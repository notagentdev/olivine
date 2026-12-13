//! Hooks of Kanban boards in the workspace (`docs/contracts.md`, "Stage 13", "olivin: the board in a note tab"):
//! the hidden source editor of a board tab, the header button, a new board in a folder. Declared by the orchestrator
//! with stub bodies; the Kanban app worker fills them and keeps the signatures.

use gpui::{AnyElement, Context, Window};
use olivin_core::VaultPath;

use super::{Tab, Workspace};

impl Workspace {
    /// Called after a tab's view is connected: for a board tab, sets `Tab::kanban_source` (undo, indent).
    pub(super) fn prepare_kanban(&mut self, _index: usize, _cx: &mut Context<Self>) {}

    /// The header button "Open as Markdown" / "Open as board" of a note tab whose text is a board (V04).
    pub(super) fn kanban_header_button(&self, _tab: Option<&Tab>, _cx: &mut Context<Self>) -> Option<AnyElement> {
        None
    }

    /// Makes a new board in `folder` (the folder of the active file when `None`) and opens it (V02).
    pub(super) fn create_kanban(&mut self, _folder: Option<VaultPath>, _window: &mut Window, _cx: &mut Context<Self>) {}
}
