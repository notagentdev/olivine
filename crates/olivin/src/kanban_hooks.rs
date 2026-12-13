//! Hooks of Kanban boards in the workspace (`docs/contracts.md`, "Stage 13", "olivin: the board in a note tab"):
//! the hidden source editor of a board tab, the header button, a new board in a folder.

use gpui::{AnyElement, AppContext, Context, Window};
use olivin_editor::Editor;
use olivin_core::VaultPath;

use super::{Tab, TabKind, Workspace};

impl Workspace {
    /// Called after a tab's view is connected: for a board tab, sets `Tab::kanban_source` (undo, indent).
    pub(super) fn prepare_kanban(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(index) else { return };
        if matches!(tab.kind, TabKind::Kanban(_)) && tab.kanban_source.is_none()
            && let Some(base) = &tab.save.base
        {
            tab.kanban_source = Some(cx.new(|cx| Editor::new(base.to_string(), cx)));
        }
    }

    /// The header button "Open as Markdown" / "Open as board" of a note tab whose text is a board (V04).
    pub(super) fn kanban_header_button(&self, _tab: Option<&Tab>, _cx: &mut Context<Self>) -> Option<AnyElement> {
        None
    }

    /// Makes a new board in `folder` (the folder of the active file when `None`) and opens it (V02).
    pub(super) fn create_kanban(&mut self, _folder: Option<VaultPath>, _window: &mut Window, _cx: &mut Context<Self>) {}
}
