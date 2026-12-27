//! Modal commands use source byte offsets; the buffer still owns text and undo.

use std::ops::Range;

use gpui::{ClipboardItem, Context, KeyBinding, KeyContext, Pixels, Point, Window, px};
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

use crate::{Editor, EditorEvent, layout::Layout, reading};

/// The mode of an editor with Vim keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VimMode {
    Normal,
    Insert,
    Visual,
    VisualLine,
}

/// What a Vim command asks of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VimHost {}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operator {
    Delete,
    Change,
    Yank,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Motion {
    Left,
    Down,
    Up,
    Right,
    Word,
    Back,
    EndWord,
    Start,
    First,
    End,
    Top,
    Bottom,
    PreviousParagraph,
    NextParagraph,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Insert {
    Here,
    After,
    First,
    End,
    Below,
    Above,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Key {
    Move(Motion),
    Digit(usize),
    G,
    Insert(Insert),
    Operate(Operator),
    ToEnd(Operator),
    Visual(bool),
    Put(bool),
    Find(bool),
    Search,
    Delete,
    Undo,
    Escape,
    Cancel,
}

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = vim, no_json)]
pub(crate) struct VimKey(Key);

pub(crate) fn bindings() -> Vec<KeyBinding> {
    use Key::*;
    use Motion::*;
    use Operator::{Change, Yank};
    let command = Some("Editor && vim == command && !(Editor > Input) && !(Editor > Passage)");
    let mut keys = [
        ("h", Move(Left)),
        ("left", Move(Left)),
        ("j", Move(Down)),
        ("down", Move(Down)),
        ("k", Move(Up)),
        ("up", Move(Up)),
        ("l", Move(Right)),
        ("right", Move(Right)),
        ("w", Move(Word)),
        ("b", Move(Back)),
        ("e", Move(EndWord)),
        ("^", Move(First)),
        ("shift-6", Move(First)),
        ("$", Move(End)),
        ("shift-4", Move(End)),
        ("g", G),
        ("G", Move(Bottom)),
        ("{", Move(PreviousParagraph)),
        ("}", Move(NextParagraph)),
        ("shift-[", Move(PreviousParagraph)),
        ("shift-]", Move(NextParagraph)),
        ("i", Insert(self::Insert::Here)),
        ("a", Insert(self::Insert::After)),
        ("I", Insert(self::Insert::First)),
        ("A", Insert(self::Insert::End)),
        ("o", Insert(self::Insert::Below)),
        ("O", Insert(self::Insert::Above)),
        ("d", Operate(Operator::Delete)),
        ("c", Operate(Change)),
        ("y", Operate(Yank)),
        ("D", ToEnd(Operator::Delete)),
        ("C", ToEnd(Change)),
        ("x", Delete),
        ("p", Put(true)),
        ("P", Put(false)),
        ("v", Visual(false)),
        ("V", Visual(true)),
        ("u", Undo),
        ("/", Search),
        ("n", Find(true)),
        ("N", Find(false)),
        ("escape", Escape),
        ("enter", Cancel),
        ("tab", Cancel),
        ("backspace", Cancel),
        ("delete", Cancel),
        ("home", Cancel),
        ("end", Cancel),
    ]
    .into_iter()
    .map(|(key, action)| KeyBinding::new(key, VimKey(action), command))
    .collect::<Vec<_>>();
    keys.extend((0..10).map(|digit| KeyBinding::new(&digit.to_string(), VimKey(Digit(digit)), command)));
    keys.push(KeyBinding::new(
        "escape",
        VimKey(Escape),
        Some("Editor && vim == insert && !(Editor > Input) && !(Editor > Passage)"),
    ));
    keys
}

/// Charwise positions are inclusive, while the buffer selection is half-open.
/// Remember the displayed endpoints so a mouse move or an ordinary modified
/// selection key can replace the Visual endpoints.
struct Visual {
    anchor: usize,
    head: usize,
    displayed: (usize, usize),
}

struct Register {
    text: String,
    lines: bool,
}

struct Repetition {
    start: usize,
    count: usize,
    line_break: Option<&'static str>,
}

