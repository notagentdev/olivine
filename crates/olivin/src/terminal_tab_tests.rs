//! Headless tests of shell tabs using a real PTY in a temporary vault.

use std::fs;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use gpui::{Entity, Focusable, Modifiers, MouseButton, TestAppContext, VisualTestContext, font, point, px, size};
use olivin_terminal::Terminal;
use olivin_terminal::alacritty_terminal::grid::Dimensions;
use olivin_terminal_view::TerminalView;
use olivin_ui::IconName;
use serde_json::{Value, json};

use super::{TabKind, Target, Workspace, tab_icon};
use crate::root::Launch;
use crate::settings_view_tests::reveal;
use crate::ui_tests::{Fixture, advance, bounds, click, disk, opening, repaint, start, titles, workspace};

pub(super) const SHELL: &str = if cfg!(windows) { "cmd.exe" } else { "sh" };

pub(super) fn open<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let (root, cx) = start(cx, fixture, Launch { open: vec!["a.md".into()], ..opening(fixture) });
    let ws = workspace(cx, &root);
    let file = fixture.dir.path().join("settings.json");
    fs::write(&file, json!({"terminal_shell": SHELL}).to_string()).unwrap();
    ws.update(cx, |ws, cx| ws.set_settings_file(file, cx));
    cx.simulate_resize(size(px(1500.), px(800.)));
    repaint(cx);
    (ws, cx)
}

#[gpui::test]
fn exhausted_terminal_ids_leave_the_current_tab_alone(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx) = open(cx, &fixture);
    ws.update(cx, |ws, _| ws.next_terminal = u32::MAX);
    let before = titles(cx, &ws);
    keys(cx, "secondary-shift-`");
    assert_eq!(titles(cx, &ws), before);
    ws.read_with(cx, |ws, _| assert_eq!(ws.status.as_deref(), Some("No more terminal IDs are available")));
}

pub(super) fn keys(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

pub(super) fn enter(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
    keys(cx, "enter");
}

pub(super) fn terminal(
    cx: &VisualTestContext,
    ws: &Entity<Workspace>,
    id: u32,
) -> (Entity<TerminalView>, Arc<Terminal>) {
    cx.read(|app| {
        let tab = ws.read(app).tabs.iter().find(|tab| tab.target == Target::Terminal(id)).unwrap();
        let TabKind::Terminal(view) = &tab.kind else { panic!("a terminal tab has a terminal view") };
        (view.clone(), view.read(app).terminal().clone())
    })
}

/// Waits until `check` holds. PowerShell alone can take many seconds to start on a busy machine.
pub(super) fn wait(
    cx: &mut VisualTestContext,
    shell: &Terminal,
    description: &str,
    check: impl Fn(&mut VisualTestContext) -> bool,
) {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        repaint(cx);
        if check(cx) {
            return;
        }
        assert!(
            Instant::now() < end,
            "Timed out waiting for {description}; exit {:?}, title {:?}, rows {:#?}",
            shell.exited(),
            shell.title(),
            rows(shell)
        );
        thread::sleep(Duration::from_millis(5));
    }
}

/// The rows on the screen that are not empty.
pub(super) fn rows(terminal: &Terminal) -> Vec<String> {
    terminal.with_content(|term| {
        let grid = term.grid();
        let mut rows = vec![String::new()];
        for item in grid.display_iter() {
            rows.last_mut().unwrap().push(item.cell.c);
            if item.point.column == grid.last_column() {
                rows.push(String::new());
            }
        }
        rows.iter().map(|row| row.trim_end().to_owned()).filter(|row| !row.is_empty()).collect()
    })
}

pub(super) fn has_line(terminal: &Terminal, text: &str) -> bool {
    rows(terminal).iter().any(|row| row == text)
}

#[gpui::test]
fn the_command_opens_the_terminal_in_the_vault_and_close_ends_the_shell(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx) = open(cx, &fixture);
    keys(cx, "secondary-p");
    enter(cx, "Terminal: Open");
    let (view, shell) = terminal(cx, &ws, 0);
    assert!(cx.update(|window, app| view.focus_handle(app).is_focused(window)));
    assert_eq!(tab_icon(&Target::Terminal(0)), Some(IconName::Terminal));
    // ConPTY may set a title when cmd starts. A shell that sets none uses the fallback.
    if cfg!(unix) {
        assert_eq!(titles(cx, &ws), ["a", "Terminal"]);
    }

    // Typed before the shell has its prompt, the prompt comes after it: the path gets a row of its own.
    enter(cx, if cfg!(windows) { "cd" } else { "echo; pwd" });
    let vault = olivin_core::plain_path(&fixture.root).to_string_lossy().into_owned();
    wait(cx, &shell, "the vault path", |_| has_line(&shell, &vault));

    click(cx, "tab-1-close");
    assert_eq!(titles(cx, &ws), ["a"]);
    // Keep an Arc to prove that closing the tab kills it outright, not just on drop.
    wait(cx, &shell, "the shell to be reaped", |_| shell.exited().is_some());
}

