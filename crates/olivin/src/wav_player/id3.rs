//! The optional ID3v2 tag before an audio stream: skipped, so the stream behind it is what gets decoded.
//!
//! A tag is read only to know where it ends: its payload is of no use to the player. The header is checked
//! against what the specification allows, and damage is refused rather than guessed at, because a tag size read
//! wrong would hand the decoder bytes of tag instead of samples.
//!
//! - The identifier `ID3` and a ten byte header: major version, revision, flags and a four byte synchsafe size.
//! - ID3v2.2, v2.3 and v2.4 are read; another version is refused rather than skipped.
//! - The four size bytes each hold seven bits, and a size that sets the top bit of one is refused.
//! - ID3v2.4 may close the tag with a ten byte footer whose identifier is `3DI`; when the header's footer flag
//!   says so, a footer repeating the header is required. In v2.2 and v2.3 the same bit means something else.
//! - The tag has to fit in the file, and the bytes after it have to be a supported FLAC, AIFF or AU stream. A file that starts
//!   without a tag is returned as it is, so the caller still decides what it holds.
//!
//! Nothing is allocated: the bytes behind the tag are a slice of the bytes given.

use super::{PlayerError, damaged};

/// The three bytes that open an ID3v2 tag.
const ID3: &[u8] = b"ID3";
/// The three bytes that open the footer of an ID3v2.4 tag: the identifier, reversed.
const FOOTER_ID: &[u8] = b"3DI";
/// The four bytes that open a FLAC stream.
const FLAC: &[u8] = b"fLaC";
/// The tag header: identifier, major version, revision, flags, and a four byte size.
const HEADER: usize = 10;
/// The footer of an ID3v2.4 tag: the same ten bytes as the header, with the identifier reversed.
const FOOTER: usize = 10;
/// The header and footer flag that says an ID3v2.4 tag ends with a footer.
const FOOTER_FLAG: u8 = 0x10;

/// The bytes of `bytes` after one optional leading ID3v2 tag.
pub(super) fn audio(bytes: &[u8]) -> Result<&[u8], PlayerError> {
    if !bytes.starts_with(ID3) {
        return Ok(bytes);
    }
    let Some(header) = bytes.first_chunk::<HEADER>().copied() else {
        return Err(damaged("its ID3 tag is cut short"));
    };
    let [_, _, _, major, _, flags, first, second, third, fourth] = header;
    if !matches!(major, 2..=4) {
        return Err(PlayerError::Unsupported(format!(
            "its ID3 tag is ID3v2.{major}, and only the tags of ID3v2.2, v2.3 and v2.4 are read"
        )));
    }
    let Some(size) = synchsafe([first, second, third, fourth]) else {
        return Err(damaged("the size of its ID3 tag is not a synchsafe number"));
    };
    // The footer flag is only defined in ID3v2.4; in the versions before it the same bit means something else.
    let with_footer = major == 4 && flags & FOOTER_FLAG != 0;
    let Some(end) = tag_end(size, with_footer) else {
        return Err(damaged("the size of its ID3 tag overflows"));
    };
    if end > bytes.len() {
        return Err(damaged("its ID3 tag is cut short"));
    }
    if with_footer && !matches_footer(bytes, end, header) {
        return Err(damaged("its ID3 footer does not repeat its header"));
    }
    let Some(stream) = bytes.get(end..) else {
        return Err(damaged("its ID3 tag is cut short"));
    };
    if !stream.starts_with(FLAC) && !stream.starts_with(b"FORM") && !stream.starts_with(b".snd") {
        return Err(PlayerError::Unsupported("its ID3 tag is not followed by a FLAC, AIFF or AU stream".into()));
    }
    Ok(stream)
}

/// Where the tag whose header starts the file ends: header, declared size, and the footer when it has one.
fn tag_end(size: usize, with_footer: bool) -> Option<usize> {
    size.checked_add(HEADER).and_then(|end| end.checked_add(if with_footer { FOOTER } else { 0 }))
}

/// The size the four synchsafe bytes of a header hold: seven bits each, the top bit of every byte clear.
fn synchsafe([first, second, third, fourth]: [u8; 4]) -> Option<usize> {
    let mut size = 0_usize;
    for byte in [first, second, third, fourth] {
        if byte & 0x80 != 0 {
            return None;
        }
        size = size.checked_mul(0x80)?.checked_add(usize::from(byte))?;
    }
    Some(size)
}

