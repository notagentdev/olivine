//! A WAV file: the header in front of a recording and the samples behind it.
//!
//! The format is the plainest one there is: 16 bit samples, channels interleaved, no compression.

use std::time::Duration;

/// The bytes in front of the samples: `RIFF`, the sizes, the format and `data`.
pub(crate) const HEADER: usize = 44;

/// The most sample bytes a WAV file can hold: its sizes are 32 bit wide.
pub(crate) const MAX_DATA: u64 = 0xFFFF_0000;

/// What a microphone delivers: how many samples a second, in how many channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RecordFormat {
    pub(crate) sample_rate: u32,
    pub(crate) channels: u16,
}

impl RecordFormat {
    /// The sample bytes of one frame: every channel, 16 bits each. A file cut anywhere else is
    /// a file whose channels are out of step.
    pub(crate) fn frame_bytes(self) -> usize {
        usize::from(self.channels.max(1)).saturating_mul(2)
    }

    /// The sample bytes of one second: 16 bits a sample, the channels interleaved.
    fn bytes_per_second(self) -> u64 {
        u64::from(self.sample_rate).saturating_mul(self.frame_bytes() as u64)
    }

    /// How long `bytes` of samples of this format play.
    pub(crate) fn duration(self, bytes: u64) -> Duration {
        Duration::from_millis(bytes.saturating_mul(1000) / self.bytes_per_second().max(1))
    }
}

/// The header of a WAV file holding `data` bytes of samples.
pub(crate) fn header(format: RecordFormat, data: u32) -> Vec<u8> {
    let channels = format.channels.max(1);
    let rate = format.sample_rate.max(1);
    let block = u32::from(channels).saturating_mul(2);
    let byte_rate = rate.saturating_mul(block);
    let mut header = Vec::with_capacity(HEADER);
    header.extend_from_slice(b"RIFF");
    header.extend_from_slice(&data.saturating_add(36).to_le_bytes());
    header.extend_from_slice(b"WAVEfmt ");
    header.extend_from_slice(&16u32.to_le_bytes());
    header.extend_from_slice(&1u16.to_le_bytes());
    header.extend_from_slice(&channels.to_le_bytes());
    header.extend_from_slice(&rate.to_le_bytes());
    header.extend_from_slice(&byte_rate.to_le_bytes());
    header.extend_from_slice(&u16::try_from(block).unwrap_or(u16::MAX).to_le_bytes());
    header.extend_from_slice(&16u16.to_le_bytes());
    header.extend_from_slice(b"data");
    header.extend_from_slice(&data.to_le_bytes());
    header
}

/// The samples as 16 bit little endian, cut into what the format can hold.
pub(crate) fn pcm16(samples: &[f32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(samples.len() * 2);
    for sample in samples {
        let value = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes
}
