//! Playing a note's WAV or FLAC file through the default output device.
//!
//! Little-endian samples are read: 8, 16, 24 and 32 bit PCM, and 32 bit IEEE
//! floating point, one to eight channels, 8_000 to 192_000 samples a second, at
//! most 64 MiB of them in the file. Every chunk length is checked against the
//! bytes that are really there, so a cut file is refused instead of read; the
//! size in the RIFF header is not trusted, and neither is the frame size the
//! format chunk claims: it has to be the one the channel count and the sample
//! width give, or the file is refused as damaged. The stream asks for the
//! output device's own sample format, rate and channel count. The note is
//! resampled by advancing a fixed point position, and its channels are mixed to
//! the device's channels inside the callback, which allocates and waits for
//! nothing. Dropping the player stops the stream.
//!
//! Nothing is asked of the output device until someone plays: opening a file,
//! seeking in it, pausing it and closing it make no stream, so a note touches
//! the hardware only when it is heard. The stream is made by the first play,
//! used again for every pause and resume, and made again after a failure or a
//! stop, so a device that was not there the first time can still be found. The
//! callback reads compact PCM16 directly and converts other decoded formats
//! from normalized floating point samples.
//!
//! These are the limits, and none of them is silent: a file outside them is
//! refused with a sentence that says why.
//!
//! - Sample width: 8, 16, 24 and 32 bit PCM, and 32 bit IEEE floating point.
//!   Eight bit samples are the unsigned ones of the format, 128 being silence;
//!   the wider ones are signed and two's complement. Twelve, 20 and 64 bit
//!   samples, and 64 bit floating point ones, are not read.
//! - Encoding: PCM and IEEE float, including `WAVE_FORMAT_EXTENSIBLE` with
//!   supported subformats and channel masks. WAV and AU also support 8-bit
//!   G.711 A-law and mu-law. Other compressed files such as ADPCM or MP3 in a
//!   WAV container are not read.
//! - Samples: every sample of every channel in order, no byte left over and no
//!   frame half written. A floating point file that holds a value that is not
//!   a finite number is refused, because such a sample would reach the device.
//! - Channels: one to eight in the file. The device's own count may differ;
//!   mono is copied to every device channel, many channels are mixed together
//!   for a mono device, and otherwise channels are picked in order.
//! - Rate: 8_000 to 192_000 samples a second. The device's rate may differ:
//!   the note is read at a step that keeps its pitch and its length.
//! - Size is capped at 64 MiB for both input and decoded samples. PCM16
//!   retains its original width. Other encodings take four bytes per sample.
//! - Hardware: a device whose default sample format is not `f32`, `i16`,
//!   `u16` or `i32` is refused, and so is a machine with no output device;
//!   both are asked for again by the next play.
//! - Seeking is to a whole frame, and a note that has played to its end stays
//!   finished until it is played again or seeks back.

mod aiff;
mod au;
mod flac;
mod id3;

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};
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

/// The most sample bytes a note may hold: 64 MiB, about six minutes of 16 bit
/// stereo at 44.1 kHz.
const MAX_DATA: usize = 64 << 20;
/// Keep long PCM16 recordings playable without doubling their storage.
const MAX_DECODED: usize = 64 << 20;
/// The lowest rate of samples a note may hold.
const MIN_RATE: u32 = 8_000;
/// The highest rate of samples a note may hold.
const MAX_RATE: u32 = 192_000;
/// The most channels a note may hold.
const MAX_CHANNELS: u16 = 8;
/// The format tag of plain PCM samples.
const PCM: u16 = 1;
/// The format tag of IEEE floating point samples.
const FLOAT: u16 = 3;
/// The format tag of `WAVE_FORMAT_EXTENSIBLE`, which names its real format in
/// an extension of the format chunk.
const EXTENSIBLE: u16 = 0xFFFE;
/// Where an unsigned 8 bit sample sits when it is silence.
const U8_SILENCE: f32 = 128.0;
/// What the samples of each width are divided by to reach `-1.0` to `1.0`:
/// full scale for the signed widths and half of it for 8 bit, whose range is
/// centred on 128 rather than on zero.
const U8_SCALE: f32 = 128.0;
const I16_SCALE: f32 = 32_768.0;
const I24_SCALE: f32 = 8_388_608.0;
const I32_SCALE: f32 = 2_147_483_648.0;
/// Samples converted in one pass of the callback, so it needs no allocation.
const CHUNK: usize = 1024;
/// A position in the note is fixed point with this many steps per frame, so
/// resampling keeps its exactness and needs no division per sample.
const STEP: u64 = 1 << 16;

/// What one sample of a note is, once its format chunk is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sample {
    /// Eight bits, unsigned, 128 being silence.
    U8,
    /// Sixteen bits, signed, two's complement.
    I16,
    /// Twenty-four bits, signed, two's complement.
    I24,
    /// Thirty-two bits, signed, two's complement.
    I32,
    /// Thirty-two bits of IEEE 754 floating point.
    F32,
    /// Eight-bit G.711 companded samples.
    ALaw,
    MuLaw,
}

impl Sample {
    /// The bytes one sample takes in the file.
    fn width(self) -> usize {
        match self {
            Sample::U8 | Sample::ALaw | Sample::MuLaw => 1,
            Sample::I16 => 2,
            Sample::I24 => 3,
            Sample::I32 | Sample::F32 => 4,
        }
    }

    /// The packing that `tag` and `bits` name, when this player reads it.
    fn of(tag: u16, bits: u16) -> Result<Sample, PlayerError> {
        match (tag, bits) {
            (PCM, 8) => Ok(Sample::U8),
            (PCM, 16) => Ok(Sample::I16),
            (PCM, 24) => Ok(Sample::I24),
            (PCM, 32) => Ok(Sample::I32),
            (FLOAT, 32) => Ok(Sample::F32),
            (6, 8) => Ok(Sample::ALaw),
            (7, 8) => Ok(Sample::MuLaw),
            (FLOAT, other) => Err(PlayerError::Unsupported(format!(
                "its samples are {other} bit floating point, and only 32 bit ones are read"
            ))),
            (PCM, other) => Err(PlayerError::Unsupported(format!(
                "its samples are {other} bits wide, and only 8, 16, 24 and 32 bit ones are read"
            ))),
            (other, _) => Err(PlayerError::Unsupported(format!(
                "it is WAV format {other}, and only PCM, 32 bit floating point and 8 bit G.711 are read"
            ))),
        }
    }
}

