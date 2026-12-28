//! What Olivine knows of a movie before its player reads it: the ending of a movie, the size it may
//! have, and a quick look at the header of an AVI file that tells whether the player can show it.

use olivin_core::VaultPath;

/// The ending of a movie that is played in its tab.
const ENDING: &str = "avi";
/// The line of the page of a movie that cannot be shown.
pub(super) const CANNOT_SHOW: &str = "Cannot show this video";
/// The line of the page of a movie that is too large to be read.
pub(super) const TOO_LARGE: &str = "This video file is too large to play";

/// Whether `path` is a movie that is played in its tab.
pub(super) fn is_video(path: &VaultPath) -> bool {
    path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case(ENDING))
}

/// Whether the bytes of a file are a movie that the player can show: an AVI file with one Motion
/// JPEG video stream and optionally one PCM audio stream. The player validates the complete file.
pub(super) fn supported(bytes: &[u8]) -> bool {
    let Some(streams) = inspect(bytes) else { return false };
    streams.videos == 1
        && ((streams.declared == Some(1) && streams.audios == 0)
            || (streams.declared == Some(2) && streams.audios == 1 && streams.pcm))
}

/// The streams that the header of an AVI file names.
struct Streams {
    /// The number of streams the main header declares.
    declared: Option<u32>,
    /// The number of video streams.
    videos: usize,
    /// The number of audio streams.
    audios: usize,
    /// Whether the audio stream has a supported PCM format.
    pcm: bool,
}

/// Reads the header of an AVI file: the number of streams it declares and the kinds it names.
fn inspect(bytes: &[u8]) -> Option<Streams> {
    if bytes.get(0..4) != Some(b"RIFF".as_slice()) || bytes.get(8..12) != Some(b"AVI ".as_slice()) {
        return None;
    }
    let mut streams = Streams { declared: None, videos: 0, audios: 0, pcm: false };
    let mut at = 12usize;
    while at + 8 <= bytes.len() {
        let id = bytes.get(at..at + 4)?;
        let size = bytes.get(at + 4..at + 8).and_then(|body| body.try_into().ok().map(u32::from_le_bytes))?;
        let size = usize::try_from(size).ok()?;
        let start = at.checked_add(8)?;
        let end = start.checked_add(size)?;
        let body = bytes.get(start..end)?;
        if id == b"LIST" && body.get(0..4) == Some(b"hdrl".as_slice()) {
            header(body.get(4..)?, &mut streams);
        }
        at = end.checked_add(size & 1)?;
    }
    Some(streams)
}

/// Reads the header list of an AVI file: its main header and its streams.
fn header(bytes: &[u8], streams: &mut Streams) {
    let mut at = 0usize;
    while at + 8 <= bytes.len() {
        let Some(id) = bytes.get(at..at + 4) else { return };
        let Some(size) = bytes.get(at + 4..at + 8).and_then(|body| body.try_into().ok().map(u32::from_le_bytes)) else {
            return;
        };
        let size = usize::try_from(size).ok().unwrap_or(usize::MAX);
        let Some(start) = at.checked_add(8) else { return };
        let Some(end) = start.checked_add(size) else { return };
        let Some(body) = bytes.get(start..end) else { return };
        if id == b"avih" {
            streams.declared = body.get(24..28).and_then(|value| value.try_into().ok().map(u32::from_le_bytes));
        }
        if id == b"LIST" && body.get(0..4) == Some(b"strl".as_slice()) {
            stream(body.get(4..).unwrap_or_default(), streams);
        }
        at = end.saturating_add(size & 1);
    }
}

/// Reads the header of one stream: its kind is the first four bytes of the stream header.
fn stream(bytes: &[u8], streams: &mut Streams) {
    let mut at = 0usize;
    let mut audio = false;
    let mut format = None;
    while at + 8 <= bytes.len() {
        let Some(id) = bytes.get(at..at + 4) else { return };
        let Some(size) = bytes.get(at + 4..at + 8).and_then(|body| body.try_into().ok().map(u32::from_le_bytes)) else {
            return;
        };
        let size = usize::try_from(size).ok().unwrap_or(usize::MAX);
        let Some(start) = at.checked_add(8) else { return };
        let Some(end) = start.checked_add(size) else { return };
        let Some(body) = bytes.get(start..end) else { return };
        if id == b"strh" {
            match body.get(0..4) {
                Some(kind) if kind == b"vids".as_slice() => streams.videos += 1,
                Some(kind) if kind == b"auds".as_slice() => {
                    streams.audios += 1;
                    audio = true;
                }
                _ => {}
            }
        }
        if id == b"strf" {
            format = Some(body);
        }
        at = end.saturating_add(size & 1);
    }
    if audio {
        streams.pcm = format.is_some_and(pcm_format);
    }
}

fn pcm_format(bytes: &[u8]) -> bool {
    let u16_at = |at| bytes.get(at..at + 2).and_then(|b| b.try_into().ok()).map(u16::from_le_bytes);
    let u32_at = |at| bytes.get(at..at + 4).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes);
    let (
        Some(1),
        Some(channels @ 1..=2),
        Some(rate @ 8_000..=192_000),
        Some(byte_rate),
        Some(align),
        Some(bits @ (8 | 16 | 24 | 32)),
    ) = (u16_at(0), u16_at(2), u32_at(4), u32_at(8), u16_at(12), u16_at(14))
    else {
        return false;
    };
    let expected = channels * (bits / 8);
    align == expected && byte_rate == rate * u32::from(expected)
}
