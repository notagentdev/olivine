use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use gpui::{
    ClipboardItem, Entity, EntityInputHandler, KeyBinding, KeyDownEvent, KeyUpEvent, Keystroke, Pixels, Point,
    ScrollDelta, TestAppContext, TouchPhase, VisualTestContext, point, size,
};
use olivin_terminal::alacritty_terminal::grid::Dimensions;
use olivin_terminal::{SpawnOptions, TerminalSize};
use tempfile::TempDir;

use super::*;

fn shell() -> Option<String> {
    #[cfg(unix)]
    let path = std::env::var_os("PATH")
        .and_then(|path| std::env::split_paths(&path).map(|path| path.join("sh")).find(|path| path.is_file()));
    #[cfg(windows)]
    let path = std::env::var_os("ComSpec")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("SystemRoot").map(|dir| PathBuf::from(dir).join("System32").join("cmd.exe")));
    path.filter(|path| path.is_file()).and_then(|path: PathBuf| path.into_os_string().into_string().ok())
}

struct Session<'a> {
    _dir: TempDir,
    terminal: Arc<Terminal>,
    view: Entity<TerminalView>,
    cx: &'a mut VisualTestContext,
}

impl<'a> Session<'a> {
    fn new(cx: &'a mut TestAppContext) -> Option<Self> {
        let program = Some(shell()?);
        let dir = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        let (args, env) = (&["-i"][..], vec![("PS1".into(), "".into()), ("ENV".into(), "".into())]);
        #[cfg(windows)]
        let (args, env) = (&["/D", "/Q"][..], Vec::new());
        let (terminal, events) = Terminal::spawn(SpawnOptions {
            cwd: dir.path().to_path_buf(),
            program,
            args: args.iter().map(|arg| (*arg).into()).collect(),
            env,
            size: TerminalSize::default(),
        })
        .unwrap();
        let (view, cx) = cx.add_window_view(|window, cx| TerminalView::new(terminal.clone(), events, window, cx));
        cx.update(|window, cx| view.read(cx).focus.focus(window));
        let mut session = Self { _dir: dir, terminal, view, cx };
        session.redraw();
        Some(session)
    }

    fn redraw(&mut self) {
        self.cx.run_until_parked();
        self.cx.update(|window, cx| window.draw(cx).clear());
    }

