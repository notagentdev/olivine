//! The settings page "Interface".

use gpui::Context;

use super::{Item, SettingsView};

impl SettingsView {
    pub(super) fn interface_items(&self, cx: &mut Context<Self>) -> Vec<Item> {
        vec![
            Item::row(
                "tab-header",
                "Show tab title bar",
                "Show the header at the top of every tab.",
                self.switch("settings-tab-header", self.tab_header, |this, _, cx| this.toggle_tab_header(cx), cx),
            ),
            Item::row(
                "ribbon",
                "Show ribbon",
                "Show the strip of buttons at the left edge of the window.",
                self.switch("settings-ribbon", self.ribbon, |this, _, cx| this.toggle_ribbon(cx), cx),
            ),
        ]
    }
}