#[derive(Default)]
pub(crate) struct State {
    mode: Option<VimMode>,
    count: Option<usize>,
    operator: Option<(Operator, Option<usize>)>,
    g: bool,
    column: Option<(usize, usize)>,
    visual: Option<Visual>,
    visual_size: Option<(VimMode, usize, usize)>,
    register: Option<Register>,
    repeat: Option<Repetition>,
}

impl State {
    fn cancel(&mut self) {
        self.count = None;
        self.operator = None;
        self.g = false;
    }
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
            context.set("vim", if mode == VimMode::Insert { "insert" } else { "command" });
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
        } else if self.vim_command_mode() && !self.buffer.has_selection() {
            self.vim_place(self.buffer.cursor(), cx);
        }
    }

    pub(crate) fn vim_key(&mut self, key: &VimKey, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mode) = self.vim_mode().filter(|_| self.focus_handle.is_focused(window)) else {
            cx.propagate();
            return;
        };
        if matches!(key.0, Key::Escape) {
            self.vim.cancel();
            self.vim.column = None;
            self.vim_escape(mode, cx);
            return;
        }
        if mode == VimMode::Insert {
            cx.propagate();
            return;
        }
        let visual = matches!(mode, VimMode::Visual | VimMode::VisualLine);
        let key = match key.0 {
            Key::Digit(0) if self.vim.count.is_none() => Key::Move(Motion::Start),
            Key::Digit(digit) if !self.vim.g => {
                self.vim.count =
                    Some(self.vim.count.unwrap_or(0).saturating_mul(10).saturating_add(digit).min(999_999_999));
                return;
            }
            Key::G if self.vim.g => Key::Move(Motion::Top),
            Key::G => {
                self.vim.g = true;
                return;
            }
            _ if self.vim.g => Key::Cancel,
            key => key,
        };
        self.vim.g = false;
        let count = self.vim.count.take();
        let times = count.unwrap_or(1);
        let pending = self.vim.operator.take();
        let from = if visual { self.vim_endpoints().1 } else { self.buffer.cursor() };
        let from = self.vim_text(&self.layout.borrow()).normal(from);
        if !matches!(key, Key::Move(Motion::Up | Motion::Down)) {
            self.vim.column = None;
        }
        match (pending, key) {
            (Some((op, first)), Key::Move(motion)) => {
                let explicit = count.is_some() || first.is_some();
                let times = first.unwrap_or(1).saturating_mul(times);
                let (to, span) = self.vim_motion(from, motion, times, explicit, Some(op));
                if let Some(span) = span {
                    self.vim_operate(op, span, from, to.min(from), cx);
                }
            }
            (Some((op, first)), Key::Operate(second)) if op == second => {
                let span = self.vim_lines(from, first.unwrap_or(1).saturating_mul(times));
                self.vim_operate(op, span, from, from, cx);
            }
            (Some(_), _) => {}
            (None, Key::Move(motion)) => {
                let (to, _) = self.vim_motion(from, motion, times, count.is_some(), None);
                self.vim_move(from, to, mode, cx);
            }
            (None, Key::Operate(op)) if visual => self.vim_on_selection(op, mode, from, cx),
            (None, Key::Operate(op)) => self.vim.operator = Some((op, count)),
            (None, Key::Delete) if visual => self.vim_on_selection(Operator::Delete, mode, from, cx),
            (None, Key::Delete) => {
                let text = self.text();
                let end = advance(text, from, line_end(text, from), times);
                self.vim_operate(Operator::Delete, Span::chars(from..end), from, from, cx);
            }
            (None, Key::ToEnd(op)) if !visual => {
                let span = self.vim_motion(from, Motion::End, times, false, Some(op)).1;
                if let Some(span) = span {
                    self.vim_operate(op, span, from, from, cx);
                } else if op == Operator::Change {
                    self.vim_insert(Insert::Here, from, 1, cx);
                }
            }
            (None, Key::Insert(insert)) if !visual => self.vim_insert(insert, from, times, cx),
            (None, Key::Visual(lines)) => self.vim_toggle_visual(lines, mode, from, count, cx),
            (None, Key::Put(after)) if !visual => self.vim_put(from, after, times, cx),
            (None, Key::Undo) if !visual => {
                for _ in 0..times {
                    if !self.buffer.undo() {
                        break;
                    }
                    self.after_edit(true, cx);
                }
                self.vim_place(self.buffer.cursor(), cx);
            }
            (None, Key::Search) => self.find(false, window, cx),
            (None, Key::Find(forward)) => {
                let start = self.buffer.selection().map_or(from, |range| range.start);
                if let Some(to) = self.vim_find(start, forward, times, cx) {
                    self.vim_move(from, to, mode, cx);
                }
            }
            _ => {}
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
        self.vim_operate(op, span, from, a.min(b), cx);
    }

    fn vim_operate(&mut self, op: Operator, span: Span, from: usize, yank_to: usize, cx: &mut Context<Self>) {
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
            cx.write_to_clipboard(ClipboardItem::new_string(value.clone()));
            self.vim.register = Some(Register { text: value, lines: span.lines });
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

    fn vim_put(&mut self, from: usize, after: bool, count: usize, cx: &mut Context<Self>) {
        let Some(register) = &self.vim.register else { return };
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
        let linewise = matches!(motion, Up | Down | Top | Bottom);
        let inclusive = matches!(motion, End | EndWord)
            || matches!(motion, Word)
                && op == Some(Operator::Change)
                && kind(source, from) != Kind::Space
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
            Start => row,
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
            Word | Back | EndWord => text.word(from, motion, count, op, inclusive),
            PreviousParagraph | NextParagraph => text.paragraph(from, count, matches!(motion, NextParagraph)),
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

struct Text<'a> {
    source: &'a str,
    first: usize,
    hidden: &'a [Range<usize>],
}

impl Text<'_> {
    fn visible(&self, at: usize, forward: bool) -> usize {
        let at = at.max(self.first);
        let i = self.hidden.partition_point(|range| range.end <= at);
        if let Some(range) = self.hidden.get(i).filter(|range| range.contains(&at)) {
            if forward && range.end <= last_line(self.source) {
                range.end
            } else {
                prev(self.source, range.start).max(self.first)
            }
        } else {
            at
        }
    }

    fn normal(&self, at: usize) -> usize {
        let on_line = normal_on_line(self.source, at.min(self.source.len()));
        let visible = self.visible(on_line, true);
        normal_on_line(self.source, visible).max(self.first)
    }

    fn line_steps(&self, mut row: usize, count: usize, down: bool) -> usize {
        let source = self.source;
        let last = last_line(source);
        for _ in 0..count {
            let to = if down { after_line(source, row) } else { prev(source, row) };
            let to = line_start(source, self.visible(to.min(last), down));
            if to == row {
                break;
            }
            row = to;
        }
        row
    }

    fn step(&self, from: usize, forward: bool) -> usize {
        let raw = if forward { next(self.source, from) } else { prev(self.source, from) };
        let visible = self.visible(raw, forward);
        // A terminal fold has no visible row after it. Word scans still need to reach EOF.
        if forward && visible <= from { self.source.len() } else { visible }
    }

    fn word(&self, mut at: usize, motion: Motion, count: usize, op: Option<Operator>, inclusive: bool) -> usize {
        let source = self.source;
        let kind_at = |at| kind(source, at);
        for index in 0..count {
            let before = at;
            match motion {
                Motion::Back => {
                    at = self.step(at, false);
                    while kind_at(at) == Kind::Space && at > self.first {
                        at = self.step(at, false);
                    }
                    let current = kind_at(at);
                    if current != Kind::Empty {
                        while at > self.first {
                            let prev = self.step(at, false);
                            if kind_at(prev) != current {
                                break;
                            }
                            at = prev;
                        }
                    }
                }
                Motion::EndWord | Motion::Word if inclusive => {
                    // cw on nonblank text includes the current word's end, even
                    // when already standing on its last character.
                    if !matches!(motion, Motion::Word) || index != 0 {
                        at = self.step(at, true);
                    }
                    while at < source.len() && matches!(kind_at(at), Kind::Space | Kind::Empty) {
                        at = self.step(at, true);
                    }
                    if at == source.len() {
                        return self.normal(at);
                    }
                    let current = kind_at(at);
                    while at < source.len() {
                        let next = self.step(at, true);
                        if kind_at(next) != current {
                            break;
                        }
                        at = next;
                    }
                }
                Motion::Word => {
                    let current = kind_at(at);
                    if current == Kind::Empty {
                        at = self.step(at, true);
                    } else if current != Kind::Space {
                        while at < source.len() && kind_at(at) == current {
                            at = self.step(at, true);
                        }
                    }
                    while at < source.len() && kind_at(at) == Kind::Space {
                        at = self.step(at, true);
                    }
                    if op.is_some() && index == count - 1 && current != Kind::Empty && at > line_end(source, before) {
                        return line_end(source, before);
                    }
                }
                _ => {}
            }
            if at == before {
                break;
            }
        }
        at
    }

    fn paragraph(&self, from: usize, count: usize, down: bool) -> usize {
        let source = self.source;
        let mut row = line_start(source, from);
        for _ in 0..count {
            let mut in_text = row < line_end(source, row);
            loop {
                let next = self.line_steps(row, 1, down);
                if row == next {
                    return if down { line_end(source, row) } else { row };
                }
                row = next;
                let line = source.get(row..line_end(source, row)).unwrap_or_default();
                if line.is_empty() {
                    if in_text {
                        break;
                    }
                } else if line.starts_with('\u{c}') || paragraph_macro(line) {
                    break;
                } else {
                    in_text = true;
                }
            }
        }
        row
    }
}

