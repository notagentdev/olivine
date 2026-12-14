//! A numbered list keeps its order: after a key of the user added, removed or moved an item, the items of
//! the lists the key touched are numbered again, in the same step of undo as the key. `renumber` is the
//! rule, on texts; `Editor::numbers_again` is the one place that hands it the note.

use std::ops::Range;

use gpui::Context;
use olivin_markdown::syntax::{Line, LineKind, Prefix, Syntax, syntax};

use crate::Editor;

/// A numbered list at one level.
struct List {
    depth: usize,
    /// What follows the number: `.` or `)`.
    delim: Option<u8>,
    items: Vec<Item>,
    /// From the start of its first item's line to the end of its last item's line.
    extent: Range<usize>,
}

/// The number of one item of a numbered list, and where its digits are.
struct Item {
    digits: Range<usize>,
    number: u64,
}

impl List {
    fn in_order(&self) -> bool {
        self.items.iter().zip(self.items.iter().skip(1)).all(|(a, b)| a.number.checked_add(1) == Some(b.number))
    }

    fn touched(&self, at: &Range<usize>) -> bool {
        self.extent.start <= at.end && at.start <= self.extent.end
    }
}

/// The marker a line starts with, after its inset.
struct Marker {
    /// The inset, in columns, and where the text of the item starts.
    inset: usize,
    content: usize,
    /// The number, with where its digits are in the line and what follows them (`.` or `)`);
    /// `None` for a bullet.
    number: Option<(u64, Range<usize>, u8)>,
}

/// The marker of a line: a number and `.` or `)`, or a bullet, then a space or the end of the line.
/// Read from the characters, not from the syntax: after `tab`, `2. b` under `1. a` is no item for a
/// Markdown reader, a number other than 1 cannot break a paragraph, but it is the item the user means.
fn marker(line: &str) -> Option<Marker> {
    let (mut inset, mut at) = (0, 0);
    for byte in line.bytes() {
        match byte {
            b' ' => inset += 1,
            b'\t' => inset += 4 - inset % 4,
            _ => break,
        }
        at += 1;
    }
    let rest = line.get(at..)?;
    let space = |index: usize| matches!(rest.as_bytes().get(index), None | Some(b' ' | b'\t'));
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=9).contains(&digits)
        && let Some(delim) = rest.as_bytes().get(digits).copied().filter(|delim| matches!(delim, b'.' | b')'))
        && space(digits + 1)
    {
        let number = rest.get(..digits)?.parse().ok()?;
        return Some(Marker { inset, content: inset + digits + 2, number: Some((number, at..at + digits, delim)) });
    }
    (matches!(rest.as_bytes().first(), Some(b'-' | b'*' | b'+')) && space(1)).then_some(Marker {
        inset,
        content: inset + 2,
        number: None,
    })
}

/// The numbered lists of `text`, each level for itself: a list ends where a bullet or another kind of
/// number (`1.` or `1)`) is its next sibling, or where a paragraph starts that is no part of an item.
fn lists(text: &str) -> Vec<List> {
    let syntax = syntax(text);
    let mut out: Vec<List> = Vec::new();
    // Per depth, the list of the items there: `None` after a bullet.
    let mut open: Vec<Option<usize>> = Vec::new();
    // Where the text of the open items starts, per depth.
    let mut columns: Vec<usize> = Vec::new();
    let mut blank = true;
    for line in &syntax.lines {
        if line.kind == LineKind::Blank {
            blank = true;
            continue;
        }
        let source = text.get(line.range.clone()).unwrap_or_default();
        let quoted = line.prefix.iter().any(|prefix| matches!(prefix, Prefix::Quote { .. }));
        let item = if line.kind == LineKind::Text && !quoted { marker(source) } else { None };
        let Some(item) = item else {
            if blank && !quoted && source.starts_with(|c: char| !c.is_whitespace()) {
                open.clear();
                columns.clear();
            }
            blank = false;
            continue;
        };
        blank = false;
        while columns.last().is_some_and(|column| *column > item.inset) {
            columns.pop();
        }
        let depth = columns.len();
        columns.push(item.content);
        open.truncate(depth + 1);
        open.resize(depth + 1, None);
        let Some((number, digits, delim)) = item.number else {
            if let Some(slot) = open.get_mut(depth) {
                *slot = None;
            }
            continue;
        };
        let item = Item { digits: line.range.start + digits.start..line.range.start + digits.end, number };
        let delim = Some(delim);
        let joined =
            open.get(depth).copied().flatten().filter(|index| out.get(*index).is_some_and(|list| list.delim == delim));
        match joined.and_then(|index| out.get_mut(index)) {
            Some(list) => {
                list.items.push(item);
                list.extent.end = line.range.end;
            }
            None => {
                if let Some(slot) = open.get_mut(depth) {
                    *slot = Some(out.len());
                }
                out.push(List { depth, delim, items: vec![item], extent: line.range.clone() });
            }
        }
    }
    out
}

