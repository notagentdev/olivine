//! What all Olivine views share: the theme and the icons, the metrics they are
//! laid out by, and the bridge between gpui's pixel types and `olivin_core`'s
//! plain math.

pub mod css;
mod file_icons;
mod icons;
mod scrollbar;
mod theme;

pub use file_icons::{FileIcon, FileIconColor, file_icon, file_icon_element};
pub use icons::{Assets, IconName, icon, icon_button, tooltip};
pub use scrollbar::{ScrollSource, scrollbar};
pub use theme::{
    Appearance, FolderWatch, Hue, MarkdownColours, OPTIONAL_ROLES, SyntaxColours, Theme, ThemeCatalog, ThemeFault,
    ThemeMode, accent, contrast, init, reload_themes, set_accent, set_theme_mode, system_appearance_changed, theme,
    theme_catalog, theme_mode, watch_folder, watch_theme_files,
};

use gpui::{Pixels, Point, point, px};
use olivin_core::Vec2;

/// Small controls, rows, tags.
pub const RADIUS_S: Pixels = px(4.0);
/// Cards, inputs, menus.
pub const RADIUS_M: Pixels = px(8.0);
/// Modals.
pub const RADIUS_L: Pixels = px(12.0);
/// Status bar, badges.
pub const FONT_UI_SMALLER: Pixels = px(12.0);
/// File tree, tabs, panels.
pub const FONT_UI_SMALL: Pixels = px(13.0);
/// Menus, inputs.
pub const FONT_UI_MEDIUM: Pixels = px(15.0);
/// The text of a note.
pub const FONT_TEXT: Pixels = px(16.0);
/// Every icon, square.
pub const ICON_SIZE: Pixels = px(16.0);
/// The line height of the text of a note.
pub const LINE_HEIGHT_TEXT: f32 = 1.5;
/// Rows, results, tooltips.
pub const LINE_HEIGHT_TIGHT: f32 = 1.3;

pub fn to_vec2(point: Point<Pixels>) -> Vec2 {
    Vec2::new(point.x.into(), point.y.into())
}

pub fn to_point(vec: Vec2) -> Point<Pixels> {
    point(px(vec.x), px(vec.y))
}

#[cfg(test)]
mod ui_tests;
