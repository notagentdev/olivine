// Ported from NotTerm (MIT), crates/notterm-terminal/src/terminal.rs.

use std::fmt;
use std::ops::Index;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::{ClipboardType, Config, Term, TermMode, color};
use alacritty_terminal::vte::ansi::{ClearMode, Handler, Processor, Rgb};
use async_channel::{Receiver, Sender};
use parking_lot::Mutex;
use portable_pty::PtySize;

#[cfg(test)]
#[path = "protocol_tests.rs"]
mod protocol_tests;

use crate::backend::LocalBackend;
use crate::osc_colors::OscPalette;
use crate::{DetectedLink, links, pty_manager, shell_config};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerminalSize {
    pub cols: u16,
    pub rows: u16,
    pub cell_width: f32,
    pub cell_height: f32,
}

impl Default for TerminalSize {
    fn default() -> Self {
        Self { cols: 80, rows: 24, cell_width: 8.0, cell_height: 16.0 }
    }
}

impl TerminalSize {
    fn normalized(self) -> Self {
        // A terminal needs at least two columns for a wide glyph. ConPTY
        // stores both dimensions as signed 16-bit integers.
        Self {
            cols: self.cols.clamp(2, i16::MAX as u16),
            rows: self.rows.clamp(1, i16::MAX as u16),
            cell_width: self.cell_width.max(0.0),
            cell_height: self.cell_height.max(0.0),
        }
    }

    fn pty(self, scale: f32) -> PtySize {
        PtySize {
            cols: self.cols,
            rows: self.rows,
            pixel_width: pixels(f32::from(self.cols) * self.cell_width, scale),
            pixel_height: pixels(f32::from(self.rows) * self.cell_height, scale),
        }
    }
}

fn pixels(value: f32, scale: f32) -> u16 {
    (value * scale).round().clamp(0.0, f32::from(u16::MAX)) as u16
}

impl Dimensions for TerminalSize {
    fn total_lines(&self) -> usize {
        self.screen_lines()
    }

    fn screen_lines(&self) -> usize {
        usize::from(self.rows)
    }

    fn columns(&self) -> usize {
        usize::from(self.cols)
    }
}

#[derive(Clone, Debug)]
pub struct SpawnOptions {
    pub cwd: PathBuf,
    pub program: Option<String>,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub size: TerminalSize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalEvent {
    Wakeup,
    Title(String),
    Bell,
    Clipboard(String),
    Exit(Option<i32>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalError {
    Spawn(String),
}

impl fmt::Display for TerminalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spawn(message) => write!(f, "Could not start terminal: {message}"),
        }
    }
}

impl std::error::Error for TerminalError {}

/// Emulator replies queued while the grid is locked and sent in order.
enum Reply {
    Bytes(String),
    Color(usize, Arc<dyn Fn(Rgb) -> String + Send + Sync>),
    TextAreaSize(Arc<dyn Fn(WindowSize) -> String + Send + Sync>),
}

#[derive(Clone)]
pub struct ZedEventListener {
    events: Sender<TerminalEvent>,
    title: Arc<Mutex<Option<String>>>,
    replies: Arc<Mutex<Vec<Reply>>>,
}

impl EventListener for ZedEventListener {
    fn send_event(&self, event: Event) {
        let event = match event {
            Event::Title(title) => {
                *self.title.lock() = Some(title.clone());
                TerminalEvent::Title(title)
            }
            Event::ResetTitle => {
                *self.title.lock() = None;
                TerminalEvent::Title(String::new())
            }
            Event::Bell => TerminalEvent::Bell,
            // OSC 52 may copy to the system clipboard. Reads are not answered.
            Event::ClipboardStore(ClipboardType::Clipboard, text) => TerminalEvent::Clipboard(text),
            Event::PtyWrite(data) => return self.replies.lock().push(Reply::Bytes(data)),
            Event::ColorRequest(index, format) => return self.replies.lock().push(Reply::Color(index, format)),
            Event::TextAreaSizeRequest(format) => return self.replies.lock().push(Reply::TextAreaSize(format)),
            _ => return,
        };
        let _ = self.events.try_send(event);
    }
}