#[derive(PartialEq, Eq)]
enum Kind {
    Space,
    Empty,
    Word,
    Punctuation,
    End,
}

fn kind(source: &str, at: usize) -> Kind {
    match source.get(at..).and_then(|tail| tail.chars().next()) {
        None => Kind::End,
        Some('\n' | '\r') if at == line_start(source, at) => Kind::Empty,
        Some(c) if c.is_whitespace() => Kind::Space,
        Some(c) if c.is_alphanumeric() || c == '_' => Kind::Word,
        Some(_) => Kind::Punctuation,
    }
}

fn paragraph_macro(line: &str) -> bool {
    matches!(line.split_whitespace().next(), Some(".IP" | ".LP" | ".PP" | ".QP" | ".TP" | ".P" | ".LI" | ".p" | ".bp"))
}

fn normal_on_line(source: &str, at: usize) -> usize {
    let at = if at == source.len() && source.ends_with('\n') { prev(source, at) } else { at };
    if at == line_end(source, at) && at > line_start(source, at) { prev(source, at) } else { at }
}

fn line_start(source: &str, at: usize) -> usize {
    source.get(..at).and_then(|prefix| prefix.rfind('\n')).map_or(0, |at| at + 1)
}

fn line_end(source: &str, at: usize) -> usize {
    let ending = source.get(at..).and_then(|tail| tail.find('\n')).map_or(source.len(), |index| at + index);
    source.get(..ending).and_then(|prefix| prefix.strip_suffix('\r')).map_or(ending, str::len)
}

