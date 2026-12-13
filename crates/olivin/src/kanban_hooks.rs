//! Hooks of Kanban boards in the workspace (`docs/contracts.md`, "Stage 13", "olivin: the board in a note tab"):
//! the hidden source editor of a board tab, the header button, a new board in a folder.

use gpui::{AnyElement, AppContext, Context, Window};
use olivin_core::VaultPath;
use olivin_editor::Editor;

use super::{Tab, TabKind, Workspace};

impl Workspace {
    /// Called after a tab's view is connected: for a board tab, sets `Tab::kanban_source` (undo, indent).
    pub(super) fn prepare_kanban(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(index) else { return };
        let source = if let TabKind::Note(source) = &tab.kind {
            source.clone()
        } else if matches!(tab.kind, TabKind::Kanban(_))
            && tab.kanban_source.is_none()
            && let Some(base) = &tab.save.base
        {
            let source = cx.new(|cx| Editor::new(base.to_string(), cx));
            // Connect once: switching back and forth keeps this editor and its undo history.
            Self::observe_web_cover(&source, cx);
            cx.observe(&source, |this, view, cx| this.toolbar_changed(view, cx)).detach();
            cx.subscribe_in(&source, window, |this, view, event: &olivin_editor::EditorEvent, window, cx| {
                this.editor_event(view, event, window, cx);
            })
            .detach();
            tab.kanban_source = Some(source.clone());
            source
        } else {
            return;
        };
        // Observe rather than subscribe: disk reloads use set_text, which emits no Changed event.
        cx.observe(&source, |this, source, cx| {
            let Some(path) = this
                .tabs
                .iter()
                .find(|tab| matches!(&tab.kind, TabKind::Note(view) if view == &source))
                .and_then(Tab::path)
            else {
                return;
            };
            let text = source.read(cx).text();
            if this.tabs.iter().any(|tab| {
                tab.path() == Some(path) && tab.kanban_source.as_ref().is_some_and(|peer| peer.read(cx).text() != text)
            }) {
                this.sync_kanban_copies(&path.clone(), &text.to_owned(), cx);
            }
        })
        .detach();
    }

    /// The header button "Open as Markdown" / "Open as board" of a note tab whose text is a board (V04).
    pub(super) fn kanban_header_button(&self, _tab: Option<&Tab>, _cx: &mut Context<Self>) -> Option<AnyElement> {
        None
    }

    /// Makes a new board in `folder` (the folder of the active file when `None`) and opens it (V02).
    pub(super) fn create_kanban(&mut self, _folder: Option<VaultPath>, _window: &mut Window, _cx: &mut Context<Self>) {}
}