struct GridState {
    term: Term<ZedEventListener>,
    size: TerminalSize,
    scale: f32,
    selecting: bool,
    focused: Option<bool>,
    light: Option<bool>,
    color_scheme_reports: bool,
    palette: Option<OscPalette>,
}

impl GridState {
    fn color_scheme_report(&self) -> &'static str {
        if self.light == Some(true) { "\x1b[?997;2n" } else { "\x1b[?997;1n" }
    }

    fn window_size(&self) -> WindowSize {
        WindowSize {
            num_lines: self.size.rows,
            num_cols: self.size.cols,
            cell_width: pixels(self.size.cell_width, self.scale),
            cell_height: pixels(self.size.cell_height, self.scale),
        }
    }

    fn selection_point(&self, col: usize, row: i32) -> Point {
        let grid = self.term.grid();
        let row = row.saturating_sub(grid.display_offset() as i32);
        let line = Line(row).clamp(grid.topmost_line(), grid.bottommost_line());
        Point::new(line, Column(col.min(grid.last_column().0)))
    }
}

struct Shared {
    grid: Mutex<GridState>,
    listener: ZedEventListener,
    exit: Mutex<Option<Option<i32>>>,
    dirty: AtomicBool,
    generation: AtomicU64,
}

impl Shared {
    fn changed(&self) {
        self.generation.fetch_add(1, Relaxed);
        self.dirty.store(true, Relaxed);
    }

    fn process_output(&self, parser: &mut OutputParser, bytes: &[u8], input: &Sender<Vec<u8>>) {
        let mut state = self.grid.lock();
        let mut output = Vec::new();
        parser.advance(&mut state, self, bytes, &mut output);
        self.drain_replies(&state, &mut output);
        if !output.is_empty() {
            let _ = input.try_send(output);
        }
        self.changed();
        drop(state);
        let _ = self.listener.events.try_send(TerminalEvent::Wakeup);
    }

    fn drain_replies(&self, state: &GridState, output: &mut Vec<u8>) {
        let palette = state.palette.unwrap_or_else(|| OscPalette::fallback(state.light == Some(true)));
        for reply in self.listener.replies.lock().drain(..) {
            let reply = match reply {
                Reply::Bytes(bytes) => bytes,
                Reply::TextAreaSize(format) => format(state.window_size()),
                Reply::Color(index, format) => {
                    // Alacritty's color table only exposes Index; check its bound first.
                    let rgb = (index < color::COUNT)
                        .then(|| *state.term.colors().index(index))
                        .flatten()
                        .unwrap_or_else(|| {
                            let [_, r, g, b] = palette.color(index).to_be_bytes();
                            Rgb { r, g, b }
                        });
                    format(rgb)
                }
            };
            output.extend_from_slice(reply.as_bytes());
        }
    }
}

#[derive(Default)]
struct OutputParser {
    processor: Processor,
    partial: Vec<u8>,
}