    fn wait<T>(&mut self, description: &str, check: impl Fn(&Terminal) -> Option<T>) -> T {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            self.redraw();
            if let Some(result) = check(&self.terminal) {
                return result;
            }
            assert!(Instant::now() < end, "Timed out waiting for {description}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn command(&mut self, command: &str) {
        self.cx.simulate_input(command);
        self.cx.simulate_keystrokes("enter");
    }

    fn row(&mut self, text: &str) -> i32 {
        self.wait(text, |terminal| find_row(terminal, text))
    }

    fn cell(&mut self, col: f32, row: i32) -> Point<Pixels> {
        self.cx.update(|_, cx| {
            let grid = self.view.read(cx).grid.unwrap();
            grid.bounds.origin + point(grid.cell.width * col, grid.cell.height * (row as f32 + 0.5))
        })
    }

    fn scroll(&mut self, position: Point<Pixels>, lines: f32) {
        self.cx.simulate_event(ScrollWheelEvent {
            position,
            delta: ScrollDelta::Lines(point(0., lines)),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
        });
    }

    fn key(&mut self, name: &str, modifiers: Modifiers) {
        let keystroke = Keystroke { key: name.to_owned(), key_char: None, modifiers };
        self.cx.simulate_event(KeyDownEvent { keystroke: keystroke.clone(), is_held: false });
        self.cx.simulate_event(KeyUpEvent { keystroke });
    }
}

fn find_row(terminal: &Terminal, text: &str) -> Option<i32> {
    terminal.with_content(|term| {
        let grid = term.grid();
        let mut row = String::new();
        for item in grid.display_iter() {
            row.push(item.cell.c);
            if item.point.column == grid.last_column() {
                if row.trim_end() == text {
                    return Some(item.point.line.0 + grid.display_offset() as i32);
                }
                row.clear();
            }
        }
        None
    })
}

fn clipboard_modifiers() -> Modifiers {
    Modifiers { shift: !cfg!(target_os = "macos"), ..Modifiers::secondary_key() }
}

#[gpui::test]
fn input_enter_resize_and_exit(cx: &mut TestAppContext) {
    let Some(mut session) = Session::new(cx) else { return };
    let received = Rc::new(RefCell::new(Vec::new()));
    let _events = session.cx.update(|_, cx| {
        let received = received.clone();
        cx.subscribe(&session.view, move |_, event, _| match event {
            TerminalViewEvent::Title(title) => received.borrow_mut().push(TerminalViewEvent::Title(title.clone())),
            TerminalViewEvent::Exit(status) => received.borrow_mut().push(TerminalViewEvent::Exit(*status)),
            TerminalViewEvent::Bell => received.borrow_mut().push(TerminalViewEvent::Bell),
        })
    });

    session.cx.simulate_input("echo olivin-echo");
    assert!(find_row(&session.terminal, "olivin-echo").is_none());
    session.cx.simulate_keystrokes("enter");
    session.row("olivin-echo");

    session.cx.simulate_resize(size(px(650.), px(400.)));
    session.redraw();
    let before = session.terminal.screen_lines();
    session.cx.simulate_resize(size(px(460.), px(180.)));
    session.wait("changed rows after resizing", |term| (term.screen_lines() < before).then_some(()));

    #[cfg(unix)]
    {
        session.command(r"printf '\033]2;view-title\007\007'");
        session.wait("title and bell events", |_| {
            let events = received.borrow();
            (events.contains(&TerminalViewEvent::Title("view-title".into()))
                && events.contains(&TerminalViewEvent::Bell))
            .then_some(())
        });
    }
    session.command("exit");
    session.wait("exit event", |_| received.borrow().contains(&TerminalViewEvent::Exit(Some(0))).then_some(()));
}

#[gpui::test]
fn preedit_uses_utf16_and_only_committed_input_reaches_the_shell(cx: &mut TestAppContext) {
    let Some(mut session) = Session::new(cx) else { return };
    session.cx.update(|window, cx| {
        session.view.update(cx, |view, cx| {
            view.replace_and_mark_text_in_range(None, "漢🌿", None, window, cx);
            assert_eq!(view.marked_text_range(window, cx), Some(0..3));
            assert_eq!(view.selected_text_range(false, window, cx).unwrap().range, 3..3);
            assert_eq!(view.text_for_range(1..3, &mut None, window, cx).as_deref(), Some("🌿"));
            assert_eq!(view.text_for_range(1..2, &mut None, window, cx), None);
            view.replace_text_in_range(None, "echo committed", window, cx);
            assert_eq!(view.marked_text_range(window, cx), None);
        });
    });
    session.cx.simulate_keystrokes("enter");
    session.row("committed");
}

#[gpui::test]
fn ime_anchors_at_the_cursor_and_unmark_discards_preedit(cx: &mut TestAppContext) {
    let Some(session) = Session::new(cx) else { return };
    session.cx.update(|window, cx| {
        session.view.update(cx, |view, cx| {
            let grid = view.grid.unwrap();
            view.replace_and_mark_text_in_range(None, "漢", None, window, cx);
            let rect = view.bounds_for_range(0..1, grid.bounds, window, cx).unwrap();
            assert_eq!(rect.size, grid.cell);
            assert!(grid.bounds.contains(&rect.origin));
            assert_eq!(view.character_index_for_point(rect.origin, window, cx), None);
            view.unmark_text(window, cx);
            assert_eq!(view.marked_text_range(window, cx), None);
            assert_eq!(view.selected_text_range(false, window, cx).unwrap().range, 0..0);
        });
    });
}

#[gpui::test]
fn blur_cancels_preedit_and_held_keys(cx: &mut TestAppContext) {
    let Some(mut session) = Session::new(cx) else { return };
    session.cx.update(|window, _| window.activate_window());
    session.redraw();
    let keystroke = Keystroke { key: "left".into(), ..Default::default() };
    session.cx.simulate_event(KeyDownEvent { keystroke, is_held: false });
    session.cx.update(|window, cx| {
        session.view.update(cx, |view, cx| {
            assert!(view.pressed_keys.contains("left"));
            view.replace_and_mark_text_in_range(None, "漢", None, window, cx);
        });
        window.blur();
    });
    session.redraw();
    session.cx.update(|_, cx| {
        let view = session.view.read(cx);
        assert!(view.pressed_keys.is_empty());
        assert!(view.marked_text.is_empty());
    });
}

#[gpui::test]
fn drag_past_left_edge_selects_to_start_and_releases_outside(cx: &mut TestAppContext) {
    let Some(mut session) = Session::new(cx) else { return };
    session.command("echo first second");
    let row = session.row("first second");
    let start = session.cell(4.8, row);
    let outside = session.cell(-2., row);
    let mods = Modifiers::secondary_key();
    session.cx.simulate_mouse_down(start, MouseButton::Left, mods);
    session.cx.simulate_mouse_move(outside, MouseButton::Left, mods);
    session.cx.simulate_mouse_up(outside, MouseButton::Left, mods);
    assert!(session.cx.opened_url().is_none());
    session.cx.simulate_mouse_down(start, MouseButton::Right, mods);
    session.cx.simulate_mouse_up(start, MouseButton::Right, mods);
    assert_eq!(session.terminal.selected_text().as_deref(), Some("first"));
    assert!(!session.cx.update(|_, cx| session.view.read(cx).selecting));
}

#[gpui::test]
fn reverse_drag_selects_in_reading_order_until_a_key_is_sent(cx: &mut TestAppContext) {
    let Some(mut session) = Session::new(cx) else { return };
    let rows = session.terminal.screen_lines();
    session.view.update(session.cx, |view, cx| view.set_font(MONOSPACE.into(), 22., cx));
    session.redraw();
    assert!(session.terminal.screen_lines() < rows);
    session.command("echo first second third");
    let row = session.row("first second third");
    let right = session.cell(11.8, row);
    let left = session.cell(0.2, row);
    let none = Modifiers::none();
    session.cx.simulate_mouse_down(right, MouseButton::Left, none);
    session.cx.simulate_mouse_move(left, MouseButton::Left, none);
    session.cx.simulate_mouse_up(left, MouseButton::Left, none);
    assert_eq!(session.terminal.selected_text().as_deref(), Some("first second"));
    session.key("insert", none);
    assert!(session.terminal.selected_text().is_none());
}

#[gpui::test]
fn select_copy_paste_and_open_link(cx: &mut TestAppContext) {
    let Some(mut session) = Session::new(cx) else { return };
    session.command("echo select alpha beta");
    let row = session.row("select alpha beta");
    let left = session.cell(7.2, row);
    let right = session.cell(11.8, row);
    let none = Modifiers::none();
    session.cx.simulate_mouse_down(left, MouseButton::Left, none);
    session.cx.simulate_mouse_move(right, MouseButton::Left, none);
    session.cx.simulate_mouse_up(right, MouseButton::Left, none);
    assert_eq!(session.terminal.selected_text().as_deref(), Some("alpha"));
    session.key("c", clipboard_modifiers());
    assert_eq!(
        session.cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text())).as_deref(),
        Some("alpha")
    );

    for (click_count, expected) in [(2, "alpha"), (3, "select alpha beta")] {
        session.cx.simulate_event(MouseDownEvent {
            position: left,
            button: MouseButton::Left,
            modifiers: none,
            click_count,
            first_mouse: false,
        });
        session.cx.simulate_event(MouseUpEvent {
            position: left,
            button: MouseButton::Left,
            modifiers: none,
            click_count,
        });
        assert_eq!(session.terminal.selected_text().unwrap().trim_end(), expected);
    }

    session.cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("echo olivin-paste".into())));
    session.key("v", clipboard_modifiers());
    session.cx.simulate_keystrokes("enter");
    session.row("olivin-paste");

    let url = "https://example.com/olivin";
    session.command(&format!("echo {url}"));
    let row = session.row(url);
    let link = session.cell(2.5, row);
    session.cx.simulate_click(link, Modifiers::secondary_key());
    assert_eq!(session.cx.opened_url().as_deref(), Some(url));
}

