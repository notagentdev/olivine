//! The changes of the Vim keys that are not a plain delete or yank: case,
//! indentation, joining, wrapping and `R`.

use std::ops::Range;

use gpui::{App, Context};

use super::session::Clip;
use super::{Editor, Operator, Span, VimMode, text::*};

/// The last change, for `.`: the keys that made it, the text Insert mode typed,
/// or the `:` command when the change came from one.
#[derive(Clone, Debug, Default)]
pub(super) struct Change {
    pub(super) keys: Vec<super::Key>,
    pub(super) text: String,
    pub(super) command: Option<String>,
}

impl Editor {
    /// `>`, `<`, `gu`, `gU`, `g~`, `gq` and `=`: a change of the text that is
    /// there, not its bytes under an operator.
    pub(super) fn vim_filter(&mut self, op: Operator, span: Span, cx: &mut Context<Self>) {
        let source = self.text().to_owned();
        let range = span.bytes.clone();
        let Some(value) = source.get(range.clone()) else { return };
        let tab = usize::from(self.tab_width.max(1));
        let replacement = match op {
            Operator::Indent(more) => shift_indent(&source, &range, more, tab),
            Operator::Case { upper } => {
                if upper {
                    value.to_uppercase()
                } else {
                    value.to_lowercase()
                }
            }
            Operator::Toggle => swap_case(value),
            Operator::Wrap => wrap(value, 80),
            Operator::Equal => equal(&source, &range, tab),
            _ => return,
        };
        let at = if matches!(op, Operator::Indent(_) | Operator::Equal) {
            let row = line_start(&source, range.start);
            first_nonblank(&source, row, line_end(&source, row))
        } else {
            range.start
        };
        self.buffer.move_to(range.start, false);
        let changed = self.buffer.replace_range(range, &replacement);
        let at = at.min(self.text().len());
        self.buffer.move_to(at, false);
        self.after_edit(changed, cx);
    }

    /// `J` and `gJ`: the next `times` lines join the caret's line.
    pub(super) fn vim_join(&mut self, times: usize, space: bool, cx: &mut Context<Self>) {
        let source = self.text().to_owned();
        let mut at = self.buffer.cursor();
        let mut changed = false;
        for _ in 0..times.max(1) {
            let end = line_end(&source, at);
            if end >= source.len() {
                break;
            }
            let next = after_line(&source, end);
            let after = line_end(&source, next.min(source.len()));
            let left = source.get(end..next).map_or("", |value| value.trim_end_matches(['\n', '\r']));
            let right = source.get(next..after).map_or("", |value| value.trim_start());
            let joined = join(left, right, space);
            let changed_here = self.buffer.replace_range(end..after, &joined);
            changed |= changed_here;
            at = end;
            // The text moved under the offsets: read it again for the next line.
            let now = self.text().to_owned();
            at = line_end(&now, at);
            if at >= now.len() {
                break;
            }
            at += usize::from(now.as_bytes().get(at) == Some(&b'\n'));
        }
        let at = line_start(self.text(), at.min(self.text().len()));
        let end = line_end(self.text(), at);
        let at = first_nonblank(self.text(), at, end);
        self.buffer.move_to(at, false);
        self.after_edit(changed, cx);
    }

    /// `~`: the case of `times` characters turns over.
    pub(super) fn vim_toggle(&mut self, times: usize, cx: &mut Context<Self>) {
        let source = self.text().to_owned();
        let from = self.buffer.cursor();
        let end = advance(&source, from, line_end(&source, from), times.max(1));
        let Some(value) = source.get(from..end) else { return };
        let replacement = swap_case(value);
        self.buffer.move_to(from, false);
        let changed = self.buffer.replace_range(from..end, &replacement);
        let to = (end.saturating_sub(1)).max(from);
        self.buffer.move_to(self.layout.borrow_mut().allowed(self.text(), from, to), false);
        self.after_edit(changed, cx);
    }

    /// `x` and `X`: `times` characters go.
    pub(super) fn vim_delete_chars(
        &mut self,
        times: usize,
        before: bool,
        register: Option<char>,
        cx: &mut Context<Self>,
    ) {
        let source = self.text();
        let caret = self.buffer.cursor();
        let range = if before {
            prev_chars(source, caret, times.max(1)).max(line_start(source, caret))..caret
        } else {
            caret..advance(source, caret, line_end(source, caret), times.max(1))
        };
        if !range.is_empty() {
            self.vim_operate(Operator::Delete, Span::chars(range), caret, caret, register, cx);
        }
    }

    /// Deletes `range` as a charwise delete, keeping its text in the registers.
    pub(super) fn vim_cut(&mut self, range: Range<usize>, at: usize, cx: &mut Context<Self>) {
        let source = self.text().to_owned();
        if let Some(value) = source.get(range.clone()).filter(|value| !value.is_empty()) {
            super::session::of(cx).deleted(Clip::new(value.to_owned(), false));
        }
        self.buffer.move_to(range.start.min(source.len()), false);
        let changed = self.buffer.replace_range(range, "");
        let at = at.min(self.text().len());
        self.buffer.move_to(at, false);
        self.after_edit(changed, cx);
    }

    /// `r`: the next `times` characters become `c`.
    pub(super) fn vim_replace_char(&mut self, c: char, times: usize, cx: &mut Context<Self>) {
        let source = self.text().to_owned();
        let from = self.buffer.cursor();
        let end = advance(&source, from, line_end(&source, from), times.max(1));
        let Some(value) = source.get(from..end).filter(|value| !value.is_empty()) else { return };
        let count = value.chars().count();
        let replacement: String = std::iter::repeat_n(c, count).collect();
        self.buffer.move_to(from, false);
        let changed = self.buffer.replace_range(from..end, &replacement);
        let to = self.layout.borrow_mut().allowed(self.text(), from, end.saturating_sub(1).max(from));
        self.buffer.move_to(to, false);
        self.after_edit(changed, cx);
    }