/// The footer of the tag that ends at `end` repeats its header: `3DI`, and then the version, revision, flags and
/// size bytes of the header in order.
fn matches_footer(bytes: &[u8], end: usize, header: [u8; HEADER]) -> bool {
    let Some(footer) = end.checked_sub(FOOTER).and_then(|at| bytes.get(at..end)) else {
        return false;
    };
    let expected = FOOTER_ID.iter().copied().chain(header.iter().skip(3).copied());
    footer.iter().copied().eq(expected)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What [`audio`] answers, with the reason as text, so a test can compare it with a stream.
    fn behind(bytes: &[u8]) -> Result<&[u8], String> {
        audio(bytes).map_err(|error| error.to_string())
    }

    /// The four synchsafe bytes of `size`, as a tag header holds them.
    fn size_bytes(size: usize) -> [u8; 4] {
        [(size >> 21) & 0x7f, (size >> 14) & 0x7f, (size >> 7) & 0x7f, size & 0x7f].map(|byte| byte as u8)
    }

    /// An ID3v2 tag of `major`, with `flags`, holding `body`, and the ten byte footer when `footer` is asked for.
    fn tag(major: u8, flags: u8, body: &[u8], footer: bool) -> Vec<u8> {
        let size = size_bytes(body.len());
        let mut bytes = vec![b'I', b'D', b'3', major, 0, flags];
        bytes.extend_from_slice(&size);
        bytes.extend_from_slice(body);
        if footer {
            bytes.extend_from_slice(FOOTER_ID);
            bytes.extend_from_slice(&[major, 0, flags]);
            bytes.extend_from_slice(&size);
        }
        bytes
    }

    /// A file of `tag` followed by a FLAC stream, and the stream itself.
    fn file(tag: Vec<u8>) -> (Vec<u8>, Vec<u8>) {
        let stream = [b"fLaC".as_slice(), b"samples"].concat();
        let mut whole = tag;
        whole.extend_from_slice(&stream);
        (whole, stream)
    }

    #[test]
    fn a_file_without_a_tag_is_returned_as_it_is() {
        let flac = b"fLaC\x00\x01\x02";
        assert_eq!(behind(flac), Ok(flac.as_slice()));
        let wav = b"RIFF\x00\x00";
        assert_eq!(behind(wav), Ok(wav.as_slice()));
        assert_eq!(behind(b""), Ok(b"".as_slice()));
        assert_eq!(behind(b"ID"), Ok(b"ID".as_slice()));
    }

    #[test]
    fn a_tagged_flac_returns_the_stream_behind_the_tag() {
        let (whole, stream) = file(tag(3, 0, b"title", false));
        assert_eq!(behind(&whole), Ok(stream.as_slice()));
    }

    #[test]
    fn the_tags_of_every_read_version_are_skipped() {
        for major in [2, 3, 4] {
            let (whole, stream) = file(tag(major, 0, b"\x00\x01\x02", false));
            assert_eq!(behind(&whole), Ok(stream.as_slice()), "ID3v2.{major}");
        }
    }

    #[test]
    fn the_payload_of_a_tag_is_never_taken_for_the_stream() {
        let (whole, stream) = file(tag(3, 0, b"fLaC in the tag", false));
        assert_eq!(behind(&whole), Ok(stream.as_slice()));
    }

    #[test]
    fn a_footer_is_required_when_the_header_announces_one() {
        let (whole, stream) = file(tag(4, FOOTER_FLAG, b"body", true));
        assert_eq!(behind(&whole), Ok(stream.as_slice()), "a matching footer");
        let (whole, _) = file(tag(4, FOOTER_FLAG, b"body", false));
        assert!(matches!(audio(&whole), Err(PlayerError::Damaged(_))), "a missing footer");
        let mut whole = tag(4, FOOTER_FLAG, b"body", true);
        let last = whole.len();
        if let Some(byte) = whole.get_mut(last - 1) {
            *byte ^= 0x01;
        }
        whole.extend_from_slice(b"fLaC");
        assert!(matches!(audio(&whole), Err(PlayerError::Damaged(_))), "a footer that disagrees");
    }

    #[test]
    fn the_footer_flag_means_nothing_before_id3v24() {
        let (whole, stream) = file(tag(3, FOOTER_FLAG, b"body", false));
        assert_eq!(behind(&whole), Ok(stream.as_slice()));
    }

    #[test]
    fn a_truncated_header_is_damaged() {
        for cut in [b"ID3".as_slice(), b"ID3\x03\x00\x00".as_slice(), b"ID3\x03\x00\x00\x00\x00\x00".as_slice()] {
            assert!(matches!(audio(cut), Err(PlayerError::Damaged(_))), "{cut:?} is a cut header");
        }
    }

    #[test]
    fn a_tag_of_an_unknown_version_is_unsupported() {
        for major in [0, 1, 5, 0xFF] {
            let (whole, _) = file(tag(major, 0, b"body", false));
            assert!(matches!(audio(&whole), Err(PlayerError::Unsupported(_))), "ID3v2.{major}");
        }
    }

    #[test]
    fn a_size_that_is_not_synchsafe_is_damaged() {
        let mut whole = tag(3, 0, b"body", false);
        if let Some(byte) = whole.get_mut(6) {
            *byte = 0x80;
        }
        assert!(matches!(audio(&whole), Err(PlayerError::Damaged(_))));
    }

    #[test]
    fn a_tag_that_is_larger_than_the_file_is_damaged() {
        let mut whole = tag(3, 0, b"body", false);
        if let Some(byte) = whole.get_mut(9) {
            *byte = 0x7F;
        }
        assert!(matches!(audio(&whole), Err(PlayerError::Damaged(_))));
    }

    #[test]
    fn a_tag_without_a_supported_stream_is_rejected() {
        let whole = tag(3, 0, b"body", false);
        assert!(matches!(audio(&whole), Err(PlayerError::Unsupported(_))), "nothing after the tag");
        let (mut whole, _) = file(tag(3, 0, b"body", false));
        let start = tag(3, 0, b"body", false).len();
        if let Some(byte) = whole.get_mut(start) {
            *byte = b'I';
        }
        assert!(matches!(audio(&whole), Err(PlayerError::Unsupported(_))), "another stream behind the tag");
    }

    #[test]
    fn a_damaged_tag_says_so() {
        let error = audio(b"ID3\x03\x00\x00").expect_err("a cut header");
        assert_eq!(error.to_string(), "the audio file is damaged: its ID3 tag is cut short");
    }
}
