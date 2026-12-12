//! Score factors from a note's age and folder (`docs/contracts.md`, "Stage 11, fifth set").

use std::time::SystemTime;

use olivin_core::VaultPath;

use super::FileTimes;

/// How much a recent change raises a note's score.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Recency {
    #[default]
    Off,
    Day,
    Week,
    Month,
}

/// The score factors a vault sets for its search.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Boosts {
    pub recency: Recency,
    /// Folders, as vault paths without a trailing slash, whose notes rank lower.
    pub downranked: Vec<String>,
}

/// The factor a note's BM25F score is multiplied with.
pub(super) fn factor(_path: &VaultPath, _times: FileTimes, _boosts: &Boosts, _now: SystemTime) -> f64 {
    1.0
}