/// The edits that number again the lists a change touched, as `(range, digits)` in `after`, ascending.
///
/// `at` is the range the change filled in `after`; `before` is the text it was made in. A list that was in
/// order before is numbered again from its first number; a list the change made (an item moved a level in)
/// from 1, when everything it touched was in order. A list that was not in order is left as it is.
pub fn renumber(before: &str, after: &str, at: Range<usize>) -> Vec<(Range<usize>, String)> {
    let Some(end) = (at.end + before.len()).checked_sub(after.len()) else {
        return Vec::new();
    };
    let was = at.start..end;
    let old = lists(before);
    let old: Vec<&List> = old.iter().filter(|list| list.touched(&was)).collect();
    let mut edits = Vec::new();
    for list in lists(after).iter().filter(|list| list.touched(&at)) {
        let start = match old.iter().find(|before| before.depth == list.depth) {
            Some(before) => before.in_order().then(|| before.items.first().map(|item| item.number)).flatten(),
            None => (!old.is_empty() && old.iter().all(|list| list.in_order())).then_some(1),
        };
        let Some(start) = start else { continue };
        for (index, item) in list.items.iter().enumerate() {
            let Some(want) = u64::try_from(index).ok().and_then(|index| start.checked_add(index)) else { break };
            if want != item.number {
                edits.push((item.digits.clone(), want.to_string()));
            }
        }
    }
    edits.sort_by_key(|(range, _)| range.start);
    edits
}

/// Whether a line is, or is inside, an item.
fn in_item(line: &Line) -> bool {
    line.prefix.iter().any(|prefix| matches!(prefix, Prefix::Item { .. }))
}

/// Whether a line is, or is inside, an item with a number.
fn numbered(line: &Line) -> bool {
    line.prefix.iter().any(|prefix| matches!(prefix, Prefix::Item { number: Some(_), .. }))
}

/// The bytes of `text` that hold the lists round `at`: its lines, and the items next to them.
fn window(syntax: &Syntax, first: usize, last: usize, at: &Range<usize>) -> Range<usize> {
    let lines = &syntax.lines;
    let (mut top, mut bottom) = (first, last);
    // Blank lines go with the list only when an item follows them.
    while let Some(next) =
        (0..top).rev().find(|index| lines.get(*index).is_some_and(|line| line.kind != LineKind::Blank))
        && lines.get(next).is_some_and(in_item)
    {
        top = next;
    }
    while let Some(next) =
        (bottom + 1..lines.len()).find(|index| lines.get(*index).is_some_and(|line| line.kind != LineKind::Blank))
        && lines.get(next).is_some_and(in_item)
    {
        bottom = next;
    }
    let start = lines.get(top).map_or(at.start, |line| line.range.start).min(at.start);
    let end = lines.get(bottom).map_or(at.end, |line| line.range.end).max(at.end);
    start..end
}

