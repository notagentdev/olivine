//! A small, bounded demuxer for AVI files containing Motion JPEG video.
//!
//! This deliberately handles only one MJPG video stream. It keeps the file
//! bytes once and records the byte range of each JPEG packet, so asking for a
//! frame does not copy the file or decode any picture.
use std::ops::Range;

const MAX_FRAMES: usize = 100_000;
const MAX_DIMENSION: u32 = 16_384;
const MAX_PACKET_SIZE: usize = 64 << 20;
/// The declared bound on the size of a file the demuxer reads.
pub(super) const MAX_FILE_SIZE: usize = 512 << 20;
/// The declared bound on the frame rate of a movie the demuxer reads.
const MAX_FRAMES_PER_SECOND: u64 = 240;
const MAX_LIST_DEPTH: usize = 8;

const MJPG: &[u8] = b"MJPG";

/// Why an AVI file cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Error {
    /// A required structure is absent.
    Missing(&'static str),
    /// The file is well formed but uses something this reader does not read.
    Unsupported(String),
    /// The file is malformed or contradicts itself.
    Invalid(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Missing(what) => write!(formatter, "the AVI file has no {what}"),
            Error::Unsupported(reason) => write!(formatter, "the AVI file cannot be read: {reason}"),
            Error::Invalid(reason) => write!(formatter, "the AVI file is damaged: {reason}"),
        }
    }
}

impl std::error::Error for Error {}

/// A rational number of seconds per video frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FrameInterval {
    pub(super) numerator: u32,
    pub(super) denominator: u32,
}

/// A demuxed AVI movie. The bytes and the frame ranges are owned together.
pub(super) struct Movie {
    bytes: Vec<u8>,
    frames: Vec<Range<usize>>,
    width: u32,
    height: u32,
    interval: FrameInterval,
}

impl Movie {
    /// The picture width in pixels.
    pub(super) fn width(&self) -> u32 {
        self.width
    }

    /// The picture height in pixels.
    pub(super) fn height(&self) -> u32 {
        self.height
    }

    /// The duration of one frame.
    pub(super) fn frame_interval(&self) -> FrameInterval {
        self.interval
    }

    /// The number of JPEG packets in the movie.
    pub(super) fn frame_count(&self) -> usize {
        self.frames.len()
    }

    /// The JPEG bytes for one frame, without copying them.
    pub(super) fn frame(&self, number: usize) -> Option<&[u8]> {
        let range = self.frames.get(number)?;
        self.bytes.get(range.clone())
    }
}

fn fourcc(bytes: &[u8], at: usize) -> Option<&[u8]> {
    let end = at.checked_add(4)?;
    bytes.get(at..end)
}

fn u32le(bytes: &[u8], at: usize) -> Option<u32> {
    let end = at.checked_add(4)?;
    <[u8; 4]>::try_from(bytes.get(at..end)?).ok().map(u32::from_le_bytes)
}

fn invalid(reason: impl Into<String>) -> Error {
    Error::Invalid(reason.into())
}

fn unsupported(reason: impl Into<String>) -> Error {
    Error::Unsupported(reason.into())
}

fn gcd(left: u32, right: u32) -> u32 {
    let mut left = left;
    let mut right = right;
    while right != 0 {
        let remainder = left % right;
        left = right;
        right = remainder;
    }
    left
}

/// The information collected from `avih`, `strh` and `strf`.
#[derive(Default)]
struct Header {
    width: Option<u32>,
    height: Option<u32>,
    scale: Option<u32>,
    rate: Option<u32>,
    codec: Option<Vec<u8>>,
    streams: Option<u32>,
    parsed_streams: u32,
    audio: bool,
}

/// Check the bounded container and stream headers without scanning or decoding media packets.
pub(crate) fn probe(bytes: &[u8]) -> bool {
    probe_inner(bytes).is_ok()
}

