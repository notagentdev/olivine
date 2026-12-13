//! A Kanban board in a note tab (`docs/contracts.md`, "Stage 13: Kanban", "olivin: the board in a note tab").
//! Declared by the orchestrator with stub bodies; the Kanban app worker fills it and keeps the signatures.

use gpui::{AnyElement, App, Context, Div, Entity, IntoElement, Window};
use olivin_core::VaultPath;
use olivin_kanban::codec::{self, Indent};
use olivin_kanban_view::KanbanView;

use super::Workspace;
use crate::commands::Command;

/// The commands `kanban:*` (each with an action of this file's own `gpui::actions!`).
pub(crate) static COMMANDS: &[Command] = &[];

impl Workspace {
    /// The listeners of the actions of [`COMMANDS`] on the root of the workspace.
    pub(super) fn kanban_actions(root: Div, _cx: &Context<Self>) -> Div {
        root
    }

    /// A board view for a note whose text is a board, unless this tab shows it as Markdown (F01).
    pub(super) fn kanban_view_for(
        &mut self,
        _path: &VaultPath,
        _text: &str,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Entity<KanbanView>> {
        None
    }

    /// Subscribes to the board's events (`KanbanEvent`).
    pub(super) fn connect_kanban(&self, _view: &Entity<KanbanView>, _window: &mut Window, _cx: &mut Context<Self>) {}

    /// The global Kanban settings changed or were read (`Settings::kanban`).
    pub(super) fn kanban_settings_changed(&mut self, _cx: &mut Context<Self>) {}

    /// The note changed on disk while its tab showed the board without unsaved edits.
    pub(super) fn reload_kanban(
        &mut self,
        _view: &Entity<KanbanView>,
        _path: &VaultPath,
        _text: &str,
        _cx: &mut Context<Self>,
    ) {
    }
}

/// The text a board tab saves.
pub(super) fn text(view: &Entity<KanbanView>, cx: &App) -> String {
    codec::write(view.read(cx).board(), Indent::Spaces)
}

/// The body of a board tab.
pub(super) fn document(view: &Entity<KanbanView>, _cx: &App) -> AnyElement {
    view.clone().into_any_element()
}
