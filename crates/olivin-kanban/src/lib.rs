//! A Kanban board kept as one Markdown note, in the file format of the Obsidian plugin "Kanban"
//! (`docs/contracts.md`, "Stage 13: Kanban"; behaviour: `docs/features/kanban.md`). No gpui.

pub mod codec;
pub mod model;
pub mod ops;
pub mod projection;
pub mod settings;

pub use model::{Board, BoardFormat, Card, Lane};
