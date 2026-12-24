//! Mind maps in the view: the keys, the tool, the drop of a branch and the marks of folded branches.
//!
//! The tree and its layout are `olivin_canvas::mindmap`. `lib.rs` calls in at the places named here.

use gpui::{App, Context, Window};
use olivin_canvas::CanvasDoc;
use olivin_core::Vec2;

use crate::{Board, WhiteboardView};

/// What a key asks of the mind map the selected card belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MindKey {
    /// `tab`: a card under this one, ready to be written.
    Child,
    /// `enter`: a card after this one under the same card.
    Sibling,
    Up,
    Down,
    Left,
    Right,
}

/// What the view remembers of mind maps between two events.
#[derive(Default)]
pub(crate) struct State {}

impl WhiteboardView {
    /// A key on the board while no text is written. `false`: not for a mind map, the board goes on.
    pub(crate) fn mind_key(&mut self, _key: MindKey, _window: &mut Window, _cx: &mut Context<Self>) -> bool {
        false
    }

    /// `Child` or `Sibling` while the text of a card is written. `false`: the editor gets the key.
    pub(crate) fn mind_edit_key(&mut self, _key: MindKey, _window: &mut Window, _cx: &mut Context<Self>) -> bool {
        false
    }

    /// A press with the tool "Mind map".
    pub(crate) fn mind_press(&mut self, _world: Vec2, _window: &mut Window, _cx: &mut Context<Self>) {}

    /// A press with the tool "Select", before anything else gets it. `true`: a mark of a branch took it.
    pub(crate) fn mind_mark_press(&mut self, _world: Vec2, _cx: &mut Context<Self>) -> bool {
        false
    }

    /// The text of the card `id` was written. The undo step is made already: what changes here belongs to it.
    pub(crate) fn mind_edited(&mut self, _id: &str, _window: &mut Window, _cx: &mut Context<Self>) {}

    /// The cards `ids` were moved and let go at `world`. The undo step is made already, `before` is the board before
    /// the move. True when this changed the board further.
    pub(crate) fn mind_dropped(&mut self, _ids: &[String], _before: &CanvasDoc, _world: Vec2) -> bool {
        false
    }

    /// Cards were removed; the undo step is made already.
    pub(crate) fn mind_removed(&mut self) {}
}

/// Adds the branches under the cards `ids`: they move and go with them.
pub(crate) fn with_branches(_doc: &CanvasDoc, _ids: &mut Vec<String>) {}

impl Board<'_> {
    /// The marks of the branches, over the cards.
    pub(crate) fn mind_marks(&mut self, _doc: &CanvasDoc, _window: &mut Window, _cx: &mut App) {}
}
