//! A suffix the editor offers at the caret, drawn muted, taken with Tab.
//!
//! The editor asks nothing and knows nobody: the host decides that a suggestion
//! exists and says so with [`Editor::set_completion`], at the caret it belongs
//! to. Until Tab takes it the text, the save state and the undo history are
//! untouched, so a suggestion that is never taken changes nothing.
//!
//! What this does not do:
//!
//! - The suffix is drawn over the text that follows the caret, not pushed into
//!   it: no character moves and nothing wraps again.
//! - Only the first line of a suffix that holds a line break is drawn.
//! - A heading's suffix is drawn in the body size, not in the heading's.
//! - Nothing here asks a provider, waits, retries or times out, and there is no
//!   setting for it: the host owns the request and can withdraw it with
//!   [`Editor::clear_completion`]. An edit, a moved caret, Escape and Tab each
//!   drop the suggestion that was shown.

use gpui::{Context, SharedString};

use crate::{Editor, reading};

/// A suffix offered at a caret, as the text that would come after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completion {
    /// The byte offset in the text the suffix starts at: where the caret is.
    pub at: usize,
    /// The text that would be inserted there.
    pub text: SharedString,
}

impl Editor {
    /// Whether the editor can show a completion at all: one caret, no selection,
    /// text that can be edited, and no Vim command line.
    fn shows_completion(&self) -> bool {
        !reading::on(self.mode) && !self.vim_command_mode() && !self.buffer.multiple() && !self.buffer.has_selection()
    }

    /// Offers `text` as the suffix at byte offset `at`, drawn muted at the caret.
    ///
    /// Does nothing when the editor cannot show one, when `text` is empty or only
    /// blank, or when `at` is not where the caret is: an answer for another caret
    /// is stale, and it must not cover a caret the user moved meanwhile.
    pub fn set_completion(&mut self, at: usize, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let text = text.into();
        if !self.shows_completion() || text.trim().is_empty() || at != self.buffer.cursor() {
            return;
        }
        if self.completion.as_ref().is_some_and(|completion| completion.at == at && completion.text == text) {
            return;
        }
        self.completion = Some(Completion { at, text });
        cx.notify();
    }

    /// The suffix drawn at the caret, if the host offered one.
    pub fn completion(&self) -> Option<&Completion> {
        self.completion.as_ref()
    }

    /// Withdraws the suggestion, e.g. because the answer came too late.
    pub fn clear_completion(&mut self, cx: &mut Context<Self>) {
        if self.completion.take().is_some() {
            cx.notify();
        }
    }

    /// Drops the suggestion without asking for a frame: whoever calls this draws
    /// one anyway (an edit, a move, a new text, another mode).
    pub(crate) fn release_completion(&mut self) {
        self.completion = None;
    }

    /// Takes the suffix with Tab: one undo step, an edit like any other.
    pub(crate) fn take_completion(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(completion) = self.completion.take() else { return false };
        if !self.shows_completion() || completion.at != self.buffer.cursor() {
            cx.notify();
            return false;
        }
        let changed = self.buffer.replace_range(completion.at..completion.at, completion.text.as_str());
        self.after_key(changed, cx);
        true
    }

    /// Gives the suffix up with Escape. Answers whether there was one, so Escape
    /// falls through to the other things it does when there was not.
    pub(crate) fn dismiss_completion(&mut self, cx: &mut Context<Self>) -> bool {
        if self.completion.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }
}
