//! What all Olivin views share: the theme and the bridge between gpui's
//! pixel types and `olivin_core`'s plain math.

use std::sync::LazyLock;

use gpui::{App, Global, Hsla, Pixels, Point, point, px, rgb};
use olivin_core::Vec2;

/// The colours of the app. Read it with [`theme`]; never hard-code colours
/// in a view.
#[derive(Clone, Debug)]
pub struct Theme {
    /// Behind everything: editor, graph and whiteboard background.
    pub background: Hsla,
    /// Panels and cards that sit on the background.
    pub surface: Hsla,
    pub surface_hover: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub text_muted: Hsla,
    /// Selection, focus and the active item.
    pub accent: Hsla,
    pub graph_node: Hsla,
    pub graph_node_unresolved: Hsla,
    pub graph_node_tag: Hsla,
    pub graph_edge: Hsla,
}

impl Global for Theme {}

impl Theme {
    pub fn dark() -> Self {
        Self {
            background: rgb(0x1e1e1e).into(),
            surface: rgb(0x262626).into(),
            surface_hover: rgb(0x333333).into(),
            border: rgb(0x3a3a3a).into(),
            text: rgb(0xdadada).into(),
            text_muted: rgb(0x8a8a8a).into(),
            accent: rgb(0x8b6cef).into(),
            graph_node: rgb(0xb3b3b3).into(),
            graph_node_unresolved: rgb(0x5c5c5c).into(),
            graph_node_tag: rgb(0x53c08a).into(),
            graph_edge: rgb(0x4a4a4a).into(),
        }
    }
}

static DEFAULT_THEME: LazyLock<Theme> = LazyLock::new(Theme::dark);

/// Installs the theme. Call once at startup.
pub fn init(cx: &mut App) {
    cx.set_global(Theme::dark());
}

/// The current theme; the dark theme if [`init`] was not called.
pub fn theme(cx: &App) -> &Theme {
    cx.try_global::<Theme>().unwrap_or(&DEFAULT_THEME)
}

pub fn to_vec2(point: Point<Pixels>) -> Vec2 {
    Vec2::new(point.x.into(), point.y.into())
}

pub fn to_point(vec: Vec2) -> Point<Pixels> {
    point(px(vec.x), px(vec.y))
}
