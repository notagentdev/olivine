//! The words and characters of the active note and of its selection, kept with
//! what they were counted for: a frame in which neither changed walks nothing.

use std::ops::Range;

use gpui::EntityId;
use olivin_editor::Editor;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Count {
    words: usize,
    chars: usize,
}

#[cfg(test)]
thread_local! {
    /// How many texts were walked, for the tests.
    pub(super) static WALKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn count(text: &str) -> Count {
    #[cfg(test)]
    WALKS.set(WALKS.get() + 1);
    Count { words: text.split_whitespace().count(), chars: text.chars().count() }
}

/// What was counted: the whole text for one editor and its count of edits, the selection for a range of it.
#[derive(Default)]
pub(super) struct Counts {
    whole: Option<(EntityId, u64, Count)>,
    part: Option<(EntityId, u64, Range<usize>, Count)>,
}

impl Counts {
    /// The entries of the status bar for a note: words, then characters.
    pub(super) fn entries(&mut self, editor_id: EntityId, edits: u64, editor: &Editor) -> [String; 2] {
        let text = editor.text();
        let whole = match &self.whole {
            Some((kept, kept_edits, count)) if *kept == editor_id && *kept_edits == edits => *count,
            _ => {
                let counted = count(text);
                self.whole = Some((editor_id, edits, counted));
                counted
            }
        };
        let selection = editor.selection();
        let part = match &self.part {
            Some((kept, kept_edits, range, count))
                if *kept == editor_id && *kept_edits == edits && *range == selection =>
            {
                Some(*count)
            }
            _ => text.get(selection.clone()).filter(|part| !part.is_empty()).map(|part| {
                let counted = count(part);
                self.part = Some((editor_id, edits, selection, counted));
                counted
            }),
        };
        match part {
            Some(part) => [
                format!("{} of {} words", part.words, whole.words),
                format!("{} of {} characters", part.chars, whole.chars),
            ],
            None => [format!("{} words", whole.words), format!("{} characters", whole.chars)],
        }
    }
}

#[cfg(test)]
#[path = "counts_tests.rs"]
mod tests;