fn after_line(source: &str, at: usize) -> usize {
    source.get(at..).and_then(|tail| tail.find('\n')).map_or(source.len(), |index| at + index + 1)
}

fn last_line(source: &str) -> usize {
    line_start(source, source.strip_suffix('\n').unwrap_or(source).len())
}

fn first_nonblank(source: &str, start: usize, end: usize) -> usize {
    source.get(start..end).map_or(start, |line| end - line.trim_start_matches([' ', '\t']).len())
}

fn newline(source: &str) -> &'static str {
    if source.find('\n').is_some_and(|at| source.as_bytes().get(at.wrapping_sub(1)) == Some(&b'\r')) {
        "\r\n"
    } else {
        "\n"
    }
}

fn next(source: &str, at: usize) -> usize {
    GraphemeCursor::new(at, source.len(), true).next_boundary(source, 0).ok().flatten().unwrap_or(source.len())
}

fn prev(source: &str, at: usize) -> usize {
    GraphemeCursor::new(at, source.len(), true).prev_boundary(source, 0).ok().flatten().unwrap_or(0)
}

fn advance(source: &str, from: usize, limit: usize, count: usize) -> usize {
    source.get(from..limit).unwrap_or_default().grapheme_indices(true).nth(count).map_or(limit, |(at, _)| from + at)
}

fn repeated(text: &str, count: usize) -> Option<String> {
    let mut out = String::new();
    if !text.is_empty() {
        out.try_reserve_exact(text.len().checked_mul(count)?).ok()?;
        for _ in 0..count {
            out.push_str(text);
        }
    }
    Some(out)
}
