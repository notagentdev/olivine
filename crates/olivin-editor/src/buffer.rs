//! The text buffer: text, selection and edit history. No gpui in here.

use std::ops::Range;

use unicode_segmentation::GraphemeCursor;

use crate::carets::{self, Caret};

/// How many undo steps are kept.
pub const MAX_UNDO: usize = 200;

/// One replacement, at its offset when the edit was made.
#[derive(Clone, Debug)]
struct Change {
    start: usize,
    old: String,
    new: String,
}

impl Change {
    fn new(text: &str, range: Range<usize>, replacement: &str) -> Self {
        Self { start: range.start, old: text.get(range).unwrap_or_default().to_owned(), new: replacement.to_owned() }
    }

    fn reverse(&self, text: &mut String, base: usize) {
        let start = self.start - base;
        text.replace_range(start..start + self.new.len(), &self.old);
    }

    fn apply(&self, text: &mut String) {
        text.replace_range(self.start..self.start + self.old.len(), &self.new);
    }
}

/// One undo step. The offsets record the selection to restore when replayed.
#[derive(Clone, Debug)]
struct Step {
    changes: Vec<Change>,
    anchor: usize,
    head: usize,
}

#[derive(Clone, Debug)]
struct Batch {
    main: Caret,
    changes: Vec<Change>,
    start: usize,
    suffix: usize,
    steps: Vec<(Range<usize>, usize)>,
    merge_undo: bool,
}

/// The text being edited, its selection (anchor and head) and its history.
///
/// Offsets are byte offsets. They always sit on a grapheme boundary, so a
/// `\r\n` line break or an emoji is one step for the caret and for delete.
#[derive(Clone, Debug)]
pub struct Buffer {
    text: String,
    anchor: usize,
    head: usize,
    column: Option<f32>,
    extra: Vec<Caret>,
    batch: Option<Batch>,
    pub(crate) last_batch: bool,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The last edit was a single typed character, so the next one joins it.
    merging: bool,
    /// Whether a modal Insert command has already recorded its undo step.
    insert_undo: Option<bool>,
    version: u64,
    pub(crate) last_splice: Option<crate::fold::Splice>,
    /// The range the last change filled in the new text, and the text it replaced.
    pub(crate) last_edit: Option<(Range<usize>, String)>,
}

