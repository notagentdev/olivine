//! Decode bounded Sun/NeXT AU audio on the file loader thread.
use super::{MAX_CHANNELS, MAX_DECODED, MAX_RATE, MIN_RATE, PlayerError, Samples, Wave, check_size, damaged, g711};

const MAGIC: &[u8; 4] = b".snd";
const UNSPECIFIED_SIZE: u32 = u32::MAX;
const ENCODING_MULAW: u32 = 1;
const ENCODING_ALAW: u32 = 27;
const ENCODING_PCM8: u32 = 2;
const ENCODING_PCM16: u32 = 3;
const ENCODING_PCM24: u32 = 4;
const ENCODING_PCM32: u32 = 5;
const LIMIT: usize = MAX_DECODED / size_of::<f32>();

fn be_u32(bytes: &[u8], at: usize) -> Option<u32> {
    let end = at.checked_add(4)?;
    <[u8; 4]>::try_from(bytes.get(at..end)?).ok().map(u32::from_be_bytes)
}

fn encoding_width(encoding: u32) -> Result<usize, PlayerError> {
    match encoding {
        ENCODING_PCM8 | ENCODING_MULAW | ENCODING_ALAW => Ok(1),
        ENCODING_PCM16 => Ok(2),
        ENCODING_PCM24 => Ok(3),
        ENCODING_PCM32 => Ok(4),
        other => Err(PlayerError::Unsupported(format!(
            "its AU encoding is {other}, and only signed PCM and G.711 A-law and mu-law are read"
        ))),
    }
}

/// Decode a Sun/NeXT AU file into the samples the device plays.
pub(super) fn decode(bytes: &[u8]) -> Result<Wave, PlayerError> {
    if bytes.get(..4) != Some(MAGIC.as_slice()) {
        return Err(PlayerError::NotWav);
    }
    let Some(offset) = be_u32(bytes, 4) else {
        return Err(damaged("the AU header is cut short"));
    };
    let Some(data_size) = be_u32(bytes, 8) else {
        return Err(damaged("the AU header is cut short"));
    };
    let Some(encoding) = be_u32(bytes, 12) else {
        return Err(damaged("the AU header is cut short"));
    };
    let Some(rate) = be_u32(bytes, 16) else {
        return Err(damaged("the AU header is cut short"));
    };
    let Some(channel_count) = be_u32(bytes, 20) else {
        return Err(damaged("the AU header is cut short"));
    };
    if offset < 24 {
        return Err(damaged("its AU data offset points into the header"));
    }
    let offset = usize::try_from(offset).map_err(|_| damaged("its AU data offset is invalid"))?;
    let channels = u16::try_from(channel_count)
        .map_err(|_| PlayerError::Unsupported("it holds more channels than a note can".to_owned()))?;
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
    if !(MIN_RATE..=MAX_RATE).contains(&rate) {
        return Err(PlayerError::Unsupported(format!(
            "its samples are {rate} a second, and only {MIN_RATE} to {MAX_RATE} a second are read"
        )));
    }
    let width = encoding_width(encoding)?;
    let frame_bytes =
        usize::from(channels).checked_mul(width).ok_or_else(|| damaged("its AU frame size is invalid"))?;
    let data_end = if data_size == UNSPECIFIED_SIZE {
        bytes.len()
    } else {
        let size = usize::try_from(data_size).map_err(|_| damaged("its AU data size is invalid"))?;
        offset.checked_add(size).ok_or_else(|| damaged("its AU data size is invalid"))?
    };
    let data = bytes.get(offset..data_end).ok_or_else(|| damaged("its AU data runs past the end of the file"))?;
    if data.len() % frame_bytes != 0 {
        return Err(damaged("its AU samples end inside a frame"));
    }
    if data.is_empty() {
        return Err(damaged("it holds no samples, and a note needs some to play"));
    }
    check_size(data.len(), width)?;
    let samples = if matches!(encoding, ENCODING_ALAW | ENCODING_MULAW) {
        Samples::Pcm16(data.iter().map(|byte| g711(*byte, encoding == ENCODING_ALAW)).collect())
    } else {
        decode_samples(data, width)?
    };
    Ok(Wave { rate, channels, samples })
}

