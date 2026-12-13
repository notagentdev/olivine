//! The board settings (`docs/contracts.md`, "Stage 13: Kanban", "olivin-kanban-view", `preferences.rs`).

use gpui::{Context, IntoElement, Render, Window, div};

use crate::KanbanView;

/// Shows the board settings dialog over the view. Declared by the orchestrator; the preferences worker fills it.
pub fn open(_view: &mut KanbanView, _window: &mut Window, _cx: &mut Context<KanbanView>) {}

/// The board settings form, also used by the app for its global Kanban page. Declared by the orchestrator; the
/// preferences worker fills it.
pub struct PreferencesForm {}

impl Render for PreferencesForm {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
