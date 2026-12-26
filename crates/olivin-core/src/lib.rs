//! Shared contracts of Olivine: the types every other crate agrees on.
//!
//! No UI and no I/O here. Changing a public item in this crate changes the
//! contract between crates that are developed independently.

pub mod edit;
pub mod geom;
pub mod graph;
pub mod note;
pub mod path;

pub use edit::Edit;
pub use geom::{Camera, Rect, Vec2};
pub use graph::{GraphData, GraphEdge, GraphNode, NodeKind};
pub use note::{Heading, Link, LinkKind, ParsedNote};
pub use path::{FileKind, VaultPath, plain_path};
