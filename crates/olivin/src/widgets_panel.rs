//! The panel "Widgets": the library of the vault, and what is done with a widget: new, open, insert, duplicate, delete.
//! Contract: `docs/contracts.md`, "Stage 22", "olivin (the app): the library". Look: `docs/design.md`, "Widgets".

use gpui::{AnyElement, Context, Div, Window, div, prelude::*};
use olivin_core::VaultPath;

use super::Workspace;
use crate::commands::actions;

#[derive(Default)]
pub(super) struct Library {}

impl Library {
    /// Whether a menu of the panel lies over the content.
    pub(super) fn covers_content(&self) -> bool {
        false
    }
}

impl Workspace {
    /// The widgets of the vault, by name.
    pub(super) fn widget_files(&self) -> Vec<VaultPath> {
        self.session
            .entries()
            .iter()
            .filter(|entry| !entry.is_dir && olivin_widgets::is_widget(&entry.path))
            .map(|entry| entry.path.clone())
            .collect()
    }

    pub(super) fn widgets_panel(&self, _cx: &mut Context<Self>) -> AnyElement {
        div().into_any_element()
    }

    /// `widget:new`.
    pub(super) fn new_widget(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}

    /// Puts `![[Name.widget]]` at the caret of the note in the active tab.
    pub(super) fn insert_widget(&mut self, _path: &VaultPath, _window: &mut Window, _cx: &mut Context<Self>) {}

    /// Makes a copy with an empty state and opens it.
    pub(super) fn duplicate_widget(&mut self, _path: &VaultPath, _window: &mut Window, _cx: &mut Context<Self>) {}

    pub(super) fn widget_actions(root: Div, cx: &Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &actions::NewWidget, window, cx| this.new_widget(window, cx))).on_action(
            cx.listener(|this, _: &actions::ShowWidgets, window, cx| {
                this.show_panel(super::panels::PanelKind::Widgets, window, cx);
            }),
        )
    }
}