/// The samples of one note, decoded and ready to be read at any rate.
#[derive(Debug, PartialEq)]
struct Wave {
    rate: u32,
    channels: u16,
    /// Every channel of every frame in order, from `-1.0` to `1.0`.
    samples: Samples,
}

#[derive(Debug, PartialEq)]
enum Samples {
    Pcm16(Vec<i16>),
    Float(Vec<f32>),
}

impl Wave {
    /// How many frames, one sample per channel, the note holds.
    fn frames(&self) -> usize {
        let count = match &self.samples {
            Samples::Pcm16(samples) => samples.len(),
            Samples::Float(samples) => samples.len(),
        };
        count / usize::from(self.channels.max(1))
    }

    fn duration(&self) -> Duration {
        frame_time(self.frames(), self.rate)
    }

    /// Sample `channel` of frame `frame`, as the `-1.0` to `1.0` the device
    /// wants. A frame or channel that is not there is silence.
    fn sample(&self, frame: usize, channel: usize) -> f32 {
        let at = frame.saturating_mul(usize::from(self.channels)).saturating_add(channel);
        match &self.samples {
            Samples::Pcm16(samples) => samples.get(at).map_or(0., |&n| f32::from(n) / I16_SCALE),
            Samples::Float(samples) => samples.get(at).copied().unwrap_or(0.),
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
            PlayerError::NotWav => formatter.write_str("expected a WAV, FLAC, AIFF or AU file"),
            PlayerError::Damaged(reason) => write!(formatter, "the audio file is damaged: {reason}"),
            PlayerError::Unsupported(reason) => write!(formatter, "this audio file cannot be played: {reason}"),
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
    sample: Sample,
}

impl Format {
    /// The bytes one frame, one sample of every channel, takes.
    fn frame(&self) -> usize {
        usize::from(self.channels) * self.sample.width()
    }
}

fn read_format(body: &[u8]) -> Result<Format, PlayerError> {
    let short = || damaged("the format chunk is too short");
    let Some(mut tag) = half(body, 0) else { return Err(short()) };
    let Some(channels) = half(body, 2) else { return Err(short()) };
    let Some(rate) = word(body, 4) else { return Err(short()) };
    let Some(align) = half(body, 12) else { return Err(short()) };
    let Some(bits) = half(body, 14) else { return Err(short()) };
    if tag == EXTENSIBLE {
        let Some(extension) = half(body, 16) else { return Err(short()) };
        if extension < 22 || body.len() < 18 + usize::from(extension) {
            return Err(damaged("the extensible format chunk is truncated"));
        }
        let Some(valid_bits) = half(body, 18) else { return Err(short()) };
        let Some(mask) = word(body, 20) else { return Err(short()) };
        let Some(guid) = body.get(24..40) else { return Err(short()) };
        const GUID_TAIL: [u8; 12] = [0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113];
        if guid.get(4..) != Some(GUID_TAIL.as_slice()) {
            return Err(PlayerError::Unsupported("its extensible subformat is not PCM or IEEE float".to_owned()));
        }
        let Some(subformat) = word(guid, 0) else { return Err(short()) };
        tag = match subformat {
            1 => PCM,
            3 => FLOAT,
            _ => return Err(PlayerError::Unsupported("its extensible subformat is not PCM or IEEE float".to_owned())),
        };
        if valid_bits == 0 || valid_bits > bits || (tag == FLOAT && valid_bits != bits) {
            return Err(damaged("the extensible valid-bit count is inconsistent"));
        }
        if mask & !0x3ffff != 0 || (mask != 0 && mask.count_ones() != u32::from(channels)) {
            return Err(PlayerError::Unsupported("its extensible channel mask is invalid or unsupported".to_owned()));
        }
    }
    let sample = Sample::of(tag, bits)?;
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
    // The frame size is what keeps every channel aligned in the sample chunk.
    // A file that disagrees with itself would have its channels read from the
    // wrong bytes, so it is refused rather than guessed at.
    let frame = usize::from(channels) * sample.width();
    if usize::from(align) != frame {
        return Err(damaged(format!(
            "it says a frame of {channels} channels is {align} bytes, and its samples need {frame}"
        )));
    }
    Ok(Format { rate, channels, sample })
}

/// Refuse samples that are too much to hold, both as bytes in the file and as
/// their decoded representation.
fn check_size(len: usize, width: usize) -> Result<(), PlayerError> {
    if len > MAX_DATA {
        return Err(PlayerError::Unsupported(format!(
            "its samples take {} MiB, and at most {} MiB are read",
            len >> 20,
            MAX_DATA >> 20
        )));
    }
    let decoded = if width == 2 { len } else { len / width.max(1) * 4 };
    if decoded > MAX_DECODED {
        return Err(PlayerError::Unsupported(format!(
            "its samples take {} MiB once decoded, and at most {} MiB are held",
            decoded >> 20,
            MAX_DECODED >> 20
        )));
    }
    Ok(())
}

/// Decode once. No temporary floating point buffer is needed for PCM16.
fn decode(data: &[u8], sample: Sample) -> Result<Samples, PlayerError> {
    let count = data.len() / sample.width();
    let mut samples = Vec::new();
    if !matches!(sample, Sample::I16 | Sample::ALaw | Sample::MuLaw) {
        samples.reserve_exact(count);
    }
    match sample {
        Sample::U8 => {
            samples.extend(data.iter().map(|byte| (f32::from(*byte) - U8_SILENCE) / U8_SCALE));
        }
        Sample::ALaw | Sample::MuLaw => {
            return Ok(Samples::Pcm16(data.iter().map(|byte| g711(*byte, sample == Sample::ALaw)).collect()));
        }
        Sample::I16 => {
            let mut pcm = Vec::with_capacity(count);
            pcm.extend(data.as_chunks::<2>().0.iter().copied().map(i16::from_le_bytes));
            return Ok(Samples::Pcm16(pcm));
        }
        Sample::I24 => {
            samples.extend(
                data.chunks_exact(3)
                    .filter_map(|triple| <[u8; 3]>::try_from(triple).ok())
                    .map(|triple| twenty_four(triple) as f32 / I24_SCALE),
            );
        }
        Sample::I32 => {
            samples.extend(
                data.chunks_exact(4)
                    .filter_map(|quad| <[u8; 4]>::try_from(quad).ok())
                    .map(|quad| i32::from_le_bytes(quad) as f32 / I32_SCALE),
            );
        }
        Sample::F32 => {
            for quad in data.chunks_exact(4) {
                let Ok(quad) = <[u8; 4]>::try_from(quad) else { continue };
                let value = f32::from_le_bytes(quad);
                // A sample that is not a number or is infinite would reach the
                // device as it is and could damage what is listening.
                if !value.is_finite() {
                    return Err(damaged("it holds a sample that is not a finite number"));
                }
                samples.push(value.clamp(-1., 1.));
            }
        }
    }
    Ok(Samples::Float(samples))
}

/// Expand one G.711 code to signed PCM16. A-law uses positive sign bits;
/// mu-law inverts the code and subtracts its bias after expanding the segment.
fn g711(byte: u8, a_law: bool) -> i16 {
    if a_law {
        let code = byte ^ 0x55;
        let segment = (code >> 4) & 7;
        let mut magnitude = i32::from(code & 15) * 16 + 8;
        if segment > 0 {
            magnitude += 256;
            magnitude <<= segment - 1;
        }
        if code & 0x80 == 0 { -magnitude as i16 } else { magnitude as i16 }
    } else {
        let code = !byte;
        let magnitude = ((i32::from(code & 15) * 8 + 132) << ((code >> 4) & 7)) - 132;
        if code & 0x80 != 0 { -magnitude as i16 } else { magnitude as i16 }
    }
}

/// The signed twenty-four bit sample that `bytes` hold, little endian. The top
/// byte is the sign, so it is the byte the number is extended with.
fn twenty_four(bytes: [u8; 3]) -> i32 {
    let [low, middle, high] = bytes;
    let sign = if high & 0x80 == 0 { 0x00 } else { u8::MAX };
    i32::from_le_bytes([low, middle, high, sign])
}

/// Read the samples out of the bytes of a WAV file, whatever width they are.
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
    check_size(data.len(), format.sample.width())?;
    let frame = format.frame();
    if !data.len().is_multiple_of(frame) {
        return Err(damaged(format!(
            "it holds {} bytes of samples, which is not a whole number of {} channel frames",
            data.len(),
            format.channels
        )));
    }
    let samples = decode(data, format.sample)?;
    Ok(Wave { rate: format.rate, channels: format.channels, samples })
}

/// What the stream callback reads: the note, where it is, and whether it plays.
struct Shared {
    wave: Wave,
    /// The channel count of the stream that plays the note, one or more. The
    /// note's own count until a stream is made.
    channels: AtomicU16,
    /// How far the note moves per stream frame, in fixed point. One frame per
    /// frame until a stream is made.
    step: AtomicU64,
    playing: AtomicBool,
    finished: AtomicBool,
    /// Where the note is, in fixed point frames.
    position: AtomicU64,
    /// The first thing the device said when it failed.
    failure: Mutex<Option<String>>,
}

impl Shared {
    fn new(wave: Wave) -> Shared {
        let channels = wave.channels.max(1);
        Shared {
            wave,
            channels: AtomicU16::new(channels),
            step: AtomicU64::new(STEP),
            playing: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            position: AtomicU64::new(0),
            failure: Mutex::new(None),
        }
    }