impl OutputParser {
    /// Intercept the handful of NotTerm queries Alacritty does not answer.
    /// The only bytes held across reads are prefixes of those sequences.
    fn advance(&mut self, state: &mut GridState, shared: &Shared, bytes: &[u8], output: &mut Vec<u8>) {
        const EXTRA: [&[u8]; 5] = [b"\x1b[16t", b"\x1b[?996n", b"\x1b[?2031$p", b"\x1b[?2031h", b"\x1b[?2031l"];
        let mut buffered;
        let mut rest = if self.partial.is_empty() {
            bytes
        } else {
            buffered = std::mem::take(&mut self.partial);
            buffered.extend_from_slice(bytes);
            &buffered
        };
        while let Some(escape) = rest.iter().position(|byte| *byte == 0x1b) {
            let Some((before, after)) = rest.split_at_checked(escape) else { break };
            self.processor.advance(&mut state.term, before);
            // Resolve earlier color queries before OSC or a reset can change the palette.
            if after.starts_with(b"\x1b]") || after.starts_with(b"\x1bc") {
                shared.drain_replies(state, output);
            }
            if let Some(seq) = EXTRA.into_iter().find(|seq| after.starts_with(seq)) {
                rest = after.strip_prefix(seq).unwrap_or_default();
                // DECRQM 2031 would elicit an extra "not recognized" reply;
                // feed an ignored CSI instead to keep parser state in sync.
                let feed = if seq == b"\x1b[?2031$p" { b"\x1b[0t" } else { seq };
                self.processor.advance(&mut state.term, feed);
                let reply = match seq {
                    b"\x1b[16t" => {
                        let size = state.window_size();
                        format!("\x1b[6;{};{}t", size.cell_height, size.cell_width)
                    }
                    b"\x1b[?996n" => state.color_scheme_report().into(),
                    b"\x1b[?2031$p" => {
                        let value = if state.color_scheme_reports { 1 } else { 2 };
                        format!("\x1b[?2031;{value}$y")
                    }
                    b"\x1b[?2031h" => {
                        state.color_scheme_reports = true;
                        continue;
                    }
                    b"\x1b[?2031l" => {
                        state.color_scheme_reports = false;
                        continue;
                    }
                    _ => continue,
                };
                shared.listener.replies.lock().push(Reply::Bytes(reply));
            } else if EXTRA.iter().any(|seq| seq.starts_with(after)) {
                self.partial.extend_from_slice(after);
                return;
            } else if let Some((esc, tail)) = after.split_at_checked(1) {
                self.processor.advance(&mut state.term, esc);
                rest = tail;
            } else {
                break;
            }
        }
        self.processor.advance(&mut state.term, rest);
    }
}

/// One running local terminal. Dropping the last handle ends the PTY child.
pub struct Terminal {
    shared: Arc<Shared>,
    backend: LocalBackend,
}