#[gpui::test]
fn wheel_moves_view_through_scrollback(cx: &mut TestAppContext) {
    let Some(mut session) = Session::new(cx) else { return };
    #[cfg(unix)]
    session.command("for n in 1 2 3 4 5 6 7 8 9 10 11 12; do echo history-$n; done");
    #[cfg(windows)]
    session.command("for /L %n in (1,1,12) do @echo history-%n");
    session.cx.simulate_resize(size(px(640.), px(100.)));
    session.row("history-12");
    let position = session.cell(2.5, 1);
    assert_eq!(session.terminal.display_offset(), 0);
    session.scroll(position, 3.);
    assert_eq!(session.terminal.display_offset(), 3);
    session.scroll(position, -3.);
    assert_eq!(session.terminal.display_offset(), 0);
}

#[cfg(unix)]
impl Session<'_> {
    fn expect_bytes(&mut self, modes: &str, expected: &[u8]) -> String {
        self.cx.simulate_resize(size(px(1400.), px(420.)));
        self.redraw();
        self.command(&format!(
            r#"stty raw -echo; printf '{modes}RAW-READY\r\n'; printf '\r\n%s\r\n' "$(od -An -v -tx1 -N {} | tr -d ' \n')""#,
            expected.len(),
        ));
        self.row("RAW-READY");
        use std::fmt::Write as _;
        let mut hex = String::new();
        for byte in expected {
            write!(&mut hex, "{byte:02x}").unwrap();
        }
        hex
    }
}

