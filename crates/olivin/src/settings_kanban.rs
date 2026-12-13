//! The settings page "Kanban" (`docs/contracts.md`, "Stage 13", global Kanban settings). Declared by the
//! orchestrator; the Kanban app worker fills it.

use gpui::{Context, Window};

use super::{Item, SettingsView};

impl SettingsView {
    pub(super) fn kanban_items(&self, _window: &Window, _cx: &mut Context<Self>) -> Vec<Item> {
        Vec::new()
    }
}
