//! Playing a note's PCM WAV file through the default output device.
//!
//! Only what the recorder writes is read: 16-bit little-endian PCM samples,
//! one to eight channels, 8_000 to 192_000 samples a second, at most 64 MiB of
//! samples. Every chunk length is checked against the bytes that are really
//! there, so a cut file is refused instead of read; the size in the RIFF
//! header is not trusted. The stream asks for the output device's own sample
//! format, rate and channel count. The note is resampled by advancing a fixed
//! point position, and its channels are mixed to the device's channels inside
//! the callback, which allocates and waits for nothing. Dropping the player
//! stops the stream.
//!
//! These are the limits, and none of them is silent: a file outside them is
//! refused with a sentence that says why.
//!
//! - Sample width: 16 bits only. 8, 24 and 32 bit samples, and floating point
//!   ones, are not read.
//! - Encoding: plain PCM (format tag 1). `WAVE_FORMAT_EXTENSIBLE` and
//!   compressed files such as ADPCM or MP3 in a WAV container are not read.
//! - Channels: one to eight in the file. The device's own count may differ;
//!   mono is copied to every device channel, many channels are mixed together
//!   for a mono device, and otherwise channels are picked in order.
//! - Rate: 8_000 to 192_000 samples a second. The device's rate may differ:
//!   the note is read at a step that keeps its pitch and its length.
//! - Size: 64 MiB of samples, about six minutes of stereo at 44.1 kHz, because
//!   the samples are held decoded in memory while the note plays.
//! - Hardware: a device whose default sample format is not `f32`, `i16`,
//!   `u16` or `i32` is refused, and so is a machine with no output device.
//! - Seeking is to a whole frame, and a note that has played to its end stays
//!   finished until it is played again or seeks back.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, Stream, StreamConfig};

/// Four bytes that name a RIFF chunk.
const RIFF: &[u8] = b"RIFF";
/// The form type of a WAV file.
const WAVE: &[u8] = b"WAVE";
/// The chunk that holds the format of the samples.
const FMT: &[u8] = b"fmt ";
/// The chunk that holds the samples themselves.
const DATA: &[u8] = b"data";

/// The most sample bytes a note may hold: 64 MiB, about six minutes of stereo
/// at 44.1 kHz.
const MAX_DATA: usize = 64 << 20;
/// The lowest rate of samples a note may hold.
const MIN_RATE: u32 = 8_000;
/// The highest rate of samples a note may hold.
const MAX_RATE: u32 = 192_000;
/// The most channels a note may hold.
const MAX_CHANNELS: u16 = 8;
/// The only sample width that is read.
const BITS: u16 = 16;
/// Samples converted in one pass of the callback, so it needs no allocation.
const CHUNK: usize = 1024;
/// A position in the note is fixed point with this many steps per frame, so
/// resampling keeps its exactness and needs no division per sample.
const STEP: u64 = 1 << 16;

/// The samples of one note, decoded and ready to be read at any rate.
#[derive(Debug, PartialEq, Eq)]
struct Wave {
    rate: u32,
    channels: u16,
    samples: Vec<i16>,
}

impl Wave {
    /// How many frames, one sample per channel, the note holds.
    fn frames(&self) -> usize {
        self.samples.len() / usize::from(self.channels.max(1))
    }

    fn duration(&self) -> Duration {
        millis(self.frames(), self.rate)
    }

    /// Sample `channel` of frame `frame`, as the `-1.0` to `1.0` the device
    /// wants. A frame or channel that is not there is silence.
    fn sample(&self, frame: usize, channel: usize) -> f32 {
        let at = frame.saturating_mul(usize::from(self.channels)).saturating_add(channel);
        match self.samples.get(at) {
            Some(sample) => f32::from(*sample) / 32768.0,
            None => 0.0,
        }
    }

