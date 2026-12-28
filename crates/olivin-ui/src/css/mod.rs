//! The CSS of a snippet: its colours and lengths, its rules read with their
//! lines, the variables of Obsidian and the theme on screen, and what a rule
//! says about the elements of a note. `docs/contracts.md`, "Themes: code,
//! Markdown, hues, cards, live reload, preview, CSS snippets".
//!
//! Olivine draws natively, so no browser is involved: `parse` reads the text,
//! `variables` gives `var()` its values, and `style` answers, for one element
//! of a note, the colour, background, font, spacing and borders a snippet asks
//! for. A rule Olivine has no counterpart for is kept as a fault with its
//! line, so that the reader can be told which of them apply.

pub mod colour;
pub mod length;
pub mod parse;
pub mod style;
pub mod variables;

pub use length::Length;
pub use parse::{Declarations, Fault, Media, Rule, Sheet};
pub use style::{Align, Border, Decoration, Node, Note, Style, Unmatched};
pub use variables::Variables;
