//! Modal commands use source byte offsets; the buffer still owns text and undo.

use std::collections::BTreeMap;
use std::ops::Range;

use gpui::{ClipboardItem, Context, KeyBinding, KeyContext, Pixels, Point, Window, px};
use unicode_segmentation::UnicodeSegmentation;

use crate::{Editor, EditorEvent, layout::Layout, reading};

mod change;
pub(crate) mod cmdline;
mod command;
mod motion;
mod pattern;
mod session;
mod text;

use self::change::Change;
use self::session::Clip;
use self::text::*;

/// The mode of an editor with Vim keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VimMode {
    Normal,
    Insert,
    Visual,
    VisualLine,
}

/// What a Vim command asks of the app: another note, another tab, a window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VimHost {
    /// `:w`, `:w!`: write the note.
    Save,
    /// `:wa`, `:wa!`: write every note.
    SaveAll,
    /// `ZZ`, `:x`: write the note and close its tab.
    SaveAndQuit,
    /// `ZQ`, `:q`, `:q!`: close the tab.
    Quit,
    /// `:qa`, `:qa!`: close the window.
    QuitAll { force: bool },
    /// `:wq`, `:wq!`, `:xa`: write and close this tab, or every one.
    WriteQuit { all: bool },
    /// `:e note` opens a note, `:e` rereads this one, `:enew` is `None`.
    Edit(Option<String>),
    /// `:bn` and `:bp`: the next and the previous tab.
    Buffer { forward: bool },
    /// `:sp` and `:vs`: this note in a split.
    Split { vertical: bool },
    /// `:r note`: the text of a note, below the caret's line.
    Read(String),
    /// `mA` to `mZ` are the marks of the window, remembered by the host.
    SetMark { name: char, offset: usize },
    /// `'A` to `'Z`: go to a mark of the window.
    JumpMark(char),
    /// Ask the host for the name of the note, for the `%` register.
    FileName,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Operator {
    Delete,
    Change,
    Yank,
    /// `>` and `<`.
    Indent(bool),
    /// `gu` and `gU`.
    Case {
        upper: bool,
    },
    /// `g~`.
    Toggle,
    /// `gq`.
    Wrap,
    /// `=`.
    Equal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Motion {
    Left,
    Down,
    Up,
    Right,
    Word,
    Back,
    EndWord,
    /// `W`.
    BigWord,
    /// `B`.
    BigBack,
    /// `E`.
    BigEndWord,
    /// `ge`.
    BackEnd,
    /// `gE`.
    BackEndBig,
    /// `0`.
    Zero,
    /// `^`.
    First,
    /// `$`.
    End,
    /// `gg` and `G`.
    Top,
    Bottom,
    /// `{` and `}`.
    ParagraphBack,
    ParagraphForward,
    /// `(` and `)`.
    SentenceBack,
    SentenceForward,
    /// `H`, `M`, `L`.
    ScreenTop,
    ScreenMiddle,
    ScreenBottom,
    /// `|`.
    Column,
    /// `+` and `-`.
    Plus,
    Minus,
    /// `_`.
    Under,
    /// `gj` and `gk`.
    ScreenDown,
    ScreenUp,
    /// `go`: the byte at this offset.
    Byte(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Insert {
    Here,
    After,
    First,
    End,
    Below,
    Above,
}

/// One key of a Vim command, whatever the keyboard spells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Char(char),
    Enter,
    Escape,
    Cancel,
    /// The keys only the foot line takes.
    Backspace,
    Up,
    Down,
}

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = vim, no_json)]
pub(crate) struct VimKey(Key);

/// The contexts of the keys: command mode takes every printable key, Insert mode
/// only leaves.
const COMMAND: &str = "Editor && vim == command && !(Editor > Input) && !(Editor > Passage) && !(Editor > VimLine)";
const INSERT: &str = "Editor && vim == insert && !(Editor > Input) && !(Editor > Passage) && !(Editor > VimLine)";
/// The foot line takes every key, the `:` or `/` itself included.
const LINE: &str = "Editor && vim == line && !(Editor > Input) && !(Editor > Passage)";

/// The shifted keys of a US keyboard and how gpui spells them.
const SHIFTED: &[(char, &str)] = &[
    ('!', "shift-1"),
    ('@', "shift-2"),
    ('#', "shift-3"),
    ('$', "shift-4"),
    ('%', "shift-5"),
    ('^', "shift-6"),
    ('&', "shift-7"),
    ('*', "shift-8"),
    ('(', "shift-9"),
    (')', "shift-0"),
    ('_', "shift-minus"),
    ('+', "shift-equal"),
    ('{', "shift-["),
    ('}', "shift-]"),
    ('|', "shift-\\"),
    (':', "shift-;"),
    ('"', "shift-'"),
    ('<', "shift-,"),
    ('>', "shift-."),
    ('?', "shift-/"),
];

/// The spellings a key of a command can arrive with: the letter itself, and for a
/// key a US keyboard shifts, the shifted spelling gpui reads from the keyboard.
fn spellings(key: char) -> Vec<String> {
    if key == ' ' {
        return vec!["space".to_owned()];
    }
    let mut spellings = vec![key.to_string()];
    if key.is_ascii_uppercase() {
        spellings.push(format!("shift-{}", key.to_ascii_lowercase()));
    } else if let Some((_, shifted)) = SHIFTED.iter().find(|(c, _)| *c == key) {
        spellings.push((*shifted).to_owned());
    }
    spellings
}

pub(crate) fn bindings() -> Vec<KeyBinding> {
    let mut keys = Vec::new();
    for code in 0x20u8..=0x7e {
        let key = Key::Char(code as char);
        for spelling in spellings(code as char) {
            keys.push(KeyBinding::new(&spelling, VimKey(key), Some(COMMAND)));
        }
    }
    // The normal editor arrows move one character and cannot take a Vim count or operator.
    for (key, motion) in [("left", 'h'), ("down", 'j'), ("up", 'k'), ("right", 'l')] {
        keys.push(KeyBinding::new(key, VimKey(Key::Char(motion)), Some(COMMAND)));
    }
    keys.push(KeyBinding::new("enter", VimKey(Key::Enter), Some(COMMAND)));
    keys.push(KeyBinding::new("escape", VimKey(Key::Escape), Some(COMMAND)));
    keys.push(KeyBinding::new("escape", VimKey(Key::Escape), Some(INSERT)));
    keys.extend(
        ["tab", "backspace", "delete", "home", "end"]
            .into_iter()
            .map(|spelling| KeyBinding::new(spelling, VimKey(Key::Cancel), Some(COMMAND))),
    );
    for code in 0x20u8..=0x7e {
        let key = Key::Char(code as char);
        for spelling in spellings(code as char) {
            keys.push(KeyBinding::new(&spelling, VimKey(key), Some(LINE)));
        }
    }
    keys.push(KeyBinding::new("enter", VimKey(Key::Enter), Some(LINE)));
    keys.push(KeyBinding::new("escape", VimKey(Key::Escape), Some(LINE)));
    keys.push(KeyBinding::new("backspace", VimKey(Key::Backspace), Some(LINE)));
    keys.push(KeyBinding::new("up", VimKey(Key::Up), Some(LINE)));
    keys.push(KeyBinding::new("down", VimKey(Key::Down), Some(LINE)));
    keys
}