#[cfg(unix)]
#[gpui::test]
fn application_cursor_bracketed_paste_and_mouse_reach_the_program(cx: &mut TestAppContext) {
    let Some(mut session) = Session::new(cx) else { return };
    let bytes = session.expect_bytes(
        r"\033[?1h\033[?2004h\033[?1003h\033[?1006h",
        b"\x1bOA\x1b[200~clip\x1b[201~\x1b[<35;2;2M\x1b[<0;2;2M\x1b[<32;3;2M\x1b[<0;3;2m\x1b[<64;3;2M",
    );
    session.key("up", Modifiers::none());
    session.cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("clip".into())));
    session.key("v", clipboard_modifiers());

    let start = session.cell(1.5, 1);
    let end = session.cell(2.5, 1);
    let none = Modifiers::none();
    session.cx.simulate_mouse_move(start, None, none);
    session.cx.simulate_mouse_down(start, MouseButton::Left, none);
    session.cx.simulate_mouse_move(end, MouseButton::Left, none);
    session.cx.simulate_mouse_up(end, MouseButton::Left, none);
    session.scroll(end, 1.);
    session.row(&bytes);
}

#[cfg(unix)]
#[gpui::test]
fn styled_unicode_and_blocks_copy_as_plain_text(cx: &mut TestAppContext) {
    let Some(mut session) = Session::new(cx) else { return };
    session.command(
        r"printf '\033]4;1;#123456\007\033[31;1;3;4;9mBold\033[2;7;38;2;1;2;3;48;5;202m漢e\314\201╭█\033[0m\n'",
    );
    let row = session.row("Bold漢 e╭█");
    session.redraw();
    let position = session.cell(1.5, row);
    session.cx.simulate_event(MouseDownEvent {
        position,
        button: MouseButton::Left,
        modifiers: Modifiers::none(),
        click_count: 3,
        first_mouse: false,
    });
    session.cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::none());
    session.key("c", clipboard_modifiers());
    let copied = session.cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap());
    assert_eq!(copied.trim_end(), "Bold漢e\u{301}╭█");
}

#[cfg(unix)]
#[gpui::test]
fn osc52_sets_the_clipboard_without_a_selection(cx: &mut TestAppContext) {
    let Some(mut session) = Session::new(cx) else { return };
    session.command(r"printf '\033]52;c;aGk=\007stored\n'");
    session.row("stored");
    session.redraw();
    session.key("c", clipboard_modifiers());
    let copied = session.cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(copied.as_deref(), Some("hi"));
}

#[cfg(unix)]
#[gpui::test]
fn bound_space_and_multiline_commit_preserve_input(cx: &mut TestAppContext) {
    let Some(mut session) = Session::new(cx) else { return };
    let bytes = session.expect_bytes(r"\033[?2004h", b" \x1b[200~a\nb\x1b[201~");
    session.cx.update(|_, cx| cx.bind_keys([KeyBinding::new("space", AppShortcut, None)]));
    session.key("space", Modifiers::none());
    session.cx.update(|window, cx| {
        session.view.update(cx, |view, cx| {
            view.replace_text_in_range(None, "", window, cx);
            view.replace_text_in_range(None, "a\nb", window, cx);
        });
    });
    session.row(&bytes);
}