fn probe_inner(bytes: &[u8]) -> Result<(), Error> {
    check_file_size(bytes.len())?;
    if fourcc(bytes, 0) != Some(b"RIFF".as_slice()) || fourcc(bytes, 8) != Some(b"AVI ".as_slice()) {
        return Err(invalid("its RIFF or AVI header is missing"));
    }
    let size = usize::try_from(u32le(bytes, 4).ok_or_else(|| invalid("its RIFF header is cut short"))?)
        .map_err(|_| invalid("its RIFF size does not match the file"))?;
    let end = 8usize
        .checked_add(size)
        .filter(|end| size >= 4 && *end <= bytes.len())
        .ok_or_else(|| invalid("its RIFF size does not match the file"))?;
    let mut header = Header::default();
    let mut saw_header = false;
    let mut saw_movie = false;
    let mut at = 12;
    while at < end {
        let (id, body, next) = chunk(bytes, at, end)?;
        if id == b"LIST" {
            match fourcc(body, 0).ok_or_else(|| invalid("a LIST chunk is cut short"))? {
                b"hdrl" if !saw_header => {
                    saw_header = true;
                    parse_hdrl(body.get(4..).ok_or_else(|| invalid("a header LIST is cut short"))?, &mut header, true)?;
                }
                b"hdrl" => return Err(invalid("it holds more than one header")),
                b"movi" => {
                    let content = body.get(4..).ok_or_else(|| invalid("a movie LIST is cut short"))?;
                    if content.is_empty() {
                        return Err(invalid("it holds no video frames"));
                    }
                    chunk(content, 0, content.len())?;
                    saw_movie = true;
                }
                _ => {}
            }
        }
        at = next;
    }
    if !saw_header || !saw_movie {
        return Err(invalid("its header or movie data is missing"));
    }
    validate_header(&header, header.audio)?;
    Ok(())
}

fn validate_header(header: &Header, allow_audio: bool) -> Result<FrameInterval, Error> {
    if header.streams != Some(header.parsed_streams)
        || header.parsed_streams != if allow_audio { 2 } else { 1 }
        || header.audio != allow_audio
    {
        return Err(unsupported("its declared streams do not match its supported tracks"));
    }
    let width = header.width.ok_or(Error::Missing("video dimensions"))?;
    let height = header.height.ok_or(Error::Missing("video dimensions"))?;
    if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(unsupported("its picture dimensions are unsupported"));
    }
    let scale = header.scale.ok_or(Error::Missing("frame rate"))?;
    let rate = header.rate.ok_or(Error::Missing("frame rate"))?;
    check_rate(scale, rate)?;
    if header.codec.as_deref() != Some(MJPG) {
        return Err(unsupported("its video codec is not MJPG"));
    }
    let divisor = gcd(scale, rate);
    Ok(FrameInterval { numerator: scale / divisor, denominator: rate / divisor })
}

/// Parse an AVI file and retain its MJPG packets.
///
/// The bytes are taken by value, so the movie keeps the one copy of the file
/// that was read: nothing here copies the whole file a second time.
pub(super) fn decode(bytes: Vec<u8>) -> Result<Movie, Error> {
    decode_inner(bytes, false)
}

/// Decode an MJPG movie with at most one validated PCM audio stream.
/// The default decoder continues to reject all audio.
pub(super) fn decode_with_audio(bytes: Vec<u8>) -> Result<(Movie, Option<super::pcm::Pcm>), Error> {
    let audio =
        super::pcm::extract(&bytes).map_err(|error| unsupported(format!("invalid or unsupported audio: {error:?}")))?;
    let movie = if audio.is_some() { decode_inner(bytes, true)? } else { decode(bytes)? };
    Ok((movie, audio))
}