/// An operator that waits for a motion, a text object or its own letter.
#[derive(Clone, Copy, Debug)]
struct Pending {
    op: Operator,
    count: Option<usize>,
    register: Option<char>,
}

/// The second key of a command: the one a `f`, a `g` or a `z` waits for.
#[derive(Clone, Copy, Debug)]
enum Want {
    Find {
        forward: bool,
        until: bool,
    },
    Replace,
    Mark,
    /// `'` when `line` is set, and `` ` ``.
    Tick {
        line: bool,
    },
    Register,
    Record,
    Play,
    /// `g` and what follows it.
    Goto,
    /// `z` and what follows it.
    Zee,
    /// `[` and `]`.
    Bracket {
        close: bool,
    },
    /// `i` and `a` before a text object.
    Object {
        around: bool,
    },
    /// `Z` and what follows it.
    Close,
}

#[derive(Default)]
pub(crate) struct State {
    mode: Option<VimMode>,
    count: Option<usize>,
    operator: Option<Pending>,
    want: Option<Want>,
    register: Option<char>,
    column: Option<(usize, usize)>,
    visual: Option<Visual>,
    visual_size: Option<(VimMode, usize, usize)>,
    /// The insert `o` or `3i` repeats when it leaves Insert mode.
    repeat: Option<Repetition>,
    /// The keys of the command being typed, for `.`.
    keys: Vec<Key>,
    /// Buffer version before the current command, including an Insert session.
    command_version: u64,
    /// What the last change did, for `.`.
    change: Option<Change>,
    /// What Insert mode typed, for `.`.
    typed: String,
    /// `ma` to `mz`, in the note this editor shows.
    marks: BTreeMap<char, usize>,
    /// `^`: where Insert mode started.
    last_insert: Option<usize>,
    /// `[` and `]`: the ends of the last change.
    last_change: Option<(usize, usize)>,
    /// `` ` ``: the last jump.
    last_jump: Option<usize>,
    /// `<` and `>`: the last Visual selection.
    last_visual: Option<(usize, usize)>,
    /// The character and direction of the last `f`, `F`, `t`, `T`.
    find: Option<(char, bool, bool)>,
    /// `R`: Insert mode writes over what stands there.
    overtype: bool,
    /// The foot line, `:` or `/`, while it is open.
    line: Option<cmdline::Line>,
    /// The name of the note, given by the host, for `:e` and the `%` register.
    pub(crate) name: Option<String>,
    recording: Option<char>,
    replay: usize,
    /// Why the last command did nothing, shown at the foot.
    message: Option<String>,
}

impl State {
    fn cancel(&mut self) {
        self.count = None;
        self.operator = None;
        self.want = None;
        self.register = None;
        self.keys.clear();
        self.typed.clear();
        self.line = None;
    }

    /// Whether a command is complete: nothing waits for another key.
    fn idle(&self) -> bool {
        self.count.is_none()
            && self.operator.is_none()
            && self.want.is_none()
            && self.register.is_none()
            && self.visual.is_none()
            && self.mode == Some(VimMode::Normal)
    }
}

/// Charwise positions are inclusive, while the buffer selection is half-open.
/// Remember the displayed endpoints so a mouse move or an ordinary modified
/// selection key can replace the Visual endpoints.
struct Visual {
    anchor: usize,
    head: usize,
    displayed: (usize, usize),
}

/// The Insert `o` or `3i` that repeats when it leaves Insert mode.
struct Repetition {
    start: usize,
    count: usize,
    line_break: Option<&'static str>,
}

impl Editor {
    /// Turns Vim keys on or off. Turning them on starts in Normal mode.
    pub fn set_vim_keys(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.is_input() || self.passages.is_child() || on == self.vim.mode.is_some() {
            return;
        }
        let before = self.vim_mode();
        self.vim.mode = on.then_some(VimMode::Normal);
        self.vim_view_changed(before, cx);
    }

    pub fn vim_keys(&self) -> bool {
        self.vim_mode().is_some()
    }

    /// The text of the foot line while it is open, for a test.
    #[cfg(test)]
    pub(crate) fn vim_foot_line(&self) -> Option<String> {
        self.vim.line.as_ref().map(|line| line.text.clone())
    }

    /// Why the last command did nothing, for a test.
    #[cfg(test)]
    pub(crate) fn vim_line_error(&self) -> Option<&str> {
        self.vim.line.as_ref()?.error.as_deref()
    }

    #[cfg(test)]
    pub(crate) fn vim_message(&self) -> Option<String> {
        self.vim.message.clone()
    }

    /// The active mode, or `None` when Vim commands aren't available.
    pub fn vim_mode(&self) -> Option<VimMode> {
        if self.is_input() || self.passages.is_child() || reading::on(self.mode) {
            return None;
        }
        self.vim.mode
    }

    pub(crate) fn vim_view_changed(&mut self, before: Option<VimMode>, cx: &mut Context<Self>) {
        if before == self.vim_mode() {
            return;
        }
        self.buffer.group_insert_undo(false);
        self.vim.cancel();
        self.vim.column = None;
        self.vim.visual = None;
        self.vim.repeat = None;
        if self.vim.mode.is_some() {
            self.vim.mode = Some(VimMode::Normal);
        }
        if self.vim_keys() {
            self.vim_place(self.buffer.cursor(), cx);
        } else {
            self.update_suggestions(cx);
        }
        cx.emit(EditorEvent::VimModeChanged);
        cx.notify();
    }

    pub(crate) fn vim_context(&self, base: &str) -> KeyContext {
        let mut context = KeyContext::default();
        context.add(base.to_owned());
        if let Some(mode) = self.vim_mode() {
            let vim = if self.vim.line.is_some() {
                "line"
            } else if mode == VimMode::Insert {
                "insert"
            } else {
                "command"
            };
            context.set("vim", vim);
        }
        context
    }

    pub(crate) fn vim_command_mode(&self) -> bool {
        self.vim_mode().is_some_and(|mode| mode != VimMode::Insert)
    }

    pub(crate) fn vim_drop_input(&mut self) -> bool {
        let drop = self.vim_command_mode();
        if drop {
            self.vim.cancel();
        }
        drop
    }

    fn vim_set_mode(&mut self, mode: VimMode, cx: &mut Context<Self>) {
        if self.vim.mode != Some(mode) {
            self.vim.mode = Some(mode);
            self.update_suggestions(cx);
            cx.emit(EditorEvent::VimModeChanged);
            cx.notify();
        }
    }

