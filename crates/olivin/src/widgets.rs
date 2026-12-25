//! The widgets of the open vault: one document per file, shared by every tab and note that shows it.
//! Contract: `docs/contracts.md`, "Stage 22", "olivin (the app): the documents".

use gpui::{App, AppContext, Context, Entity, Window};
use olivin_core::VaultPath;
use olivin_web_view::WidgetFrame;

use super::Workspace;

#[derive(Default)]
pub(super) struct Widgets {}

impl Widgets {
    /// Whether a menu or a list of a widget's tab lies over the content.
    pub(super) fn covers_content(&self) -> bool {
        false
    }
}

impl Workspace {
    /// A new frame of the widget `path` with its state `state`, joined to the document: it follows the file, the state
    /// and the theme, and its messages are handled. The caller keeps the entity and places it; dropping it ends it.
    pub(super) fn widget_frame(
        &mut self,
        _path: &VaultPath,
        _state: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<WidgetFrame> {
        cx.new(|cx| WidgetFrame::new(window, cx))
    }

    /// What the widget hit since its last change, the first 20 lines, each once.
    pub(super) fn widget_errors(&self, _path: &VaultPath) -> Vec<String> {
        Vec::new()
    }

    /// A living frame of the widget, the one in the active tab first.
    pub(super) fn widget_frame_of(&self, _path: &VaultPath, _cx: &App) -> Option<Entity<WidgetFrame>> {
        None
    }

    /// Files of the vault changed (`Workspace::changed`): their documents are read again.
    pub(super) fn widgets_changed(&mut self, _paths: &[VaultPath], _cx: &mut Context<Self>) {}

    /// A widget moved from `from` to `to`, or a folder with widgets.
    pub(super) fn widgets_moved(&mut self, _moves: &[(VaultPath, VaultPath)], _cx: &mut Context<Self>) {}

    /// Writes every state that is not on disk yet.
    pub(super) fn flush_widgets(&mut self, _cx: &mut Context<Self>) {}

    /// The frames in shown tabs and shown notes may be seen while nothing covers the content.
    pub(super) fn sync_widget_visibility(&self, _covered: bool, _cx: &mut Context<Self>) {}
}

#[cfg(test)]
#[path = "widgets_tests.rs"]
mod tests;
