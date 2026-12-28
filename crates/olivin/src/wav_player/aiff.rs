//! Decode uncompressed AIFF on the file loader thread, with the same limits as WAV.
use super::{MAX_CHANNELS, MAX_DECODED, PlayerError, Samples, Wave, check_size, damaged};

const FORM: &[u8] = b"FORM";
const AIFF: &[u8] = b"AIFF";
const AIFC: &[u8] = b"AIFC";
const COMM: &[u8] = b"COMM";
const SSND: &[u8] = b"SSND";

/// The maximum number of decoded floating point samples held in memory.
const LIMIT: usize = MAX_DECODED / size_of::<f32>();

fn be_u16(bytes: &[u8], at: usize) -> Option<u16> {
    let end = at.checked_add(2)?;
    <[u8; 2]>::try_from(bytes.get(at..end)?).ok().map(u16::from_be_bytes)
}

fn be_u32(bytes: &[u8], at: usize) -> Option<u32> {
    let end = at.checked_add(4)?;
    <[u8; 4]>::try_from(bytes.get(at..end)?).ok().map(u32::from_be_bytes)
}

/// Read the 80-bit extended integer used for an AIFF sample rate.
///
/// AIFF stores the exponent and mantissa separately, while this format only
/// accepts the two common integer rates. Its sample-rate convention uses the
/// mantissa as an integer and exponent 16446 as the unscaled rate. All shifts
/// and conversions below are checked, so malformed or enormous rates cannot
/// overflow or cause an excessive allocation.
fn sample_rate(bytes: &[u8]) -> Result<u32, PlayerError> {
    let Some(extended) = bytes.get(..10) else {
        return Err(damaged("the sample rate is missing"));
    };
    let Some(&first) = extended.first() else {
        return Err(damaged("the sample rate is missing"));
    };
    let Some(&second) = extended.get(1) else {
        return Err(damaged("the sample rate is missing"));
    };
    if first & 0x80 != 0 {
        return Err(damaged("the sample rate is negative"));
    }
    let exponent = u32::from((u16::from(first & 0x7f) << 8) | u16::from(second));
    let mut mantissa = 0_u64;
    for byte in extended.iter().skip(2) {
        mantissa = (mantissa << 8) | u64::from(*byte);
    }
    let shift = exponent as i32 - 16_446;
    let rate = if shift >= 0 {
        let shift = u32::try_from(shift).map_err(|_| damaged("the sample rate is invalid"))?;
        let shifted = (mantissa as u128).checked_shl(shift).ok_or_else(|| damaged("the sample rate is invalid"))?;
        u64::try_from(shifted).map_err(|_| damaged("the sample rate is invalid"))?
    } else {
        let shift = shift
            .checked_neg()
            .and_then(|shift| u32::try_from(shift).ok())
            .ok_or_else(|| damaged("the sample rate is invalid"))?;
        if shift >= u64::BITS {
            return Err(damaged("the sample rate is invalid"));
        }
        let divisor = 1_u64 << shift;
        if mantissa % divisor != 0 {
            return Err(damaged("the sample rate is not an integer"));
        }
        mantissa / divisor
    };
    match rate {
        44_100 => Ok(44_100),
        48_000 => Ok(48_000),
        other => {
            Err(PlayerError::Unsupported(format!("its sample rate is {other}, and only 44100 and 48000 are read")))
        }
    }
}

fn sample_width(bits: u16) -> Result<usize, PlayerError> {
    match bits {
        8 => Ok(1),
        16 => Ok(2),
        24 => Ok(3),
        other => Err(PlayerError::Unsupported(format!(
            "its samples are {other} bits wide, and only 8, 16 and 24 bit ones are read"
        ))),
    }
}

