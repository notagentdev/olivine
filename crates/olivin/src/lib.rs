//! The Olivin app as a library: one module per concern, so each part can be
//! built and tested on its own. `main.rs` only starts it.
//!
//! [`Session`] is the app's brain: an open vault with its files, links and
//! graph, and no window. The views read from it and tell it what happened.

pub mod live;
pub mod picker;
pub mod root;
pub mod session;
pub mod sidebar;
pub mod tabs;
pub mod tree;
pub mod workspace;

pub use session::{Change, Session, SessionError};
pub use tree::{Row, Tree};