fn decode_samples(data: &[u8], width: usize) -> Result<Samples, PlayerError> {
    let count = data.len() / width;
    if count > LIMIT {
        return Err(PlayerError::Unsupported("the decoded AU exceeds the sample limit".to_owned()));
    }
    let mut samples = Vec::with_capacity(count);
    match width {
        1 => samples.extend(data.iter().map(|byte| f32::from(i8::from_ne_bytes([*byte])) / 128.0)),
        2 => {
            for pair in data.chunks_exact(2) {
                let Ok(pair) = <[u8; 2]>::try_from(pair) else { continue };
                samples.push(f32::from(i16::from_be_bytes(pair)) / 32_768.0);
            }
        }
        3 => {
            for triple in data.chunks_exact(3) {
                let Ok(triple) = <[u8; 3]>::try_from(triple) else { continue };
                let [high, middle, low] = triple;
                let sign = if high & 0x80 == 0 { 0x00 } else { 0xff };
                let value = i32::from_be_bytes([sign, high, middle, low]);
                samples.push(value as f32 / 8_388_608.0);
            }
        }
        4 => {
            for quad in data.chunks_exact(4) {
                let Ok(quad) = <[u8; 4]>::try_from(quad) else { continue };
                samples.push(i32::from_be_bytes(quad) as f32 / 2_147_483_648.0);
            }
        }
        _ => return Err(PlayerError::Unsupported("its AU sample width is not read".to_owned())),
    }
    Ok(Samples::Float(samples))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn au(channels: u32, rate: u32, encoding: u32, samples: &[u8], size: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&24_u32.to_be_bytes());
        bytes.extend_from_slice(&size.to_be_bytes());
        bytes.extend_from_slice(&encoding.to_be_bytes());
        bytes.extend_from_slice(&rate.to_be_bytes());
        bytes.extend_from_slice(&channels.to_be_bytes());
        bytes.extend_from_slice(samples);
        bytes
    }

    fn sample(wave: &Wave, index: usize) -> f32 {
        match &wave.samples {
            Samples::Float(samples) => samples[index],
            Samples::Pcm16(samples) => f32::from(samples[index]) / 32_768.0,
        }
    }

    #[test]
    fn reads_signed_big_endian_pcm_at_supported_widths() {
        let bytes = au(1, 44_100, ENCODING_PCM8, &[0x00, 0x80, 0x7f], 3);
        let wave = decode(&bytes).expect("8-bit AU is read");
        assert_eq!((wave.rate, wave.channels, wave.frames()), (44_100, 1, 3));
        assert_eq!(sample(&wave, 0), 0.0);
        assert_eq!(sample(&wave, 1), -1.0);

        let bytes = au(2, 48_000, ENCODING_PCM16, &[0x40, 0x00, 0xc0, 0x00], 4);
        let wave = decode(&bytes).expect("16-bit AU is read");
        assert_eq!((wave.rate, wave.channels, wave.frames()), (48_000, 2, 1));
        assert_eq!(sample(&wave, 0), 0.5);
        assert_eq!(sample(&wave, 1), -0.5);

        let bytes = au(1, 44_100, ENCODING_PCM24, &[0x80, 0x00, 0x00], 3);
        let wave = decode(&bytes).expect("24-bit AU is read");
        assert_eq!(sample(&wave, 0), -1.0);
        let bytes = au(1, 44_100, ENCODING_PCM32, &[0x80, 0x00, 0x00, 0x00], 4);
        let wave = decode(&bytes).expect("32-bit AU is read");
        assert_eq!(sample(&wave, 0), -1.0);
    }

    #[test]
    fn accepts_unspecified_size_and_skips_annotations() {
        let mut bytes = au(1, 44_100, ENCODING_PCM8, &[0x10], UNSPECIFIED_SIZE);
        bytes[4..8].copy_from_slice(&26_u32.to_be_bytes());
        bytes.insert(24, 0xaa);
        bytes.insert(25, 0xbb);
        let wave = decode(&bytes).expect("an AU with annotations is read");
        assert_eq!(wave.frames(), 1);
        assert_eq!(sample(&wave, 0), 16.0 / 128.0);
    }

    #[test]
    fn refuses_bad_headers_offsets_and_incomplete_frames() {
        let mut bytes = au(1, 44_100, ENCODING_PCM8, &[0x10], 1);
        bytes[0..4].copy_from_slice(b"nope");
        assert_eq!(decode(&bytes), Err(PlayerError::NotWav));

        let mut bytes = au(1, 44_100, ENCODING_PCM8, &[0x10], 1);
        bytes[4..8].copy_from_slice(&23_u32.to_be_bytes());
        assert!(matches!(decode(&bytes), Err(PlayerError::Damaged(_))));

        let mut bytes = au(2, 44_100, ENCODING_PCM16, &[0x10], 2);
        bytes[8..12].copy_from_slice(&3_u32.to_be_bytes());
        assert!(matches!(decode(&bytes), Err(PlayerError::Damaged(_))));
    }

    #[test]
    fn reads_g711_and_rejects_truncated_or_incomplete_frames() {
        let wave = decode(&au(2, 8_000, ENCODING_MULAW, &[0xff, 0x7f, 0x80, 0x00], 4)).unwrap();
        assert_eq!((wave.frames(), wave.duration()), (2, std::time::Duration::from_micros(250)));
        assert_eq!(wave.samples, Samples::Pcm16(vec![0, 0, 32124, -32124]));
        let wave = decode(&au(2, 8_000, ENCODING_ALAW, &[0xd5, 0x55, 0xaa, 0x2a], 4)).unwrap();
        assert_eq!(wave.samples, Samples::Pcm16(vec![8, -8, 32256, -32256]));
        assert!(matches!(decode(&au(2, 8_000, ENCODING_ALAW, &[0xd5], 1)), Err(PlayerError::Damaged(_))));
        assert!(matches!(decode(&au(2, 8_000, ENCODING_MULAW, &[0xff, 0x7f], 4)), Err(PlayerError::Damaged(_))));
    }

    #[test]
    fn refuses_unsupported_encodings_rates_and_channels() {
        let bytes = au(1, 44_100, 6, &[0x10], 1);
        assert!(matches!(decode(&bytes), Err(PlayerError::Unsupported(_))));
        let bytes = au(1, 192_001, ENCODING_PCM8, &[0x10], 1);
        assert!(matches!(decode(&bytes), Err(PlayerError::Unsupported(_))));
        let bytes = au(3, 44_100, ENCODING_PCM8, &[0x10], 1);
        assert!(matches!(decode(&bytes), Err(PlayerError::Unsupported(_))));
    }
}
