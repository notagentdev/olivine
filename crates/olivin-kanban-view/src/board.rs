//! The board and list layouts (`docs/contracts.md`, "Stage 13: Kanban", "olivin-kanban-view", `board.rs`).

use gpui::{AnyElement, Context, IntoElement, Window, div};

use crate::KanbanView;

/// The state of the board and list layouts. Declared by the orchestrator; the board worker fills it.
#[derive(Default)]
pub struct State {}

/// The whole view: header, then the board, list or table layout. Declared by the orchestrator; the board worker
/// fills it.
pub fn render(_view: &mut KanbanView, _window: &mut Window, _cx: &mut Context<KanbanView>) -> AnyElement {
    div().into_any_element()
}
