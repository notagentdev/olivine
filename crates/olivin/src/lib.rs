//! The app's brain: an open vault with its files, links and graph, and no window.
//!
//! The user interface only reads from [`Session`] and tells it what happened on
//! disk; everything here is testable without gpui.

pub mod session;
pub mod tree;

pub use session::{Change, Session, SessionError};
pub use tree::{Row, Tree};