    fn vim_text<'a>(&'a self, layout: &'a Layout) -> Text<'a> {
        Text { source: self.text(), first: layout.fold.visible_offset(0), hidden: layout.fold.hidden() }
    }

    fn vim_place(&mut self, to: usize, cx: &mut Context<Self>) {
        let to = {
            let layout = self.layout.borrow();
            self.vim_text(&layout).normal(to)
        };
        self.move_to(to, cx);
    }

    pub(crate) fn vim_caret(&self, cursor: usize, layout: &Layout) -> (Point<Pixels>, Pixels, Pixels) {
        if !self.vim_command_mode() {
            return (layout.caret(cursor), px(1.5), layout.line_height_at(cursor));
        }
        let text = self.vim_text(layout);
        let cursor = self.vim_visual().map_or_else(|| text.normal(cursor), |visual| visual.head);
        let end = next(text.source, cursor).min(line_end(text.source, cursor));
        let (position, width) = layout.block_caret(cursor, end);
        (position, width, layout.line_height_at(cursor))
    }

    fn vim_visual(&self) -> Option<&Visual> {
        self.vim.visual.as_ref().filter(|v| v.displayed == (self.buffer.anchor(), self.buffer.cursor()))
    }

    fn vim_endpoints(&self) -> (usize, usize) {
        if let Some(v) = self.vim_visual() {
            return (v.anchor, v.head);
        }
        let anchor = self.buffer.anchor();
        let head = self.buffer.cursor();
        let text = self.text();
        if anchor < head {
            (anchor, prev(text, head))
        } else if anchor > head {
            (prev(text, anchor), head)
        } else {
            (anchor, head)
        }
    }

    pub(crate) fn vim_mouse(&mut self, dragged: bool, cx: &mut Context<Self>) {
        if !self.vim_keys() {
            return;
        }
        self.vim.cancel();
        self.vim.column = None;
        self.vim.visual = None;
        if dragged && self.buffer.has_selection() {
            self.buffer.group_insert_undo(false);
            self.vim.repeat = None;
            self.vim_set_mode(VimMode::Visual, cx);
            let (anchor, head) = self.vim_endpoints();
            let displayed = (self.buffer.anchor(), self.buffer.cursor());
            self.vim.visual = Some(Visual { anchor, head, displayed });
        } else if self.vim_command_mode() && !self.buffer.has_selection() {
            self.vim_place(self.buffer.cursor(), cx);
        }
    }

