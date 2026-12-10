//! The settings page "Hotkeys".

use gpui::{App, Context, SharedString, Window, div, prelude::*, px};
use olivin_ui::{FONT_UI_SMALLER, IconName, RADIUS_S, icon_button, theme};

use crate::{commands, named, palette::key_chips};

use super::{FieldId, HotRow, Item, SettingsView};

impl SettingsView {
    /// The commands the filter leaves, by title or by key, with their keys.
    pub(super) fn hot_rows(&self, cx: &App) -> Vec<HotRow> {
        let filter = self.text(FieldId::Filter, cx).trim().to_lowercase();
        let keys: Vec<_> =
            commands::all().iter().map(|command| (command, commands::key_of(command, &self.hotkeys))).collect();
        let same = |a: &str, b: &str| key_chips(a) == key_chips(b);
        keys.iter()
            .filter(|(command, key)| {
                command.title.to_lowercase().contains(&filter)
                    || key.as_deref().is_some_and(|key| key.to_lowercase().contains(&filter))
            })
            .map(|(command, key)| HotRow {
                id: command.id,
                title: command.title,
                clash: key.as_deref().is_some_and(|key| {
                    keys.iter().filter(|(_, other)| other.as_deref().is_some_and(|other| same(key, other))).count() > 1
                }),
                key: key.clone(),
            })
            .collect()
    }

    pub(super) fn hotkey_items(&self, window: &Window, cx: &mut Context<Self>) -> Vec<Item> {
        let theme = theme(cx).clone();
        let mut rows = vec![div().pb(px(8.)).child(self.field(FieldId::Filter, window, cx)).into_any_element()];
        for hot in self.hot_rows(cx) {
            let id = hot.id;
            let chips = match (&hot.key, self.waiting == Some(id)) {
                (_, true) => div().text_color(theme.accent_text).child("Press a key…"),
                (None, _) => div().text_color(theme.text_faint).child("Not set"),
                (Some(key), _) => div().flex().gap_1().children(key_chips(key).into_iter().map(|chip| {
                    div()
                        .bg(theme.control)
                        .rounded(RADIUS_S)
                        .px(px(6.))
                        .py(px(1.))
                        .text_color(if hot.clash { theme.error } else { theme.text_muted })
                        .child(chip)
                })),
            };
            let reset = format!("settings-hotkey-{id}-reset");
            rows.push(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(32.))
                    .child(div().text_color(theme.text).child(hot.title))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                named(div(), format!("settings-hotkey-{id}"))
                                    .px(px(4.))
                                    .py(px(2.))
                                    .rounded(RADIUS_S)
                                    .cursor_pointer()
                                    .text_size(FONT_UI_SMALLER)
                                    .hover(|style| style.bg(theme.surface_hover))
                                    .child(chips)
                                    .on_click(
                                        cx.listener(move |this, _, window, cx| this.wait_for_key(id, window, cx)),
                                    ),
                            )
                            .when(self.hotkeys.contains_key(id), |this| {
                                this.child(
                                    icon_button(SharedString::from(reset.clone()), IconName::Close, cx)
                                        .debug_selector(move || reset.clone())
                                        .size(px(22.))
                                        .on_click(cx.listener(move |this, _, _, cx| this.reset_key(id, cx))),
                                )
                            }),
                    )
                    .into_any_element(),
            );
        }
        vec![Item::Custom(div().children(rows).into_any_element())]
    }
}
