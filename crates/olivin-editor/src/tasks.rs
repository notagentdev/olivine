//! Tasks in the editor (`docs/contracts.md`, "Stage 15: tasks", "olivin-editor: task statuses and suggestions"):
//! the status menu of a task checkbox and the suggestions of task fields. Declared by the orchestrator with stub
//! bodies; the editor worker fills it and keeps the signatures.

use gpui::Context;

use crate::Editor;

impl Editor {
    /// The statuses a task checkbox offers on right click: symbol and name, in order. Empty: no menu.
    pub fn set_task_statuses(&mut self, _statuses: Vec<(char, String)>, _cx: &mut Context<Self>) {}

    /// Whether typing in a task line asks the host for field suggestions (`SuggestKind::Task`).
    pub fn set_task_suggestions(&mut self, _on: bool, _cx: &mut Context<Self>) {}
}