impl Terminal {
    pub fn spawn(options: SpawnOptions) -> Result<(Arc<Self>, Receiver<TerminalEvent>), TerminalError> {
        let command = shell_config::build_command(&options)?;
        let size = options.size.normalized();
        let (events, receiver) = async_channel::unbounded();
        let listener = ZedEventListener { events, title: Arc::default(), replies: Arc::default() };
        let config = Config { kitty_keyboard: true, ..Config::default() };
        let shared = Arc::new(Shared {
            grid: Mutex::new(GridState {
                term: Term::new(config, &size, listener.clone()),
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
            dirty: AtomicBool::new(true),
            generation: AtomicU64::default(),
        });
        let for_reader = shared.clone();
        let for_exit = shared.clone();
        let mut parser = OutputParser::default();
        let backend = pty_manager::spawn(
            command,
            size.pty(1.0),
            move |bytes, input| for_reader.process_output(&mut parser, bytes, input),
            move |status| {
                *for_exit.exit.lock() = Some(status);
                let _ = for_exit.listener.events.try_send(TerminalEvent::Exit(status));
                for_exit.listener.events.close();
            },
        )?;
        Ok((Arc::new(Self { shared, backend }), receiver))
    }

    /// Stop the shell and its children. The exit event arrives asynchronously.
    pub fn kill(&self) {
        self.backend.kill();
    }

    /// `None` while running, or `Some` with the exit code (if available).
    pub fn exited(&self) -> Option<Option<i32>> {
        *self.shared.exit.lock()
    }

    pub fn with_content<R>(&self, f: impl FnOnce(&Term<ZedEventListener>) -> R) -> R {
        f(&self.shared.grid.lock().term)
    }

    pub fn take_dirty(&self) -> bool {
        self.shared.dirty.swap(false, Relaxed)
    }

    pub fn content_generation(&self) -> u64 {
        self.shared.generation.load(Relaxed)
    }

    pub fn send_input(&self, input: &str) {
        self.send_bytes(input.as_bytes());
    }

    pub fn send_paste(&self, text: &str) {
        let bracketed = self.mode().contains(TermMode::BRACKETED_PASTE);
        self.scroll_to_bottom();
        self.write(encode_paste(text, bracketed));
    }

    pub fn send_bytes(&self, data: &[u8]) {
        self.scroll_to_bottom();
        self.write(data.to_vec());
    }

    fn write(&self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            let _ = self.backend.input.try_send(bytes);
        }
    }

    pub fn resize(&self, size: TerminalSize) {
        let size = size.normalized();
        let mut state = self.shared.grid.lock();
        if size != state.size {
            state.term.resize(size);
            state.size = size;
            self.backend.resize(size.pty(state.scale));
            self.shared.changed();
        }
    }

    pub fn cell_dimensions(&self) -> (f32, f32) {
        let size = self.shared.grid.lock().size;
        (size.cell_width, size.cell_height)
    }

    pub fn set_pixel_scale(&self, scale: f32) {
        if scale.is_finite() && scale > 0.0 {
            let mut state = self.shared.grid.lock();
            if state.scale != scale {
                state.scale = scale;
                self.backend.resize(state.size.pty(scale));
            }
        }
    }

    pub fn screen_lines(&self) -> usize {
        self.with_content(Dimensions::screen_lines)
    }

    pub fn scroll_info(&self) -> (usize, usize, i32) {
        self.with_content(|term| (term.total_lines(), term.screen_lines(), term.grid().display_offset() as i32))
    }

    pub fn display_offset(&self) -> usize {
        self.with_content(|term| term.grid().display_offset())
    }

    pub fn scroll(&self, delta: i32) {
        self.scroll_display(Scroll::Delta(delta));
    }

    pub fn scroll_to_bottom(&self) {
        self.scroll_display(Scroll::Bottom);
    }

    fn scroll_display(&self, scroll: Scroll) {
        let mut grid = self.shared.grid.lock();
        let previous = grid.term.grid().display_offset();
        grid.term.scroll_display(scroll);
        if grid.term.grid().display_offset() != previous {
            self.shared.changed();
        }
    }

    pub fn start_selection(&self, col: usize, row: i32, side: Side) {
        self.start_selection_with_type(col, row, SelectionType::Simple, side);
    }

    pub fn start_word_selection(&self, col: usize, row: i32) {
        self.start_selection_with_type(col, row, SelectionType::Semantic, Side::Left);
    }

    pub fn start_line_selection(&self, col: usize, row: i32) {
        self.start_selection_with_type(col, row, SelectionType::Lines, Side::Left);
    }

    fn start_selection_with_type(&self, col: usize, row: i32, kind: SelectionType, side: Side) {
        let mut state = self.shared.grid.lock();
        state.term.selection = Some(Selection::new(kind, state.selection_point(col, row), side));
        state.selecting = true;
        self.shared.changed();
    }

    pub fn update_selection(&self, col: usize, row: i32, side: Side) {
        let mut state = self.shared.grid.lock();
        if state.selecting {
            let point = state.selection_point(col, row);
            if let Some(selection) = &mut state.term.selection {
                selection.update(point, side);
                self.shared.changed();
            }
        }
    }

    pub fn end_selection(&self) {
        self.shared.grid.lock().selecting = false;
    }

    pub fn clear_selection(&self) {
        let mut state = self.shared.grid.lock();
        state.selecting = false;
        if state.term.selection.take().is_some() {
            self.shared.changed();
        }
    }

    pub fn select_all(&self) {
        let mut state = self.shared.grid.lock();
        let grid = state.term.grid();
        let first = Point::new(grid.topmost_line(), Column(0));
        let end = Point::new(grid.bottommost_line(), grid.last_column());
        let mut selection = Selection::new(SelectionType::Simple, first, Side::Left);
        selection.update(end, Side::Right);
        state.term.selection = Some(selection);
        state.selecting = false;
        self.shared.changed();
    }

    pub fn selected_text(&self) -> Option<String> {
        self.with_content(Term::selection_to_string)
    }

    pub fn get_selected_text(&self) -> Option<String> {
        self.selected_text()
    }

    pub fn has_selection(&self) -> bool {
        self.with_content(|term| term.selection.is_some())
    }

    pub fn title(&self) -> Option<String> {
        self.shared.listener.title.lock().clone()
    }

    pub fn clear(&self) {
        let mut state = self.shared.grid.lock();
        state.term.clear_screen(ClearMode::All);
        state.term.goto(0, 0);
        state.term.scroll_display(Scroll::Bottom);
        state.selecting = false;
        self.shared.changed();
    }

    pub fn set_focused(&self, focused: bool) {
        let mut state = self.shared.grid.lock();
        if let Some(previous) = state.focused.replace(focused)
            && previous != focused
            && state.term.mode().contains(TermMode::FOCUS_IN_OUT)
        {
            self.write(if focused { b"\x1b[I" } else { b"\x1b[O" }.to_vec());
        }
        state.term.is_focused = focused;
    }

    pub fn set_light_appearance(&self, light: bool) {
        let mut state = self.shared.grid.lock();
        if let Some(previous) = state.light.replace(light)
            && previous != light
            && state.color_scheme_reports
        {
            self.write(state.color_scheme_report().as_bytes().to_vec());
        }
    }

    pub fn set_osc_palette(&self, palette: OscPalette) {
        self.shared.grid.lock().palette = Some(palette);
    }

    pub fn detect_urls(&self) -> Vec<DetectedLink> {
        self.with_content(|term| links::detect(term.grid()))
    }

    pub fn mode(&self) -> TermMode {
        self.with_content(|term| *term.mode())
    }

    pub fn is_alt_screen(&self) -> bool {
        self.mode().contains(TermMode::ALT_SCREEN)
    }

    pub fn is_app_cursor_mode(&self) -> bool {
        self.mode().contains(TermMode::APP_CURSOR)
    }

    pub fn is_mouse_mode(&self) -> bool {
        self.mode().intersects(TermMode::MOUSE_MODE)
    }

    pub fn supports_mouse_drag(&self) -> bool {
        self.mode().intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION)
    }

