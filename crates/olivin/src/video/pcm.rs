//! Bounded extraction of a single uncompressed AVI audio stream.
#[cfg(test)]
use std::time::Duration;

const MAX_SAMPLES: usize = 64 << 20;
const MAX_DEPTH: usize = 8;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Error {
    Invalid,
    Unsupported,
    TooLarge,
}

/// Interleaved little-endian PCM. Eight-bit PCM is unsigned.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Pcm {
    pub(super) channels: u16,
    pub(super) rate: u32,
    pub(super) bits: u16,
    pub(super) samples: Vec<u8>,
}

#[cfg(test)]
impl Pcm {
    /// Number of complete sample frames at the supplied playback time.
    pub(super) fn frame_at(&self, time: Duration) -> usize {
        let frame = time.as_nanos().saturating_mul(u128::from(self.rate)) / 1_000_000_000;
        let total = self.samples.len() / (usize::from(self.channels) * usize::from(self.bits / 8));
        usize::try_from(frame).unwrap_or(usize::MAX).min(total)
    }
}

fn u16le(bytes: &[u8], at: usize) -> Result<u16, Error> {
    Ok(u16::from_le_bytes(bytes.get(at..at + 2).ok_or(Error::Invalid)?.try_into().map_err(|_| Error::Invalid)?))
}
fn u32le(bytes: &[u8], at: usize) -> Result<u32, Error> {
    Ok(u32::from_le_bytes(bytes.get(at..at + 4).ok_or(Error::Invalid)?.try_into().map_err(|_| Error::Invalid)?))
}

fn chunks<'a>(
    mut bytes: &'a [u8],
    mut visit: impl FnMut(&'a [u8], &'a [u8]) -> Result<(), Error>,
) -> Result<(), Error> {
    while !bytes.is_empty() {
        let id = bytes.get(..4).ok_or(Error::Invalid)?;
        let len = usize::try_from(u32le(bytes, 4)?).map_err(|_| Error::Invalid)?;
        let end = 8usize.checked_add(len).ok_or(Error::Invalid)?;
        let body = bytes.get(8..end).ok_or(Error::Invalid)?;
        let next = end.checked_add(len & 1).ok_or(Error::Invalid)?;
        let rest = bytes.get(next..).ok_or(Error::Invalid)?;
        visit(id, body)?;
        bytes = rest;
    }
    Ok(())
}

fn list(body: &[u8]) -> Result<(&[u8], &[u8]), Error> {
    Ok((body.get(..4).ok_or(Error::Invalid)?, body.get(4..).ok_or(Error::Invalid)?))
}

pub(super) fn format(bytes: &[u8]) -> Result<(u16, u32, u16, usize), Error> {
    if u16le(bytes, 0)? != 1 {
        return Err(Error::Unsupported);
    }
    let channels = u16le(bytes, 2)?;
    let rate = u32le(bytes, 4)?;
    let byte_rate = u32le(bytes, 8)?;
    let align = u16le(bytes, 12)?;
    let bits = u16le(bytes, 14)?;
    if !(1..=2).contains(&channels) || !(8_000..=192_000).contains(&rate) || !matches!(bits, 8 | 16 | 24 | 32) {
        return Err(Error::Unsupported);
    }
    let expected = channels * (bits / 8);
    if align != expected || byte_rate != rate * u32::from(expected) {
        return Err(Error::Invalid);
    }
    Ok((channels, rate, bits, usize::from(align)))
}

/// Returns None only when the AVI has no audio stream.
pub(super) fn extract(bytes: &[u8]) -> Result<Option<Pcm>, Error> {
    if bytes.len() > super::avi::MAX_FILE_SIZE {
        return Err(Error::TooLarge);
    }
    if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"AVI ") {
        return Err(Error::Invalid);
    }
    let end =
        8usize.checked_add(usize::try_from(u32le(bytes, 4)?).map_err(|_| Error::Invalid)?).ok_or(Error::Invalid)?;
    let root = bytes.get(12..end).ok_or(Error::Invalid)?;
    let mut stream_index = 0usize;
    let mut audio = None;
    let mut movies = Vec::new();
    chunks(root, |id, body| {
        if id != b"LIST" {
            return Ok(());
        }
        let (kind, content) = list(body)?;
        if kind == b"movi" {
            movies.push(content);
        }
        if kind == b"hdrl" {
            chunks(content, |id, body| {
                if id != b"LIST" {
                    return Ok(());
                }
                let (kind, content) = list(body)?;
                if kind != b"strl" {
                    return Ok(());
                }
                let index = stream_index;
                stream_index = stream_index.checked_add(1).ok_or(Error::Invalid)?;
                let mut header = None;
                let mut fmt = None;
                chunks(content, |id, body| {
                    if id == b"strh" {
                        header = Some(body.get(..4).ok_or(Error::Invalid)?);
                    }
                    if id == b"strf" {
                        fmt = Some(body);
                    }
                    Ok(())
                })?;
                if header == Some(b"auds".as_slice()) {
                    if audio.is_some() || index > 99 {
                        return Err(Error::Unsupported);
                    }
                    audio = Some((index, format(fmt.ok_or(Error::Invalid)?)?));
                }
                Ok(())
            })?;
        }
        Ok(())
    })?;
    let Some((index, (channels, rate, bits, align))) = audio else {
        return Ok(None);
    };
    let mut packets = Vec::new();
    let mut total = 0usize;
    for movie in movies {
        collect(movie, index, 0, align, &mut packets, &mut total)?;
    }
    if packets.is_empty() {
        return Err(Error::Invalid);
    }
    // Account for the player's decoded representation before copying any samples.
    crate::wav_player::check_pcm_size(total, bits).map_err(|_| Error::TooLarge)?;
    let mut samples = Vec::with_capacity(total);
    for packet in packets {
        samples.extend_from_slice(packet);
    }
    Ok(Some(Pcm { channels, rate, bits, samples }))
}