fn decode_inner(bytes: Vec<u8>, allow_audio: bool) -> Result<Movie, Error> {
    check_file_size(bytes.len())?;
    let data = bytes.as_slice();
    if fourcc(data, 0) != Some(b"RIFF".as_slice()) {
        return Err(Error::Missing("RIFF header"));
    }
    let riff_size = usize::try_from(u32le(data, 4).ok_or_else(|| invalid("its RIFF header is cut short"))?)
        .map_err(|_| invalid("its RIFF size does not match the file"))?;
    if riff_size < 4 || riff_size > data.len().saturating_sub(8) {
        return Err(invalid("its RIFF size does not match the file"));
    }
    if fourcc(data, 8) != Some(b"AVI ".as_slice()) {
        return Err(Error::Missing("AVI header"));
    }
    let end = 8 + riff_size;
    let mut header = Header::default();
    let mut frames = Vec::new();
    let mut saw_movi = false;
    let mut at = 12;
    while at < end {
        let (id, body, next) = chunk(data, at, end)?;
        if id == b"LIST" {
            let kind = fourcc(body, 0).ok_or_else(|| invalid("a LIST chunk is cut short"))?;
            match kind {
                b"hdrl" => parse_hdrl(
                    body.get(4..).ok_or_else(|| invalid("a header LIST is cut short"))?,
                    &mut header,
                    allow_audio,
                )?,
                b"movi" => {
                    saw_movi = true;
                    let content = body.get(4..).ok_or_else(|| invalid("a movie LIST is cut short"))?;
                    let base = at.saturating_add(12);
                    parse_movi(content, &mut frames, 0, base, allow_audio)?;
                }
                _ => {}
            }
        }
        at = next;
    }
    let interval = validate_header(&header, allow_audio)?;
    let width = header.width.ok_or(Error::Missing("video dimensions"))?;
    let height = header.height.ok_or(Error::Missing("video dimensions"))?;
    if !saw_movi {
        return Err(Error::Missing("movie data"));
    }
    if frames.is_empty() {
        return Err(invalid("it holds no video frames"));
    }
    Ok(Movie { bytes, frames, width, height, interval })
}

/// The declared bound on the size of a file, checked before anything is read.
fn check_file_size(length: usize) -> Result<(), Error> {
    if length > MAX_FILE_SIZE {
        return Err(unsupported("the AVI file is too large"));
    }
    Ok(())
}

/// The declared bound on the frame rate of a movie.
fn check_rate(scale: u32, rate: u32) -> Result<(), Error> {
    if scale == 0 || rate == 0 {
        return Err(invalid("its frame rate is zero"));
    }
    if u64::from(rate) > u64::from(scale).saturating_mul(MAX_FRAMES_PER_SECOND) {
        return Err(unsupported(format!("it plays faster than {MAX_FRAMES_PER_SECOND} frames a second")));
    }
    Ok(())
}

/// Return a chunk's identifier, body and the next chunk position.
fn chunk(bytes: &[u8], at: usize, end: usize) -> Result<(&[u8], &[u8], usize), Error> {
    let id = fourcc(bytes, at).ok_or_else(|| invalid("a chunk header is cut short"))?;
    let size =
        usize::try_from(u32le(bytes, at.saturating_add(4)).ok_or_else(|| invalid("a chunk header is cut short"))?)
            .map_err(|_| invalid("a chunk is too large"))?;
    let start = at.saturating_add(8);
    let chunk_end = start.checked_add(size).ok_or_else(|| invalid("a chunk is too large"))?;
    if chunk_end > end {
        return Err(invalid("a chunk runs past the end of the file"));
    }
    let body = bytes.get(start..chunk_end).ok_or_else(|| invalid("a chunk is cut short"))?;
    let next = chunk_end
        .checked_add(size & 1)
        .filter(|next| *next <= end)
        .ok_or_else(|| invalid("a chunk's padding runs past the end of the file"))?;
    Ok((id, body, next))
}

fn parse_hdrl(bytes: &[u8], header: &mut Header, allow_audio: bool) -> Result<(), Error> {
    let mut at = 0;
    while at < bytes.len() {
        let (id, body, next) = chunk(bytes, at, bytes.len())?;
        match id {
            b"avih" => parse_avih(body, header)?,
            b"LIST" => {
                let kind = fourcc(body, 0).ok_or_else(|| invalid("a header LIST is cut short"))?;
                if kind == b"strl" {
                    parse_strl(
                        body.get(4..).ok_or_else(|| invalid("a stream LIST is cut short"))?,
                        header,
                        allow_audio,
                    )?;
                }
            }
            _ => {}
        }
        at = next;
    }
    Ok(())
}