    pub(crate) fn vim_key(&mut self, key: &VimKey, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mode) = self.vim_mode().filter(|_| self.focus_handle.is_focused(window)) else {
            cx.propagate();
            return;
        };
        if self.vim.line.is_some() {
            let key = key.0;
            self.vim_line_key(key, window, cx);
            return;
        }
        match key.0 {
            Key::Escape => {
                let version = self.vim.command_version;
                let keys = std::mem::take(&mut self.vim.keys);
                let text = std::mem::take(&mut self.vim.typed);
                let start = self.vim.last_insert.unwrap_or_else(|| self.buffer.cursor());
                self.vim.cancel();
                self.vim.column = None;
                self.vim_escape(mode, cx);
                self.vim_record(version, start, keys, text);
            }
            Key::Cancel => {
                self.vim.cancel();
                self.vim.column = None;
                cx.notify();
            }
            _ if mode == VimMode::Insert => cx.propagate(),
            Key::Enter => self.vim_char('+', window, cx),
            Key::Char(c) => self.vim_char(c, window, cx),
            Key::Backspace | Key::Up | Key::Down => {}
        }
    }

    fn vim_escape(&mut self, mode: VimMode, cx: &mut Context<Self>) {
        let at = match mode {
            VimMode::Insert => {
                self.vim_repeat(cx);
                self.buffer.group_insert_undo(false);
                let at = self.buffer.cursor();
                prev(self.text(), at).max(line_start(self.text(), at))
            }
            VimMode::Visual | VimMode::VisualLine => {
                let at = self.vim_endpoints().1;
                self.vim_remember_visual(mode);
                at
            }
            VimMode::Normal => self.buffer.cursor(),
        };
        self.vim.visual = None;
        self.vim_set_mode(VimMode::Normal, cx);
        self.vim_place(at, cx);
    }

    fn vim_insert(&mut self, insert: Insert, from: usize, count: usize, cx: &mut Context<Self>) {
        let source = self.text();
        let start = line_start(source, from);
        let end = line_end(source, from);
        let ending = newline(source);
        let at = match insert {
            Insert::Here => from,
            Insert::After => next(source, from).min(end),
            Insert::First => first_nonblank(source, start, end),
            Insert::End | Insert::Below => end,
            Insert::Above => start,
        };
        self.move_to(at, cx);
        self.buffer.group_insert_undo(true);
        self.vim_set_mode(VimMode::Insert, cx);
        self.vim.last_insert = Some(self.buffer.cursor());
        let open = matches!(insert, Insert::Below | Insert::Above);
        if open {
            let changed = self.buffer.replace_range(at..at, ending);
            if insert == Insert::Above {
                self.buffer.move_to(at, false);
            }
            self.after_edit(changed, cx);
        }
        self.vim.repeat =
            (count > 1).then(|| Repetition { start: self.buffer.cursor(), count, line_break: open.then_some(ending) });
    }

    fn vim_repeat(&mut self, cx: &mut Context<Self>) {
        let Some(repeat) = self.vim.repeat.take() else { return };
        let at = self.buffer.cursor();
        let Some(added) = self.text().get(repeat.start..at) else { return };
        let unit = match repeat.line_break {
            Some(ending) => format!("{ending}{added}"),
            None => added.to_owned(),
        };
        if let Some(extra) = repeated(&unit, repeat.count - 1) {
            let changed = self.buffer.replace_range(at..at, &extra);
            if changed {
                self.after_edit(true, cx);
            }
        }
    }

    fn vim_move(&mut self, from: usize, to: usize, mode: VimMode, cx: &mut Context<Self>) {
        if matches!(mode, VimMode::Visual | VimMode::VisualLine) {
            let anchor = self.vim_endpoints().0;
            self.vim_select(anchor, from, to, mode, cx);
        } else {
            self.vim_place(to, cx);
        }
    }

    fn vim_select(&mut self, anchor: usize, from: usize, to: usize, mode: VimMode, cx: &mut Context<Self>) {
        let head = self.layout.borrow_mut().allowed(self.text(), from, to);
        let source = self.text();
        let low = anchor.min(head);
        let high = anchor.max(head);
        let span = if mode == VimMode::VisualLine {
            line_start(source, low)..after_line(source, high)
        } else {
            low..next(source, high).min(line_end(source, high))
        };
        self.buffer.select(span.clone());
        if head < anchor {
            self.buffer.move_to(span.end, false);
            self.buffer.move_to(span.start, true);
        }
        self.vim.visual = Some(Visual { anchor, head, displayed: (self.buffer.anchor(), self.buffer.cursor()) });
        // The half-open end can be just inside a fold, even though the
        // logical endpoints of the selection are both on visible lines.
        self.finish_move(cx);
    }

    fn vim_toggle_visual(
        &mut self,
        line: bool,
        mode: VimMode,
        from: usize,
        count: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let target = if line { VimMode::VisualLine } else { VimMode::Visual };
        if mode == target {
            self.vim_escape(mode, cx);
            return;
        }
        let (anchor, head) = if matches!(mode, VimMode::Visual | VimMode::VisualLine) {
            self.vim_endpoints()
        } else {
            let to = if let Some(count) = count {
                let (lines, columns) = self
                    .vim
                    .visual_size
                    .filter(|(mode, _, _)| *mode == target)
                    .map_or((1, 1), |(_, lines, columns)| (lines, columns));
                let down = if line || lines > 1 { lines.saturating_mul(count) - 1 } else { 0 };
                let layout = self.layout.borrow();
                let text = self.vim_text(&layout);
                let start = text.line_steps(line_start(text.source, from), down, true);
                let end = line_end(text.source, start);
                let (at, steps) = if line {
                    (start, 0)
                } else if down > 0 {
                    (start, columns - 1)
                } else {
                    (from, columns.saturating_mul(count) - 1)
                };
                text.normal(advance(text.source, at, end, steps))
            } else {
                from
            };
            (from, to)
        };
        self.vim_set_mode(target, cx);
        self.vim_select(anchor, from, head, target, cx);
    }

    fn vim_remember_visual(&mut self, mode: VimMode) {
        let (a, b) = self.vim_endpoints();
        let source = self.text();
        let (lo, hi) = (a.min(b), a.max(b));
        let lines = source.get(lo..hi).unwrap_or_default().bytes().filter(|b| *b == b'\n').count() + 1;
        let start = if lines > 1 { line_start(source, hi) } else { lo };
        let columns = source.get(start..hi).unwrap_or_default().graphemes(true).count() + 1;
        self.vim.visual_size = Some((mode, lines, columns));
    }

    fn vim_lines(&self, from: usize, count: usize) -> Span {
        let layout = self.layout.borrow();
        let text = self.vim_text(&layout);
        let start = line_start(text.source, from);
        Span::lines(text.source, start, text.line_steps(start, count - 1, true))
    }

    fn vim_on_selection(&mut self, op: Operator, mode: VimMode, from: usize, cx: &mut Context<Self>) {
        self.vim_remember_visual(mode);
        let (a, b) = self.vim_endpoints();
        let span =
            if mode == VimMode::VisualLine { Span::lines(self.text(), a, b) } else { Span::chars(self.selection()) };
        self.vim_operate(op, span, from, a.min(b), None, cx);
    }

    fn vim_operate(
        &mut self,
        op: Operator,
        span: Span,
        from: usize,
        yank_to: usize,
        register: Option<char>,
        cx: &mut Context<Self>,
    ) {
        let mut edited = span.bytes.clone();
        let source = self.text();
        let ending = newline(source);
        let last = edited.end == source.len() && !source.ends_with('\n');
        let replacement = if span.lines && op == Operator::Change && !last { ending } else { "" };
        if let Some(value) = source.get(span.bytes.clone()).filter(|value| !value.is_empty() || span.lines) {
            let mut value = value.to_owned();
            if span.lines && !value.ends_with('\n') {
                value.push_str(ending);
            }
            let clip = Clip::new(value, span.lines);
            // A yank reaches the clipboard whatever register it also goes to.
            if matches!(register, None | Some('+' | '*')) || (op == Operator::Yank && register != Some('_')) {
                cx.write_to_clipboard(ClipboardItem::new_string(clip.text.clone()));
            }
            if register != Some('_') {
                let session = session::of(cx);
                match register {
                    None if op == Operator::Yank => session.yanked(clip),
                    None => session.deleted(clip),
                    _ => session.write(register, clip),
                }
            }
        }
        if span.lines && last && op == Operator::Delete && edited.start > 0 {
            edited.start = prev(self.text(), edited.start);
        }
        self.vim.visual = None;
        if op == Operator::Yank {
            self.vim_set_mode(VimMode::Normal, cx);
            self.vim_place(yank_to, cx);
            return;
        }
        // Undo restores the original caret, not the half-open selection endpoint.
        self.buffer.move_to(from, false);
        if op == Operator::Change {
            self.buffer.group_insert_undo(true);
            self.vim_set_mode(VimMode::Insert, cx);
        } else {
            self.vim_set_mode(VimMode::Normal, cx);
        }
        let at = edited.start;
        let changed = self.buffer.replace_range(edited, replacement);
        let mut to = if changed { at } else { from };
        if span.lines && op == Operator::Delete {
            let text = self.text();
            let row = line_start(text, to.min(last_line(text)));
            to = first_nonblank(text, row, line_end(text, row));
        }
        let to = if op == Operator::Change { to } else { normal_on_line(self.text(), to) };
        self.buffer.move_to(to, false);
        self.after_edit(changed, cx);
    }

    fn vim_put(&mut self, from: usize, after: bool, count: usize, register: Option<char>, cx: &mut Context<Self>) {
        let Some(register) = self.vim_read(register, cx) else { return };
        let Some(mut value) = repeated(&register.text, count) else { return };
        let source = self.text();
        let ending = newline(source);
        let (at, prefix) = if register.lines {
            if after {
                let at = after_line(source, from);
                (at, usize::from(at == source.len() && !source.ends_with('\n') && !source.is_empty()) * ending.len())
            } else {
                (line_start(source, from), 0)
            }
        } else if after {
            (next(source, from).min(line_end(source, from)), 0)
        } else {
            (from, 0)
        };
        let lines = register.lines;
        if prefix > 0 {
            value.insert_str(0, ending);
            if let Some(line) = value.strip_suffix(ending) {
                value.truncate(line.len());
            }
        }
        let multiline = !lines && value.contains('\n');
        self.buffer.move_to(from, false);
        let changed = self.buffer.replace_range(at..at, &value);
        let source = self.text();
        let to = if lines {
            let start = at + prefix;
            first_nonblank(source, start, line_end(source, start))
        } else if multiline {
            at
        } else {
            prev(source, self.buffer.cursor())
        };
        self.buffer.move_to(to, false);
        self.after_edit(changed, cx);
    }

    fn vim_motion(
        &mut self,
        from: usize,
        motion: Motion,
        count: usize,
        explicit: bool,
        op: Option<Operator>,
    ) -> (usize, Option<Span>) {
        use Motion::*;
        let layout = self.layout.borrow();
        let text = self.vim_text(&layout);
        let source = text.source;
        let row = line_start(source, from);
        let end = line_end(source, from);
        let mut column = None;
        let linewise = matches!(motion, Up | Down | Top | Bottom | Plus | Minus | Under);
        let inclusive = matches!(motion, End | EndWord)
            || matches!(motion, Word)
                && op == Some(Operator::Change)
                && kind(source, from, false) != Kind::Space
                && from < end;
        let to = match motion {
            Left => source
                .get(row..from)
                .unwrap_or_default()
                .grapheme_indices(true)
                .rev()
                .nth(count - 1)
                .map_or(row, |(at, _)| row + at),
            Right => advance(source, from, end, count),
            Up | Down => {
                let target = text.line_steps(row, count, matches!(motion, Down));
                let desired = self
                    .vim
                    .column
                    .filter(|(at, _)| *at == from)
                    .map_or_else(|| source.get(row..from).unwrap_or_default().graphemes(true).count(), |(_, col)| col);
                let to = advance(source, target, line_end(source, target), desired);
                column = Some((text.normal(to), desired));
                to
            }
            Zero => row,
            First => first_nonblank(source, row, end),
            End => {
                let target = text.line_steps(row, count - 1, true);
                let to = text.normal(line_end(source, target));
                column = Some((to, usize::MAX));
                to
            }
            Top | Bottom => {
                let row = if matches!(motion, Bottom) && !explicit {
                    last_line(source)
                } else if count == 1 {
                    0
                } else {
                    source.match_indices('\n').nth(count - 2).map_or_else(|| last_line(source), |(at, _)| at + 1)
                };
                let row = line_start(source, text.visible(row.min(last_line(source)), true));
                first_nonblank(source, row, line_end(source, row))
            }
            Word | Back | EndWord | BigWord | BigBack | BigEndWord => {
                let big = matches!(motion, BigWord | BigBack | BigEndWord);
                let base = match motion {
                    BigWord => Word,
                    BigBack => Back,
                    BigEndWord => EndWord,
                    other => other,
                };
                text.word(from, base, count, op.is_some(), inclusive, big)
            }
            BackEnd => text.back_end(from, count, false),
            BackEndBig => text.back_end(from, count, true),
            SentenceBack => sentence(source, from, count, false),
            SentenceForward => sentence(source, from, count, true),
            ScreenTop | ScreenMiddle | ScreenBottom | Column | ScreenDown | ScreenUp | Byte(_) => {
                self.vim_screen_motion(motion, from, count).unwrap_or(from)
            }
            Plus | Minus => {
                let row = text.line_steps(row, count, matches!(motion, Plus));
                first_nonblank(source, row, line_end(source, row))
            }
            Under => {
                let row = text.line_steps(row, count, true);
                first_nonblank(source, row, line_end(source, row))
            }
            ParagraphBack | ParagraphForward => text.paragraph(from, count, matches!(motion, ParagraphForward)),
        };
        let normal = text.normal(to);
        let span = op.and_then(|_| {
            if linewise {
                if matches!(motion, Up | Down) && line_start(source, to) == row {
                    None
                } else {
                    Some(Span::lines(source, from, to))
                }
            } else if inclusive {
                let end = next(source, to).min(line_end(source, to));
                (from < end).then(|| Span::chars(from..end))
            } else {
                let (lo, hi) = (from.min(to), from.max(to));
                if lo == hi {
                    return None;
                }
                if hi == line_start(source, hi) && !matches!(motion, Left | Right) {
                    let prev_end = prev(source, hi);
                    if lo <= first_nonblank(source, line_start(source, lo), line_end(source, lo)) {
                        return Some(Span::lines(source, lo, prev_end));
                    }
                    return Some(Span::chars(lo..prev_end));
                }
                Some(Span::chars(lo..hi))
            }
        });
        drop(layout);
        self.vim.column = column;
        (normal, span)
    }

    /// A character of a command: a count, the key a prefix waits for, the motion
    /// an operator waits for, or the command itself.
    fn vim_char(&mut self, c: char, window: &mut Window, cx: &mut Context<Self>) {
        let version = self.buffer.version();
        let at = self.buffer.cursor();
        // The `q` that ends a recording is not part of the macro: replaying it
        // would start a recording of the keys that follow.
        if let Some(name) = self.vim.recording.filter(|_| self.vim.replay == 0) {
            if c != 'q' {
                session::of(cx).record(name, Key::Char(c));
            }
        }
        self.vim.message = None;
        if self.vim.keys.is_empty() {
            self.vim.command_version = version;
        }
        self.vim.keys.push(Key::Char(c));
        if let Some(want) = self.vim.want.take() {
            self.vim_after(want, c, window, cx);
        } else if c == '"' {
            self.vim.want = Some(Want::Register);
        } else if c.is_ascii_digit() && (c != '0' || self.vim.count.is_some()) {
            // A count after an operator, as in `c2c`, belongs to the operator.
            let digit = c.to_digit(10).unwrap_or_default() as usize;
            self.vim.count = Some(self.vim.count.unwrap_or_default().saturating_mul(10).saturating_add(digit));
        } else if let Some(pending) = self.vim.operator.take() {
            self.vim_operator_key(pending, c, window, cx);
        } else {
            self.vim_plain(c, window, cx);
        }
        self.vim_settle(version, at);
    }

    /// Keep the keys of a command that changed the text as the change `.` repeats.
    fn vim_settle(&mut self, version: u64, at: usize) {
        if self.vim.replay > 0 || !self.vim.idle() {
            return;
        }
        if self.buffer.version() != version && !self.vim.keys.is_empty() {
            let keys = std::mem::take(&mut self.vim.keys);
            let text = std::mem::take(&mut self.vim.typed);
            self.vim.change = Some(Change { keys, text, command: None });
            let cursor = self.buffer.cursor();
            self.vim.last_change = Some((at.min(cursor), at.max(cursor)));
        } else {
            self.vim.keys.clear();
            self.vim.typed.clear();
        }
    }

    /// Keep the keys of a command that typed until Escape as the change `.` repeats.
    fn vim_record(&mut self, version: u64, start: usize, keys: Vec<Key>, text: String) {
        if self.vim.replay > 0 || keys.is_empty() || self.buffer.version() == version {
            return;
        }
        let at = self.buffer.cursor();
        self.vim.change = Some(Change { keys, text, command: None });
        self.vim.last_change = Some((start.min(at), start.max(at)));
    }

    /// The key after a `d`, a `c`: its own letter, a text object, `g`, or a motion.
    fn vim_operator_key(&mut self, pending: Pending, c: char, window: &mut Window, cx: &mut Context<Self>) {
        let counted = self.vim.count.is_some();
        let count = self.vim.count.unwrap_or(1).saturating_mul(pending.count.unwrap_or(1)).max(1);
        let from = self.vim_from();
        if let Some(op) = vim_doubled(pending.op, c) {
            let span = self.vim_lines(from, count);
            self.vim.count = None;
            self.vim_apply(op, span, from, pending.register, cx);
            return;
        }
        if matches!(c, 'i' | 'a') {
            self.vim.count = counted.then_some(count);
            self.vim.operator = Some(pending);
            self.vim.want = Some(Want::Object { around: c == 'a' });
            return;
        }
        if c == 'g' {
            self.vim.count = counted.then_some(count);
            self.vim.operator = Some(pending);
            self.vim.want = Some(Want::Goto);
            return;
        }
        if c == '%' {
            self.vim.count = None;
            self.vim.operator = Some(pending);
            self.vim_percent(from, count, cx);
            return;
        }
        if let Some(motion) = vim_motion_key(c) {
            self.vim.count = None;
            let (_, span) = self.vim_motion(from, motion, count, counted, Some(pending.op));
            match span {
                Some(span) => self.vim_apply(pending.op, span, from, pending.register, cx),
                None => {
                    self.vim.message = Some(format!("{c} does not move"));
                    cx.notify();
                }
            }
            return;
        }
        let _ = window;
        self.vim.message = Some(format!("unknown motion {c}"));
        self.vim.cancel();
        cx.notify();
    }

    /// Apply an operator to what a motion or a text object selected.
    fn vim_apply(&mut self, op: Operator, span: Span, from: usize, register: Option<char>, cx: &mut Context<Self>) {
        match op {
            Operator::Delete | Operator::Change | Operator::Yank => {
                self.vim_operate(op, span, from, from, register, cx)
            }
            _ => self.vim_filter(op, span, cx),
        }
    }

    /// A key in command mode that is not a count, a prefix or an operator.
    fn vim_plain(&mut self, c: char, window: &mut Window, cx: &mut Context<Self>) {
        let counted = self.vim.count.is_some();
        let count = self.vim.count.take().unwrap_or(1).max(1);
        let register = self.vim.register.take();
        let from = self.vim_from();
        let mode = self.vim.mode.unwrap_or(VimMode::Normal);
        if self.vim_visual().is_some() {
            let op = match c {
                'x' | 'd' | 'D' | 'X' => Some(Operator::Delete),
                's' | 'c' | 'C' | 'S' => Some(Operator::Change),
                'y' | 'Y' => Some(Operator::Yank),
                '>' => Some(Operator::Indent(true)),
                '<' => Some(Operator::Indent(false)),
                '=' => Some(Operator::Equal),
                'u' => Some(Operator::Case { upper: false }),
                'U' => Some(Operator::Case { upper: true }),
                '~' => Some(Operator::Toggle),
                'q' => Some(Operator::Wrap),
                _ => None,
            };
            if let Some(op) = op {
                self.vim.operator = None;
                self.vim_on_selection(op, mode, from, cx);
                return;
            }
        }
        if let Some(motion) = vim_motion_key(c) {
            let explicit = counted || !matches!(motion, Motion::Bottom);
            let (to, span) =
                self.vim_motion(from, motion, count, explicit, self.vim.operator.map(|pending| pending.op));
            self.vim_yield(to, span, from, cx);
            return;
        }
        match c {
            '%' => self.vim_percent(from, count, cx),
            'd' | 'c' | 'y' | '>' | '<' | '=' => {
                let op = match c {
                    'd' => Operator::Delete,
                    'c' => Operator::Change,
                    'y' => Operator::Yank,
                    '>' => Operator::Indent(true),
                    '<' => Operator::Indent(false),
                    _ => Operator::Equal,
                };
                self.vim.operator = Some(Pending { op, count: counted.then_some(count), register });
            }
            'D' | 'C' | 'Y' => {
                let op = match c {
                    'D' => Operator::Delete,
                    'C' => Operator::Change,
                    _ => Operator::Yank,
                };
                self.vim.operator = Some(Pending { op, count: None, register });
                self.vim_jump_to(Motion::End, 1, cx);
            }
            'x' => self.vim_delete_chars(count, false, register, cx),
            'X' => self.vim_delete_chars(count, true, register, cx),
            's' => {
                self.buffer.group_insert_undo(true);
                self.vim_delete_chars(count, false, register, cx);
                self.vim_set_mode(VimMode::Insert, cx);
                self.vim.last_insert = Some(self.buffer.cursor());
            }
            'S' => {
                let span = self.vim_lines(from, count);
                self.vim_apply(Operator::Change, span, from, register, cx);
            }
            'p' | 'P' => {
                if self.vim_visual().is_some() {
                    self.vim_put_over(register, cx);
                } else {
                    self.vim_put(from, c == 'p', count, register, cx);
                }
            }
            'u' => {
                self.vim.keys.clear();
                let mut undone = false;
                for _ in 0..count {
                    if !self.buffer.undo() {
                        break;
                    }
                    undone = true;
                }
                if undone {
                    self.vim.repeat = None;
                    self.after_edit(true, cx);
                } else {
                    self.vim.message = Some("already at the oldest change".to_owned());
                    cx.notify();
                }
            }
            'J' => self.vim_join(count, true, cx),
            '~' => self.vim_toggle(count, cx),
            'r' => self.vim.want = Some(Want::Replace),
            'R' => {
                self.vim.overtype = true;
                self.buffer.group_insert_undo(true);
                self.vim_set_mode(VimMode::Insert, cx);
                self.vim.last_insert = Some(self.buffer.cursor());
            }
            '.' => self.vim_dot(count, window, cx),
            'm' => self.vim.want = Some(Want::Mark),
            '\'' => self.vim.want = Some(Want::Tick { line: true }),
            '`' => self.vim.want = Some(Want::Tick { line: false }),
            '"' => self.vim.want = Some(Want::Register),
            'q' => match self.vim.recording.take() {
                Some(name) => {
                    session::of(cx).last_macro = Some(name);
                    self.vim.message = Some(format!("recorded @{name}"));
                }
                None => self.vim.want = Some(Want::Record),
            },
            '@' => self.vim.want = Some(Want::Play),
            'f' => self.vim.want = Some(Want::Find { forward: true, until: false }),
            'F' => self.vim.want = Some(Want::Find { forward: false, until: false }),
            't' => self.vim.want = Some(Want::Find { forward: true, until: true }),
            'T' => self.vim.want = Some(Want::Find { forward: false, until: true }),
            ';' => self.vim_find_repeat(true, count, cx),
            ',' => self.vim_find_repeat(false, count, cx),
            '/' => self.vim_open_line(cmdline::Kind::Search { forward: true }, cx),
            '?' => self.vim_open_line(cmdline::Kind::Search { forward: false }, cx),
            'n' => self.vim_search_repeat(true, count, cx),
            'N' => self.vim_search_repeat(false, count, cx),
            '*' => self.vim_search_word(false, true, count, cx),
            '#' => self.vim_search_word(false, false, count, cx),
            'g' => {
                self.vim.count = counted.then_some(count);
                self.vim.want = Some(Want::Goto);
            }
            'z' => self.vim.want = Some(Want::Zee),
            'Z' => self.vim.want = Some(Want::Close),
            '[' => self.vim.want = Some(Want::Bracket { close: false }),
            ']' => self.vim.want = Some(Want::Bracket { close: true }),
            ':' => self.vim_open_line(cmdline::Kind::Ex, cx),
            '&' => {
                let substitute = session::get(cx).substitute;
                let range = self.vim_lines(from, count).bytes;
                match substitute {
                    Some((pattern, replacement)) => {
                        if let Err(error) = command::substitute(self, range, &pattern, &replacement, "g", cx) {
                            self.vim.message = Some(error);
                        }
                    }
                    None => self.vim.message = Some("no previous substitute".to_owned()),
                }
            }
            'v' => self.vim_toggle_visual(false, mode, from, counted.then_some(count), cx),
            'V' => self.vim_toggle_visual(true, mode, from, counted.then_some(count), cx),
            'i' => self.vim_insert(Insert::Here, from, count, cx),
            'a' => self.vim_insert(Insert::After, from, count, cx),
            'I' => self.vim_insert(Insert::First, from, count, cx),
            'A' => self.vim_insert(Insert::End, from, count, cx),
            'o' => self.vim_insert(Insert::Below, from, count, cx),
            'O' => self.vim_insert(Insert::Above, from, count, cx),
            _ => {
                self.vim.message = Some(format!("unknown key {c}"));
                cx.notify();
            }
        }
    }

    /// The second key of a command.
    fn vim_after(&mut self, want: Want, c: char, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(want, Want::Goto) {
            return self.vim_goto(c, cx);
        }
        if matches!(want, Want::Zee) {
            return self.vim_zee(c, cx);
        }
        let count = self.vim.count.take().unwrap_or(1).max(1);
        match want {
            Want::Find { forward, until } => self.vim_find_char(c, forward, until, count, cx),
            Want::Replace => self.vim_replace_char(c, count, cx),
            Want::Mark => self.vim_set_mark(c, cx),
            Want::Tick { line } => self.vim_jump_mark(c, line, cx),
            Want::Register => self.vim.register = Some(c),
            Want::Record => self.vim_macro_record(c, cx),
            Want::Play => self.vim_play_macro(c, count, window, cx),
            Want::Bracket { close } => self.vim_bracket(close, c, cx),
            Want::Object { around } => self.vim_text_object(around, c, cx),
            Want::Close => self.vim_close(c, cx),
            Want::Goto | Want::Zee => {}
        }
    }

    /// The text a register holds, `+` and `*` from the clipboard.
    fn vim_read(&mut self, register: Option<char>, cx: &mut Context<Self>) -> Option<Clip> {
        match register {
            Some('_') => None,
            Some('%') => {
                let name = self.vim.name.clone();
                if name.is_none() {
                    cx.emit(EditorEvent::Vim(VimHost::FileName));
                    self.vim.message = Some("the note has no name yet".to_owned());
                    cx.notify();
                }
                name.map(|name| Clip::new(name, false))
            }
            Some('+') | Some('*') => clipboard(cx),
            other => {
                let clip = session::get(cx).read(other);
                if clip.is_some() || other.is_some() { clip } else { clip.or_else(|| clipboard(cx)) }
            }
        }
    }

    /// `.`: the last change again, `count` times.
    fn vim_dot(&mut self, count: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(change) = self.vim.change.clone() else {
            self.vim.message = Some("nothing to repeat".to_owned());
            cx.notify();
            return;
        };
        for _ in 0..count.max(1) {
            match change.command.clone() {
                Some(line) => {
                    if let Err(error) = command::run(self, &line, window, cx) {
                        self.vim.message = Some(error);
                        return;
                    }
                }
                None => {
                    let mut keys = change.keys.clone();
                    keys.extend(change.text.chars().map(Key::Char));
                    keys.push(Key::Escape);
                    self.vim_replay(&keys, window, cx);
                }
            }
        }
    }

    /// Type the keys of a macro or of a change, as if they came from the keyboard.
    fn vim_replay(&mut self, keys: &[Key], window: &mut Window, cx: &mut Context<Self>) {
        if self.vim.replay >= 8 {
            return;
        }
        self.vim.replay += 1;
        self.vim.keys.clear();
        self.vim.typed.clear();
        for key in keys {
            if self.vim_mode() == Some(VimMode::Insert) {
                match key {
                    Key::Char(c) => {
                        let mut buffer = [0u8; 4];
                        let text = c.encode_utf8(&mut buffer).to_owned();
                        let at = self.buffer.cursor();
                        let changed = self.buffer.replace_range(at..at, &text);
                        if changed {
                            self.vim.typed.push(*c);
                            self.after_edit(true, cx);
                        }
                    }
                    Key::Enter => {
                        let at = self.buffer.cursor();
                        let changed = self.buffer.replace_range(at..at, "\n");
                        if changed {
                            self.vim.typed.push('\n');
                            self.after_edit(true, cx);
                        }
                    }
                    Key::Escape => {
                        if let Some(mode) = self.vim_mode() {
                            self.vim_escape(mode, cx);
                        }
                    }
                    Key::Cancel | Key::Backspace | Key::Up | Key::Down => {}
                }
                continue;
            }
            match key {
                Key::Char(c) => self.vim_char(*c, window, cx),
                Key::Enter => self.vim_char('+', window, cx),
                Key::Escape => {
                    if let Some(mode) = self.vim_mode() {
                        self.vim_escape(mode, cx);
                    }
                }
                Key::Cancel | Key::Backspace | Key::Up | Key::Down => {}
            }
        }
        self.vim.replay = self.vim.replay.saturating_sub(1);
    }

    /// `q{name}`: record the keys that follow into a register of keys.
    fn vim_macro_record(&mut self, name: char, cx: &mut Context<Self>) {
        if !name.is_ascii_alphanumeric() {
            self.vim.cancel();
            return;
        }
        session::of(cx).start_macro(name);
        self.vim.recording = Some(name);
        cx.notify();
    }

    /// `@{name}`, `@@` and `@:`: the keys of a macro, the last `:` command, `count` times.
    fn vim_play_macro(&mut self, c: char, count: usize, window: &mut Window, cx: &mut Context<Self>) {
        let name = if c == '@' { session::get(cx).last_macro } else { Some(c) };
        let Some(name) = name.filter(|name| name.is_ascii_alphanumeric() || *name == ':') else {
            self.vim.cancel();
            return;
        };
        if name == ':' {
            self.vim_play_command(count, window, cx);
            return;
        }
        let Some(keys) = session::of(cx).macro_keys(name).cloned() else {
            self.vim.message = Some(format!("nothing recorded in @{name}"));
            cx.notify();
            return;
        };
        session::of(cx).last_macro = Some(name);
        for _ in 0..count.max(1) {
            self.vim_replay(&keys, window, cx);
        }
    }

    /// `@:`: the last `:` command, `count` times, as if it were a macro.
    fn vim_play_command(&mut self, count: usize, window: &mut Window, cx: &mut Context<Self>) {
        let command = session::get(cx).command.clone();
        if command.is_empty() {
            self.vim.message = Some("no previous `:` command".to_owned());
            cx.notify();
            return;
        }
        if self.vim.replay >= 8 {
            return;
        }
        session::of(cx).last_macro = Some(':');
        self.vim.replay += 1;
        for _ in 0..count.max(1) {
            if let Err(error) = command::run(self, &command, window, cx) {
                self.vim.message = Some(error);
                break;
            }
        }
        self.vim.replay = self.vim.replay.saturating_sub(1);
        cx.notify();
    }

    /// `:`, `/` and `?`: the foot line, with the range of a Visual selection ready.
    fn vim_open_line(&mut self, kind: cmdline::Kind, cx: &mut Context<Self>) {
        let mut text = String::new();
        if let Some(mode) = self.vim_mode().filter(|mode| *mode != VimMode::Normal) {
            let (a, b) = self.vim_endpoints();
            self.vim_remember_visual(mode);
            self.vim.last_visual = Some((a.min(b), a.max(b)));
            self.vim_escape(mode, cx);
            if matches!(kind, cmdline::Kind::Ex) {
                text.push_str("'<,'>");
            }
        }
        self.vim.line = Some(cmdline::Line { kind, text, error: None, index: None });
        cx.notify();
    }

    /// A key while the foot line is open.
    fn vim_line_key(&mut self, key: Key, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut line) = self.vim.line.take() else { return };
        match key {
            Key::Escape | Key::Cancel => {}
            Key::Enter => {
                self.vim.line = Some(line);
                self.vim_run_line(window, cx);
                return;
            }
            Key::Backspace => {
                if line.text.pop().is_none() {
                    cx.notify();
                    return;
                }
                line.error = None;
                self.vim.line = Some(line);
            }
            Key::Char(c) => {
                line.text.push(c);
                line.error = None;
                self.vim.line = Some(line);
            }
            Key::Up | Key::Down => {
                let history = session::get(cx).history;
                let index = match key {
                    Key::Up => match line.index {
                        Some(index) => index.checked_sub(1),
                        None => history.len().checked_sub(1),
                    },
                    _ => line.index.and_then(|index| Some(index + 1).filter(|index| *index < history.len())),
                };
                if let Some(index) = index {
                    if let Some(text) = history.get(index) {
                        line.text = text.clone();
                        line.index = Some(index);
                    }
                }
                self.vim.line = Some(line);
            }
        }
        cx.notify();
    }

    /// Enter of the foot line: the search or the `:` command, or its error.
    fn vim_run_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(line) = self.vim.line.take() else { return };
        let text = line.text.clone();
        if !text.is_empty() {
            let session = session::of(cx);
            if session.history.last().is_none_or(|last| *last != text) {
                session.history.push(text.clone());
            }
        }
        match line.kind {
            cmdline::Kind::Search { forward } => {
                if text.is_empty() {
                    return;
                }
                let session = session::of(cx);
                session.search = text.clone();
                session.search_forward = forward;
                self.vim_search(&text, forward, 1, cx);
            }
            cmdline::Kind::Ex => {
                if text.is_empty() {
                    return;
                }
                session::of(cx).command = text.clone();
                if let Err(error) = command::run(self, &text, window, cx) {
                    self.vim.line = Some(cmdline::Line { error: Some(error), ..line });
                }
            }
        }
        cx.notify();
    }

    /// `'A`: the caret at `offset`, scrolled into view.
    pub fn vim_jump_to_offset(&mut self, offset: usize, cx: &mut Context<Self>) {
        let offset = self.buffer.clamp_offset(offset);
        self.buffer.move_to(offset, false);
        self.reveal.set(true);
        self.finish_move(cx);
        cx.notify();
    }

    /// `:r note`: the text of a note as lines of its own below the caret's line.
    pub fn vim_read_note(&mut self, text: &str, cx: &mut Context<Self>) {
        let source = self.text().to_owned();
        let at = line_end(&source, self.buffer.cursor());
        let mut block = String::from("\n");
        block.push_str(text);
        if !block.ends_with('\n') {
            block.push('\n');
        }
        let end = at + block.len();
        if self.buffer.replace_range(at..at, &block) {
            let to = self.buffer.clamp_offset(end.saturating_sub(1));
            self.buffer.move_to(to, false);
            self.reveal.set(true);
            self.after_edit(true, cx);
        }
    }
}