#[cfg(unix)]
#[gpui::test]
fn sgr_mouse_reports_modified_buttons_but_ignores_navigation(cx: &mut TestAppContext) {
    let Some(mut session) = Session::new(cx) else { return };
    let bytes = session
        .expect_bytes(r"\033[?1000h\033[?1006h", b"\x1b[<13;2;2M\x1b[<13;2;2m\x1b[<14;2;2M\x1b[<14;2;2m\x1b[<65;2;2M");
    let position = session.cell(1.5, 1);
    let mods = Modifiers { shift: true, alt: true, ..Modifiers::none() };
    for button in [MouseButton::Navigate(gpui::NavigationDirection::Back), MouseButton::Middle, MouseButton::Right] {
        session.cx.simulate_mouse_down(position, button, mods);
        session.cx.simulate_mouse_up(position, button, mods);
    }
    session.scroll(position, -0.5);
    session.scroll(position, -0.5);
    session.row(&bytes);
}

gpui::actions!(terminal_view_tests, [AppShortcut]);

#[gpui::test]
fn application_shortcuts_keep_platform_precedence(cx: &mut TestAppContext) {
    let Some(mut session) = Session::new(cx) else { return };
    let calls = Rc::new(Cell::new(0));
    session.cx.update(|_, cx| {
        let calls = calls.clone();
        cx.on_action(move |_: &AppShortcut, _| calls.set(calls.get() + 1));
        cx.bind_keys([
            KeyBinding::new("secondary-b", AppShortcut, None),
            KeyBinding::new("secondary-shift-b", AppShortcut, None),
        ]);
    });
    session.key("b", Modifiers::secondary_key());
    assert_eq!(calls.get(), usize::from(cfg!(target_os = "macos")));
    session.key("b", Modifiers { shift: true, ..Modifiers::secondary_key() });
    assert_eq!(calls.get(), 1 + usize::from(cfg!(target_os = "macos")));
}

struct Workspace(Entity<TerminalView>, Rc<Cell<usize>>);

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let calls = self.1.clone();
        div()
            .size_full()
            .key_context("Workspace")
            .on_action(move |_: &AppShortcut, _, _| calls.set(calls.get() + 1))
            .child(self.0.clone())
    }
}

#[gpui::test]
fn focused_terminal_gets_keys_before_workspace_bindings(cx: &mut TestAppContext) {
    let Some(mut session) = Session::new(cx) else { return };
    #[cfg(unix)]
    let bytes = session.expect_bytes("", b"\x1bOQxyzz");
    let calls = Rc::new(Cell::new(0));
    session.cx.update(|window, cx| {
        let view = session.view.clone();
        window.replace_root(cx, |_, _| Workspace(view, calls.clone()));
        cx.bind_keys([
            KeyBinding::new("f2", AppShortcut, Some("Workspace")),
            KeyBinding::new("x", AppShortcut, Some("Workspace")),
            KeyBinding::new("z z", AppShortcut, Some("Workspace")),
            KeyBinding::new("secondary-shift-b", AppShortcut, Some("Workspace")),
        ]);
    });
    session.redraw();
    session.key("f2", Modifiers::none());
    session.cx.simulate_input("xyzz");
    assert_eq!(calls.get(), 0);
    session.key("b", Modifiers { shift: true, ..Modifiers::secondary_key() });
    assert_eq!(calls.get(), 1);
    #[cfg(unix)]
    session.row(&bytes);
}

#[cfg(unix)]
#[gpui::test]
fn kitty_key_press_repeat_and_release_reach_the_program(cx: &mut TestAppContext) {
    let Some(mut session) = Session::new(cx) else { return };
    let bytes = session.expect_bytes(r"\033[>3u", b"\x1b[98;5u\x1b[98;5:2u\x1b[98;5:3u");
    let keystroke =
        Keystroke { key: "b".into(), key_char: None, modifiers: Modifiers { control: true, ..Modifiers::none() } };
    session.cx.simulate_event(KeyDownEvent { keystroke: keystroke.clone(), is_held: false });
    session.cx.simulate_event(KeyDownEvent { keystroke: keystroke.clone(), is_held: true });
    session.cx.simulate_event(KeyUpEvent { keystroke });
    session.row(&bytes);
}