fn parse_avih(body: &[u8], header: &mut Header) -> Result<(), Error> {
    if body.len() < 56 {
        return Err(invalid("its avih chunk is too short"));
    }
    header.streams = Some(u32le(body, 24).ok_or_else(|| invalid("its avih chunk is cut short"))?);
    header.width = Some(u32le(body, 32).ok_or_else(|| invalid("its avih chunk is cut short"))?);
    header.height = Some(u32le(body, 36).ok_or_else(|| invalid("its avih chunk is cut short"))?);
    Ok(())
}

fn parse_strl(bytes: &[u8], header: &mut Header, allow_audio: bool) -> Result<(), Error> {
    let mut at = 0;
    let mut stream_count = 0_u32;
    let mut is_audio = false;
    let mut has_format = false;
    while at < bytes.len() {
        let (id, body, next) = chunk(bytes, at, bytes.len())?;
        if id == b"strh" {
            stream_count += 1;
            if stream_count > 1 {
                return Err(unsupported("it holds more than one stream"));
            }
            let kind = fourcc(body, 0).ok_or_else(|| invalid("its strh chunk is cut short"))?;
            is_audio = kind == b"auds";
            if is_audio {
                if !allow_audio || header.parsed_streams != 1 || header.audio {
                    return Err(unsupported("it holds an unsupported audio track"));
                }
                header.audio = true;
            } else {
                if header.parsed_streams != 0 {
                    return Err(unsupported("it holds an extra stream"));
                }
                parse_strh(body, header)?;
            }
        } else if id == b"strf" {
            if stream_count != 1 {
                return Err(invalid("its stream format precedes its header"));
            }
            if has_format {
                return Err(invalid("its stream has more than one format"));
            }
            has_format = true;
            if is_audio {
                if super::pcm::format(body).is_err() {
                    return Err(unsupported("its audio format is not supported PCM"));
                }
            } else {
                parse_strf(body, header)?;
            }
        }
        at = next;
    }
    if stream_count != 1 || !has_format {
        return Err(invalid("its stream has no header or format"));
    }
    header.parsed_streams = header.parsed_streams.checked_add(1).ok_or_else(|| invalid("too many streams"))?;
    Ok(())
}

fn parse_strh(body: &[u8], header: &mut Header) -> Result<(), Error> {
    if body.len() < 32 {
        return Err(invalid("its strh chunk is too short"));
    }
    let kind = fourcc(body, 0).ok_or_else(|| invalid("its strh chunk is cut short"))?;
    let codec = fourcc(body, 4).ok_or_else(|| invalid("its strh chunk is cut short"))?;
    if kind == b"auds" {
        return Err(unsupported("it holds an audio track"));
    }
    if kind != b"vids" {
        return Err(unsupported("its stream is not a video track"));
    }
    header.codec = Some(codec.to_vec());
    header.scale = Some(u32le(body, 20).ok_or_else(|| invalid("its strh chunk is cut short"))?);
    header.rate = Some(u32le(body, 24).ok_or_else(|| invalid("its strh chunk is cut short"))?);
    Ok(())
}

fn parse_strf(body: &[u8], header: &mut Header) -> Result<(), Error> {
    if body.len() < 20 {
        return Err(invalid("its strf chunk is too short"));
    }
    let width = u32le(body, 4).ok_or_else(|| invalid("its strf chunk is cut short"))?;
    let height = u32le(body, 8).ok_or_else(|| invalid("its strf chunk is cut short"))?;
    let codec = fourcc(body, 16).ok_or_else(|| invalid("its strf chunk is cut short"))?;
    if codec != MJPG {
        return Err(unsupported("its video codec is not MJPG"));
    }
    if header.width.is_none() {
        header.width = Some(width);
    }
    if header.height.is_none() {
        header.height = Some(height);
    }
    Ok(())
}

