//! The settings page "Appearance".

use std::cell::RefCell;

use gpui::{App, Context, Div, Window, div, prelude::*, px};
use olivin_ui::{Appearance, Hue, ThemeFault, ThemeMode, accent, theme, theme_catalog, theme_mode, tooltip};

use super::{FIELD_WIDTH, FieldId, Item, SettingsEvent, SettingsView};
use crate::named;
use crate::settings::{MIN_FONT_SIZE, accent_name};
use crate::theme_files;

thread_local! {
    /// The theme row the pointer is over, and the theme that is kept. Two rows
    /// touch, so the leave of the one left can arrive after the enter of the
    /// next: only the row that is still under the pointer takes its preview
    /// away.
    static HOVERED: RefCell<Option<(String, ThemeMode)>> = const { RefCell::new(None) };
}

/// Says the pointer is over the row `key`, and that `kept` comes back when it
/// leaves.
fn hovered_row(key: String, kept: ThemeMode) {
    HOVERED.with(|hovered| *hovered.borrow_mut() = Some((key, kept)));
}

/// Says the pointer left the row `key`: the theme that is kept, when that row
/// was still the one under it.
fn left_row(key: &str) -> Option<ThemeMode> {
    HOVERED.with(|hovered| {
        let mut hovered = hovered.borrow_mut();
        match hovered.as_ref() {
            Some((mine, _)) if mine == key => hovered.take().map(|(_, kept)| kept),
            _ => None,
        }
    })
}

/// Puts the theme that is kept back, for the settings page leaving the screen
/// under the pointer: no row then says the mouse left it.
pub(crate) fn put_back_preview(cx: &mut App) {
    let kept = HOVERED.with(|hovered| hovered.borrow_mut().take().map(|(_, kept)| kept));
    if let Some(kept) = kept {
        olivin_ui::set_theme_mode(kept, cx);
    }
}