    pub fn supports_mouse_motion(&self) -> bool {
        self.mode().contains(TermMode::MOUSE_MOTION)
    }

    /// Mouse button 0=left, 1=middle, 2=right; modifiers 4=shift,
    /// 8=alt, 16=control. Coordinates are zero-based cells.
    pub fn send_mouse_button(&self, button: u8, pressed: bool, col: usize, row: usize, modifiers: u8) {
        let code = (button & 3) | (modifiers & 28);
        self.send_bytes(&mouse_report(self.mode(), code, pressed, col, row));
    }

    pub fn send_mouse_drag(&self, button: u8, col: usize, row: usize, modifiers: u8) {
        let code = (button & 3) | (modifiers & 28) | 32;
        self.send_bytes(&mouse_report(self.mode(), code, true, col, row));
    }

    pub fn send_mouse_motion(&self, col: usize, row: usize, modifiers: u8) {
        self.send_mouse_drag(3, col, row, modifiers);
    }

    /// Scroll reports use button 64 for up or 65 for down.
    pub fn send_mouse_scroll(&self, button: u8, col: usize, row: usize, count: usize) {
        if count > 0 {
            self.send_bytes(&mouse_report(self.mode(), button, true, col, row).repeat(count));
        }
    }
}

pub(crate) fn encode_paste(text: &str, bracketed: bool) -> Vec<u8> {
    if bracketed {
        // Keep newlines but prevent embedded escapes from ending the paste.
        let text = text.replace("\x1b[200~", "").replace("\x1b[201~", "").replace('\x1b', "");
        format!("\x1b[200~{text}\x1b[201~").into_bytes()
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    }
}

fn mouse_report(mode: TermMode, code: u8, pressed: bool, col: usize, row: usize) -> Vec<u8> {
    if mode.contains(TermMode::SGR_MOUSE) {
        let action = if pressed { 'M' } else { 'm' };
        return format!("\x1b[<{code};{};{}{action}", col.saturating_add(1), row.saturating_add(1)).into_bytes();
    }
    let code = if pressed { code } else { 3 | (code & 28) };
    let mut report = vec![0x1b, b'[', b'M', code.saturating_add(32)];
    for value in [col, row].map(|coord| coord.saturating_add(33)) {
        if mode.contains(TermMode::UTF8_MOUSE) {
            if let Some(ch) = u32::try_from(value).ok().filter(|v| *v <= 0x7ff).and_then(char::from_u32) {
                report.extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes());
            } else {
                return Vec::new();
            }
        } else if let Ok(value) = u8::try_from(value) {
            report.push(value);
        } else {
            return Vec::new();
        }
    }
    report
}
