//! The settings pages "Tasks" and "Task notes" (`docs/contracts.md`, "Stage 15"). Declared by the orchestrator; the
//! tasks app worker fills them.

use gpui::{Context, Window};

use super::{Item, SettingsView};

impl SettingsView {
    pub(super) fn tasks_items(&self, _window: &Window, _cx: &mut Context<Self>) -> Vec<Item> {
        Vec::new()
    }

    pub(super) fn task_notes_items(&self, _window: &Window, _cx: &mut Context<Self>) -> Vec<Item> {
        Vec::new()
    }
}
