//! The settings page "Appearance".

use gpui::{Context, div, prelude::*, px};
use olivin_ui::{ThemeMode, theme_catalog};

use super::{FIELD_WIDTH, Item, SettingsView};

impl SettingsView {
    pub(super) fn appearance_items(&self, cx: &mut Context<Self>) -> Vec<Item> {
        let catalog = theme_catalog(cx);
        let modes: Vec<_> = catalog.names().map(|name| catalog.mode(name)).collect();
        let buttons = std::iter::once(ThemeMode::System).chain(modes).map(|mode| {
            let name = mode.as_str();
            let key = format!("settings-theme-{name}");
            let label = if mode == ThemeMode::System { "System" } else { name }.to_owned();
            self.button(&key, label, self.theme == mode, move |this, _, cx| this.set_theme(mode.clone(), cx), cx)
                .w_full()
                .h(px(36.))
                .flex()
                .items_center()
        });
        vec![Item::row(
            "theme",
            "Theme",
            "Choose how Olivine looks.",
            div().w(px(FIELD_WIDTH)).flex().flex_col().children(buttons),
        )]
    }
}
