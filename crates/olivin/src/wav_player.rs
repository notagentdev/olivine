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
//! Nothing is asked of the output device until someone plays: opening a file,
//! seeking in it, pausing it and closing it make no stream, so a note touches
//! the hardware only when it is heard. The stream is made by the first play,
//! used again for every pause and resume, and made again after a failure or a
//! stop, so a device that was not there the first time can still be found. The
//! samples are decoded once, as 16 bit, and turned into the device's own
//! samples inside the callback, so the note is held only once.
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
//!   `u16` or `i32` is refused, and so is a machine with no output device;
//!   both are asked for again by the next play.
//! - Seeking is to a whole frame, and a note that has played to its end stays
//!   finished until it is played again or seeks back.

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
        millis(frame_at(self.position.load(Ordering::Relaxed)), self.wave.rate)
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

/// How long `frames` last at `rate`.
fn millis(frames: usize, rate: u32) -> Duration {
    let frames = u64::try_from(frames).unwrap_or(u64::MAX);
    Duration::from_millis(frames.saturating_mul(1000) / u64::from(rate.max(1)))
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

impl Player {
    /// Open the bytes of a PCM WAV file. No device is asked for here, and none
    /// is asked for by reading or seeking: the stream is made the first time
    /// someone plays.
    pub(crate) fn open(bytes: &[u8]) -> Result<Player, PlayerError> {
        let wave = parse(bytes)?;
        Ok(Player {
            shared: Arc::new(Shared::new(wave)),
            stream: RefCell::new(None),
            #[cfg(test)]
            probe: Probe::default(),
        })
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
        let shared = shared_at(sample_wave(48_000, 1, &[16384, -16384]), 48_000, 2);
        shared.playing.store(true, Ordering::Relaxed);
        assert_eq!(fill(&shared, 2), vec![0.5, 0.5, -0.5, -0.5]);
    }

    #[test]
    fn a_stereo_note_mixed_down_to_one_channel_is_the_average_of_the_two() {
        let shared = shared_at(sample_wave(48_000, 2, &[16384, 0, 16384, 0]), 48_000, 1);
        shared.playing.store(true, Ordering::Relaxed);
        assert_eq!(fill(&shared, 2), vec![0.25, 0.25]);
    }

    #[test]
    fn a_note_plays_at_the_rate_of_the_device() {
        // 8 kHz frames on a 16 kHz device: each device frame is half a note frame.
        let shared = shared_at(sample_wave(8_000, 1, &[0, 16384]), 16_000, 1);
        shared.playing.store(true, Ordering::Relaxed);
        assert_eq!(fill(&shared, 4), vec![0.0, 0.25, 0.5, 0.5]);
        assert!(!playing(&shared), "the note is over");
        assert!(finished(&shared));
    }

    #[test]
    fn a_note_that_has_played_to_its_end_stays_finished() {
        let shared = shared_at(sample_wave(8_000, 1, &[16384]), 8_000, 1);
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
        let shared = shared_at(sample_wave(8_000, 1, &[16384, 16384, 16384, 16384]), 8_000, 1);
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
        let shared = shared_at(sample_wave(8_000, 1, &[0, 0]), 8_000, 1);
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
