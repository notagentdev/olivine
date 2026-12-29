//! "Select next occurrence": the next place of the main selection's text becomes one more
//! selection, so typing, deleting and formatting reach every place at once.
//!
//! The first press, with no selection, takes the word under the caret. Every later press keeps
//! the selections that are there and adds one: the next exact match after the main selection,
//! searching to the end of the note and then once from its start. Places already selected are
//! skipped, so a press can add no selection but never a duplicate. Matches must start and end
//! on grapheme boundaries, so a selection cannot split a combining sequence or emoji.

use std::ops::Range;

use gpui::{Context, Window};

use crate::buffer::is_word;
use crate::carets::Caret;
use crate::{Editor, SelectNextOccurrence, reading};

impl Editor {
    /// Adds the next occurrence of the main selection as one more selection, keeping the ones
    /// that are there. With no selection the word under the caret is selected instead. Wraps
    /// once, and does nothing when no unselected occurrence is left. Emits nothing.
    pub fn select_next_occurrence(&mut self, cx: &mut Context<Self>) {
        if self.is_input() || reading::on(self.mode) || self.vim_command_mode() {
            return;
        }
        if self.buffer.selection().is_none() {
            let Some(start) = self.word_start() else {
                return;
            };
            if !self.buffer.select_word_at(start) {
                return;
            }
            self.after_move(cx);
            return;
        }
        let Some(next) = self.next_occurrence() else {
            return;
        };
        let mut carets: Vec<Caret> =
            self.buffer.selections().into_iter().map(|range| Caret::new(range.start, range.end)).collect();
        // Last, so the new selection is the main one.
        carets.push(Caret::new(next.start, next.end));
        self.buffer.set_carets(carets);
        self.after_move(cx);
    }

    pub(crate) fn select_next_occurrence_key(
        &mut self,
        _: &SelectNextOccurrence,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_next_occurrence(cx);
        self.paint_brush(cx);
    }

    /// Where the word under the caret starts: the caret is inside a word, or right after one,
    /// whose last character then counts. `None` when the caret touches no word.
    fn word_start(&self) -> Option<usize> {
        let text = self.buffer.text();
        let at = self.buffer.cursor();
        if word_at(text, at) {
            return Some(at);
        }
        // The character before the caret, which is a whole character because offsets are.
        let (start, previous) = text.get(..at)?.char_indices().next_back()?;
        is_word(previous).then_some(start)
    }

    /// The first exact match of the main selection that no selection covers, from the end of the
    /// main selection, wrapping once at the end of the note.
    fn next_occurrence(&self) -> Option<Range<usize>> {
        let text = self.buffer.text();
        let main = self.buffer.selection()?;
        let pattern = text.get(main.clone())?;
        if pattern.is_empty() {
            return None;
        }
        let selected = self.buffer.selections();
        let mut at = main.end;
        let mut wrapped = false;
        loop {
            let found = text.get(at..).and_then(|rest| rest.find(pattern));
            let Some(found) = found else {
                if wrapped {
                    return None;
                }
                wrapped = true;
                at = 0;
                continue;
            };
            let start = at + found;
            let range = start..start + pattern.len();
            if self.buffer.clamp_offset(range.start) == range.start
                && self.buffer.clamp_offset(range.end) == range.end
                && !selected.iter().any(|taken| overlaps(taken, &range))
            {
                return Some(range);
            }
            at = start + text.get(start..)?.chars().next()?.len_utf8();
        }
    }
}

fn word_at(text: &str, offset: usize) -> bool {
    text.get(offset..).and_then(|rest| rest.chars().next()).is_some_and(is_word)
}

fn overlaps(taken: &Range<usize>, range: &Range<usize>) -> bool {
    taken.start < range.end && range.start < taken.end
}