fn parse_movi(
    bytes: &[u8],
    frames: &mut Vec<Range<usize>>,
    depth: usize,
    base: usize,
    allow_audio: bool,
) -> Result<(), Error> {
    if depth > MAX_LIST_DEPTH {
        return Err(invalid("its movie lists are nested too deeply"));
    }
    let mut at = 0;
    while at < bytes.len() {
        let (id, body, next) = chunk(bytes, at, bytes.len())?;
        if id == b"LIST" {
            let kind = fourcc(body, 0).ok_or_else(|| invalid("a movie LIST is cut short"))?;
            if kind == b"rec " {
                let content = body.get(4..).ok_or_else(|| invalid("a record LIST is cut short"))?;
                let content_base = base.saturating_add(at).saturating_add(12);
                parse_movi(content, frames, depth.saturating_add(1), content_base, allow_audio)?;
            }
            at = next;
            continue;
        }
        if allow_audio && id == b"01wb" {
            at = next;
            continue;
        }
        let stream = stream_id(id).ok_or_else(|| unsupported("its movie contains an unknown chunk"))?;
        if stream != 0 {
            return Err(unsupported("its movie contains more than one stream"));
        }
        if body.len() > MAX_PACKET_SIZE {
            return Err(unsupported("one of its video packets is too large"));
        }
        if body.is_empty() {
            return Err(invalid("one of its video packets is empty"));
        }
        let packet_start = base.saturating_add(at).saturating_add(8);
        frames.push(packet_start..packet_start.saturating_add(body.len()));
        if frames.len() > MAX_FRAMES {
            return Err(unsupported("it holds too many video frames"));
        }
        at = next;
    }
    Ok(())
}