    /// Sample `channel` `fraction` of the way from frame `frame` to frame
    /// `next`: what makes a note keep its pitch at another rate.
    fn between(&self, frame: usize, next: usize, fraction: f32, channel: usize) -> f32 {
        let first = self.sample(frame, channel);
        let second = self.sample(next, channel);
        first + (second - first) * fraction
    }
}

/// Why a note cannot be played.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PlayerError {
    /// The bytes do not start with a RIFF/WAVE header.
    NotWav,
    /// The bytes are a WAV file that is cut short or contradicts itself.
    Damaged(String),
    /// The file is a WAV file of a kind this player does not read.
    Unsupported(String),
    /// The output device refused the stream.
    Device(String),
}

impl std::fmt::Display for PlayerError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PlayerError::NotWav => formatter.write_str("these bytes are not a WAV file"),
            PlayerError::Damaged(reason) => write!(formatter, "the WAV file is damaged: {reason}"),
            PlayerError::Unsupported(reason) => write!(formatter, "this WAV file cannot be played: {reason}"),
            PlayerError::Device(reason) => write!(formatter, "the audio device failed: {reason}"),
        }
    }
}

impl std::error::Error for PlayerError {}

fn damaged(reason: impl Into<String>) -> PlayerError {
    PlayerError::Damaged(reason.into())
}

/// The four bytes of a chunk name at `at`, when the bytes are there.
fn tag(bytes: &[u8], at: usize) -> Option<&[u8]> {
    let end = at.checked_add(4)?;
    bytes.get(at..end)
}

/// The little-endian 32-bit word at `at`, when the bytes are there.
fn word(bytes: &[u8], at: usize) -> Option<u32> {
    let end = at.checked_add(4)?;
    <[u8; 4]>::try_from(bytes.get(at..end)?).ok().map(u32::from_le_bytes)
}

/// The little-endian 16-bit word at `at`, when the bytes are there.
fn half(bytes: &[u8], at: usize) -> Option<u16> {
    let end = at.checked_add(2)?;
    <[u8; 2]>::try_from(bytes.get(at..end)?).ok().map(u16::from_le_bytes)
}

/// What the `fmt ` chunk of a WAV file says the samples are.
struct Format {
    rate: u32,
    channels: u16,
}

fn read_format(body: &[u8]) -> Result<Format, PlayerError> {
    let short = || damaged("the format chunk is too short");
    let Some(kind) = half(body, 0) else { return Err(short()) };
    let Some(channels) = half(body, 2) else { return Err(short()) };
    let Some(rate) = word(body, 4) else { return Err(short()) };
    let Some(bits) = half(body, 14) else { return Err(short()) };
    if kind == 0xFFFE {
        return Err(PlayerError::Unsupported("it is WAVE_FORMAT_EXTENSIBLE".to_owned()));
    }
    if kind != 1 {
        return Err(PlayerError::Unsupported(format!("it is WAV format {kind}, and only PCM is read")));
    }
    if channels == 0 || channels > MAX_CHANNELS {
        return Err(PlayerError::Unsupported(format!(
            "it holds {channels} channels, and only one to {MAX_CHANNELS} are read"
        )));
    }
    if !(MIN_RATE..=MAX_RATE).contains(&rate) {
        return Err(PlayerError::Unsupported(format!(
            "its samples are {rate} a second, and only {MIN_RATE} to {MAX_RATE} are read"
        )));
    }
    if bits != BITS {
        return Err(PlayerError::Unsupported(format!(
            "its samples are {bits} bits wide, and only {BITS} bit samples are read"
        )));
    }
    Ok(Format { rate, channels })
}