/// The edits of the change `removed` → `text[at]`, from the note and its syntax: the items of the lists
/// next to the change, never the rest of the note.
fn edits(syntax: &Syntax, text: &str, at: &Range<usize>, removed: &str) -> Vec<(Range<usize>, String)> {
    let inserted = text.get(at.clone()).unwrap_or_default();
    // A key inside a line changes no list, unless it takes a marker away.
    if !inserted.contains('\n')
        && !removed.contains('\n')
        && !removed.trim_start().starts_with(|c: char| c.is_ascii_digit())
    {
        return Vec::new();
    }
    let lines = &syntax.lines;
    let held = |offset: usize| lines.partition_point(|line| line.range.start <= offset).saturating_sub(1);
    let (first, last) = (held(at.start), held(at.end));
    let near = first.saturating_sub(1)..=(last + 1).min(lines.len().saturating_sub(1));
    if !lines.get(near).is_some_and(|near| near.iter().any(numbered)) {
        return Vec::new();
    }
    let window = window(syntax, first, last, at);
    let (Some(head), Some(after), Some(tail)) =
        (text.get(window.start..at.start), text.get(window.clone()), text.get(at.end..window.end))
    else {
        return Vec::new();
    };
    let before = format!("{head}{removed}{tail}");
    let rel = at.start - window.start..at.end - window.start;
    renumber(&before, after, rel)
        .into_iter()
        .map(|(range, digits)| (range.start + window.start..range.end + window.start, digits))
        .collect()
}

/// Where `offset` is after `edits` made their digits longer or shorter.
fn moved(offset: usize, edits: &[(Range<usize>, String)]) -> usize {
    let mut shift: isize = 0;
    for (range, digits) in edits {
        if offset >= range.end {
            shift += digits.len() as isize - range.len() as isize;
        } else if offset > range.start {
            // Inside the digits: the same number of digits in, as far as they go.
            return range.start.saturating_add_signed(shift) + (offset - range.start).min(digits.len());
        } else {
            break;
        }
    }
    offset.saturating_add_signed(shift)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_stops_count_columns_but_digits_keep_byte_offsets() {
        let marker = marker(" \t12. item").unwrap();
        assert_eq!((marker.inset, marker.content), (4, 8));
        assert_eq!(marker.number, Some((12, 2..4, b'.')));
    }

    #[test]
    fn a_caret_in_renumbered_digits_clamps_to_the_new_width() {
        assert_eq!(moved(6, &[(0..1, "10".into()), (4..7, "1".into())]), 6);
    }
}

impl Editor {
    /// `after_edit` for a key of the user: the lists the key touched are numbered again first.
    pub(crate) fn after_key(&mut self, changed: bool, cx: &mut Context<Self>) {
        self.renumber = true;
        self.after_edit(changed, cx);
        self.renumber = false;
    }

    /// Numbers again the lists the last change touched, as part of its step of undo, and keeps the
    /// caret and the selection at the same place of their text.
    pub(crate) fn numbers_again(&mut self, cx: &mut Context<Self>) {
        let Some((at, removed)) = self.buffer.last_edit.clone() else { return };
        let edits = {
            let mut layout = self.layout.borrow_mut();
            let text = self.buffer.text();
            edits(layout.syntax.update(text), text, &at, &removed)
        };
        let (Some((first, _)), Some((last, _))) = (edits.first(), edits.last()) else { return };
        let span = first.start..last.end;
        let text = self.buffer.text();
        let mut rebuilt = String::new();
        let mut cursor = span.start;
        for (range, digits) in &edits {
            rebuilt.push_str(text.get(cursor..range.start).unwrap_or_default());
            rebuilt.push_str(digits);
            cursor = range.end;
        }
        if self.buffer.last_batch {
            self.buffer.amend_batch(span, &rebuilt, |offset| moved(offset, &edits));
            return;
        }
        let (anchor, head) = (moved(self.buffer.anchor(), &edits), moved(self.buffer.cursor(), &edits));
        // The folds follow the key first, and then the numbers.
        self.folds_after_edit(true, cx);
        if self.buffer.amend(span, &rebuilt) {
            self.buffer.move_to(anchor, false);
            self.buffer.move_to(head, true);
        }
    }
}
