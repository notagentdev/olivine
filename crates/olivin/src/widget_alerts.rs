//! The alerts of widgets: the bell in the window header, its list, and the file that keeps them.
//! Contract: `docs/contracts.md`, "Stage 24", "The alerts". Look: `docs/design.md`, "The bell".

use gpui::{Context, Div, Stateful};
use olivin_core::VaultPath;
use olivin_ui::{IconName, Theme};
use olivin_widgets::Alert;

use super::Workspace;
use crate::chrome_icon_button;

#[derive(Default)]
pub(super) struct Alerts {}

impl Alerts {
    /// Whether the list lies over the content.
    pub(super) fn covers_content(&self) -> bool {
        false
    }
}

impl Workspace {
    /// The bell in the window header, with its count and, while it is open, its list.
    pub(super) fn alerts_button(&self, theme: &Theme, _cx: &mut Context<Self>) -> Stateful<Div> {
        chrome_icon_button("alerts-toggle", IconName::Bell, theme, theme.text_muted, theme.text)
    }

    /// The widget `path` with the state `state` tells the user something. `Err`: a sentence for the widget.
    pub(super) fn widget_alert(
        &mut self,
        _path: &VaultPath,
        _state: &str,
        _alert: &Alert,
        _cx: &mut Context<Self>,
    ) -> Result<(), String> {
        Err("Not built yet".to_owned())
    }

    /// Widgets moved, one entry per file: their alerts go along.
    pub(super) fn widget_alerts_moved(&mut self, _moves: &[(VaultPath, VaultPath)], _cx: &mut Context<Self>) {}

    /// `path` was deleted, a widget or a folder: the alerts of the widgets in it go.
    pub(super) fn widget_alerts_deleted(&mut self, _path: &VaultPath, _cx: &mut Context<Self>) {}
}
