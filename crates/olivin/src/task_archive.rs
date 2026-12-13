//! "Tasks: Move done tasks to the archive" (`docs/contracts.md`, "Stage 15", "Tasks: what users ask for", TG1).
//! Declared by the orchestrator with a stub body; the tasks gaps worker fills it and keeps the signature.

use gpui::Context;

use super::Workspace;

impl Workspace {
    /// Moves the done tasks of the active note to the archive target of the settings (`archive_target`).
    pub(super) fn archive_done_tasks(&mut self, _cx: &mut Context<Self>) {}
}
