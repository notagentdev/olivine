//! The settings page "General".

use gpui::Context;

use super::{Item, SettingsView};
use crate::commands::actions::About;

impl SettingsView {
    pub(super) fn general_items(&self, cx: &mut Context<Self>) -> Vec<Item> {
        vec![Item::row(
            "version",
            "Version",
            concat!("Olivine ", env!("CARGO_PKG_VERSION")),
            self.button(
                "settings-about",
                "About",
                false,
                |this, window, cx| {
                    this.commit_focused(window, cx);
                    window.dispatch_action(Box::new(About), cx);
                },
                cx,
            ),
        )]
    }
}
