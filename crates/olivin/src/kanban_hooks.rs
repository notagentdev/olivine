//! Hooks of Kanban boards in the workspace (`docs/contracts.md`, "Stage 13", "olivin: the board in a note tab"):
//! the hidden source editor of a board tab, the header button, a new board in a folder.

use gpui::{AnyElement, AppContext, Context, IntoElement, StatefulInteractiveElement, Window};
use olivin_core::VaultPath;
use olivin_editor::Editor;
use olivin_kanban::codec;
use olivin_ui::{IconName, theme};

use super::{Tab, TabKind, Workspace};

impl Workspace {
    /// Called after a tab's view is connected: for a board tab, sets `Tab::kanban_source` (undo, indent).
    pub(super) fn prepare_kanban(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(index) else { return };
        let source = if let TabKind::Note(source) = &tab.kind {
            source.clone()
        } else if matches!(tab.kind, TabKind::Kanban(_))
            && tab.kanban_source.is_none()
            && let Some(base) = &tab.save.base
        {
            // A split may have edits newer than the shared disk base.
            let text = tab.path().and_then(|path| self.note_memory(path, cx)).unwrap_or(base).to_owned();
            let source = cx.new(|cx| Editor::new(text, cx));
            // Connect once: switching back and forth keeps this editor and its undo history.
            Self::observe_web_cover(&source, cx);
            cx.observe(&source, |this, view, cx| this.toolbar_changed(view, cx)).detach();
            cx.subscribe_in(&source, window, |this, view, event: &olivin_editor::EditorEvent, window, cx| {
                this.editor_event(view, event, window, cx);
            })
            .detach();
            if let Some(tab) = self.tabs.get_mut(index) {
                tab.kanban_source = Some(source.clone());
            }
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
                let text = text.to_owned();
                this.sync_kanban_copies(&path.clone(), &text, cx);
            }
        })
        .detach();
    }

    /// The header button "Open as Markdown" / "Open as board" of a note tab whose text is a board (V04).
    pub(super) fn kanban_header_button(&self, tab: Option<&Tab>, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tab = tab?;
        let (icon, label) = match &tab.kind {
            TabKind::Kanban(_) => (IconName::Code, "Open as Markdown"),
            TabKind::Note(editor) if codec::is_board(editor.read(cx).text()) => (IconName::Layout, "Open as board"),
            _ => return None,
        };
        let index = self.index_in_group(tab.group, &tab.target)?;
        Some(
            super::ribbon_button("kanban-toggle", icon, label, theme(cx))
                .on_click(cx.listener(move |this, _, window, cx| this.toggle_kanban(index, window, cx)))
                .into_any_element(),
        )
    }

    /// Makes a new board in `folder` (the folder of the active file when `None`) and opens it (V02).
    pub(super) fn create_kanban(&mut self, folder: Option<VaultPath>, window: &mut Window, cx: &mut Context<Self>) {
        let folder = folder
            .or_else(|| self.active.and_then(|i| self.tabs.get(i)).and_then(Tab::path).and_then(VaultPath::parent));
        let code = codec::new_board();
        match self.session.create_numbered(folder.as_ref(), "Untitled Kanban", "md", &code) {
            Ok((path, change)) => {
                self.wrote_file(&path, &code, cx);
                self.changed(change, cx);
                self.open_path(&path, window, cx);
            }
            Err(error) => self.report(format!("Cannot create board: {error}"), cx),
        }
    }
}
