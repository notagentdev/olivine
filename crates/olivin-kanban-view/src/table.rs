//! The table layout (`docs/contracts.md`, "Stage 13: Kanban", "olivin-kanban-view", `table.rs`).

use gpui::{AnyElement, Context, IntoElement, Window, div};

use crate::KanbanView;

/// The table layout of the board. Declared by the orchestrator; the table worker fills it.
pub fn render(_view: &mut KanbanView, _window: &mut Window, _cx: &mut Context<KanbanView>) -> AnyElement {
    div().into_any_element()
}
