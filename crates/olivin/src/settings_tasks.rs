//! The settings pages "Tasks" and "Task notes" (`docs/contracts.md`, "Stage 15"). Declared by the orchestrator; the
//! tasks app worker fills them.

use gpui::{Context, Window};

use super::{Item, SettingsView};
use crate::settings::Features;

/// The state of the page (text fields, open editors). Declared by the orchestrator; the worker fills it.
pub(super) struct Page {}

impl Page {
    pub(super) fn new(_features: &Features, _window: &mut Window, _cx: &mut Context<SettingsView>) -> Self {
        Self {}
    }

    fn items(&self, _notes: bool, _window: &Window, _cx: &mut Context<SettingsView>) -> Vec<Item> {
        Vec::new()
    }
}

impl SettingsView {
    pub(super) fn tasks_items(&self, window: &Window, cx: &mut Context<Self>) -> Vec<Item> {
        self.tasks_page.items(false, window, cx)
    }

    pub(super) fn task_notes_items(&self, window: &Window, cx: &mut Context<Self>) -> Vec<Item> {
        self.tasks_page.items(true, window, cx)
    }
}