fn find_keys() -> &'static str {
    if cfg!(target_os = "macos") { "secondary-f" } else { "secondary-shift-f" }
}

impl Session<'_> {
    /// Forty numbered lines, so that the first ones are scrollback.
    fn numbered(&mut self) {
        self.command("i=0; while [ $i -lt 40 ]; do echo line-$i; i=$((i+1)); done; echo Needle; echo needle");
        self.row("needle");
        self.cx.simulate_resize(size(px(600.), px(200.)));
        self.redraw();
    }

    fn click(&mut self, selector: &'static str) {
        let bounds = self.cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn"));
        self.cx.simulate_click(bounds.center(), Modifiers::none());
        self.redraw();
    }

    fn typed(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.redraw();
    }

    fn input(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.redraw();
    }

    fn shown(&mut self, selector: &'static str) -> bool {
        self.cx.debug_bounds(selector).is_some()
    }
}

#[cfg(unix)]
#[gpui::test]
fn search_bar_counts_steps_scrolls_and_keeps_its_keys_from_the_shell(cx: &mut TestAppContext) {
    let Some(mut session) = Session::new(cx) else { return };
    session.numbered();
    session.typed(find_keys());
    assert!(session.shown("terminal-find") && session.shown("terminal-find-count 0 of 0"));

    // One match, in the scrollback: it is scrolled to and marked.
    session.input("line-3");
    let found = session.view.read_with(session.cx, |view, _| view.marks().0.len());
    assert_eq!(found, 11, "line-3 and line-30 to line-39");
    session.typed("backspace backspace backspace backspace backspace backspace");
    session.input("line-7");
    assert!(session.shown("terminal-find-count 1 of 1"));
    assert!(session.terminal.display_offset() > 0);
    let (matches, current) = session.view.read_with(session.cx, |view, _| view.marks());
    assert_eq!((matches.len(), current), (1, 0));
    assert!(matches[0].start.line.0 < 0);

    // Two matches: case, next, previous.
    session.typed("escape");
    assert!(!session.shown("terminal-find"));
    session.terminal.scroll_to_bottom();
    session.typed(find_keys());
    session.input("needle");
    // The typed command line holds both words too, above the screen or on it.
    let all = session.view.read_with(session.cx, |view, _| view.marks().0.len());
    assert!(all >= 2);
    let current = |session: &Session<'_>| session.view.read_with(session.cx, |view, _| view.marks().1);
    let first = current(&session);
    session.typed("enter");
    assert_eq!(current(&session), (first + 1) % all);
    session.typed("shift-enter");
    assert_eq!(current(&session), first);
    session.click("terminal-find-next");
    assert_eq!(current(&session), (first + 1) % all);
    session.click("terminal-find-previous");
    assert_eq!(current(&session), first);
    session.click("terminal-find-case");
    assert!(session.view.read_with(session.cx, |view, _| view.marks().0.len()) < all);

    // A regular expression, and a broken one.
    session.click("terminal-find-regex");
    session.typed("backspace backspace backspace backspace backspace backspace");
    session.input("(");
    assert!(session.shown("terminal-find-count Invalid expression"));
    session.input("a|b)");
    assert!(!session.shown("terminal-find-count Invalid expression"));

    session.click("terminal-find-close");
    assert!(!session.shown("terminal-find"));
    // Nothing typed into the bar reached the shell: the next command runs as typed.
    session.command("echo after-search");
    session.row("after-search");
}

#[cfg(unix)]
#[gpui::test]
fn search_bar_stays_open_while_the_grid_takes_the_keys(cx: &mut TestAppContext) {
    let Some(mut session) = Session::new(cx) else { return };
    session.typed(find_keys());
    session.input("after");
    let row = session.cell(1., 5);
    session.cx.simulate_click(row, Modifiers::none());
    session.redraw();
    session.command("echo after-click");
    session.row("after-click");
    assert!(session.shown("terminal-find"));
    // New output is searched as it arrives.
    assert!(session.view.read_with(session.cx, |view, _| !view.marks().0.is_empty()));
}
