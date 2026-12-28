use super::*;
use crate::backend::PtyState;

// Capture writes at the PTY boundary, including the exact grouping of replies per read.
struct Session {
    terminal: Terminal,
    parser: OutputParser,
    writes: Receiver<Vec<u8>>,
    events: Receiver<TerminalEvent>,
}

impl Session {
    fn new() -> Self {
        let (input, writes) = async_channel::unbounded();
        let state = Arc::new(Mutex::new(PtyState { master: None, child: None }));
        let backend = LocalBackend { state, input, client_only: false };
        let (sender, events) = async_channel::unbounded();
        let listener =
            ZedEventListener { events: sender, title: Arc::default(), replies: Arc::default(), muted: Arc::default() };
        let size = TerminalSize::default();
        let shared = Arc::new(Shared {
            grid: Mutex::new(GridState {
                term: Term::new(Config::default(), &size, listener.clone()),
                size,
                scale: 1.0,
                selecting: false,
                focused: None,
                light: None,
                color_scheme_reports: false,
                palette: None,
            }),
            listener,
            exit: Mutex::default(),
            dirty: AtomicBool::default(),
            generation: AtomicU64::default(),
            recorder: None,
        });
        Self {
            terminal: Terminal {
                shared,
                backend,
                session: None,
                child: None,
                default_max_lines: 10_000,
                _writer: None,
            },
            parser: OutputParser::default(),
            writes,
            events,
        }
    }

    fn output(&mut self, data: &[u8]) {
        self.terminal.shared.process_output(&mut self.parser, data, &self.terminal.backend.input);
    }
}

#[test]
fn split_query_preserves_order_and_reports_scaled_cell_and_window_sizes() {
    let mut session = Session::new();
    let term = &session.terminal;
    assert_eq!(TerminalSize::default().total_lines(), term.screen_lines());
    assert_eq!(term.scroll_info(), (24, 24, 0));
    assert_eq!(term.cell_dimensions(), (8., 16.));
    term.set_pixel_scale(1.5);
    term.set_pixel_scale(f32::NAN);
    session.output(b"\x1b[1");
    assert!(session.writes.is_empty());
    session.output(b"6t\x1b[14t\x1b[5n");
    assert_eq!(session.writes.try_recv().unwrap(), b"\x1b[6;24;12t\x1b[4;576;960t\x1b[0n");
}

#[test]
fn color_queries_use_the_host_palette_unless_the_program_overrides_it() {
    let mut session = Session::new();
    session.terminal.set_osc_palette(OscPalette { foreground: 0x123456, ..OscPalette::fallback(false) });
    session.output(b"\x1b]10;?\x07\x1b]10;#abcdef\x07\x1b]10;?\x07");
    assert_eq!(session.writes.try_recv().unwrap(), b"\x1b]10;rgb:1212/3434/5656\x07\x1b]10;rgb:abab/cdcd/efef\x07");
}

#[test]
fn appearance_reports_require_subscription_and_an_actual_change() {
    let mut session = Session::new();
    session.terminal.set_light_appearance(false);
    session.output(b"\x1b[?996n\x1b[?2031$p\x1b[?2031h\x1b[?2031$p");
    assert_eq!(session.writes.try_recv().unwrap(), b"\x1b[?997;1n\x1b[?2031;2$y\x1b[?2031;1$y");
    session.terminal.set_light_appearance(true);
    assert_eq!(session.writes.try_recv().unwrap(), b"\x1b[?997;2n");
    session.terminal.set_light_appearance(true);
    session.output(b"\x1b[?2031l");
    session.terminal.set_light_appearance(false);
    assert!(session.writes.is_empty());
}

#[test]
fn focus_reporting_only_sends_transitions() {
    let mut session = Session::new();
    session.output(b"\x1b[?1004h");
    for focused in [true, true, false, true] {
        session.terminal.set_focused(focused);
    }
    assert_eq!(session.writes.try_recv().unwrap(), b"\x1b[O");
    assert_eq!(session.writes.try_recv().unwrap(), b"\x1b[I");
    assert!(session.writes.is_empty());
}

#[test]
fn restoring_an_empty_title_notifies_the_host() {
    let mut session = Session::new();
    session.output(b"\x1b[22t\x1b]2;editor\x07\x1b[23t");
    assert_eq!(session.events.try_recv().unwrap(), TerminalEvent::Title("editor".into()));
    assert_eq!(session.events.try_recv().unwrap(), TerminalEvent::Title(String::new()));
    assert_eq!(session.terminal.title(), None);
}

#[test]
fn alternate_screen_line_selection_includes_the_whole_row() {
    let mut session = Session::new();
    session.output("\x1b[?1049h\x1b[?1hone 猫\r\ntwo".as_bytes());
    let term = &session.terminal;
    assert!(term.is_alt_screen() && term.is_app_cursor_mode());
    term.start_line_selection(2, 0);
    assert_eq!(term.get_selected_text().as_deref(), Some("one 猫\n"));
}

#[test]
fn legacy_mouse_reports_keep_modifiers_and_reject_unrepresentable_coordinates() {
    let mut session = Session::new();
    session.output(b"\x1b[?1003h");
    let term = &session.terminal;
    assert!(term.is_mouse_mode() && term.supports_mouse_drag() && term.supports_mouse_motion());
    term.send_mouse_button(1, false, 1, 2, 4);
    assert_eq!(session.writes.try_recv().unwrap(), b"\x1b[M'\"#");
    term.send_mouse_motion(222, 0, 0);
    assert_eq!(session.writes.try_recv().unwrap(), b"\x1b[MC\xff!");
    term.send_mouse_motion(223, 0, 0);
    assert!(session.writes.is_empty());
    session.output(b"\x1b[?1005h");
    session.terminal.send_mouse_drag(0, 223, 0, 0);
    assert_eq!(session.writes.try_recv().unwrap(), "\x1b[M@Ā!".as_bytes());
    session.terminal.send_mouse_motion(2015, 0, 0);
    assert!(session.writes.is_empty());
}
