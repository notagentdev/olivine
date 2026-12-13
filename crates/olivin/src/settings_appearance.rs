//! The settings page "Appearance".

use gpui::{Context, Div, Window, div, prelude::*, px};
use olivin_ui::{Appearance, Hue, ThemeMode, accent, theme, theme_catalog, theme_mode, tooltip};

use super::{FIELD_WIDTH, FieldId, Item, SettingsEvent, SettingsView};
use crate::named;
use crate::settings::{MAX_FONT_SIZE, MIN_FONT_SIZE, accent_name};

impl SettingsView {
    pub(super) fn appearance_items(&self, window: &Window, cx: &mut Context<Self>) -> Vec<Item> {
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
        let theme_buttons = div().w(px(FIELD_WIDTH)).flex().flex_col().children(buttons);
        vec![
            Item::row("theme", "Theme", "Choose how Olivine looks.", theme_buttons),
            Item::row(
                "accent",
                "Accent colour",
                "The colour of buttons, switches and links. \"Default\" is the colour of the theme.",
                self.accent_swatches(cx),
            ),
            Item::row(
                "file-icons",
                "File icons",
                "Show the icons of VS Code before file names",
                self.switch(
                    "settings-file-icons",
                    self.file_icons,
                    |this, _, cx| {
                        this.file_icons = !this.file_icons;
                        cx.emit(SettingsEvent::FileIcons(this.file_icons));
                        cx.notify();
                    },
                    cx,
                ),
            ),
            Item::Heading("Font"),
            Item::row(
                "interface-font",
                "Interface font",
                "The base font of the window.",
                self.field(FieldId::InterfaceFont, window, cx),
            ),
            Item::row(
                "text-font",
                "Text font",
                "The font of note text. Default: the interface font.",
                self.field(FieldId::TextFont, window, cx),
            ),
            Item::row(
                "monospace-font",
                "Monospace font",
                "The font of code and line numbers.",
                self.field(FieldId::MonospaceFont, window, cx),
            ),
            Item::row("font-size", "Font size", "The size of the text of a note, in pixels.", self.font_stepper(cx)),
            Item::row(
                "translucent-window",
                "Translucent window",
                "The ribbon, the sidebars, the header and the status bar let the desktop show through.",
                self.switch(
                    "settings-translucent-window",
                    self.translucent_window,
                    |this, _, cx| {
                        this.translucent_window = !this.translucent_window;
                        cx.emit(SettingsEvent::TranslucentWindow(this.translucent_window));
                        cx.notify();
                    },
                    cx,
                ),
            ),
        ]
    }

    fn accent_swatches(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme(cx);
        let mode = match theme_mode(cx) {
            ThemeMode::System => match colors.appearance {
                Appearance::Dark => ThemeMode::Dark,
                Appearance::Light => ThemeMode::Light,
            },
            mode => mode,
        };
        let default = theme_catalog(cx).get(mode.as_str()).map_or(colors.accent, |theme| theme.accent);
        let picked = accent(cx);
        let swatches = std::iter::once(None).chain(Hue::ALL.map(Some)).map(|hue| {
            let name = accent_name(hue);
            let mut label = name.to_owned();
            if let Some(first) = label.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            named(
                div()
                    .relative()
                    .size(px(20.))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(hue.map_or(default, |hue| colors.hue(hue))),
                format!("settings-accent-{name}"),
            )
            .cursor_pointer()
            .tooltip(tooltip(label))
            .when(picked == hue, |swatch| {
                swatch.child(div().absolute().inset(px(-4.)).rounded_full().border_2().border_color(colors.text))
            })
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(SettingsEvent::Accent(hue))))
        });
        div().flex().gap(px(6.)).children(swatches)
    }

    fn font_stepper(&self, cx: &mut Context<Self>) -> Div {
        let less = self.font_size.saturating_sub(1).max(MIN_FONT_SIZE);
        let more = (self.font_size + 1).min(MAX_FONT_SIZE);
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(self.button(
                "settings-font-size-less",
                "−",
                false,
                move |_, _, cx| cx.emit(SettingsEvent::FontSize(less)),
                cx,
            ))
            .child(named(div(), "settings-font-size-value").child(self.font_size.to_string()))
            .child(self.button(
                "settings-font-size-more",
                "+",
                false,
                move |_, _, cx| cx.emit(SettingsEvent::FontSize(more)),
                cx,
            ))
    }
}