/// Decode an uncompressed AIFF file.
pub(super) fn decode(bytes: &[u8]) -> Result<Wave, PlayerError> {
    if bytes.get(..4) != Some(FORM) {
        return Err(PlayerError::NotWav);
    }
    let Some(size) = be_u32(bytes, 4) else {
        return Err(damaged("the FORM header is cut short"));
    };
    if bytes.get(8..12) == Some(AIFC) {
        return Err(PlayerError::Unsupported("compressed AIFF files are not read".to_owned()));
    }
    if bytes.get(8..12) != Some(AIFF) {
        return Err(PlayerError::NotWav);
    }
    let expected = usize::try_from(size).map_err(|_| damaged("the FORM size is invalid"))?;
    if expected != bytes.len().saturating_sub(8) {
        return Err(damaged("the FORM size does not match the file"));
    }

    let mut comm = None;
    let mut ssnd = None;
    let mut at = 12_usize;
    while at < bytes.len() {
        let Some(name) = bytes.get(at..at.saturating_add(4)) else {
            return Err(damaged("a chunk header is cut short"));
        };
        let Some(chunk_size) = be_u32(bytes, at.saturating_add(4)) else {
            return Err(damaged("a chunk header is cut short"));
        };
        let start = at.saturating_add(8);
        let size = usize::try_from(chunk_size).map_err(|_| damaged("a chunk size is invalid"))?;
        let end = start.checked_add(size).ok_or_else(|| damaged("a chunk is longer than the file"))?;
        let body = bytes.get(start..end).ok_or_else(|| damaged("a chunk runs past the end of the file"))?;
        match name {
            COMM => {
                if comm.is_some() {
                    return Err(damaged("it holds two COMM chunks"));
                }
                comm = Some(body);
            }
            SSND => {
                if ssnd.is_some() {
                    return Err(damaged("it holds two SSND chunks"));
                }
                ssnd = Some(body);
            }
            _ => {}
        }
        let padded = end.checked_add(size & 1).ok_or_else(|| damaged("a chunk is longer than the file"))?;
        if padded > bytes.len() {
            return Err(damaged("a chunk's padding runs past the end of the file"));
        }
        at = padded;
    }

    let comm = comm.ok_or_else(|| damaged("it has no COMM chunk"))?;
    let ssnd = ssnd.ok_or_else(|| damaged("it has no SSND chunk"))?;
    if comm.len() != 18 {
        return Err(damaged("the COMM chunk has an invalid size"));
    }
    let Some(channels) = be_u16(comm, 0) else {
        return Err(damaged("the COMM chunk is too short"));
    };
    let Some(frames) = be_u32(comm, 2) else {
        return Err(damaged("the COMM chunk is too short"));
    };
    let Some(bits) = be_u16(comm, 6) else {
        return Err(damaged("the COMM chunk is too short"));
    };
    let rate = sample_rate(comm.get(8..18).ok_or_else(|| damaged("the COMM chunk is too short"))?)?;
    if !(1..=MAX_CHANNELS).contains(&channels) {
        return Err(PlayerError::Unsupported(format!(
            "it holds {channels} channels, and only one to {MAX_CHANNELS} are read"
        )));
    }
    if channels > 2 {
        return Err(PlayerError::Unsupported(format!(
            "it holds {channels} channels, and only mono and stereo are read"
        )));
    }
    let width = sample_width(bits)?;

    let Some(offset) = be_u32(ssnd, 0) else {
        return Err(damaged("the SSND chunk is too short"));
    };
    let offset = usize::try_from(offset).map_err(|_| damaged("the SSND offset is invalid"))?;
    let data_start = 8_usize.checked_add(offset).ok_or_else(|| damaged("the SSND offset is invalid"))?;
    let data = ssnd.get(data_start..).ok_or_else(|| damaged("the SSND offset runs past its chunk"))?;
    let frame_bytes = usize::from(channels).checked_mul(width).ok_or_else(|| damaged("the frame size is invalid"))?;
    let expected_bytes = usize::try_from(frames)
        .ok()
        .and_then(|frames| frames.checked_mul(frame_bytes))
        .ok_or_else(|| damaged("the sample count is invalid"))?;
    if data.len() != expected_bytes {
        return Err(damaged(format!(
            "it holds {} bytes of samples, but its {frames} frames need {expected_bytes}",
            data.len()
        )));
    }
    check_size(data.len(), width)?;
    let samples = decode_samples(data, bits)?;
    Ok(Wave { rate, channels, samples })
}

