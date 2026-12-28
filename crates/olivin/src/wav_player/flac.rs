//! Decode FLAC on the file loader thread, with the same memory limit as WAV.
use super::{MAX_CHANNELS, MAX_DECODED, MAX_RATE, MIN_RATE, PlayerError, Samples, Wave, damaged};
use claxon::{FlacReader, FlacReaderOptions};
use std::io::Cursor;

const LIMIT: usize = MAX_DECODED / size_of::<f32>();

fn sample_count(frames: Option<u64>, channels: u16) -> Result<Option<usize>, PlayerError> {
    let Some(frames) = frames else { return Ok(None) };
    let count = usize::try_from(frames).ok().and_then(|n| n.checked_mul(usize::from(channels)));
    count.filter(|n| *n <= LIMIT).map(Some).ok_or_else(too_large)
}

fn too_large() -> PlayerError {
    PlayerError::Unsupported("the decoded FLAC exceeds the sample limit".into())
}

fn refused(error: claxon::Error) -> PlayerError {
    match error {
        claxon::Error::Unsupported(feature) => PlayerError::Unsupported(format!("unsupported FLAC feature: {feature}")),
        other => damaged(other.to_string()),
    }
}

pub(super) fn decode(bytes: &[u8]) -> Result<Wave, PlayerError> {
    let options = FlacReaderOptions { metadata_only: false, read_vorbis_comment: false };
    let mut reader = FlacReader::new_ext(Cursor::new(bytes), options).map_err(refused)?;
    let info = reader.streaminfo();
    let rate = info.sample_rate;
    let channels = u16::try_from(info.channels).map_err(|_| damaged("invalid channel count"))?;
    if !(MIN_RATE..=MAX_RATE).contains(&rate) || !(1..=MAX_CHANNELS).contains(&channels) {
        return Err(PlayerError::Unsupported("unsupported FLAC sample rate or channel count".into()));
    }
    if !(4..=32).contains(&info.bits_per_sample) {
        return Err(damaged("invalid FLAC sample width"));
    }
    // Claxon 0.4 needs a width encoded in the frame header.
    if !matches!(info.bits_per_sample, 8 | 12 | 16 | 20 | 24) {
        return Err(PlayerError::Unsupported("unsupported FLAC sample width".into()));
    }
    let count = sample_count(info.samples, channels)?;
    let scale = (1_u32 << (info.bits_per_sample - 1)) as f32;
    let mut samples = Vec::new();
    for sample in reader.samples() {
        let value = sample.map_err(refused)?;
        if samples.len() >= LIMIT {
            return Err(too_large());
        }
        if count.is_some_and(|expected| samples.len() >= expected) {
            return Err(damaged("extra samples after the declared FLAC frames"));
        }
        samples.push((value as f32 / scale).clamp(-1., 1.));
    }
    if samples.is_empty()
        || !samples.len().is_multiple_of(usize::from(channels))
        || count.is_some_and(|n| n != samples.len())
    {
        return Err(damaged("missing FLAC samples"));
    }
    Ok(Wave { rate, channels, samples: Samples::Float(samples) })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinguishes_unsupported_features_from_corrupt_audio() {
        assert!(matches!(refused(claxon::Error::Unsupported("frame")), PlayerError::Unsupported(_)));
        assert!(matches!(decode(b"fLaC"), Err(PlayerError::Damaged(_))));
        let mut wide = crate::wav_player::FLAC_IMPULSE.to_vec();
        // STREAMINFO packs the sample width minus one into five bits at offset 20.
        wide[20] |= 1;
        wide[21] |= 0xf0;
        assert!(matches!(decode(&wide), Err(PlayerError::Unsupported(_))));
    }

    #[test]
    fn flac_limits_count_channels_and_reject_overflow() {
        assert_eq!(sample_count(None, 2).unwrap(), None);
        assert_eq!(sample_count(Some(32), 2).unwrap(), Some(64));
        assert!(sample_count(Some(LIMIT as u64), 2).is_err());
        assert!(sample_count(Some(u64::MAX), 8).is_err());
    }
}
