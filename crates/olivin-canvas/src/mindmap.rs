//! Mind maps on a board: which cards are a tree, and where the tree puts them. No text is measured here.
//!
//! A branch is an ordinary link with a mark in `extra`, so another app shows the same picture. A link without the mark
//! is no part of the tree, however it runs.

use crate::Edge;

/// On the link from a card to the card under it.
const BRANCH: &str = "olivinBranch";

impl Edge {
    /// This link is a branch of a mind map: `from_node` stands above `to_node`.
    pub fn is_branch(&self) -> bool {
        self.extra.get(BRANCH).and_then(serde_json::Value::as_bool).unwrap_or(false)
    }

    pub fn set_branch(&mut self, branch: bool) {
        if branch {
            self.extra.insert(BRANCH.to_owned(), true.into());
        } else {
            self.extra.remove(BRANCH);
        }
    }
}