fn stream_id(id: &[u8]) -> Option<u16> {
    let &[first @ b'0'..=b'9', second @ b'0'..=b'9', b'd', b'c'] = id else {
        return None;
    };
    Some(u16::from(first - b'0') * 10 + u16::from(second - b'0'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut result = Vec::new();
        result.extend_from_slice(id);
        result.extend_from_slice(&(body.len() as u32).to_le_bytes());
        result.extend_from_slice(body);
        if body.len() & 1 != 0 {
            result.push(0);
        }
        result
    }

    fn list(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut inner = kind.to_vec();
        inner.extend_from_slice(body);
        chunk(b"LIST", &inner)
    }

    fn avih() -> Vec<u8> {
        let mut body = vec![0; 56];
        body[16..20].copy_from_slice(&2_u32.to_le_bytes());
        body[24..28].copy_from_slice(&1_u32.to_le_bytes());
        body[32..36].copy_from_slice(&640_u32.to_le_bytes());
        body[36..40].copy_from_slice(&480_u32.to_le_bytes());
        chunk(b"avih", &body)
    }

    fn strh() -> Vec<u8> {
        let mut body = vec![0; 56];
        body[0..4].copy_from_slice(b"vids");
        body[4..8].copy_from_slice(MJPG);
        body[20..24].copy_from_slice(&1_u32.to_le_bytes());
        body[24..28].copy_from_slice(&30_u32.to_le_bytes());
        chunk(b"strh", &body)
    }

    fn strf() -> Vec<u8> {
        let mut body = vec![0; 40];
        body[4..8].copy_from_slice(&640_u32.to_le_bytes());
        body[8..12].copy_from_slice(&480_u32.to_le_bytes());
        body[16..20].copy_from_slice(MJPG);
        chunk(b"strf", &body)
    }

    fn movie(stream: u8, packets: &[&[u8]]) -> Vec<u8> {
        let mut movi = Vec::new();
        for packet in packets {
            let id = [b'0', b'0' + stream, b'd', b'c'];
            movi.extend_from_slice(&chunk(&id, packet));
        }
        let mut hdrl = avih();
        let strl = list(b"strl", &[&strh()[..], &strf()[..]].concat());
        hdrl.extend_from_slice(&strl);
        let mut body = b"AVI ".to_vec();
        body.extend_from_slice(&list(b"hdrl", &hdrl));
        body.extend_from_slice(&list(b"movi", &movi));
        let mut result = b"RIFF".to_vec();
        result.extend_from_slice(&(body.len() as u32).to_le_bytes());
        result.extend_from_slice(&body);
        result
    }

    fn movie_with_audio(tag: u16) -> Vec<u8> {
        let mut main = vec![0; 56];
        main[24..28].copy_from_slice(&2_u32.to_le_bytes());
        main[32..36].copy_from_slice(&640_u32.to_le_bytes());
        main[36..40].copy_from_slice(&480_u32.to_le_bytes());
        let mut hdrl = chunk(b"avih", &main);
        hdrl.extend_from_slice(&list(b"strl", &[&strh()[..], &strf()[..]].concat()));
        let mut audio_header = vec![0; 56];
        audio_header[..4].copy_from_slice(b"auds");
        let mut format = Vec::new();
        format.extend_from_slice(&tag.to_le_bytes());
        format.extend_from_slice(&1_u16.to_le_bytes());
        format.extend_from_slice(&8000_u32.to_le_bytes());
        format.extend_from_slice(&16000_u32.to_le_bytes());
        format.extend_from_slice(&2_u16.to_le_bytes());
        format.extend_from_slice(&16_u16.to_le_bytes());
        hdrl.extend_from_slice(&list(
            b"strl",
            &[&chunk(b"strh", &audio_header)[..], &chunk(b"strf", &format)[..]].concat(),
        ));
        let packets = [
            &chunk(b"00dc", b"first")[..],
            &chunk(b"01wb", &[1, 2])[..],
            &chunk(b"00dc", b"second")[..],
            &chunk(b"01wb", &[3, 4])[..],
        ]
        .concat();
        let mut body = b"AVI ".to_vec();
        body.extend_from_slice(&list(b"hdrl", &hdrl));
        body.extend_from_slice(&list(b"movi", &list(b"rec ", &packets)));
        chunk(b"RIFF", &body)
    }

    #[test]
    fn probe_checks_headers_without_reading_packets() {
        assert!(probe(&movie(0, &[b"frame"])));
        assert!(probe(&movie_with_audio(1)));
        assert!(!probe(&movie_with_audio(3)));
        assert!(!probe(b"RIFF\x04\x00\x00\x00AVI "));
        assert!(!probe(&movie(0, &[])));
        let mut codec = movie(0, &[b"frame"]);
        let at = codec.windows(4).position(|part| part == MJPG).expect("codec");
        codec[at..at + 4].copy_from_slice(b"cvid");
        assert!(!probe(&codec));
        let mut broken = movie(0, &[b"frame"]);
        let at = broken.windows(4).position(|part| part == b"strf").expect("format");
        broken[at + 4..at + 8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(!probe(&broken));
        let mut invalid_pcm = movie_with_audio(1);
        let at = invalid_pcm.windows(4).position(|part| part == b"auds").expect("audio");
        let format = invalid_pcm[at..].windows(4).position(|part| part == b"strf").expect("format") + at;
        invalid_pcm[format + 20..format + 22].copy_from_slice(&3_u16.to_le_bytes());
        assert!(!probe(&invalid_pcm));
    }

    #[test]
    fn opt_in_demux_reads_interleaved_pcm_and_keeps_default_silent() {
        let bytes = movie_with_audio(1);
        assert!(decode(bytes.clone()).is_err());
        let (decoded, audio) = decode_with_audio(bytes).expect("supported movie");
        assert_eq!(decoded.frame(0), Some(&b"first"[..]));
        assert_eq!(decoded.frame(1), Some(&b"second"[..]));
        assert_eq!(audio.expect("audio").samples, [1, 2, 3, 4]);
        let (silent, audio) = decode_with_audio(movie(0, &[b"frame"])).expect("silent movie");
        assert_eq!(silent.frame_count(), 1);
        assert!(audio.is_none());
    }

    #[test]
    fn opt_in_demux_rejects_compressed_and_extra_streams() {
        assert!(decode_with_audio(movie_with_audio(3)).is_err());
        let mut bytes = movie_with_audio(1);
        let id = bytes.windows(4).position(|part| part == b"01wb").expect("audio packet");
        bytes[id..id + 4].copy_from_slice(b"02wb");
        assert!(decode_with_audio(bytes).is_err());
    }

    #[test]
    fn reads_a_multi_frame_movie_without_copying_packets() {
        let bytes = movie(0, &[b"first", b"second"]);
        let movie = decode(bytes).expect("the AVI is read");
        assert_eq!((movie.width(), movie.height()), (640, 480));
        assert_eq!(movie.frame_interval(), FrameInterval { numerator: 1, denominator: 30 });
        assert_eq!(movie.frame_count(), 2);
        assert_eq!(movie.frame(0), Some(&b"first"[..]));
        assert_eq!(movie.frame(1), Some(&b"second"[..]));
        assert_eq!(movie.frame(2), None);
    }

    #[test]
    fn accepts_stream_ids_and_rec_lists() {
        let mut movi = Vec::new();
        movi.extend_from_slice(&chunk(b"00dc", b"one"));
        movi.extend_from_slice(&list(b"rec ", &chunk(b"00dc", b"two")));
        let mut hdrl = avih();
        hdrl.extend_from_slice(&list(b"strl", &[&strh()[..], &strf()[..]].concat()));
        let mut body = b"AVI ".to_vec();
        body.extend_from_slice(&list(b"hdrl", &hdrl));
        body.extend_from_slice(&list(b"movi", &movi));
        let mut bytes = b"RIFF".to_vec();
        bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&body);
        let movie = decode(bytes).expect("the AVI is read");
        assert_eq!(movie.frame_count(), 2);
        assert_eq!(movie.frame(1), Some(&b"two"[..]));
    }

    #[test]
    fn refuses_truncation_and_bad_lengths() {
        let mut bytes = movie(0, &[b"frame"]);
        bytes.truncate(bytes.len() - 2);
        assert!(matches!(decode(bytes), Err(Error::Invalid(_))));
        let mut bytes = movie(0, &[b"frame"]);
        bytes[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(decode(bytes), Err(Error::Invalid(_))));
    }

    #[test]
    fn refuses_another_stream_audio_and_bad_codecs() {
        let bytes = movie(1, &[b"frame"]);
        assert!(matches!(decode(bytes), Err(Error::Unsupported(_))));
        let mut bytes = movie(0, &[b"frame"]);
        let position = bytes.windows(4).position(|part| part == b"vids").expect("audio stream");
        bytes[position..position + 4].copy_from_slice(b"auds");
        assert!(matches!(decode(bytes), Err(Error::Unsupported(_))));
        let mut bytes = movie(0, &[b"frame"]);
        let position = bytes.windows(4).position(|part| part == MJPG).expect("codec");
        bytes[position..position + 4].copy_from_slice(b"cvid");
        assert!(matches!(decode(bytes), Err(Error::Unsupported(_))));
    }

    #[test]
    fn refuses_oversized_dimensions_and_zero_rates() {
        let mut bytes = movie(0, &[b"frame"]);
        let position = bytes.windows(4).position(|part| part == 640_u32.to_le_bytes()).expect("width");
        bytes[position..position + 4].copy_from_slice(&20_000_u32.to_le_bytes());
        assert!(matches!(decode(bytes), Err(Error::Unsupported(_))));

        let mut bytes = movie(0, &[b"frame"]);
        let position = bytes.windows(4).position(|part| part == b"vids").expect("stream");
        bytes[position + 20..position + 24].copy_from_slice(&0_u32.to_le_bytes());
        assert!(matches!(decode(bytes), Err(Error::Invalid(_))));

        let mut bytes = movie(0, &[b"frame"]);
        let position = bytes.windows(4).position(|part| part == b"vids").expect("stream");
        bytes[position + 24..position + 28].copy_from_slice(&300_u32.to_le_bytes());
        assert!(matches!(decode(bytes), Err(Error::Unsupported(_))));
    }

    #[test]
    fn refuses_a_file_larger_than_the_declared_bound() {
        assert!(check_file_size(super::MAX_FILE_SIZE).is_ok(), "a file of the bound is read");
        assert!(check_file_size(super::MAX_FILE_SIZE + 1).is_err(), "a file past the bound is refused");
    }

    #[test]
    fn refuses_a_rate_faster_than_the_declared_bound() {
        assert!(check_rate(1, 240).is_ok(), "240 frames a second are read");
        assert!(check_rate(1, 241).is_err(), "241 frames a second are refused");
        assert!(check_rate(0, 30).is_err(), "a zero scale is refused");
        assert!(check_rate(30, 0).is_err(), "a zero rate is refused");
        // A scale large enough to overflow a 32 bit product still keeps the bound.
        assert!(check_rate(20_000_000, u32::MAX).is_ok(), "a slow movie with a large scale is read");
    }
}
