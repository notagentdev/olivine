//! The document of an empty tab: three rows that start the commands of the same names.
//! Contract: `docs/contracts.md`, "a new tab".

use gpui::{AnyElement, Context, IntoElement, SharedString, div, prelude::*, px};
use olivin_ui::{FONT_UI_MEDIUM, FONT_UI_SMALLER, RADIUS_S, theme};

use super::Workspace;
use crate::{commands, keys, named, palette::key_chips};

/// The commands the rows stand for, in the order they are shown.
pub(super) const ROWS: [&str; 3] = ["file:new-note", "switcher:open", "workspace:close"];
const ROW_HEIGHT: f32 = 28.;
const ROW_WIDTH: f32 = 260.;
const ROW_GAP: f32 = 16.;

impl Workspace {
    /// The rows of the document: the title of each command and the key it has now.
    pub(crate) fn empty_tab_rows(cx: &gpui::App) -> Vec<(&'static str, &'static str, Option<String>)> {
        let hotkeys = keys::hotkeys(cx);
        ROWS.iter()
            .filter_map(|id| commands::find(id))
            .map(|command| (command.id, command.title, commands::key_of(command, hotkeys)))
            .collect()
    }

    pub(super) fn empty_tab_document(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx).clone();
        let rows = Self::empty_tab_rows(cx).into_iter().enumerate().map(|(position, (id, title, key))| {
            let surface_hover = theme.surface_hover;
            let chips = key.as_deref().into_iter().flat_map(key_chips).map(|chip| {
                div()
                    .bg(theme.control)
                    .rounded(RADIUS_S)
                    .px(px(6.))
                    .py(px(1.))
                    .text_size(FONT_UI_SMALLER)
                    .text_color(theme.text_muted)
                    .child(chip)
            });
            named(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(ROW_HEIGHT))
                    .w(px(ROW_WIDTH))
                    .px(px(8.))
                    .rounded(RADIUS_S)
                    .cursor_pointer()
                    .hover(move |style| style.bg(surface_hover)),
                format!("empty-tab-row-{position}"),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.run_command(id, window, cx)))
            .child(div().text_color(theme.accent).child(SharedString::from(title)))
            .child(div().flex().gap_1().flex_none().children(chips))
        });
        named(
            div().flex().flex_col().items_center().justify_center().gap(px(ROW_GAP)).size_full().bg(theme.background),
            "empty-tab",
        )
        .child(div().text_size(FONT_UI_MEDIUM).text_color(theme.text_muted).child("No file is open"))
        .child(div().flex().flex_col().children(rows))
        .into_any_element()
    }
}
