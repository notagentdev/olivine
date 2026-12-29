//! The Olivine app as a library: one module per concern, so each part can be
//! built and tested on its own. `main.rs` only starts it.
//!
//! [`Session`] is the app's brain: an open vault with its files, links and
//! graph, and no window. The views read from it and tell it what happened.

use gpui::prelude::*;
use gpui::{App, Div, Hsla, SharedString, Stateful, div, px};
use olivin_ui::Theme;
use olivin_ui::{IconName, RADIUS_S, icon};

pub(crate) const TRANSLUCENT_ALPHA: f32 = 0.75;

struct FileIcons(bool);
impl gpui::Global for FileIcons {}

fn file_icons(cx: &App) -> bool {
    cx.try_global::<FileIcons>().is_none_or(|setting| setting.0)
}

/// Whether the window being drawn is translucent: `Root::render` sets it for its own window.
struct Translucent(bool);
impl gpui::Global for Translucent {}

fn chrome_color(mut color: Hsla, cx: &App) -> Hsla {
    if cx.try_global::<Translucent>().is_some_and(|state| state.0) {
        color.a = TRANSLUCENT_ALPHA;
    }
    color
}

/// The reader of the system clipboard's HTML, when the host installed one.
struct HtmlPaste(Option<olivin_editor::HtmlSource>);
impl gpui::Global for HtmlPaste {}

/// Installs the reader of the system clipboard's HTML for the process: every
/// note pastes HTML as Markdown while it is there, and none does without it.
pub fn set_html_paste(source: Option<olivin_editor::HtmlSource>, cx: &mut App) {
    cx.set_global(HtmlPaste(source));
}

/// The installed reader, for a note tab that keeps up with the setting.
pub(crate) fn html_paste(cx: &App) -> Option<olivin_editor::HtmlSource> {
    cx.try_global::<HtmlPaste>().and_then(|state| state.0.clone())
}

pub mod commands;
mod extract_index;
pub mod footnotes;
pub mod graph_bar;
pub mod graph_slider;
pub mod keys;
pub mod links;
pub mod live;
pub mod outline;
pub mod palette;
pub mod picker;
pub mod properties;
mod properties_all;
pub mod root;
pub mod search_panel;
pub mod session;
pub mod sidebar;
pub(crate) mod snippets;
pub mod switcher;
pub mod tabs;
pub mod tags;
pub(crate) mod theme_files;
pub(crate) mod theme_picker;
mod title_bar;
#[cfg(test)]
mod title_bar_tests;
pub mod tree;
pub mod tree_sort;
#[cfg(test)]
mod tree_sort_tests;
mod window_placement;
pub mod workspace;

pub(crate) mod embeds;
pub(crate) mod graph_groups;
pub(crate) mod history;
mod large_picture;
mod modal;
pub(crate) mod settings;
pub(crate) mod settings_view;
mod suggest;
mod video;
mod wav_player;
pub(crate) mod web_adblock;
pub(crate) mod web_history;

pub use session::{Change, FileMatch, Renamed, Session, SessionError};
pub use tree::{Row, Tree};

/// Binds every key of the app: the workspace's, the quick switcher's and the
/// search panel's. Called once, by `main.rs` and by the tests.
pub fn init(cx: &mut App) {
    keys::init(cx);
    switcher::init(cx);
    search_panel::init(cx);
    settings_view::init(cx);
    properties::init(cx);
    workspace::inline_title::init(cx);
    workspace::recovery::init(cx);
    web_history::init(cx);
    web_adblock::init(cx);
}

#[cfg(test)]
mod board_tests;
#[cfg(test)]
mod bookmarks_tests;
#[cfg(test)]
mod commands_tests;
#[cfg(test)]
mod composer_tests;
#[cfg(test)]
mod dock_note_tests;
#[cfg(test)]
mod empty_tab_tests;
#[cfg(test)]
mod file_actions_tests;
#[cfg(test)]
mod file_view_tests;
#[cfg(test)]
mod flows_tests;
#[cfg(test)]
mod folds_tests;
#[cfg(test)]
mod footnotes_tests;
#[cfg(test)]
mod graph_controls_tests;
#[cfg(test)]
mod groups_tests;
#[cfg(test)]
mod layouts_tests;
#[cfg(test)]
mod move_tests;
#[cfg(test)]
mod note_menu_tests;
#[cfg(test)]
mod outline_tests;
#[cfg(test)]
mod panel_drag_tests;
#[cfg(test)]
mod pins_tests;
#[cfg(test)]
mod preview_tests;
#[cfg(test)]
mod properties_all_tests;
#[cfg(test)]
mod properties_tests;
#[cfg(test)]
mod property_rename_tests;
#[cfg(test)]
mod rebuild_tests;
#[cfg(test)]
mod recovery_tests;
#[cfg(test)]
mod same_note_tests;
#[cfg(test)]
mod settings_view_tests;
#[cfg(test)]
mod slides_tests;
#[cfg(test)]
mod suggest_tests;
#[cfg(test)]
mod tab_drag_tests;
#[cfg(test)]
mod tab_size_tests;
#[cfg(test)]
mod table_widths_tests;
#[cfg(test)]
mod tags_tests;
#[cfg(test)]
mod ui_tests;
#[cfg(test)]
mod unlinked_tests;
#[cfg(test)]
mod web_pictures_tests;

/// An element with the id gpui tracks, and, where gpui was built with
/// `test-support`, the selector a headless test finds it by (a no-op otherwise).
pub(crate) fn named(element: Div, key: impl Into<String>) -> Stateful<Div> {
    let id = key.into();
    let selector = id.clone();
    element.id(SharedString::from(id)).debug_selector(move || selector)
}

pub(crate) const CHROME_BUTTON_SIZE: f32 = 26.;

/// An icon button of the window frame: no background until it is hovered, and
/// an icon that lifts from `color` to `hover`.
pub(crate) fn chrome_icon_button(
    id: impl Into<String>,
    name: IconName,
    theme: &Theme,
    color: Hsla,
    hover: Hsla,
) -> Stateful<Div> {
    let surface_hover = theme.surface_hover;
    named(
        div()
            .group("icon-button")
            .flex()
            .items_center()
            .justify_center()
            .flex_none()
            .size(px(CHROME_BUTTON_SIZE))
            .rounded(RADIUS_S)
            .hover(move |style| style.bg(surface_hover)),
        id,
    )
    .child(icon(name).text_color(color).group_hover("icon-button", move |style| style.text_color(hover)))
}
