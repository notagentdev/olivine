//! Identification and bounded header inspection for movies opened in a tab.

use olivin_core::VaultPath;

const ENDING: &str = "avi";
pub(super) const CANNOT_SHOW: &str = "Cannot show this video";
pub(super) const TOO_LARGE: &str = "This video file is too large to play";

pub(super) fn is_video(path: &VaultPath) -> bool {
    path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case(ENDING))
}

/// The shared demuxer checks stream headers; media packets are decoded asynchronously.
pub(super) fn supported(bytes: &[u8]) -> bool {
    crate::video::avi::probe(bytes)
}