/// Read the samples out of the bytes of a PCM WAV file.
fn parse(bytes: &[u8]) -> Result<Wave, PlayerError> {
    if tag(bytes, 0) != Some(RIFF) {
        return Err(PlayerError::NotWav);
    }
    let head = bytes.get(..12).ok_or_else(|| damaged("it is too short to hold a header"))?;
    if tag(head, 8) != Some(WAVE) {
        return Err(PlayerError::NotWav);
    }
    let mut format = None;
    let mut samples = None;
    let mut at = 12;
    while bytes.len().saturating_sub(at) >= 8 {
        let Some(name) = tag(bytes, at) else { break };
        let Some(size) = word(bytes, at + 4) else { break };
        let start = at + 8;
        let end = start.checked_add(size as usize).ok_or_else(|| damaged("a chunk is longer than the file"))?;
        let body = bytes.get(start..end).ok_or_else(|| damaged("a chunk runs past the end of the file"))?;
        if name == FMT {
            if format.is_some() {
                return Err(damaged("it holds two format chunks"));
            }
            format = Some(read_format(body)?);
        } else if name == DATA {
            if samples.is_some() {
                return Err(damaged("it holds two sample chunks"));
            }
            samples = Some(body);
        }
        // A chunk is padded to an even length, and the pad byte is not counted.
        at = end.saturating_add(size as usize & 1);
    }
    let format = format.ok_or_else(|| damaged("it has no format chunk"))?;
    let data = samples.ok_or_else(|| damaged("it has no samples"))?;
    if data.len() > MAX_DATA {
        return Err(PlayerError::Unsupported(format!(
            "its samples take {} MiB, and at most {} MiB are read",
            data.len() >> 20,
            MAX_DATA >> 20
        )));
    }
    let frame = usize::from(format.channels) * 2;
    if data.len() % frame != 0 {
        return Err(damaged(format!(
            "it holds {} bytes of samples, which is not a whole number of {} channel frames",
            data.len(),
            format.channels
        )));
    }
    let samples =
        data.chunks_exact(2).filter_map(|pair| <[u8; 2]>::try_from(pair).ok().map(i16::from_le_bytes)).collect();
    Ok(Wave { rate: format.rate, channels: format.channels, samples })
}

/// What the stream callback reads: the note, where it is, and whether it plays.
struct Shared {
    wave: Wave,
    /// The device's channel count, one or more.
    channels: usize,
    /// How far the note moves per device frame, in fixed point.
    step: u64,
    playing: AtomicBool,
    finished: AtomicBool,
    /// Where the note is, in fixed point frames.
    position: AtomicU64,
    /// The first thing the device said when it failed.
    failure: Mutex<Option<String>>,
}

impl Shared {
    fn new(wave: Wave, rate: u32, channels: u16) -> Shared {
        let step = (u64::from(wave.rate) << 16) / u64::from(rate.max(1));
        Shared {
            wave,
            channels: usize::from(channels.max(1)),
            step: step.max(1),
            playing: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            position: AtomicU64::new(0),
            failure: Mutex::new(None),
        }
    }

    /// Fill `out` with the next frames: the note while it plays, silence
    /// otherwise, and the end is noticed in the buffer where it happens.
    fn fill(&self, out: &mut [f32]) {
        let playing = self.playing.load(Ordering::Relaxed);
        let frames = self.wave.frames();
        let mut at = self.position.load(Ordering::Relaxed);
        let mut starved = false;
        for slot in out.chunks_mut(self.channels) {
            let frame = frame_at(at);
            if !playing || frame >= frames {
                slot.fill(0.0);
                starved = true;
                continue;
            }
            self.mix(at, frame, slot);
            at = at.saturating_add(self.step);
        }
        self.position.store(at, Ordering::Relaxed);
        if playing && (starved || frame_at(at) >= frames) {
            self.playing.store(false, Ordering::Relaxed);
            self.finished.store(true, Ordering::Relaxed);
        }
    }

