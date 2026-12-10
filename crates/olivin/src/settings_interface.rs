//! The settings page "Interface".

use gpui::Context;

use crate::settings::RIBBON_BUTTONS;

use super::{Item, SettingsEvent, SettingsView};

impl SettingsView {
    #[cfg(test)]
    pub(crate) fn interface_rows_for_test(&self, cx: &mut Context<Self>) -> Vec<&'static str> {
        self.interface_items(cx)
            .into_iter()
            .filter_map(|item| match item {
                Item::Row { key, .. } => Some(key),
                _ => None,
            })
            .collect()
    }

    pub(super) fn interface_items(&self, cx: &mut Context<Self>) -> Vec<Item> {
        let mut items = vec![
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
        ];
        if self.ribbon {
            items.push(Item::Heading("Ribbon buttons"));
            items.extend(RIBBON_BUTTONS.map(|(name, key, title)| {
                let shown = !self.ribbon_hidden.contains(name);
                Item::row(
                    key,
                    title,
                    "",
                    self.switch(
                        &format!("settings-{key}"),
                        shown,
                        move |this, _, cx| {
                            let shown = this.ribbon_hidden.remove(name);
                            if !shown {
                                this.ribbon_hidden.insert(name);
                            }
                            cx.emit(SettingsEvent::RibbonButton { name, shown });
                            cx.notify();
                        },
                        cx,
                    ),
                )
            }));
        }
        items
    }
}