fn collect<'a>(
    bytes: &'a [u8],
    index: usize,
    depth: usize,
    align: usize,
    packets: &mut Vec<&'a [u8]>,
    total: &mut usize,
) -> Result<(), Error> {
    if depth > MAX_DEPTH {
        return Err(Error::Invalid);
    }
    chunks(bytes, |id, body| {
        if id == b"LIST" {
            let (kind, content) = list(body)?;
            if kind == b"rec " {
                collect(content, index, depth + 1, align, packets, total)?;
            }
        } else if id.get(2..4) == Some(b"wb")
            && id.first() == Some(&(b'0' + (index / 10) as u8))
            && id.get(1) == Some(&(b'0' + (index % 10) as u8))
        {
            if body.len() % align != 0 {
                return Err(Error::Invalid);
            }
            *total = total.checked_add(body.len()).filter(|size| *size <= MAX_SAMPLES).ok_or(Error::TooLarge)?;
            if !body.is_empty() {
                if packets.len() >= 100_000 {
                    return Err(Error::TooLarge);
                }
                packets.push(body);
            }
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = id.to_vec();
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(body);
        if body.len() % 2 != 0 {
            out.push(0);
        }
        out
    }
    fn list(kind: &[u8; 4], bytes: &[u8]) -> Vec<u8> {
        let mut body = kind.to_vec();
        body.extend_from_slice(bytes);
        chunk(b"LIST", &body)
    }
    fn avi(tag: u16, packet: Option<&[u8]>) -> Vec<u8> {
        let mut fmt = Vec::new();
        fmt.extend_from_slice(&tag.to_le_bytes());
        fmt.extend_from_slice(&1u16.to_le_bytes());
        fmt.extend_from_slice(&8000u32.to_le_bytes());
        fmt.extend_from_slice(&16000u32.to_le_bytes());
        fmt.extend_from_slice(&2u16.to_le_bytes());
        fmt.extend_from_slice(&16u16.to_le_bytes());
        let mut audio = chunk(b"strh", b"auds");
        audio.extend(chunk(b"strf", &fmt));
        let mut header = list(b"strl", &chunk(b"strh", b"vids"));
        header.extend(list(b"strl", &audio));
        let mut data = chunk(b"00dc", b"frame");
        if let Some(packet) = packet {
            data.extend(chunk(b"01wb", packet));
        }
        let mut body = b"AVI ".to_vec();
        body.extend(list(b"hdrl", &header));
        body.extend(list(b"movi", &list(b"rec ", &data)));
        chunk(b"RIFF", &body)
    }

    #[test]
    fn interleaved_stream_and_sample_clock() {
        let pcm = extract(&avi(1, Some(&[1, 2, 3, 4]))).unwrap().unwrap();
        assert_eq!(pcm.samples, [1, 2, 3, 4]);
        assert_eq!(pcm.frame_at(Duration::from_micros(125)), 1);
        assert_eq!(pcm.frame_at(Duration::from_secs(5)), 2);
    }
    #[test]
    fn rejects_inconsistent_pcm_format_before_sample_allocation() {
        let mut bytes = avi(1, Some(&[1, 2]));
        let at = bytes.windows(4).position(|part| part == b"strf").unwrap() + 8;
        for (offset, replacement) in [(2, 0_u16), (12, 1_u16), (14, 12_u16)] {
            let mut bad = bytes.clone();
            bad[at + offset..at + offset + 2].copy_from_slice(&replacement.to_le_bytes());
            assert!(extract(&bad).is_err());
        }
        bytes[at + 8..at + 12].copy_from_slice(&1_u32.to_le_bytes());
        assert_eq!(extract(&bytes), Err(Error::Invalid));
    }

    #[test]
    fn rejects_bad_sizes_missing_samples_and_compression() {
        assert_eq!(extract(&avi(3, Some(&[1, 2]))), Err(Error::Unsupported));
        assert_eq!(extract(&avi(1, None)), Err(Error::Invalid));
        assert_eq!(extract(&avi(1, Some(&[1]))), Err(Error::Invalid));
        let mut cut = avi(1, Some(&[1, 2]));
        cut.pop();
        assert_eq!(extract(&cut), Err(Error::Invalid));
    }
}
