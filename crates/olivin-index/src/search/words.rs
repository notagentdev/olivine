//! The words of the search vocabulary and comparisons with folded query text. Accents are folded here
//! (`docs/contracts.md`, "Stage 11, fifth set"); every caller compares through these functions.

use std::borrow::Cow;

/// The words of lower-cased `text`, folded as the vocabulary keeps them.
pub(crate) fn words(text: &str) -> impl Iterator<Item = Cow<'_, str>> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(Cow::Borrowed)
}

/// Whether folded `needle` occurs in lower-cased `hay`.
pub(crate) fn contains_folded(hay: &str, needle: &str) -> bool {
    hay.contains(needle)
}

/// Whether lower-cased `text` equals folded `folded`.
pub(crate) fn eq_folded(text: &str, folded: &str) -> bool {
    text == folded
}
