//! The Olivin app as a library: one module per concern, so each part can be
//! built and tested on its own. `main.rs` only starts it.
//!
//! [`Session`] is the app's brain: an open vault with its files, links and
//! graph, and no window. The views read from it and tell it what happened.

use gpui::prelude::*;
use gpui::{Div, SharedString, Stateful};

pub mod graph_bar;
pub mod keys;
pub mod links;
pub mod live;
pub mod picker;
pub mod root;
pub mod search_panel;
pub mod session;
pub mod sidebar;
pub mod switcher;
pub mod tabs;
pub mod tree;
pub mod workspace;

pub use keys::init;
pub use session::{Change, FileMatch, Renamed, Session, SessionError};
pub use tree::{Row, Tree};

#[cfg(test)]
mod ui_tests;

/// An element with the id gpui tracks, and, where gpui was built with
/// `test-support`, the selector a headless test finds it by (a no-op otherwise).
pub(crate) fn named(element: Div, key: impl Into<String>) -> Stateful<Div> {
    let id = key.into();
    let selector = id.clone();
    element.id(SharedString::from(id)).debug_selector(move || selector)
}