    /// A Visual `p` or `P`: the register replaces what is selected.
    pub(super) fn vim_put_over(&mut self, register: Option<char>, cx: &mut Context<Self>) {
        let Some(selected) = self.buffer.selection().filter(|range| !range.is_empty()) else { return };
        if matches!(register, Some('_')) {
            self.vim_cut(selected.clone(), selected.start, cx);
            return;
        }
        let Some(clip) = super::session::get(cx).read(register) else { return };
        let mut value = clip.text;
        if clip.lines && !value.ends_with('\n') {
            value.push('\n');
        }
        let start = selected.start;
        let lines = clip.lines;
        self.buffer.move_to(start, false);
        let changed = self.buffer.replace_range(selected, &value);
        let source = self.text().to_owned();
        let at = if lines {
            let row = line_start(&source, start.min(source.len()));
            first_nonblank(&source, row, line_end(&source, row))
        } else {
            prev(&source, start + value.len()).max(start)
        };
        self.buffer.move_to(at.min(source.len()), false);
        self.after_edit(changed, cx);
    }

    /// The range `R` replaces instead of inserting, and the text Insert mode
    /// typed, kept for `.` and for the macro that records.
    pub(crate) fn vim_type(&mut self, text: &str, cx: &mut App) -> Option<Range<usize>> {
        if self.vim_mode() != Some(VimMode::Insert) {
            return None;
        }
        self.vim.typed.push_str(text);
        if let Some(name) = self.vim.recording {
            if self.vim.replay == 0 {
                let session = super::session::of(cx);
                for c in text.chars() {
                    session.record(name, super::Key::Char(c));
                }
            }
        }
        if !self.vim.overtype {
            return None;
        }
        let source = self.text().to_owned();
        let at = self.buffer.cursor();
        let end = line_end(&source, at);
        let count = text.chars().count().max(1);
        Some(at..advance(&source, at, end, count))
    }

    /// `gv`: the last Visual selection again.
    pub(super) fn vim_restore_visual(&mut self, cx: &mut Context<Self>) {
        let Some((a, b)) = self.vim.last_visual else { return };
        let source = self.text().to_owned();
        let len = source.len();
        let (lo, hi) = (a.min(b).min(len), a.max(b).min(len));
        let end = next(&source, hi).min(len);
        self.vim_set_mode(VimMode::Visual, cx);
        self.buffer.move_to(lo, false);
        self.buffer.select(lo..end);
        self.vim.visual =
            Some(super::Visual { anchor: lo, head: hi, displayed: (self.buffer.anchor(), self.buffer.cursor()) });
        self.finish_move(cx);
    }
}

fn prev_chars(source: &str, at: usize, count: usize) -> usize {
    let mut at = at;
    for _ in 0..count.max(1) {
        if at == 0 {
            break;
        }
        at = prev(source, at);
    }
    at
}

fn join(left: &str, right: &str, space: bool) -> String {
    let right = right.trim_start();
    if left.is_empty() {
        return right.to_owned();
    }
    let mut joined = left.trim_end().to_owned();
    if space && !joined.is_empty() && !right.is_empty() {
        joined.push(' ');
    }
    joined.push_str(right);
    joined
}

fn shift_indent(source: &str, range: &Range<usize>, more: bool, tab: usize) -> String {
    let mut out = String::new();
    let Some(value) = source.get(range.clone()) else { return out };
    for line in value.split_inclusive('\n') {
        let width = indent_width(line, tab);
        let width = if more { width + tab } else { width.saturating_sub(tab) };
        if line.trim_end_matches(['\n', '\r']).is_empty() {
            out.push_str(line);
        } else {
            out.push_str(&indent_text(width, tab, false));
            out.push_str(line.trim_start_matches([' ', '\t']));
        }
    }
    out
}

fn equal(source: &str, range: &Range<usize>, tab: usize) -> String {
    let mut out = String::new();
    let Some(value) = source.get(range.clone()) else { return out };
    let first = line_start(source, range.start);
    let previous = line_start(source, first.saturating_sub(1)).min(range.start);
    let mut indent =
        indent_width(source.get(previous..).unwrap_or_default().split_inclusive('\n').next().unwrap_or_default(), tab);
    let mut first_line = true;
    for line in value.split_inclusive('\n') {
        let body = line.trim_start_matches([' ', '\t']);
        if first_line {
            first_line = false;
            out.push_str(line);
            indent = indent_width(line, tab);
            continue;
        }
        if body.trim_end_matches(['\n', '\r']).is_empty() {
            out.push_str(line);
            continue;
        }
        out.push_str(&indent_text(indent, tab, false));
        out.push_str(body);
    }
    out
}

fn swap_case(value: &str) -> String {
    value
        .chars()
        .map(
            |c| {
                if c.is_uppercase() {
                    c.to_lowercase().next().unwrap_or(c)
                } else {
                    c.to_uppercase().next().unwrap_or(c)
                }
            },
        )
        .collect()
}

fn wrap(value: &str, width: usize) -> String {
    let mut out = String::new();
    let mut column = 0;
    for word in value.split_whitespace() {
        let size = word.chars().count();
        if column > 0 && column + 1 + size > width {
            out.push('\n');
            column = 0;
        } else if column > 0 {
            out.push(' ');
            column += 1;
        }
        out.push_str(word);
        column += size;
    }
    out
}