impl Buffer {
    pub fn new(text: String) -> Self {
        Self {
            text,
            anchor: 0,
            head: 0,
            column: None,
            extra: Vec::new(),
            batch: None,
            last_batch: false,
            undo: Vec::new(),
            redo: Vec::new(),
            merging: false,
            insert_undo: None,
            version: 1,
            last_splice: None,
            last_edit: None,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Bumped after every change, so a layout can tell whether it is stale.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The moving end of the selection: where the caret is.
    pub fn cursor(&self) -> usize {
        self.head
    }

    /// The fixed end of the selection.
    pub fn anchor(&self) -> usize {
        self.anchor
    }

    pub fn has_selection(&self) -> bool {
        self.anchor != self.head
    }

    /// The selection as an ordered byte range, if there is one.
    pub fn selection(&self) -> Option<Range<usize>> {
        self.has_selection().then(|| self.anchor.min(self.head)..self.anchor.max(self.head))
    }

    pub(crate) fn active(&self) -> Caret {
        Caret { anchor: self.anchor, head: self.head, column: self.column }
    }

    pub(crate) fn activate(&mut self, caret: Caret) {
        self.anchor = caret.anchor;
        self.head = caret.head;
        self.column = caret.column;
    }

    pub(crate) fn carets(&self) -> impl Iterator<Item = Caret> + '_ {
        self.extra.iter().copied().chain(std::iter::once(self.active()))
    }

    pub(crate) fn selections(&self) -> Vec<Range<usize>> {
        let mut ranges: Vec<_> = self.carets().map(Caret::range).collect();
        ranges.sort_unstable_by_key(|range| range.start);
        ranges
    }

    pub(crate) fn extra_carets(&self) -> &[Caret] {
        &self.extra
    }

    pub(crate) fn multiple(&self) -> bool {
        !self.extra.is_empty()
    }

    pub(crate) fn collapse(&mut self) -> bool {
        let multiple = self.multiple();
        self.extra.clear();
        multiple
    }

    pub(crate) fn reset_columns(&mut self) {
        self.column = None;
        for caret in &mut self.extra {
            caret.column = None;
        }
    }

    pub(crate) fn take_carets(&mut self) -> Vec<Caret> {
        let mut carets = std::mem::take(&mut self.extra);
        carets.push(self.active());
        carets
    }

    pub(crate) fn set_carets(&mut self, mut carets: Vec<Caret>) {
        for caret in &mut carets {
            caret.map(|offset| self.clamp_offset(offset));
        }
        let mut carets = carets::merge(carets);
        if let Some(main) = carets.pop() {
            self.activate(main);
            self.extra = carets;
            self.merging = false;
        }
    }

    pub(crate) fn toggle_caret(&mut self, offset: usize) {
        let offset = self.clamp_offset(offset);
        let mut carets = self.take_carets();
        if let Some(index) = carets.iter().position(|caret| caret.head == offset) {
            if carets.len() > 1 {
                carets.remove(index);
            }
        } else {
            carets.push(Caret::new(offset, offset));
        }
        self.set_carets(carets);
    }

    /// Replaces the whole text without recording undo. The user did not type this.
    pub fn set_text(&mut self, text: String) {
        self.collapse();
        if text == self.text {
            return;
        }
        self.last_splice = crate::fold::Splice::reload(&self.text, &text);
        self.last_edit = None;
        self.text = text;
        self.anchor = 0;
        self.head = 0;
        self.undo.clear();
        self.redo.clear();
        self.merging = false;
        self.version += 1;
    }

    /// The largest grapheme boundary at or before `offset`, clamped to the text.
    pub fn clamp_offset(&self, offset: usize) -> usize {
        let offset = self.text.floor_char_boundary(offset);
        let mut cursor = GraphemeCursor::new(offset, self.text.len(), true);
        if cursor.is_boundary(&self.text, 0) == Ok(true) {
            return offset;
        }
        cursor.prev_boundary(&self.text, 0).ok().flatten().unwrap_or(0)
    }

    /// The first grapheme boundary after `offset`, or the end of the text.
    pub fn next_boundary(&self, offset: usize) -> usize {
        let offset = self.text.floor_char_boundary(offset);
        GraphemeCursor::new(offset, self.text.len(), true)
            .next_boundary(&self.text, 0)
            .ok()
            .flatten()
            .unwrap_or(self.text.len())
    }

    /// The grapheme boundary before `offset`, or 0.
    pub fn prev_boundary(&self, offset: usize) -> usize {
        let offset = self.text.ceil_char_boundary(offset);
        GraphemeCursor::new(offset, self.text.len(), true).prev_boundary(&self.text, 0).ok().flatten().unwrap_or(0)
    }

    /// Whether the grapheme at `offset` is part of a word.
    fn is_word_at(&self, offset: usize) -> bool {
        self.text.get(offset..).and_then(|rest| rest.chars().next()).is_some_and(is_word)
    }

    /// Groups edits made between entering and leaving Vim Insert mode.
    pub(crate) fn group_insert_undo(&mut self, on: bool) {
        self.insert_undo = on.then_some(false);
        self.merging = false;
    }

    /// Starts an undo step unless the replacement continues the last one.
    fn record(&mut self, merging: bool) {
        if self.insert_undo.unwrap_or(merging && self.merging) {
            return;
        }
        self.merging = merging;
        self.push_undo(self.active());
    }

    fn push_undo(&mut self, caret: Caret) {
        self.insert_undo = self.insert_undo.map(|_| true);
        self.undo.push(Step { changes: Vec::new(), anchor: caret.anchor, head: caret.head });
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub(crate) fn begin_batch(&mut self, merge_undo: bool) {
        self.batch = Some(Batch {
            main: self.active(),
            changes: Vec::new(),
            start: self.text.len(),
            suffix: self.text.len(),
            steps: Vec::new(),
            merge_undo: self.insert_undo.is_none() && merge_undo && self.merging,
        });
    }

    pub(crate) fn map_batch_offset(&self, mut offset: usize) -> usize {
        if let Some(batch) = &self.batch {
            for (old, len) in &batch.steps {
                if offset >= old.end {
                    offset = offset - old.len() + len;
                } else if offset > old.start {
                    offset = old.start + len;
                }
            }
        }
        offset
    }

    pub(crate) fn clear_batch_steps(&mut self) {
        if let Some(batch) = &mut self.batch {
            batch.steps.clear();
        }
    }

    pub(crate) fn finish_batch(&mut self) {
        let Some(batch) = self.batch.take().filter(|batch| !batch.changes.is_empty()) else { return };
        // Metadata needs the bounding span. History keeps the individual changes
        // so it does not retain the unchanged text between distant carets.
        let mut removed = self.text.get(batch.start..self.text.len() - batch.suffix).unwrap_or_default().to_owned();
        for change in batch.changes.iter().rev() {
            change.reverse(&mut removed, batch.start);
        }
        self.describe_batch(batch.start, batch.suffix, removed);
        self.version += 1;
        self.last_batch = true;
        if !batch.merge_undo && self.insert_undo != Some(true) {
            self.push_undo(batch.main);
        }
        if let Some(step) = self.undo.last_mut() {
            step.changes.extend(batch.changes);
        }
    }

    fn describe_batch(&mut self, start: usize, suffix: usize, removed: String) {
        let new = start..self.text.len() - suffix;
        let replacement = self.text.get(new.clone()).unwrap_or_default();
        let previous = start.checked_sub(1).and_then(|i| self.text.as_bytes().get(i)).copied();
        let at_end = removed.is_empty() && suffix == 0;
        self.last_splice = Some(crate::fold::Splice::from_parts(
            start..start + removed.len(),
            &removed,
            replacement,
            previous,
            at_end,
        ));
        self.last_edit = Some((new, removed));
    }

    fn replace_with(&mut self, range: Range<usize>, text: &str, merging: bool) -> bool {
        let start = self.clamp_offset(range.start);
        let end = self.clamp_offset(range.end).max(start);
        if start == end && text.is_empty() {
            return false;
        }
        let change = Change::new(&self.text, start..end, text);
        if let Some(batch) = &mut self.batch {
            batch.start = batch.start.min(start);
            batch.suffix = batch.suffix.min(self.text.len() - end);
            batch.steps.push((start..end, text.len()));
            batch.changes.push(change);
        } else {
            self.collapse();
            self.last_batch = false;
            self.record(merging);
            self.last_splice = Some(crate::fold::Splice::new(&self.text, start..end, text));
            self.last_edit = Some((start..start + text.len(), change.old.clone()));
            if let Some(step) = self.undo.last_mut() {
                step.changes.push(change);
            }
            self.version += 1;
        }
        self.text.replace_range(start..end, text);
        self.head = start + text.len();
        self.anchor = self.head;
        true
    }

    /// Inserts typed text over the selection. Single characters in a row share one undo step.
    pub fn insert(&mut self, text: &str) -> bool {
        let merging = !self.has_selection() && text.chars().count() == 1;
        let range = self.selection().unwrap_or(self.head..self.head);
        self.replace_with(range, text, merging)
    }

    pub fn replace_range(&mut self, range: Range<usize>, text: &str) -> bool {
        self.replace_with(range, text, false)
    }

    /// Replaces `range` as part of the undo step the last change made: no step of its own.
    pub(crate) fn amend(&mut self, range: Range<usize>, text: &str) -> bool {
        let merging = std::mem::replace(&mut self.merging, true);
        let changed = self.replace_with(range, text, true);
        self.merging = merging;
        changed
    }

    /// Keeps the batch's metadata spanning the key and its list-number adjustment.
    pub(crate) fn amend_batch(&mut self, range: Range<usize>, text: &str, map: impl Fn(usize) -> usize) {
        let Some((at, removed)) = self.last_edit.take() else { return };
        let start = at.start.min(range.start);
        let end = at.end.max(range.end);
        let suffix = self.text.len() - end;
        let mut before = self.text.get(start..end).unwrap_or_default().to_owned();
        before.replace_range(at.start - start..at.end - start, &removed);
        let mut carets = self.take_carets();
        if let Some(step) = self.undo.last_mut() {
            step.changes.push(Change::new(&self.text, range.clone(), text));
        }
        self.text.replace_range(range, text);
        for caret in &mut carets {
            caret.map(&map);
        }
        self.set_carets(carets);
        self.describe_batch(start, suffix, before);
    }

    pub(crate) fn keep_composing(&mut self, changed: bool) {
        self.merging = changed;
    }

    /// Replaces `range` as part of an IME composition: the steps share one undo entry.
    pub fn compose(&mut self, range: Range<usize>, text: &str) -> bool {
        self.replace_with(range, text, true)
    }

    pub fn delete_selection(&mut self) -> bool {
        let Some(range) = self.selection() else {
            return false;
        };
        self.replace_with(range, "", false)
    }

    pub fn delete_backward(&mut self) -> bool {
        if self.has_selection() {
            return self.delete_selection();
        }
        let start = self.prev_boundary(self.head);
        self.replace_with(start..self.head, "", false)
    }

    pub fn delete_forward(&mut self) -> bool {
        if self.has_selection() {
            return self.delete_selection();
        }
        let end = self.next_boundary(self.head);
        self.replace_with(self.head..end, "", false)
    }

    /// Puts the caret at `offset`, keeping the anchor when `extend` is set.
    pub fn move_to(&mut self, offset: usize, extend: bool) {
        let offset = self.clamp_offset(offset);
        if !extend {
            self.anchor = offset;
        }
        self.head = offset;
        self.merging = false;
    }

    /// Selects `range`, with the caret at its end.
    pub fn select(&mut self, range: Range<usize>) {
        self.collapse();
        let start = self.clamp_offset(range.start);
        let end = self.clamp_offset(range.end).max(start);
        self.anchor = start;
        self.head = end;
        self.merging = false;
    }

    pub fn select_all(&mut self) {
        self.select(0..self.text.len());
    }

    pub fn left(&mut self, extend: bool) {
        match self.selection() {
            Some(range) if !extend => self.move_to(range.start, false),
            _ => self.move_to(self.prev_boundary(self.head), extend),
        }
    }

    pub fn right(&mut self, extend: bool) {
        match self.selection() {
            Some(range) if !extend => self.move_to(range.end, false),
            _ => self.move_to(self.next_boundary(self.head), extend),
        }
    }

    pub fn line_start(&mut self, extend: bool) {
        let start = self.text.get(..self.head).unwrap_or_default().rfind('\n').map_or(0, |index| index + 1);
        self.move_to(start, extend);
    }

    pub fn line_end(&mut self, extend: bool) {
        let rest = self.text.get(self.head..).unwrap_or_default();
        let end = rest.find('\n').map_or(self.text.len(), |index| self.head + index);
        // A `\r\n` break: stop before the `\r`.
        let end = self.text.get(..end).and_then(|line| line.strip_suffix('\r')).map_or(end, |line| line.len());
        self.move_to(end, extend);
    }

    pub fn doc_start(&mut self, extend: bool) {
        self.move_to(0, extend);
    }

    pub fn doc_end(&mut self, extend: bool) {
        self.move_to(self.text.len(), extend);
    }

    /// Moves the caret to the start of the word before it, e.g. for `alt-left`.
    pub fn word_left(&mut self, extend: bool) {
        let mut offset = self.head;
        while offset > 0 {
            let previous = self.prev_boundary(offset);
            if self.is_word_at(previous) {
                break;
            }
            offset = previous;
        }
        while offset > 0 {
            let previous = self.prev_boundary(offset);
            if !self.is_word_at(previous) {
                break;
            }
            offset = previous;
        }
        self.move_to(offset, extend);
    }

    /// Moves the caret past the word at it and the gap after it, e.g. for `alt-right`.
    pub fn word_right(&mut self, extend: bool) {
        let mut offset = self.head;
        while offset < self.text.len() {
            if !self.is_word_at(offset) {
                break;
            }
            offset = self.next_boundary(offset);
        }
        while offset < self.text.len() {
            if self.is_word_at(offset) {
                break;
            }
            offset = self.next_boundary(offset);
        }
        self.move_to(offset, extend);
    }

    /// Selects the word (or the run of non-word characters) at `offset`.
    pub fn select_word_at(&mut self, offset: usize) -> bool {
        let mut start = self.clamp_offset(offset);
        if start == self.text.len() && start > 0 {
            start = self.prev_boundary(start);
        }
        let word = self.is_word_at(start);
        let mut end = self.next_boundary(start);
        while start > 0 {
            let previous = self.prev_boundary(start);
            if self.is_word_at(previous) != word {
                break;
            }
            start = previous;
        }
        while end < self.text.len() {
            if self.is_word_at(end) != word {
                break;
            }
            end = self.next_boundary(end);
        }
        if start == end {
            return false;
        }
        self.anchor = start;
        self.head = end;
        self.merging = false;
        true
    }

    pub fn undo(&mut self) -> bool {
        self.collapse();
        let Some(mut step) = self.undo.pop() else {
            return false;
        };
        self.restore(&mut step, true);
        self.redo.push(step);
        true
    }

    pub fn redo(&mut self) -> bool {
        self.collapse();
        let Some(mut step) = self.redo.pop() else {
            return false;
        };
        self.restore(&mut step, false);
        self.undo.push(step);
        true
    }

    fn restore(&mut self, step: &mut Step, undo: bool) {
        // Compare both versions for the same minimal splice used by the folds.
        let before = self.text.clone();
        if undo {
            for change in step.changes.iter().rev() {
                change.reverse(&mut self.text, 0);
            }
        } else {
            for change in &step.changes {
                change.apply(&mut self.text);
            }
        }
        self.last_splice = crate::fold::Splice::between(&before, &self.text);
        self.last_edit = self.last_splice.as_ref().map(|splice| {
            let (old, inserted) = splice.change();
            (old.start..old.start + inserted, before.get(old.clone()).unwrap_or_default().to_owned())
        });
        self.anchor = self.clamp_offset(std::mem::replace(&mut step.anchor, self.anchor));
        self.head = self.clamp_offset(std::mem::replace(&mut step.head, self.head));
        self.merging = false;
        self.insert_undo = self.insert_undo.map(|_| false);
        self.version += 1;
    }

    /// How many undo steps are recorded.
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

// ASCII uses one byte and one UTF-16 code unit. Only the prefix up to the
// requested offset matters, even when the rest of the text is non-ASCII.
fn ascii_offset(text: &str, offset: usize) -> Option<usize> {
    let offset = offset.min(text.len());
    text.as_bytes().get(..offset)?.is_ascii().then_some(offset)
}

#[cfg(test)]
thread_local! {
    static UTF16_WALKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The byte offset of the UTF-16 offset `offset`, clamped to the text.
///
/// An offset inside a surrogate pair or inside a multi-byte character rounds
/// down to the start of that character.
pub fn utf16_to_byte(text: &str, offset: usize) -> usize {
    if let Some(offset) = ascii_offset(text, offset) {
        return offset;
    }
    #[cfg(test)]
    UTF16_WALKS.set(UTF16_WALKS.get() + 1);
    let mut utf16 = 0;
    for (byte, c) in text.char_indices() {
        if utf16 >= offset {
            return byte;
        }
        utf16 += c.len_utf16();
        if utf16 > offset {
            return byte;
        }
    }
    text.len()
}

/// The UTF-16 offset of the byte offset `byte`, clamped to the text.
pub fn byte_to_utf16(text: &str, byte: usize) -> usize {
    if let Some(offset) = ascii_offset(text, byte) {
        return offset;
    }
    #[cfg(test)]
    UTF16_WALKS.set(UTF16_WALKS.get() + 1);
    let mut utf16 = 0;
    for (start, c) in text.char_indices() {
        if start + c.len_utf8() > byte {
            break;
        }
        utf16 += c.len_utf16();
    }
    utf16
}

#[cfg(test)]
mod tests {
    use super::*;
    use unicode_segmentation::UnicodeSegmentation;

    fn buffer(text: &str) -> Buffer {
        Buffer::new(text.to_string())
    }

    #[test]
    fn empty_selection_and_empty_words_are_not_edits() {
        let mut buffer = Buffer::new(String::new());
        assert!(!buffer.select_word_at(10));
        assert!(!buffer.delete_selection());
        assert!(!buffer.undo());
    }

    #[test]
    fn batch_offsets_inside_a_replacement_follow_its_end() {
        let mut buffer = Buffer::new("abcde".into());
        assert_eq!(buffer.map_batch_offset(2), 2);
        buffer.begin_batch(false);
        buffer.replace_range(1..4, "é");
        assert_eq!(buffer.map_batch_offset(2), 3);
        assert_eq!(buffer.map_batch_offset(5), 4);
        assert_eq!(buffer.map_batch_offset(0), 0);
    }

    #[test]
    fn new_starts_at_the_top_without_selection() {
        let buffer = buffer("hello");
        assert_eq!(buffer.cursor(), 0);
        assert_eq!(buffer.selection(), None);
        assert!(!buffer.has_selection());
        assert_eq!(buffer.version(), 1);
    }

    #[test]
    fn typing_advances_the_caret() {
        let mut buffer = buffer("");
        assert!(buffer.insert("a"));
        assert!(buffer.insert("é"));
        assert_eq!(buffer.text(), "aé");
        assert_eq!(buffer.cursor(), "aé".len());
        assert_eq!(buffer.version(), 3);
        assert!(!buffer.insert(""));
    }

    #[test]
    fn typing_over_a_selection_replaces_it() {
        let mut buffer = buffer("hello world");
        buffer.select(6..11);
        assert!(buffer.insert("there"));
        assert_eq!(buffer.text(), "hello there");
        assert_eq!(buffer.cursor(), 11);
        assert_eq!(buffer.selection(), None);
    }

    #[test]
    fn a_run_of_single_characters_is_one_undo_step() {
        let mut buffer = buffer("");
        for c in ["a", "b", "c"] {
            assert!(buffer.insert(c));
        }
        assert_eq!(buffer.undo_depth(), 1);
        assert!(buffer.undo());
        assert_eq!(buffer.text(), "");
        assert!(!buffer.undo());
        assert!(buffer.redo());
        assert_eq!(buffer.text(), "abc");
    }

    #[test]
    fn a_longer_insert_breaks_the_run() {
        let mut buffer = buffer("");
        assert!(buffer.insert("a"));
        assert!(buffer.insert("b"));
        assert!(buffer.insert(" "));
        assert_eq!(buffer.undo_depth(), 1);
        assert!(buffer.insert("hi"));
        assert_eq!(buffer.undo_depth(), 2);
        assert!(buffer.undo());
        assert_eq!(buffer.text(), "ab ");
    }

    #[test]
    fn a_new_edit_clears_redo() {
        let mut buffer = buffer("");
        assert!(buffer.insert("a"));
        assert!(buffer.insert(" "));
        assert!(buffer.undo());
        assert!(buffer.insert("b"));
        assert!(!buffer.redo());
        assert_eq!(buffer.text(), "b");
    }

    #[test]
    fn undo_is_capped() {
        let mut buffer = buffer("");
        for _ in 0..(MAX_UNDO + 50) {
            buffer.move_to(buffer.text().len(), false);
            assert!(buffer.insert("x"));
        }
        assert_eq!(buffer.undo_depth(), MAX_UNDO);
        while buffer.undo() {}
        assert_eq!(buffer.text().len(), 50);
    }

    #[test]
    fn deleting_takes_whole_graphemes() {
        let mut buffer = buffer("aé😀");
        buffer.doc_end(false);
        assert!(buffer.delete_backward());
        assert_eq!(buffer.text(), "aé");
        assert!(buffer.delete_backward());
        assert_eq!(buffer.text(), "a");
        assert!(buffer.delete_backward());
        assert!(!buffer.delete_backward());
        assert_eq!(buffer.text(), "");
    }

    #[test]
    fn a_crlf_break_is_one_grapheme() {
        let mut buffer = buffer("a\r\nb");
        buffer.move_to(3, false);
        assert!(buffer.delete_backward());
        assert_eq!(buffer.text(), "ab");
        assert_eq!(buffer.cursor(), 1);
    }

    #[test]
    fn delete_forward_removes_the_next_grapheme() {
        let mut buffer = buffer("😀b");
        assert!(buffer.delete_forward());
        assert_eq!(buffer.text(), "b");
        assert!(buffer.delete_forward());
        assert_eq!(buffer.text(), "");
        assert!(!buffer.delete_forward());
    }

    #[test]
    fn deleting_a_selection_keeps_one_undo_step() {
        let mut buffer = buffer("hello");
        buffer.select(1..4);
        assert!(buffer.delete_backward());
        assert_eq!(buffer.text(), "ho");
        assert_eq!(buffer.cursor(), 1);
        assert!(buffer.undo());
        assert_eq!(buffer.text(), "hello");
        assert_eq!(buffer.selection(), Some(1..4));
    }

    #[test]
    fn offsets_are_clamped_to_graphemes() {
        let buffer = buffer("a😀b");
        assert_eq!(buffer.clamp_offset(0), 0);
        assert_eq!(buffer.clamp_offset(2), 1);
        assert_eq!(buffer.clamp_offset(5), 5);
        assert_eq!(buffer.clamp_offset(99), 6);
        assert_eq!(buffer.next_boundary(1), 5);
        assert_eq!(buffer.next_boundary(5), 6);
        assert_eq!(buffer.prev_boundary(5), 1);
        assert_eq!(buffer.prev_boundary(2), 1);
        assert_eq!(buffer.prev_boundary(0), 0);
    }

    #[test]
    fn local_grapheme_boundaries_match_a_full_walk() {
        let prefix = "a".repeat(16_384);
        let text = format!("{prefix}\r\ne\u{301}👩🏽‍💻🇺🇸🇨🇦🇲🇽\u{600}xक्‍ष");
        let mut starts: Vec<_> = text.grapheme_indices(true).map(|(start, _)| start).collect();
        starts.push(text.len());
        let buffer = buffer(&text);
        for offset in prefix.len() - 1..=text.len() + 1 {
            let clamped = offset.min(text.len());
            assert_eq!(buffer.clamp_offset(offset), *starts.iter().rfind(|&&start| start <= clamped).unwrap());
            assert_eq!(
                buffer.next_boundary(offset),
                starts.iter().copied().find(|&start| start > offset).unwrap_or(text.len())
            );
            assert_eq!(buffer.prev_boundary(offset), *starts.iter().rfind(|&&start| start < clamped).unwrap());
        }
    }

    #[test]
    fn line_limits_skip_the_cr_of_a_crlf() {
        let mut buffer = buffer("one\r\ntwo");
        buffer.move_to(1, false);
        buffer.line_end(false);
        assert_eq!(buffer.cursor(), 3);
        buffer.line_end(false);
        assert_eq!(buffer.cursor(), 3);
        buffer.move_to(6, false);
        buffer.line_end(false);
        assert_eq!(buffer.cursor(), 8);
        buffer.line_start(false);
        assert_eq!(buffer.cursor(), 5);
        buffer.move_to(2, false);
        buffer.line_end(false);
        assert_eq!(buffer.cursor(), 3);
    }

    #[test]
    fn document_limits() {
        let mut buffer = buffer("abc");
        buffer.doc_end(false);
        assert_eq!(buffer.cursor(), 3);
        buffer.doc_start(false);
        assert_eq!(buffer.cursor(), 0);
    }

    #[test]
    fn the_end_is_after_the_last_character() {
        // Empty text, text ending in a multi-byte character, text ending in a line break.
        for text in ["", "aé😀", "one\n", "one\r\n", "one\n\n"] {
            let mut buffer = buffer(text);
            buffer.doc_end(false);
            assert_eq!(buffer.cursor(), text.len());
            assert_eq!(buffer.selection(), None);
        }
    }

    #[test]
    fn moving_to_the_end_clears_the_selection_and_is_no_undo_step() {
        let mut buffer = buffer("aé");
        buffer.move_to(0, false);
        assert!(buffer.insert("x"));
        buffer.select_all();
        buffer.doc_end(false);
        assert_eq!(buffer.cursor(), "xaé".len());
        assert_eq!(buffer.selection(), None);
        assert_eq!(buffer.undo_depth(), 1);
        assert!(buffer.undo());
        assert_eq!(buffer.text(), "aé");
    }

    #[test]
    fn moving_without_extend_collapses_the_selection() {
        let mut buffer = buffer("hello world");
        buffer.select(2..7);
        buffer.left(false);
        assert_eq!(buffer.cursor(), 2);
        assert_eq!(buffer.selection(), None);
        buffer.select(2..7);
        buffer.right(false);
        assert_eq!(buffer.cursor(), 7);
        assert_eq!(buffer.selection(), None);
    }

    #[test]
    fn moving_with_extend_grows_the_selection() {
        let mut buffer = buffer("abc");
        buffer.move_to(0, false);
        buffer.right(true);
        buffer.right(true);
        assert_eq!(buffer.selection(), Some(0..2));
        assert_eq!(buffer.cursor(), 2);
    }

    #[test]
    fn word_steps_skip_punctuation() {
        let mut buffer = buffer("foo, bar-baz");
        buffer.move_to(0, false);
        buffer.word_right(false);
        assert_eq!(buffer.cursor(), 5);
        buffer.word_right(false);
        assert_eq!(buffer.cursor(), 9);
        buffer.word_right(false);
        assert_eq!(buffer.cursor(), 12);
        buffer.word_right(false);
        assert_eq!(buffer.cursor(), 12);
        buffer.word_left(false);
        assert_eq!(buffer.cursor(), 9);
        buffer.word_left(false);
        assert_eq!(buffer.cursor(), 5);
        buffer.word_left(false);
        assert_eq!(buffer.cursor(), 0);
    }

    #[test]
    fn selecting_a_word_takes_the_whole_word() {
        let mut buffer = buffer("foo bar");
        assert!(buffer.select_word_at(5));
        assert_eq!(buffer.selection(), Some(4..7));
        assert!(buffer.select_word_at(1));
        assert_eq!(buffer.selection(), Some(0..3));
        assert!(buffer.select_word_at(7));
        assert_eq!(buffer.selection(), Some(4..7));
        buffer.select_word_at(3);
        assert_eq!(buffer.selection(), Some(3..4));
    }

    #[test]
    fn selecting_all_covers_the_text() {
        let mut buffer = buffer("hi");
        buffer.select_all();
        assert_eq!(buffer.selection(), Some(0..2));
        assert_eq!(buffer.cursor(), 2);
    }

    #[test]
    fn set_text_resets_the_history() {
        let mut buffer = buffer("old");
        buffer.insert("!");
        buffer.select_all();
        buffer.set_text("new".to_string());
        assert_eq!(buffer.text(), "new");
        assert_eq!(buffer.cursor(), 0);
        assert_eq!(buffer.selection(), None);
        assert!(!buffer.undo());
        let version = buffer.version();
        buffer.set_text("new".to_string());
        assert_eq!(buffer.version(), version);
    }

    #[test]
    fn replace_range_composes_text() {
        let mut buffer = buffer("hello world");
        assert!(buffer.replace_range(6..11, "there"));
        assert_eq!(buffer.text(), "hello there");
        assert_eq!(buffer.cursor(), 11);
        assert!(!buffer.replace_range(0..0, ""));
        assert!(buffer.undo());
        assert_eq!(buffer.text(), "hello world");
    }

    #[test]
    fn composing_merges_the_steps() {
        let mut buffer = buffer("");
        assert!(buffer.compose(0..0, "k"));
        assert!(buffer.compose(0..1, "か"));
        assert_eq!(buffer.text(), "か");
        assert_eq!(buffer.undo_depth(), 1);
        assert!(buffer.undo());
        assert_eq!(buffer.text(), "");
    }

    #[test]
    fn moving_resets_the_merging() {
        let mut buffer = buffer("");
        assert!(buffer.insert("a"));
        buffer.move_to(1, false);
        assert!(buffer.insert("b"));
        assert_eq!(buffer.undo_depth(), 2);
    }

    #[test]
    fn undo_restores_the_caret() {
        let mut buffer = buffer("abc");
        buffer.move_to(3, false);
        assert!(buffer.insert("d"));
        assert!(buffer.undo());
        assert_eq!(buffer.cursor(), 3);
        assert!(buffer.redo());
        assert_eq!(buffer.text(), "abcd");
        assert_eq!(buffer.cursor(), 4);
    }

    #[test]
    fn history_retains_only_the_replaced_bytes() {
        let note = "x".repeat(32_768);
        let mut buffer = buffer(&note);
        for _ in 0..MAX_UNDO {
            buffer.move_to(1, false);
            assert!(buffer.insert("a"));
        }
        buffer.begin_batch(false);
        assert!(buffer.replace_range(note.len()..note.len(), "b"));
        assert!(buffer.replace_range(0..1, "c"));
        buffer.finish_batch();
        let caret_after_batch = buffer.cursor();
        let edited = buffer.text().to_owned();
        let payload = |steps: &[Step]| {
            steps.iter().flat_map(|step| &step.changes).map(|change| change.old.len() + change.new.len()).sum::<usize>()
        };
        assert_eq!(buffer.undo_depth(), MAX_UNDO);
        assert_eq!(payload(&buffer.undo), MAX_UNDO + 2);
        assert!(buffer.undo());
        assert_eq!(payload(&buffer.redo), 3);
        assert_eq!(buffer.cursor(), 2);
        assert!(buffer.text().starts_with('x'));
        assert!(buffer.redo());
        assert_eq!(buffer.cursor(), caret_after_batch);
        assert_eq!(buffer.text(), edited);
    }

    #[test]
    fn ascii_offsets_do_not_walk_unicode_characters() {
        let ascii = "x".repeat(16_384);
        UTF16_WALKS.set(0);
        assert_eq!(utf16_to_byte(&ascii, 10_000), 10_000);
        assert_eq!(byte_to_utf16(&ascii, usize::MAX), ascii.len());
        let unicode = format!("{ascii}😀");
        assert_eq!(utf16_to_byte(&unicode, ascii.len()), ascii.len());
        assert_eq!(byte_to_utf16(&unicode, ascii.len()), ascii.len());
        assert_eq!(UTF16_WALKS.get(), 0);
        assert_eq!(utf16_to_byte(&unicode, ascii.len() + 1), ascii.len());
        assert_eq!(byte_to_utf16(&unicode, unicode.len()), ascii.len() + 2);
        assert_eq!(UTF16_WALKS.get(), 2);
    }

    #[test]
    fn utf16_round_trips() {
        let text = "a😀é";
        assert_eq!(utf16_to_byte(text, 0), 0);
        assert_eq!(utf16_to_byte(text, 1), 1);
        assert_eq!(utf16_to_byte(text, 3), 5);
        assert_eq!(utf16_to_byte(text, 2), 1);
        assert_eq!(utf16_to_byte(text, 4), 7);
        assert_eq!(utf16_to_byte(text, 99), 7);
        assert_eq!(byte_to_utf16(text, 0), 0);
        assert_eq!(byte_to_utf16(text, 1), 1);
        assert_eq!(byte_to_utf16(text, 5), 3);
        assert_eq!(byte_to_utf16(text, 99), 4);
        for byte in [0, 1, 5, 7] {
            assert_eq!(utf16_to_byte(text, byte_to_utf16(text, byte)), byte);
        }
    }
}