    /// Take the rate and the channel count of the stream that is about to play
    /// the note, so the callback resamples and mixes to them. The place in the
    /// note is kept.
    fn attach(&self, rate: u32, channels: u16) {
        let step = (u64::from(self.wave.rate) << 16) / u64::from(rate.max(1));
        self.step.store(step.max(1), Ordering::Relaxed);
        self.channels.store(channels.max(1), Ordering::Relaxed);
    }

    /// How many channels the stream that plays the note has.
    fn output_channels(&self) -> usize {
        usize::from(self.channels.load(Ordering::Relaxed).max(1))
    }

    /// How far the note moves per stream frame, in fixed point.
    fn step(&self) -> u64 {
        self.step.load(Ordering::Relaxed).max(1)
    }

    /// Fill `out` with the next frames: the note while it plays, silence
    /// otherwise, and the end is noticed in the buffer where it happens.
    fn fill(&self, out: &mut [f32]) {
        let playing = self.playing.load(Ordering::Relaxed);
        let channels = self.output_channels();
        let step = self.step();
        let frames = self.wave.frames();
        let mut at = self.position.load(Ordering::Relaxed);
        let mut starved = false;
        for slot in out.chunks_mut(channels) {
            let frame = frame_at(at);
            if !playing || frame >= frames {
                slot.fill(0.0);
                starved = true;
                continue;
            }
            self.mix(at, frame, slot);
            at = at.saturating_add(step);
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
        let devices = self.output_channels();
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
        frame_time(frame_at(self.position.load(Ordering::Relaxed)), self.wave.rate)
    }

    fn is_playing(&self) -> bool {
        self.playing.load(Ordering::Relaxed)
    }

    fn has_finished(&self) -> bool {
        self.finished.load(Ordering::Relaxed)
    }

    /// Move to `to`, inside the note however far it asks to go.
    fn seek(&self, to: Duration) {
        let frames = u64::try_from(self.wave.frames()).unwrap_or(u64::MAX);
        let wanted = to.as_nanos().saturating_mul(u128::from(self.wave.rate.max(1))) / 1_000_000_000;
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

    /// Forget what the device said, because a stream was made after all.
    fn clear_failure(&self) {
        if let Ok(mut failure) = self.failure.lock() {
            *failure = None;
        }
    }
}

/// The frame that a fixed point position is in.
fn frame_at(position: u64) -> usize {
    usize::try_from(position >> 16).unwrap_or(usize::MAX)
}

/// Round up to the nearest nanosecond so seeking to this time reaches the same frame.
fn frame_time(frames: usize, rate: u32) -> Duration {
    let nanos = (frames as u128 * 1_000_000_000).div_ceil(u128::from(rate.max(1)));
    Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
}

/// In the tests, the machine's output device: it counts every ask and refuses
/// every one, so a test can see whether a stream was asked for at all without
/// touching hardware.
#[cfg(test)]
#[derive(Default)]
struct Probe {
    asked: std::rc::Rc<std::cell::Cell<usize>>,
    refusal: std::rc::Rc<RefCell<Option<String>>>,
}

#[cfg(test)]
impl Probe {
    /// The asks so far, shared, so a test can read them after the player is gone.
    fn watch(&self) -> std::rc::Rc<std::cell::Cell<usize>> {
        std::rc::Rc::clone(&self.asked)
    }

    fn count(&self) -> usize {
        self.asked.get()
    }

    /// What this device says instead of making a stream.
    fn refuse(&self, reason: &str) {
        *self.refusal.borrow_mut() = Some(reason.to_owned());
    }

    /// Count one ask and refuse it: no test makes a stream.
    fn ask(&self) -> Result<(), PlayerError> {
        self.asked.set(self.asked.get() + 1);
        let reason = self.refusal.borrow().clone().unwrap_or_else(|| "there is no output device".to_owned());
        Err(PlayerError::Device(reason))
    }
}

/// A note that one output stream plays, made when someone first asks for sound.
pub(crate) struct Player {
    shared: Arc<Shared>,
    /// The stream, made by the first `play` and used by the ones after it;
    /// empty until then, and again after a stop or a device failure.
    stream: RefCell<Option<Stream>>,
    /// In the tests, the stand-in for the hardware.
    #[cfg(test)]
    probe: Probe,
}

#[cfg(test)]
pub(crate) fn aiff_fixture() -> Vec<u8> {
    b"FORM\0\0\0\x30AIFFCOMM\0\0\0\x12\0\x01\0\0\0\x01\0\x10\x40\x0e\xac\x44\0\0\0\0\0\0SSND\0\0\0\x0a\0\0\0\0\0\0\0\0\0\0".to_vec()
}

#[cfg(test)]
pub(crate) fn au_fixture() -> Vec<u8> {
    b".snd\0\0\0\x18\0\0\0\x02\0\0\0\x03\0\0\xac\x44\0\0\0\x01\0\0".to_vec()
}

/// Decoded on a background thread. Only constructing the player needs to happen on the UI thread.
#[derive(Debug)]
pub(crate) struct Decoded(Wave);

/// Check the PCM input and decoded sample budgets before allocating either.
pub(crate) fn check_pcm_size(len: usize, bits: u16) -> Result<(), String> {
    let sample = Sample::of(PCM, bits).map_err(|error| error.to_string())?;
    check_size(len, sample.width()).map_err(|error| error.to_string())
}

/// Decode already validated little-endian PCM without building a WAV wrapper.
pub(crate) fn decode_pcm(data: &[u8], channels: u16, rate: u32, bits: u16) -> Result<Decoded, String> {
    let sample = Sample::of(PCM, bits).map_err(|error| error.to_string())?;
    if !(1..=2).contains(&channels) || !(MIN_RATE..=MAX_RATE).contains(&rate) {
        return Err("unsupported PCM channels or sample rate".to_owned());
    }
    let frame = usize::from(channels) * sample.width();
    if data.is_empty() || !data.len().is_multiple_of(frame) {
        return Err("PCM samples do not contain complete frames".to_owned());
    }
    check_pcm_size(data.len(), bits)?;
    let samples = decode(data, sample).map_err(|error| error.to_string())?;
    Ok(Decoded(Wave { rate, channels, samples }))
}

pub(crate) fn decode_audio(bytes: &[u8]) -> Result<Decoded, String> {
    let bytes = id3::audio(bytes).map_err(|error| error.to_string())?;
    let wave = if bytes.starts_with(b"fLaC") {
        flac::decode(bytes)
    } else if bytes.starts_with(b"FORM") {
        aiff::decode(bytes)
    } else if bytes.starts_with(b".snd") {
        au::decode(bytes)
    } else {
        parse(bytes)
    };
    wave.map(Decoded).map_err(|error| error.to_string())
}

impl Player {
    #[cfg(test)]
    fn open(bytes: &[u8]) -> Result<Player, String> {
        decode_audio(bytes).map(Self::from_decoded)
    }

    /// The output stream stays closed until playback starts.
    pub(crate) fn from_decoded(Decoded(wave): Decoded) -> Self {
        Self {
            shared: Arc::new(Shared::new(wave)),
            stream: RefCell::new(None),
            #[cfg(test)]
            probe: Probe::default(),
        }
    }

    pub(crate) fn duration(&self) -> Duration {
        self.shared.wave.duration()
    }

    pub(crate) fn position(&self) -> Duration {
        self.shared.position()
    }

    pub(crate) fn is_playing(&self) -> bool {
        self.shared.is_playing()
    }

    pub(crate) fn has_finished(&self) -> bool {
        self.shared.has_finished()
    }

    /// What the device said when it failed, if it did.
    pub(crate) fn failure(&self) -> Option<String> {
        self.shared.failure()
    }

    /// Start playing, from the beginning when the end was reached. The first
    /// play makes the stream, and so does the first one after a failure or a
    /// stop: a device that was not there is asked for again.
    pub(crate) fn play(&self) -> Result<(), PlayerError> {
        if self.shared.is_playing() {
            return Ok(());
        }
        if self.shared.has_finished() {
            self.shared.seek(Duration::ZERO);
        }
        // A stream that failed is not used again, so a device that came back is
        // found instead of a broken stream being prodded.
        let broken = self.shared.failure().is_some();
        if broken {
            self.shared.clear_failure();
            self.stream.borrow_mut().take();
        }
        if self.stream.borrow().is_none() {
            self.start()?;
        } else {
            let started = self.stream.borrow().as_ref().map(|stream| stream.play());
            if let Some(Err(error)) = started {
                // The stream is not used again: the next play makes a new one.
                let error = PlayerError::Device(error.to_string());
                self.stream.borrow_mut().take();
                self.shared.failed(error.to_string());
                return Err(error);
            }
        }
        self.shared.playing.store(true, Ordering::Relaxed);
        Ok(())
    }

    /// Make the stream this note plays through, and start it. A device that is
    /// not there is kept as a failure, and its sentence is shown until a stream
    /// is made after all.
    fn start(&self) -> Result<(), PlayerError> {
        match self.make() {
            Ok(stream) => {
                self.stream.replace(Some(stream));
                self.shared.clear_failure();
                Ok(())
            }
            Err(error) => {
                self.shared.failed(error.to_string());
                Err(error)
            }
        }
    }

    /// Ask the default output device for the stream that plays the note.
    fn make(&self) -> Result<Stream, PlayerError> {
        #[cfg(test)]
        self.probe.ask()?;
        let device = cpal::default_host()
            .default_output_device()
            .ok_or_else(|| PlayerError::Device("there is no output device".to_owned()))?;
        let supported = device.default_output_config().map_err(|error| PlayerError::Device(error.to_string()))?;
        self.shared.attach(supported.sample_rate().0, supported.channels());
        let config = supported.config();
        let stream = match supported.sample_format() {
            SampleFormat::F32 => build::<f32>(&device, &config, &self.shared)?,
            SampleFormat::I16 => build::<i16>(&device, &config, &self.shared)?,
            SampleFormat::U16 => build::<u16>(&device, &config, &self.shared)?,
            SampleFormat::I32 => build::<i32>(&device, &config, &self.shared)?,
            other => {
                return Err(PlayerError::Unsupported(format!(
                    "the output device plays {other:?} samples, and only f32, i16, u16 and i32 are converted"
                )));
            }
        };
        stream.play().map_err(|error| PlayerError::Device(error.to_string()))?;
        Ok(stream)
    }

    /// Stop playing and keep the place. The callback silences itself first,
    /// because not every device can pause its stream.
    pub(crate) fn pause(&self) {
        self.shared.playing.store(false, Ordering::Relaxed);
        if let Some(stream) = self.stream.borrow().as_ref() {
            let _ = stream.pause();
        }
    }

    /// Move to `to` while playing or not; the note stays inside its own length.
    pub(crate) fn seek(&self, to: Duration) {
        self.shared.seek(to);
    }

    /// Stop the stream, forget where the note was, and let the device go.
    pub(crate) fn stop(&mut self) {
        self.shared.playing.store(false, Ordering::Relaxed);
        self.shared.position.store(0, Ordering::Relaxed);
        self.shared.finished.store(false, Ordering::Relaxed);
        self.stream.get_mut().take();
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

/// A mono 8 kHz FLAC frame encoding a positive and negative impulse amid zero samples.
#[cfg(test)]
pub(crate) const FLAC_IMPULSE: &[u8] = &[
    102, 76, 97, 67, 0, 0, 0, 34, 0, 32, 0, 32, 0, 0, 21, 0, 0, 21, 1, 244, 0, 240, 0, 0, 0, 32, 112, 158, 227, 228,
    250, 227, 90, 16, 79, 179, 33, 239, 147, 117, 147, 243, 132, 0, 0, 14, 6, 0, 0, 0, 102, 102, 109, 112, 101, 103, 0,
    0, 0, 0, 255, 248, 100, 8, 0, 31, 190, 65, 0, 4, 231, 217, 179, 0, 15, 255, 255, 255, 224, 13, 224,
];

#[cfg(test)]
mod tests {
    #[test]
    fn dispatches_aiff_and_au_without_opening_a_device() {
        for bytes in [super::aiff_fixture(), super::au_fixture()] {
            let tagged = [b"ID3\x04\x00\x00\x00\x00\x00\x03abc".as_slice(), &bytes].concat();
            assert_eq!(super::decode_audio(&tagged).expect("tagged audio is decoded").0.frames(), 1);
            let decoded = super::decode_audio(&bytes).expect("audio is decoded");
            assert_eq!(decoded.0.frames(), 1);
            let player = super::Player::from_decoded(decoded);
            assert!(!player.is_playing());
        }
    }

    use super::*;

    #[test]
    fn direct_pcm_decode_preserves_samples_and_checks_budget() {
        let decoded = decode_pcm(&[0, 0, 0xff, 0x7f, 0, 0x80], 1, 8000, 16).unwrap();
        assert_eq!(decoded.0.samples, Samples::Pcm16(vec![0, i16::MAX, i16::MIN]));
        let decoded = decode_pcm(&[0, 128, 255], 1, 8000, 8).unwrap();
        assert_eq!(decoded.0.sample(0, 0), -1.0);
        assert_eq!(decoded.0.sample(1, 0), 0.0);
        assert_eq!(decoded.0.sample(2, 0), 127.0 / 128.0);
        assert!(decode_pcm(&[0], 1, 8000, 16).is_err());
        assert!(decode_pcm(&[0, 0], 0, 8000, 16).is_err());
        assert!(decode_pcm(&[0, 0], 1, 7999, 16).is_err());
        assert!(decode_pcm(&[0, 0], 1, 8000, 12).is_err());
        assert!(check_pcm_size(MAX_DECODED / 4, 8).is_ok());
        assert!(check_pcm_size(MAX_DECODED / 4 + 1, 8).is_err());
        assert!(check_pcm_size(MAX_DATA + 1, 16).is_err());
    }

    #[test]
    fn a_tagged_flac_frame_reaches_the_player_without_a_device() {
        let tagged = [b"ID3\x04\x00\x00\x00\x00\x00\x03abc".as_slice(), FLAC_IMPULSE].concat();
        let recording = decode_audio(&tagged).unwrap();
        assert_eq!(recording.0.rate, 8000);
        assert_eq!(recording.0.channels, 1);
    }

    #[test]
    fn a_flac_frame_reaches_the_player_without_a_device() {
        let player = Player::open(FLAC_IMPULSE).unwrap();
        assert_eq!(player.duration(), Duration::from_millis(4));
        assert!(!player.is_playing());
        let wave = &player.shared.wave;
        assert_eq!((wave.rate, wave.channels, wave.frames()), (8000, 1, 32));
        let Samples::Float(samples) = &wave.samples else { panic!("expected decoded samples") };
        assert!((samples[1] - 0.5).abs() < 0.0001);
        assert!((samples[2] + 0.5).abs() < 0.0001);
        assert!(decode_audio(&FLAC_IMPULSE[..FLAC_IMPULSE.len() - 3]).is_err());
    }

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

    fn extensible(bits: u16, valid: u16, channels: u16, mask: u32, subtype: u32, data: &[u8]) -> Vec<u8> {
        let mut bytes = wav_with(8_000, channels, bits, EXTENSIBLE, data);
        bytes[4..8].copy_from_slice(&(60 + data.len() as u32).to_le_bytes());
        bytes[16..20].copy_from_slice(&40u32.to_le_bytes());
        let mut extension = Vec::new();
        extension.extend_from_slice(&22u16.to_le_bytes());
        extension.extend_from_slice(&valid.to_le_bytes());
        extension.extend_from_slice(&mask.to_le_bytes());
        extension.extend_from_slice(&subtype.to_le_bytes());
        extension.extend_from_slice(&[0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113]);
        bytes.splice(36..36, extension);
        bytes
    }

    #[test]
    fn submillisecond_positions_seek_back_to_the_same_frame() {
        let shared = Shared::new(sample_wave(44100, 1, &[0.; 8]));
        for frame in 1..=8 {
            let time = frame_time(frame, 44100);
            shared.seek(time);
            assert_eq!(shared.position(), time);
            assert_eq!(shared.has_finished(), frame == 8);
        }
    }

    #[test]
    fn g711_wav_decodes_stereo_values_and_checks_frames() {
        let mulaw = wav_with(8_000, 2, 8, 7, &[0xff, 0x7f, 0x80, 0x00]);
        let wave = parse(&mulaw).unwrap();
        assert_eq!((wave.channels, wave.frames(), wave.duration()), (2, 2, Duration::from_micros(250)));
        assert_eq!(wave.samples, Samples::Pcm16(vec![0, 0, 32124, -32124]));
        let alaw = wav_with(8_000, 2, 8, 6, &[0xd5, 0x55, 0xaa, 0x2a]);
        assert_eq!(parse(&alaw).unwrap().samples, Samples::Pcm16(vec![8, -8, 32256, -32256]));
        assert!(matches!(parse(&wav_with(8_000, 2, 8, 7, &[0xff])), Err(PlayerError::Damaged(_))));
        assert!(matches!(parse(&wav_with(8_000, 1, 16, 6, &[0, 0])), Err(PlayerError::Unsupported(_))));
        let mut truncated = mulaw;
        truncated.pop();
        assert!(matches!(parse(&truncated), Err(PlayerError::Damaged(_))));
    }

    #[test]
    fn extensible_pcm_and_float_use_the_shared_sample_conversion() {
        let pcm = extensible(24, 20, 2, 3, 1, &twenty_four_data(&[0x400000, -0x400000]));
        let wave = parse(&pcm).unwrap();
        assert_eq!((wave.channels, wave.frames()), (2, 1));
        assert_eq!(wave.sample(0, 0), 0.5);
        assert_eq!(wave.sample(0, 1), -0.5);
        let float = extensible(32, 32, 1, 4, 3, &float_data(&[0.25, -0.5]));
        let wave = parse(&float).unwrap();
        assert_eq!(wave.sample(0, 0), 0.25);
        assert_eq!(wave.sample(1, 0), -0.5);
        assert!(parse(&extensible(16, 16, 1, 0, 1, &[0, 0])).is_ok());
    }

    #[test]
    fn extensible_rejects_bad_extensions_guid_bits_masks_and_frames() {
        let good = extensible(16, 16, 2, 3, 1, &[0, 0, 0, 0]);
        let mut short = good.clone();
        short[36..38].copy_from_slice(&21u16.to_le_bytes());
        assert!(matches!(parse(&short), Err(PlayerError::Damaged(_))));
        let mut truncated = good.clone();
        truncated.truncate(50);
        assert!(matches!(parse(&truncated), Err(PlayerError::Damaged(_))));
        let mut guid = good.clone();
        guid[48] ^= 1;
        assert!(matches!(parse(&guid), Err(PlayerError::Unsupported(_))));
        assert!(matches!(parse(&extensible(16, 16, 2, 3, 2, &[0; 4])), Err(PlayerError::Unsupported(_))));
        for valid in [0, 17] {
            assert!(matches!(parse(&extensible(16, valid, 2, 3, 1, &[0; 4])), Err(PlayerError::Damaged(_))));
        }
        assert!(matches!(parse(&extensible(32, 24, 1, 4, 3, &[0; 4])), Err(PlayerError::Damaged(_))));
        for mask in [1, 0x40000] {
            assert!(matches!(parse(&extensible(16, 16, 2, mask, 1, &[0; 4])), Err(PlayerError::Unsupported(_))));
        }
        assert!(matches!(parse(&extensible(16, 16, 2, 3, 1, &[0; 2])), Err(PlayerError::Damaged(_))));
        let mut align = good;
        align[32..34].copy_from_slice(&2u16.to_le_bytes());
        assert!(matches!(parse(&align), Err(PlayerError::Damaged(_))));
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

    /// The bytes of 32 bit samples, as a file holds them.
    fn thirty_two_data(samples: &[i32]) -> Vec<u8> {
        samples.iter().flat_map(|sample| sample.to_le_bytes()).collect()
    }

    /// The three little-endian bytes of each 24 bit sample, its top byte kept
    /// as the sign, as a file holds them.
    fn twenty_four_data(samples: &[i32]) -> Vec<u8> {
        samples
            .iter()
            .flat_map(|sample| {
                let bytes = sample.to_le_bytes();
                [bytes[0], bytes[1], bytes[2]]
            })
            .collect()
    }

    /// The bytes of 32 bit floating point samples, as a file holds them.
    fn float_data(samples: &[f32]) -> Vec<u8> {
        samples.iter().flat_map(|sample| sample.to_le_bytes()).collect()
    }

    /// The same file with the `at` field of its format chunk replaced: what a
    /// file that contradicts itself holds.
    fn with_field(bytes: Vec<u8>, at: usize, value: u16) -> Vec<u8> {
        let mut bytes = bytes;
        // The header is twelve bytes, the chunk name and its size eight more.
        let body = 12 + 8 + at;
        if let Some(field) = bytes.get_mut(body..body + 2) {
            field.copy_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    fn sample_wave(rate: u32, channels: u16, samples: &[f32]) -> Wave {
        Wave { rate, channels, samples: Samples::Float(samples.to_vec()) }
    }

    /// The note, played by a stream of `rate` and `channels`, such as the one
    /// the device would have made.
    fn shared_at(wave: Wave, rate: u32, channels: u16) -> Shared {
        let shared = Shared::new(wave);
        shared.attach(rate, channels);
        shared
    }

    /// Fill `frames` device frames, the way the callback does.
    fn fill(shared: &Shared, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0f32; frames * shared.output_channels()];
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
            wav(8_000, 1, 12, 1, &[0]),
            wav(8_000, 1, 64, 3, &[0]),
            wav(8_000, 1, 32, 2, &[0]),
            wav(8_000, 0, 16, 1, &[0]),
            wav(0, 1, 16, 1, &[0]),
            wav(8_000, 9, 16, 1, &[0]),
        ];
        for bytes in refused {
            let error = parse(&bytes).expect_err("the format is refused");
            assert!(matches!(error, PlayerError::Unsupported(_)), "{error}");
        }
    }

    #[test]
    fn eight_bit_samples_are_unsigned_around_silence() {
        let bytes = wav_with(8_000, 1, 8, 1, &[0, 128, 255, 64]);
        let wave = parse(&bytes).expect("eight bit samples are read");
        assert_eq!(wave.channels, 1);
        assert_eq!(wave.frames(), 4);
        assert_eq!(wave.sample(0, 0), -1.0, "zero is the bottom of the range");
        assert_eq!(wave.sample(1, 0), 0.0, "128 is silence");
        assert_eq!(wave.sample(2, 0), 127.0 / 128.0, "255 is just below the top");
        assert_eq!(wave.sample(3, 0), -0.5);
    }

    #[test]
    fn twenty_four_bit_samples_are_sign_extended() {
        let data = twenty_four_data(&[0, 8_388_607, -8_388_608, -65_536]);
        let bytes = wav_with(8_000, 1, 24, 1, &data);
        let wave = parse(&bytes).expect("twenty-four bit samples are read");
        assert_eq!(wave.frames(), 4);
        assert_eq!(wave.sample(0, 0), 0.0);
        assert_eq!(wave.sample(1, 0), 8_388_607.0 / 8_388_608.0);
        assert_eq!(wave.sample(2, 0), -1.0, "the top bit is the sign");
        assert_eq!(wave.sample(3, 0), -65_536.0 / 8_388_608.0);
    }

    #[test]
    fn thirty_two_bit_samples_are_scaled_by_full_scale() {
        let data = thirty_two_data(&[0, i32::MAX, i32::MIN, 1 << 30]);
        let bytes = wav_with(8_000, 1, 32, 1, &data);
        let wave = parse(&bytes).expect("thirty-two bit samples are read");
        assert_eq!(wave.frames(), 4);
        assert_eq!(wave.sample(0, 0), 0.0);
        assert_eq!(wave.sample(1, 0), 1.0);
        assert_eq!(wave.sample(2, 0), -1.0);
        // Signed PCM32 has a full scale of 2^31.
        assert_eq!(wave.sample(3, 0), 0.5);
    }

    #[test]
    fn floating_point_samples_are_read_as_they_are() {
        let data = float_data(&[0.0, 0.5, -0.25, 1.0, f32::MAX, f32::MIN]);
        let bytes = wav_with(48_000, 1, 32, 3, &data);
        let wave = parse(&bytes).expect("floating point samples are read");
        assert_eq!(wave.rate, 48_000);
        assert_eq!(wave.frames(), 6);
        assert_eq!(wave.sample(4, 0), 1.0);
        assert_eq!(wave.sample(5, 0), -1.0);
        assert_eq!(wave.sample(0, 0), 0.0);
        assert_eq!(wave.sample(1, 0), 0.5);
        assert_eq!(wave.sample(2, 0), -0.25);
        assert_eq!(wave.sample(3, 0), 1.0);
    }

    #[test]
    fn a_sample_that_is_not_a_finite_number_is_refused() {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let data = float_data(&[0.5, bad, 0.5]);
            let bytes = wav_with(8_000, 1, 32, 3, &data);
            let error = parse(&bytes).expect_err("a sample that is not finite is refused");
            assert!(matches!(error, PlayerError::Damaged(_)), "{error}");
            assert!(error.to_string().contains("finite"), "{error}");
        }
    }

    #[test]
    fn a_frame_size_that_contradicts_the_samples_is_refused() {
        // Two 16 bit channels are four bytes, and this file says six.
        let bytes = with_field(wav(8_000, 2, 16, 1, &[0, 0, 0, 0]), 12, 6);
        let error = parse(&bytes).expect_err("a frame size that disagrees is refused");
        assert!(matches!(error, PlayerError::Damaged(_)), "{error}");
        assert!(error.to_string().contains("frame of 2 channels is 6 bytes"), "{error}");
    }

    #[test]
    fn channels_are_read_in_the_order_they_are_interleaved() {
        let bytes = wav(8_000, 2, 16, 1, &[1000, -1000, 2000, -2000]);
        let wave = parse(&bytes).expect("stereo frames are read");
        assert_eq!(wave.frames(), 2);
        assert_eq!(wave.sample(0, 0), 1000.0 / 32_768.0);
        assert_eq!(wave.sample(0, 1), -1000.0 / 32_768.0);
        assert_eq!(wave.sample(1, 0), 2000.0 / 32_768.0);
        assert_eq!(wave.sample(1, 1), -2000.0 / 32_768.0);
    }

    #[test]
    fn samples_that_are_too_much_to_hold_are_refused() {
        assert!(check_size(MAX_DATA, 4).is_ok(), "64 MiB of 32 bit samples is held");
        assert!(check_size(16 << 20, 1).is_ok(), "64 MiB decoded is held");
        let too_long = check_size(MAX_DATA + 1, 4).expect_err("a file over the limit is refused");
        assert!(matches!(too_long, PlayerError::Unsupported(_)), "{too_long}");
        assert!(too_long.to_string().contains("64 MiB"), "{too_long}");
        assert!(check_size(MAX_DATA, 2).is_ok(), "PCM16 retains its original storage size");
        let too_wide = check_size(MAX_DATA, 3).expect_err("24-bit samples use four bytes each");
        assert!(too_wide.to_string().contains("once decoded"), "{too_wide}");
        let just_over = check_size((16 << 20) + 1, 1).expect_err("one byte over the decoded limit is refused");
        assert!(just_over.to_string().contains("once decoded"), "{just_over}");
    }

    #[test]
    fn samples_that_are_not_whole_frames_are_refused() {
        let bytes = wav_with(8_000, 2, 16, 1, &[0, 0, 0]);
        let error = parse(&bytes).expect_err("three bytes are not stereo frames");
        assert!(error.to_string().contains("whole number of 2 channel frames"), "{error}");
        let bytes = wav_with(8_000, 2, 8, 1, &[128, 128, 128]);
        let error = parse(&bytes).expect_err("three eight bit bytes are not stereo frames");
        assert!(error.to_string().contains("whole number of 2 channel frames"), "{error}");
    }

    #[test]
    fn a_note_of_any_width_reaches_the_device() {
        // The same 0.5 on the left and -0.5 on the right, at every width.
        let eight = wav_with(48_000, 2, 8, 1, &[128 + 64, 128 - 64, 128 + 64, 128 - 64]);
        let twenty_four =
            wav_with(48_000, 2, 24, 1, &twenty_four_data(&[4_194_304, -4_194_304, 4_194_304, -4_194_304]));
        let thirty_two = wav_with(48_000, 2, 32, 1, &thirty_two_data(&[1 << 30, -(1 << 30), 1 << 30, -(1 << 30)]));
        let float = wav_with(48_000, 2, 32, 3, &float_data(&[0.5, -0.5, 0.5, -0.5]));
        for bytes in [eight, twenty_four, thirty_two, float] {
            let wave = parse(&bytes).expect("the note is read");
            let shared = shared_at(wave, 48_000, 2);
            shared.playing.store(true, Ordering::Relaxed);
            assert_eq!(fill(&shared, 2), vec![0.5, -0.5, 0.5, -0.5]);
        }
    }

    #[test]
    fn one_channel_of_a_note_reaches_every_channel_of_the_device() {
        let shared = shared_at(sample_wave(48_000, 1, &[0.5, -0.5]), 48_000, 2);
        shared.playing.store(true, Ordering::Relaxed);
        assert_eq!(fill(&shared, 2), vec![0.5, 0.5, -0.5, -0.5]);
    }

    #[test]
    fn a_stereo_note_mixed_down_to_one_channel_is_the_average_of_the_two() {
        let shared = shared_at(sample_wave(48_000, 2, &[0.5, 0.0, 0.5, 0.0]), 48_000, 1);
        shared.playing.store(true, Ordering::Relaxed);
        assert_eq!(fill(&shared, 2), vec![0.25, 0.25]);
    }

    #[test]
    fn a_note_plays_at_the_rate_of_the_device() {
        // 8 kHz frames on a 16 kHz device: each device frame is half a note frame.
        let shared = shared_at(sample_wave(8_000, 1, &[0.0, 0.5]), 16_000, 1);
        shared.playing.store(true, Ordering::Relaxed);
        assert_eq!(fill(&shared, 4), vec![0.0, 0.25, 0.5, 0.5]);
        assert!(!playing(&shared), "the note is over");
        assert!(finished(&shared));
    }

    #[test]
    fn a_note_that_has_played_to_its_end_stays_finished() {
        let shared = shared_at(sample_wave(8_000, 1, &[0.5]), 8_000, 1);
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
        let shared = shared_at(sample_wave(8_000, 1, &[0.5, 0.5, 0.5, 0.5]), 8_000, 1);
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
        let silence = [0.0f32; 1000];
        let shared = shared_at(sample_wave(1_000, 1, &silence), 1_000, 1);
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
        let shared = shared_at(sample_wave(8_000, 1, &[0.0, 0.0]), 8_000, 1);
        shared.playing.store(true, Ordering::Relaxed);
        shared.failed("the device went away".to_owned());
        assert_eq!(shared.failure().as_deref(), Some("the device went away"));
        assert!(!playing(&shared), "a failure stops the note");
        shared.failed("another sentence".to_owned());
        assert_eq!(shared.failure().as_deref(), Some("the device went away"), "the first one is kept");
    }

    #[test]
    fn a_note_without_samples_finishes_at_once() {
        let shared = shared_at(sample_wave(8_000, 1, &[]), 8_000, 1);
        shared.playing.store(true, Ordering::Relaxed);
        assert_eq!(fill(&shared, 4), vec![0.0, 0.0, 0.0, 0.0]);
        assert!(finished(&shared));
        assert_eq!(shared.position(), Duration::ZERO);
    }

    #[test]
    fn opening_seeking_and_closing_a_note_ask_for_no_device() {
        let bytes = wav(8_000, 1, 16, 1, &[0i16; 8_000]);
        let mut player = Player::open(&bytes).expect("the file is read");
        let asks = player.probe.watch();
        assert_eq!(player.duration(), Duration::from_millis(1_000));
        assert_eq!(asks.get(), 0, "opening a note asks for no device");
        player.seek(Duration::from_millis(500));
        assert_eq!(player.position(), Duration::from_millis(500));
        player.pause();
        assert!(!player.is_playing());
        assert_eq!(asks.get(), 0, "a seek and a pause ask for no device");
        player.stop();
        assert_eq!(player.position(), Duration::ZERO, "a stop forgets the place");
        drop(player);
        assert_eq!(asks.get(), 0, "closing a note asks for no device");
    }

    #[test]
    fn stopping_a_note_that_never_played_asks_for_no_device() {
        let bytes = wav(8_000, 1, 16, 1, &[0i16; 8_000]);
        let mut player = Player::open(&bytes).expect("the file is read");
        player.seek(Duration::from_millis(600));
        player.stop();
        assert!(!player.is_playing());
        assert!(!player.has_finished());
        assert!(player.failure().is_none());
        assert_eq!(player.probe.count(), 0, "a stop makes no device");
        player.probe.refuse("there is no output device");
        assert!(player.play().is_err(), "a stopped note asks for a device to play again");
        assert_eq!(player.probe.count(), 1);
    }

    #[test]
    fn a_device_that_is_not_there_is_asked_for_again_on_the_next_play() {
        let bytes = wav(8_000, 1, 16, 1, &[0i16; 8_000]);
        let player = Player::open(&bytes).expect("the file is read");
        player.seek(Duration::from_millis(250));
        player.probe.refuse("there is no output device");
        let first = player.play().expect_err("there is no device to play on");
        assert!(first.to_string().contains("no output device"), "{first}");
        assert_eq!(player.probe.count(), 1);
        assert!(!player.is_playing());
        assert_eq!(player.position(), Duration::from_millis(250), "a refused device keeps the place");
        let second = player.play().expect_err("the device is still not there");
        assert_eq!(second.to_string(), first.to_string());
        assert_eq!(player.probe.count(), 2, "a failure is not kept: the next play asks again");
        player.seek(Duration::from_millis(750));
        assert_eq!(player.probe.count(), 2, "a seek asks for no device");
        assert_eq!(player.position(), Duration::from_millis(750));
        assert_eq!(player.failure().as_deref(), Some("the audio device failed: there is no output device"));
    }
}