    /// Write one device frame: every channel of it, mixed from the note.
    fn mix(&self, position: u64, frame: usize, out: &mut [f32]) {
        let sources = usize::from(self.wave.channels.max(1));
        let devices = self.channels;
        let fraction = (position & (STEP - 1)) as f32 / STEP as f32;
        let next = frame.saturating_add(1).min(self.wave.frames().saturating_sub(1));
        for (channel, slot) in out.iter_mut().enumerate() {
            if devices == 1 && sources > 1 {
                let sum: f32 = (0..sources).map(|source| self.wave.between(frame, next, fraction, source)).sum();
                *slot = sum / sources as f32;
                continue;
            }
            let source = if devices == sources || sources == 1 {
                channel.min(sources - 1)
            } else {
                (channel * sources / devices).min(sources - 1)
            };
            *slot = self.wave.between(frame, next, fraction, source);
        }
    }

    fn position(&self) -> Duration {
        millis(frame_at(self.position.load(Ordering::Relaxed)), self.wave.rate)
    }

    /// Move to `to`, inside the note however far it asks to go.
    fn seek(&self, to: Duration) {
        let frames = u64::try_from(self.wave.frames()).unwrap_or(u64::MAX);
        let wanted = to.as_millis().saturating_mul(u128::from(self.wave.rate.max(1))) / 1000;
        let last = u64::try_from(wanted).unwrap_or(u64::MAX).min(frames);
        self.position.store(last << 16, Ordering::Relaxed);
        self.finished.store(last > 0 && last == frames, Ordering::Relaxed);
    }

    /// Take what the device said, keep the first sentence, and stop playing:
    /// the callback plays silence from here on.
    fn failed(&self, reason: String) {
        if let Ok(mut failure) = self.failure.lock()
            && failure.is_none()
        {
            *failure = Some(reason);
        }
        self.playing.store(false, Ordering::Relaxed);
    }

    fn failure(&self) -> Option<String> {
        self.failure.lock().ok().and_then(|failure| failure.clone())
    }
}

/// The frame that a fixed point position is in.
fn frame_at(position: u64) -> usize {
    usize::try_from(position >> 16).unwrap_or(usize::MAX)
}

/// How long `frames` last at `rate`.
fn millis(frames: usize, rate: u32) -> Duration {
    let frames = u64::try_from(frames).unwrap_or(u64::MAX);
    Duration::from_millis(frames.saturating_mul(1000) / u64::from(rate.max(1)))
}

/// A note that one output stream plays.
pub(crate) struct Player {
    shared: Arc<Shared>,
    stream: Option<Stream>,
}

impl Player {
    /// Open the bytes of a PCM WAV file on the default output device. This
    /// asks the device for its format but plays nothing until `play`.
    pub(crate) fn open(bytes: &[u8]) -> Result<Player, PlayerError> {
        let wave = parse(bytes)?;
        let device = cpal::default_host()
            .default_output_device()
            .ok_or_else(|| PlayerError::Device("there is no output device".to_owned()))?;
        let supported = device.default_output_config().map_err(|error| PlayerError::Device(error.to_string()))?;
        let config = supported.config();
        let shared = Arc::new(Shared::new(wave, supported.sample_rate().0, supported.channels()));
        let stream = match supported.sample_format() {
            SampleFormat::F32 => build::<f32>(&device, &config, &shared)?,
            SampleFormat::I16 => build::<i16>(&device, &config, &shared)?,
            SampleFormat::U16 => build::<u16>(&device, &config, &shared)?,
            SampleFormat::I32 => build::<i32>(&device, &config, &shared)?,
            other => {
                return Err(PlayerError::Unsupported(format!(
                    "the output device plays {other:?} samples, and only f32, i16, u16 and i32 are converted"
                )));
            }
        };
        Ok(Player { shared, stream: Some(stream) })
    }

    pub(crate) fn duration(&self) -> Duration {
        self.shared.wave.duration()
    }

    pub(crate) fn position(&self) -> Duration {
        self.shared.position()
    }

    pub(crate) fn is_playing(&self) -> bool {
        self.shared.playing.load(Ordering::Relaxed)
    }

    pub(crate) fn has_finished(&self) -> bool {
        self.shared.finished.load(Ordering::Relaxed)
    }