fn decode_samples(data: &[u8], bits: u16) -> Result<Samples, PlayerError> {
    if bits == 16 {
        let count = data.len() / 2;
        if count > LIMIT {
            return Err(PlayerError::Unsupported("the decoded AIFF exceeds the sample limit".to_owned()));
        }
        let mut samples = Vec::with_capacity(count);
        for pair in data.chunks_exact(2) {
            let Ok(pair) = <[u8; 2]>::try_from(pair) else { continue };
            samples.push(i16::from_be_bytes(pair));
        }
        return Ok(Samples::Pcm16(samples));
    }

    let count = data.len() / usize::from(bits / 8);
    if count > LIMIT {
        return Err(PlayerError::Unsupported("the decoded AIFF exceeds the sample limit".to_owned()));
    }
    let mut samples = Vec::with_capacity(count);
    if bits == 8 {
        samples.extend(data.iter().map(|byte| f32::from(i8::from_ne_bytes([*byte])) / 128.0));
    } else {
        for triple in data.chunks_exact(3) {
            let Ok(triple) = <[u8; 3]>::try_from(triple) else { continue };
            let [high, middle, low] = triple;
            let sign = if high & 0x80 == 0 { 0x00 } else { 0xff };
            let value = i32::from_be_bytes([sign, high, middle, low]);
            samples.push(value as f32 / 8_388_608.0);
        }
    }
    Ok(Samples::Float(samples))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extended_rate(rate: u32) -> [u8; 10] {
        // AIFF's 80-bit extended number has a 15-bit exponent and a 64-bit
        // integer mantissa. These two rates have an exact representation.
        match rate {
            44_100 => [0x40, 0x0e, 0xac, 0x44, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
            48_000 => [0x40, 0x0e, 0xbb, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
            _ => unreachable!(),
        }
    }

    fn aiff(channels: u16, frames: u32, bits: u16, rate: u32, samples: &[u8]) -> Vec<u8> {
        let mut chunks = Vec::new();
        chunks.extend_from_slice(COMM);
        chunks.extend_from_slice(&18_u32.to_be_bytes());
        chunks.extend_from_slice(&channels.to_be_bytes());
        chunks.extend_from_slice(&frames.to_be_bytes());
        chunks.extend_from_slice(&bits.to_be_bytes());
        chunks.extend_from_slice(&extended_rate(rate));
        chunks.extend_from_slice(SSND);
        let ssnd_size = 8 + samples.len() as u32;
        chunks.extend_from_slice(&ssnd_size.to_be_bytes());
        chunks.extend_from_slice(&0_u32.to_be_bytes());
        chunks.extend_from_slice(&0_u32.to_be_bytes());
        chunks.extend_from_slice(samples);
        if samples.len() & 1 != 0 {
            chunks.push(0);
        }

        let mut bytes = Vec::new();
        bytes.extend_from_slice(FORM);
        bytes.extend_from_slice(&((4 + chunks.len()) as u32).to_be_bytes());
        bytes.extend_from_slice(AIFF);
        bytes.extend_from_slice(&chunks);
        bytes
    }

    fn sample(samples: &Samples, index: usize) -> f32 {
        match samples {
            Samples::Pcm16(samples) => f32::from(samples[index]) / 32_768.0,
            Samples::Float(samples) => samples[index],
        }
    }

    #[test]
    fn reads_mono_and_stereo_pcm_at_the_accepted_rates() {
        let mono = aiff(1, 2, 8, 44_100, &[0x00, 0x80]);
        let wave = decode(&mono).expect("mono AIFF is read");
        assert_eq!((wave.rate, wave.channels, wave.frames()), (44_100, 1, 2));
        assert_eq!(sample(&wave.samples, 0), 0.0);
        assert_eq!(sample(&wave.samples, 1), -1.0);

        let stereo = aiff(2, 1, 16, 48_000, &[0x40, 0x00, 0xc0, 0x00]);
        let wave = decode(&stereo).expect("stereo AIFF is read");
        assert_eq!((wave.rate, wave.channels, wave.frames()), (48_000, 2, 1));
        assert_eq!(sample(&wave.samples, 0), 0.5);
        assert_eq!(sample(&wave.samples, 1), -0.5);
    }

    #[test]
    fn reads_sign_extended_twenty_four_bit_samples() {
        let bytes = aiff(1, 3, 24, 44_100, &[0x00, 0x00, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x01]);
        let wave = decode(&bytes).expect("24-bit AIFF is read");
        assert_eq!(wave.frames(), 3);
        assert_eq!(sample(&wave.samples, 0), 0.0);
        assert_eq!(sample(&wave.samples, 1), -1.0);
        assert_eq!(sample(&wave.samples, 2), 1.0 / 8_388_608.0);
    }

    #[test]
    fn refuses_compressed_and_unknown_forms() {
        let mut compressed = aiff(1, 0, 8, 44_100, &[]);
        compressed[8..12].copy_from_slice(AIFC);
        assert!(matches!(decode(&compressed), Err(PlayerError::Unsupported(_))));
        let mut unknown = aiff(1, 0, 8, 44_100, &[]);
        unknown[8..12].copy_from_slice(b"WAVE");
        assert_eq!(decode(&unknown), Err(PlayerError::NotWav));
    }

    #[test]
    fn refuses_inconsistent_frames_offsets_and_sizes() {
        let wrong_frames = aiff(1, 2, 8, 44_100, &[0]);
        assert!(matches!(decode(&wrong_frames), Err(PlayerError::Damaged(_))));
        let wrong_form_size = aiff(1, 0, 8, 44_100, &[]);
        let mut wrong_form_size = wrong_form_size;
        wrong_form_size[4..8].copy_from_slice(&0_u32.to_be_bytes());
        assert!(matches!(decode(&wrong_form_size), Err(PlayerError::Damaged(_))));
        let bad_offset = aiff(1, 1, 8, 44_100, &[0]);
        let mut bad_offset = bad_offset;
        let ssnd = bad_offset.windows(4).position(|part| part == SSND).expect("SSND chunk");
        bad_offset[ssnd + 8..ssnd + 12].copy_from_slice(&1_u32.to_be_bytes());
        assert!(matches!(decode(&bad_offset), Err(PlayerError::Damaged(_))));
    }

    #[test]
    fn refuses_other_rates_widths_and_channel_counts() {
        let mut rate = aiff(1, 0, 8, 44_100, &[]);
        // 96 kHz is an integer, but not one of the accepted rates.
        rate[28..38].copy_from_slice(&[0x40, 0x0f, 0xbb, 0x80, 0, 0, 0, 0, 0, 0]);
        assert!(matches!(decode(&rate), Err(PlayerError::Unsupported(_))));
        let channels = aiff(3, 0, 8, 44_100, &[]);
        assert!(matches!(decode(&channels), Err(PlayerError::Unsupported(_))));
        let width = aiff(1, 0, 32, 44_100, &[]);
        assert!(matches!(decode(&width), Err(PlayerError::Unsupported(_))));
    }
}