/// The key of a motion, when the key is one.
fn vim_motion_key(c: char) -> Option<Motion> {
    Some(match c {
        'h' => Motion::Left,
        'l' | ' ' => Motion::Right,
        'j' => Motion::Down,
        'k' => Motion::Up,
        'w' => Motion::Word,
        'b' => Motion::Back,
        'e' => Motion::EndWord,
        'W' => Motion::BigWord,
        'B' => Motion::BigBack,
        'E' => Motion::BigEndWord,
        '0' => Motion::Zero,
        '^' => Motion::First,
        '$' => Motion::End,
        'G' => Motion::Bottom,
        '{' => Motion::ParagraphBack,
        '}' => Motion::ParagraphForward,
        '(' => Motion::SentenceBack,
        ')' => Motion::SentenceForward,
        'H' => Motion::ScreenTop,
        'M' => Motion::ScreenMiddle,
        'L' => Motion::ScreenBottom,
        '|' => Motion::Column,
        '+' => Motion::Plus,
        '-' => Motion::Minus,
        '_' => Motion::Under,
        _ => return None,
    })
}

/// The operator a key repeats on lines of its own: `dd`, `cc`, `>>`, `gUU`.
fn vim_doubled(op: Operator, c: char) -> Option<Operator> {
    Some(match (op, c) {
        (Operator::Delete, 'd') => Operator::Delete,
        (Operator::Change, 'c') => Operator::Change,
        (Operator::Yank, 'y') => Operator::Yank,
        (Operator::Indent(_), '>') => Operator::Indent(true),
        (Operator::Indent(_), '<') => Operator::Indent(false),
        (Operator::Equal, '=') => Operator::Equal,
        (Operator::Case { .. }, 'u') => Operator::Case { upper: false },
        (Operator::Case { .. }, 'U') => Operator::Case { upper: true },
        (Operator::Toggle, '~') => Operator::Toggle,
        (Operator::Wrap, 'q') => Operator::Wrap,
        _ => return None,
    })
}

/// The text of the clipboard, if it holds any.
fn clipboard(cx: &mut Context<Editor>) -> Option<Clip> {
    let text = cx.read_from_clipboard()?.text()?;
    let lines = text.ends_with('\n');
    Some(Clip::new(text, lines))
}

struct Span {
    bytes: Range<usize>,
    lines: bool,
}

impl Span {
    fn chars(bytes: Range<usize>) -> Self {
        Self { bytes, lines: false }
    }

    fn lines(source: &str, a: usize, b: usize) -> Self {
        Self { bytes: line_start(source, a.min(b))..after_line(source, a.max(b)), lines: true }
    }
}