#[gpui::test]
fn the_ribbon_and_shortcut_make_distinct_unsaved_tabs_and_exit_leaves_a_tab(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx) = open(cx, &fixture);
    click(cx, "ribbon-terminal");
    repaint(cx);
    let (_, first) = terminal(cx, &ws, 0);
    keys(cx, "secondary-shift-`");
    let (_, second) = terminal(cx, &ws, 1);
    assert!(!Arc::ptr_eq(&first, &second));
    assert_eq!(titles(cx, &ws).len(), 3);

    #[cfg(unix)]
    enter(cx, "printf '\\033]2;Olivine session\\007'");
    #[cfg(windows)]
    {
        // Supply literal OSC bytes as in the terminal core's cmd title test. cmd takes its own title back when a
        // command ends, so the file waits for the next line and runs it.
        let title = b"@echo off\r\n<nul set /p \"=\x1b]2;Olivine session\x07\"\r\nset /p next=\r\n%next%\r\n";
        fs::write(fixture.root.join("title.bat"), title).unwrap();
        enter(cx, "title.bat");
    }
    wait(cx, &second, "the shell title", |cx| titles(cx, &ws).last().is_some_and(|title| title == "Olivine session"));
    enter(cx, "exit 7");
    wait(cx, &second, "the exit status", |cx| {
        second.exited() == Some(Some(7)) && cx.debug_bounds("terminal-exit").is_some()
    });
    assert_eq!(titles(cx, &ws).len(), 3);
    assert!(first.exited().is_none());

    advance(cx, 1_100);
    let layout: Value = serde_json::from_str(&disk(&fixture, ".olivin/workspace.json")).unwrap();
    assert_eq!(layout["groups"][0]["tabs"], json!(["a.md", {"terminal": 0}, {"terminal": 1}]));
    assert_eq!(layout["groups"][0]["active"], 2);

    let from = bounds(cx, "tab-1-label").center();
    let document = bounds(cx, "document");
    let to = point(document.right() - px(16.), document.center().y);
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    repaint(cx);
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::default());
    repaint(cx);
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    repaint(cx);
    let (focused, groups) = ws.read_with(cx, |ws, _| ws.groups_for_test());
    assert_eq!(focused, 1);
    assert_eq!(groups.iter().map(Vec::len).collect::<Vec<_>>(), [2, 1]);
    assert!(Arc::ptr_eq(&terminal(cx, &ws, 0).1, &first));
    assert!(first.exited().is_none());
}

#[cfg(unix)]
fn alternative_shell(fixture: &Fixture) -> (String, &'static str) {
    let sh = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|dir| dir.join("sh"))
        .find(|path| path.is_file())
        .unwrap()
        .canonicalize()
        .unwrap();
    let alias = fixture.dir.path().join("olivine-shell");
    std::os::unix::fs::symlink(sh, &alias).unwrap();
    (alias.to_str().unwrap().to_owned(), "printf '\\nselected:%s\\n' \"${0##*/}\"")
}

#[cfg(windows)]
fn alternative_shell(_: &Fixture) -> (String, &'static str) {
    ("powershell.exe".into(), "Write-Output 'selected:olivine-shell'")
}

fn field(cx: &mut VisualTestContext, selector: &str, text: &str) {
    click(cx, selector);
    keys(cx, "secondary-a");
    enter(cx, text);
}

#[gpui::test]
fn terminal_settings_and_the_appearance_font_reach_a_new_shell(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx) = open(cx, &fixture);
    let (shell, command) = alternative_shell(&fixture);
    cx.update(|window, _| window.activate_window());
    keys(cx, "secondary-,");
    click(cx, "settings-section-terminal");
    repaint(cx);
    field(cx, "settings-field-terminal-shell", &format!(" {shell} "));
    field(cx, "settings-field-terminal-font-size", "24");
    click(cx, "settings-section-appearance");
    repaint(cx);
    reveal(cx, "settings-row-monospace-font");
    let family = if cfg!(windows) {
        "Courier New"
    } else if cfg!(target_os = "macos") {
        "Monaco"
    } else {
        "Liberation Mono"
    };
    field(cx, "settings-monospace-font", family);
    keys(cx, "escape");

    let saved: Value = serde_json::from_slice(&fs::read(fixture.dir.path().join("settings.json")).unwrap()).unwrap();
    assert_eq!(saved["terminal_shell"], shell);
    assert_eq!(saved["terminal_font_size"], 24);
    assert_eq!(saved["monospace_font"], family);
    click(cx, "ribbon-terminal");
    repaint(cx);
    let (_, terminal) = terminal(cx, &ws, 0);
    enter(cx, command);
    wait(cx, &terminal, "output from the selected shell", |_| has_line(&terminal, "selected:olivine-shell"));

    let width = cx.update(|window, _| {
        let text = window.text_system();
        let id = text.resolve_font(&font(family));
        let advance = text.advance(id, px(24.), 'M').map_or(24. * 0.6, |size| f32::from(size.width));
        let scale = window.scale_factor();
        (advance * scale).ceil().max(1.) / scale
    });
    assert_eq!(terminal.cell_dimensions().0, width);
    assert!(terminal.cell_dimensions().1 >= 24.);
}
