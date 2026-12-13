//! The settings page "Kanban" (`docs/contracts.md`, "Stage 13", global Kanban settings). Declared by the
//! orchestrator; the Kanban app worker fills it.

use gpui::{Context, Window};

use super::{Item, SettingsView};
use crate::settings::Features;

/// The state of the page (text fields, open editors). Declared by the orchestrator; the worker fills it.
pub(super) struct Page {}

impl Page {
    pub(super) fn new(_features: &Features, _window: &mut Window, _cx: &mut Context<SettingsView>) -> Self {
        Self {}
    }

    fn items(&self, _window: &Window, _cx: &mut Context<SettingsView>) -> Vec<Item> {
        Vec::new()
    }
}

impl SettingsView {
    pub(super) fn kanban_items(&self, window: &Window, cx: &mut Context<Self>) -> Vec<Item> {
        self.kanban_page.items(window, cx)
    }
}
