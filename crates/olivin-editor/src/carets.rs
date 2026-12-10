//! Carets in placement order, with the main caret last.

use std::ops::Range;

use crate::{Editor, buffer::Buffer};

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Caret {
    pub anchor: usize,
    pub head: usize,
    pub column: Option<f32>,
}

impl Caret {
    pub fn new(anchor: usize, head: usize) -> Self {
        Self { anchor, head, column: None }
    }

    pub fn range(self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    pub fn map(&mut self, map: impl Fn(usize) -> usize) {
        self.anchor = map(self.anchor);
        self.head = map(self.head);
    }
}

pub(crate) fn merge(carets: Vec<Caret>) -> Vec<Caret> {
    let mut sorted: Vec<_> = carets.into_iter().enumerate().collect();
    sorted.sort_unstable_by_key(|(_, caret)| caret.range().start);
    let mut merged: Vec<(usize, Caret)> = Vec::with_capacity(sorted.len());
    for (order, caret) in sorted {
        let range = caret.range();
        if let Some((previous, kept)) = merged.last_mut()
            && range.start <= kept.range().end
        {
            let start = kept.range().start;
            let end = range.end.max(kept.range().end);
            if order > *previous {
                *previous = order;
                *kept = caret;
            }
            (kept.anchor, kept.head) = if kept.anchor <= kept.head { (start, end) } else { (end, start) };
        } else {
            merged.push((order, caret));
        }
    }
    merged.sort_unstable_by_key(|(order, _)| *order);
    merged.into_iter().map(|(_, caret)| caret).collect()
}

impl Editor {
    /// A right-to-left pass lets each caret use the ordinary editing paths.
    /// A replacement can reach across another caret (e.g. deleting a word).
    pub(crate) fn at_carets(&mut self, action: impl FnMut(&mut Self, usize, bool) -> bool) -> bool {
        self.caret_pass(false, action)
    }

    pub(crate) fn caret_pass(
        &mut self,
        merge_undo: bool,
        mut action: impl FnMut(&mut Self, usize, bool) -> bool,
    ) -> bool {
        if !self.buffer.multiple() {
            return action(self, 0, true);
        }
        let mut carets = self.buffer.take_carets();
        let count = carets.len();
        let mut order: Vec<_> = (0..count).collect();
        order.sort_unstable_by_key(|index| carets.get(*index).map(|caret| caret.range().start));
        self.buffer.begin_batch(merge_undo);
        let mut changed = false;
        for (rank, index) in order.into_iter().enumerate().rev() {
            let Some(caret) = carets.get(index).copied() else { continue };
            self.buffer.activate(caret);
            changed |= action(self, rank, index + 1 == count);
            for (slot, other) in carets.iter_mut().enumerate() {
                if slot == index {
                    *other = self.buffer.active();
                } else {
                    other.map(|offset| self.buffer.map_batch_offset(offset));
                }
            }
            self.buffer.clear_batch_steps();
        }
        self.buffer.finish_batch();
        self.buffer.set_carets(carets);
        changed
    }

    pub(crate) fn move_carets(&mut self, move_one: impl Fn(&mut Buffer), cx: &mut gpui::Context<Self>) {
        if !self.buffer.multiple() {
            let from = self.buffer.cursor();
            self.navigate(&move_one);
            self.moved(from, cx);
            return;
        }
        self.at_carets(|editor, _, _| {
            let from = editor.buffer.cursor();
            editor.navigate(&move_one);
            editor.clamped(from);
            false
        });
        self.after_move(cx);
    }

    fn navigate(&mut self, move_one: &impl Fn(&mut Buffer)) {
        move_one(&mut self.buffer);
        let target = self.buffer.cursor();
        let visible = self.layout.borrow().fold.visible_offset(target);
        if visible != target {
            self.buffer.move_to(visible, self.buffer.has_selection());
        }
    }
}