    /// What the device said when it failed, if it did.
    pub(crate) fn failure(&self) -> Option<String> {
        self.shared.failure()
    }

    /// Start playing, from the beginning when the end was reached.
    pub(crate) fn play(&self) -> Result<(), PlayerError> {
        if self.has_finished() {
            self.shared.seek(Duration::ZERO);
        }
        let Some(stream) = self.stream.as_ref() else {
            return Err(PlayerError::Device("the player was stopped".to_owned()));
        };
        stream.play().map_err(|error| PlayerError::Device(error.to_string()))?;
        self.shared.playing.store(true, Ordering::Relaxed);
        Ok(())
    }

    /// Stop playing and keep the place. The callback silences itself first,
    /// because not every device can pause its stream.
    pub(crate) fn pause(&self) {
        self.shared.playing.store(false, Ordering::Relaxed);
        if let Some(stream) = self.stream.as_ref() {
            let _ = stream.pause();
        }
    }

    /// Move to `to` while playing or not; the note stays inside its own length.
    pub(crate) fn seek(&self, to: Duration) {
        self.shared.seek(to);
    }

    /// Stop the stream and forget where the note was.
    pub(crate) fn stop(&mut self) {
        self.shared.playing.store(false, Ordering::Relaxed);
        self.shared.position.store(0, Ordering::Relaxed);
        self.shared.finished.store(false, Ordering::Relaxed);
        self.stream = None;
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Build the output stream that converts the note to the device's samples.
fn build<T>(device: &cpal::Device, config: &StreamConfig, shared: &Arc<Shared>) -> Result<Stream, PlayerError>
where
    T: SizedSample + FromSample<f32>,
{
    let samples = Arc::clone(shared);
    let failure = Arc::clone(shared);
    let mut converted = [0.0f32; CHUNK];
    device
        .build_output_stream::<T, _, _>(
            config,
            move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
                for chunk in out.chunks_mut(CHUNK) {
                    let Some(written) = converted.get_mut(..chunk.len()) else { continue };
                    samples.fill(written);
                    for (slot, sample) in chunk.iter_mut().zip(written.iter()) {
                        *slot = T::from_sample(*sample);
                    }
                }
            },
            move |error| failure.failed(error.to_string()),
            None,
        )
        .map_err(|error| PlayerError::Device(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bytes of a PCM WAV file of `samples`, with the header a recorder writes.
    fn wav(rate: u32, channels: u16, bits: u16, tag: u16, samples: &[i16]) -> Vec<u8> {
        let data: Vec<u8> = samples.iter().flat_map(|sample| sample.to_le_bytes()).collect();
        wav_with(rate, channels, bits, tag, &data)
    }

    fn wav_with(rate: u32, channels: u16, bits: u16, tag: u16, data: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(44 + data.len());
        bytes.extend_from_slice(RIFF);
        bytes.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        bytes.extend_from_slice(WAVE);
        bytes.extend_from_slice(FMT);
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&tag.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        let block = u32::from(channels.max(1)) * (u32::from(bits.max(8)) / 8);
        bytes.extend_from_slice(&rate.saturating_mul(block).to_le_bytes());
        bytes.extend_from_slice(&(block as u16).to_le_bytes());
        bytes.extend_from_slice(&bits.to_le_bytes());
        bytes.extend_from_slice(DATA);
        bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
        bytes.extend_from_slice(data);
        bytes
    }

    /// The same file with a five byte `LIST` chunk, and its even length pad,
    /// before the format chunk.
    fn with_list(bytes: Vec<u8>) -> Vec<u8> {
        let mut head = bytes;
        let tail = head.split_off(12);
        head.extend_from_slice(b"LIST");
        head.extend_from_slice(&5u32.to_le_bytes());
        head.extend_from_slice(b"INFOx");
        head.push(0);
        head.extend_from_slice(&tail);
        head
    }

    fn sample_wave(rate: u32, channels: u16, samples: &[i16]) -> Wave {
        Wave { rate, channels, samples: samples.to_vec() }
    }

    /// Fill `frames` device frames, the way the callback does.
    fn fill(shared: &Shared, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0f32; frames * shared.channels];
        shared.fill(&mut out);
        out
    }

    fn playing(shared: &Shared) -> bool {
        shared.playing.load(Ordering::Relaxed)
    }

    fn finished(shared: &Shared) -> bool {
        shared.finished.load(Ordering::Relaxed)
    }

    #[test]
    fn a_wave_file_is_read_for_its_rate_its_channels_and_its_samples() {
        let samples: Vec<i16> = (0..16).map(|sample| sample * 1000).collect();
        let wave = parse(&wav(8_000, 1, 16, 1, &samples)).expect("the file is read");
        assert_eq!(wave.rate, 8_000);
        assert_eq!(wave.channels, 1);
        assert_eq!(wave.duration(), Duration::from_millis(2));
        assert_eq!(wave.sample(3, 0), 3000.0 / 32768.0);
        assert_eq!(wave.sample(16, 0), 0.0, "a frame past the end is silence");
    }

    #[test]
    fn a_chunk_before_the_samples_is_skipped() {
        let bytes = with_list(wav(44_100, 2, 16, 1, &[0, 16384, -16384, 32767]));
        let wave = parse(&bytes).expect("the chunk is skipped");
        assert_eq!(wave.rate, 44_100);
        assert_eq!(wave.channels, 2);
        assert_eq!(wave.frames(), 2);
        assert_eq!(wave.sample(1, 0), -16384.0 / 32768.0);
    }

    #[test]
    fn bytes_that_are_not_a_wave_file_are_refused() {
        assert_eq!(parse(b""), Err(PlayerError::NotWav));
        assert_eq!(parse(b"OggS0000"), Err(PlayerError::NotWav));
        assert_eq!(parse(b"RIFF0000XXXXXXXX"), Err(PlayerError::NotWav));
        let cut = b"RIFF\x00\x00\x00\x00WAV";
        assert!(matches!(parse(cut), Err(PlayerError::Damaged(reason)) if reason.contains("header")));
    }

    #[test]
    fn a_chunk_that_claims_more_than_the_file_holds_is_refused() {
        let mut bytes = wav(8_000, 1, 16, 1, &[0, 0, 0, 0]);
        bytes.truncate(bytes.len() - 4);
        let error = parse(&bytes).expect_err("a cut file is refused");
        assert!(error.to_string().contains("past the end"), "{error}");
    }

    #[test]
    fn a_format_this_player_does_not_read_is_refused() {
        let refused = [
            wav(8_000, 1, 16, 3, &[0]),
            wav(8_000, 1, 8, 1, &[0]),
            wav(8_000, 0, 16, 1, &[0]),
            wav(0, 1, 16, 1, &[0]),
            wav(8_000, 9, 16, 1, &[0]),
            wav(8_000, 1, 16, 0xFFFE, &[0]),
        ];
        for bytes in refused {
            let error = parse(&bytes).expect_err("the format is refused");
            assert!(matches!(error, PlayerError::Unsupported(_)), "{error}");
        }
    }

    #[test]
    fn samples_that_are_not_whole_frames_are_refused() {
        let bytes = wav_with(8_000, 2, 16, 1, &[0, 0, 0]);
        let error = parse(&bytes).expect_err("three bytes are not stereo frames");
        assert!(error.to_string().contains("whole number of 2 channel frames"), "{error}");
    }

    #[test]
    fn one_channel_of_a_note_reaches_every_channel_of_the_device() {
        let shared = Shared::new(sample_wave(48_000, 1, &[16384, -16384]), 48_000, 2);
        shared.playing.store(true, Ordering::Relaxed);
        assert_eq!(fill(&shared, 2), vec![0.5, 0.5, -0.5, -0.5]);
    }

    #[test]
    fn a_stereo_note_mixed_down_to_one_channel_is_the_average_of_the_two() {
        let shared = Shared::new(sample_wave(48_000, 2, &[16384, 0, 16384, 0]), 48_000, 1);
        shared.playing.store(true, Ordering::Relaxed);
        assert_eq!(fill(&shared, 2), vec![0.25, 0.25]);
    }

    #[test]
    fn a_note_plays_at_the_rate_of_the_device() {
        // 8 kHz frames on a 16 kHz device: each device frame is half a note frame.
        let shared = Shared::new(sample_wave(8_000, 1, &[0, 16384]), 16_000, 1);
        shared.playing.store(true, Ordering::Relaxed);
        assert_eq!(fill(&shared, 4), vec![0.0, 0.25, 0.5, 0.5]);
        assert!(!playing(&shared), "the note is over");
        assert!(finished(&shared));
    }

    #[test]
    fn a_note_that_has_played_to_its_end_stays_finished() {
        let shared = Shared::new(sample_wave(8_000, 1, &[16384]), 8_000, 1);
        shared.playing.store(true, Ordering::Relaxed);
        assert_eq!(fill(&shared, 1), vec![0.5]);
        assert!(finished(&shared));
        let end = shared.position();
        assert_eq!(fill(&shared, 2), vec![0.0, 0.0]);
        assert!(finished(&shared));
        assert_eq!(shared.position(), end, "a finished note stays where it is");
    }

    #[test]
    fn a_paused_note_is_silent_and_keeps_its_place() {
        let shared = Shared::new(sample_wave(8_000, 1, &[16384, 16384, 16384, 16384]), 8_000, 1);
        shared.playing.store(true, Ordering::Relaxed);
        assert_eq!(fill(&shared, 2), vec![0.5, 0.5]);
        shared.playing.store(false, Ordering::Relaxed);
        let paused = shared.position();
        assert_eq!(fill(&shared, 2), vec![0.0, 0.0]);
        assert_eq!(shared.position(), paused, "a pause keeps the place");
        assert!(!finished(&shared), "a pause is not an end");
        shared.playing.store(true, Ordering::Relaxed);
        assert_eq!(fill(&shared, 1), vec![0.5], "playing goes on where it stopped");
    }

    #[test]
    fn a_seek_stays_inside_the_note() {
        let silence = [0i16; 1000];
        let shared = Shared::new(sample_wave(1_000, 1, &silence), 1_000, 1);
        shared.seek(Duration::from_millis(500));
        assert_eq!(shared.position(), Duration::from_millis(500));
        assert!(!finished(&shared));
        shared.seek(Duration::from_millis(9_000));
        assert_eq!(shared.position(), Duration::from_millis(1_000), "the end of the note");
        assert!(finished(&shared));
        shared.seek(Duration::from_millis(250));
        assert_eq!(shared.position(), Duration::from_millis(250));
        assert!(!finished(&shared), "there is something left to play");
    }

    #[test]
    fn a_device_that_fails_tells_what_it_said() {
        let shared = Shared::new(sample_wave(8_000, 1, &[0, 0]), 8_000, 1);
        shared.playing.store(true, Ordering::Relaxed);
        shared.failed("the device went away".to_owned());
        assert_eq!(shared.failure().as_deref(), Some("the device went away"));
        assert!(!playing(&shared), "a failure stops the note");
        shared.failed("another sentence".to_owned());
        assert_eq!(shared.failure().as_deref(), Some("the device went away"), "the first one is kept");
    }

    #[test]
    fn a_note_without_samples_finishes_at_once() {
        let shared = Shared::new(sample_wave(8_000, 1, &[]), 8_000, 1);
        shared.playing.store(true, Ordering::Relaxed);
        assert_eq!(fill(&shared, 4), vec![0.0, 0.0, 0.0, 0.0]);
        assert!(finished(&shared));
        assert_eq!(shared.position(), Duration::ZERO);
    }
}