impl SettingsView {
    pub(super) fn appearance_items(&self, window: &Window, cx: &mut Context<Self>) -> Vec<Item> {
        let catalog = theme_catalog(cx);
        let modes: Vec<_> = catalog.names().map(|name| catalog.mode(name)).collect();
        let buttons = std::iter::once(ThemeMode::System).chain(modes).map(|mode| {
            let name = mode.as_str();
            let key = format!("settings-theme-{name}");
            let label = if mode == ThemeMode::System { "System" } else { name }.to_owned();
            let chosen = self.theme == mode;
            let picked = mode.clone();
            let kept = self.theme.clone();
            let button = self.button(&key, label, chosen, move |this, _, cx| this.set_theme(picked.clone(), cx), cx);
            // The mouse previews the theme under it, as the arrow keys of the
            // picker do, and leaving puts back the one that is kept.
            let mine = key.clone();
            let entered = mode;
            button.w_full().h(px(36.)).flex().items_center().on_hover(cx.listener(
                move |_this, hovered: &bool, _, cx| {
                    if *hovered {
                        hovered_row(mine.clone(), kept.clone());
                        olivin_ui::set_theme_mode(entered.clone(), cx);
                    } else if let Some(kept) = left_row(&mine) {
                        olivin_ui::set_theme_mode(kept, cx);
                    }
                },
            ))
        });
        let theme_buttons = div().w(px(FIELD_WIDTH)).flex().flex_col().children(buttons);
        let faults = theme_catalog(cx).faults().to_vec();
        let mut items = vec![
            Item::row("theme", "Theme", "Choose how Olivine looks.", theme_buttons),
            Item::Heading("Theme files"),
            Item::row(
                "theme-folder",
                "Themes folder",
                "One JSON file per theme, read again as you save it.",
                div()
                    .flex()
                    .gap_2()
                    .child(self.button(
                        "settings-open-themes-folder",
                        "Open folder",
                        false,
                        |_, _, cx| theme_files::open_themes_folder(cx),
                        cx,
                    ))
                    .child(self.button(
                        "settings-theme-from-this",
                        "New theme from this one",
                        false,
                        |this, _, cx| this.new_theme_from_this(cx),
                        cx,
                    )),
            ),
        ];
        items.extend(theme_file_items(&faults, cx));
        items.extend(self.snippet_items(cx));
        items.extend([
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
        ]);
        items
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

    /// The CSS snippets of the two folders, each with its switch and what
    /// Olivine reads of it, and the folder itself.
    fn snippet_items(&self, cx: &mut Context<Self>) -> Vec<Item> {
        crate::snippets::ensure(cx);
        let colors = theme(cx).clone();
        let rows: Vec<(String, bool, String)> = {
            let snippets = cx.global::<crate::snippets::Snippets>();
            snippets.list().iter().map(|snippet| (snippet.file.clone(), snippet.on, snippet.said(&colors))).collect()
        };
        let mut items = vec![
            Item::Heading("CSS snippets"),
            Item::row(
                "snippets-folder",
                "Snippets folder",
                "One .css file per snippet, read again as you save it. A vault's .obsidian/snippets is read too.",
                div()
                    .flex()
                    .gap_2()
                    .child(self.button(
                        "settings-open-snippets",
                        "Open folder",
                        false,
                        |_, _, cx| crate::snippets::open_folder(cx),
                        cx,
                    ))
                    .child(self.button(
                        "settings-reload-snippets",
                        "Reload",
                        false,
                        |_, _, cx| {
                            crate::snippets::reload(cx);
                            cx.notify();
                        },
                        cx,
                    )),
            ),
        ];
        if rows.is_empty() {
            items.push(Item::Custom(
                named(div(), "settings-snippets-none")
                    .text_size(px(12.))
                    .text_color(colors.text_faint)
                    .child("No .css file in the snippets folder yet.")
                    .into_any_element(),
            ));
        } else {
            let on = rows.iter().filter(|(_, on, _)| *on).count();
            let rules = crate::snippets::note(cx).map_or(0, |note| note.applied());
            items.push(Item::Custom(
                named(div(), "settings-snippets-summary")
                    .text_size(px(12.))
                    .text_color(colors.text_faint)
                    .child(format!("{on} on · {rules} rules apply to a note"))
                    .into_any_element(),
            ));
        }
        for (file, on, said) in rows {
            let name = format!("settings-snippet-{file}");
            let row = named(div(), format!("settings-snippet-row-{file}"))
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .min_h(px(44.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(div().text_size(px(13.)).text_color(colors.text).child(file.clone()))
                        .child(
                            named(div(), format!("settings-snippet-read-{file}"))
                                .text_size(px(11.))
                                .text_color(colors.text_faint)
                                .child(said),
                        ),
                )
                .child(self.switch(
                    &name,
                    on,
                    move |_this, _, cx| {
                        crate::snippets::set_on(cx, &file, !on);
                        cx.notify();
                    },
                    cx,
                ));
            items.push(Item::Custom(row.into_any_element()));
        }
        items
    }

    /// Writes the theme on screen out as a new theme file and switches to it.
    fn new_theme_from_this(&mut self, cx: &mut Context<Self>) {
        let colors = theme(cx).clone();
        let base = match theme_mode(cx) {
            ThemeMode::System => "system".to_owned(),
            mode => mode.as_str().to_owned(),
        };
        match theme_files::new_theme_from(&base, &colors, cx) {
            Ok(name) => self.set_theme(ThemeMode::Named(name), cx),
            // The fault is shown in the list of theme faults, and redraws this page.
            Err(_) => cx.notify(),
        }
    }

    fn font_stepper(&self, cx: &mut Context<Self>) -> Div {
        let less = self.font_size.saturating_sub(1).max(MIN_FONT_SIZE);
        let more = self.font_size.saturating_add(1);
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

/// The items of the page, for the tests of the page: what its rows are, before
/// they are drawn.
#[cfg(test)]
impl SettingsView {
    pub(crate) fn appearance_items_for_test(&self, window: &Window, cx: &mut Context<Self>) -> Vec<Item> {
        self.appearance_items(window, cx)
    }
}

/// What a theme file that does not parse says: its name, its line and the fault.
/// It comes under the one "Theme files" heading, with the folder of the files.
fn theme_file_items(faults: &[ThemeFault], cx: &mut Context<SettingsView>) -> Vec<Item> {
    if faults.is_empty() {
        return Vec::new();
    }
    let colors = theme(cx);
    faults
        .iter()
        .enumerate()
        .map(|(index, fault)| {
            let row = named(div(), format!("settings-theme-fault-{index}"))
                .w_full()
                .text_size(px(12.))
                .text_color(colors.error)
                .child(fault.to_string());
            Item::Custom(row.into_any_element())
        })
        .collect()
}
