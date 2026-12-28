//! The microphone, and the bounded buffer between it and the file.
//!
//! The audio callback must never wait and never allocate, so it pushes into a buffer of a fixed
//! size and drops the newest samples when the writer is behind; the writer drains it on its own
//! thread. A test takes the microphone's place with its own [`Capture`].

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig};

use super::RecorderError;
use super::wav::RecordFormat;

/// The samples held while the writer catches up: ten seconds of stereo at 48 kHz.
const WAITING: usize = 480_000;

/// The samples one pass of the callback converts.
const CHUNK: usize = 1024;

/// What the audio callback and the writer share.
#[derive(Default)]
struct Shared {
    samples: Mutex<VecDeque<f32>>,
    ready: Condvar,
    running: AtomicBool,
    dropped: AtomicU64,
    failure: Mutex<Option<String>>,
}

/// Where a capture puts its samples: a bounded buffer the writer drains.
#[derive(Clone)]
pub(crate) struct SampleSink(Arc<Shared>);

impl SampleSink {
    pub(crate) fn open() -> Self {
        let shared = Shared {
            samples: Mutex::new(VecDeque::with_capacity(WAITING)),
            running: AtomicBool::new(true),
            ..Shared::default()
        };
        SampleSink(Arc::new(shared))
    }

    /// Adds the samples of one callback. It never waits for room: when the buffer is full the
    /// newest samples are dropped, and counted, so the callback keeps its deadline.
    pub(crate) fn push(&self, samples: &[f32]) {
        let Ok(mut waiting) = self.0.samples.try_lock() else {
            self.0.dropped.fetch_add(samples.len() as u64, Ordering::Relaxed);
            return;
        };
        if !self.running() {
            return;
        }
        let room = WAITING.saturating_sub(waiting.len());
        let kept = room.min(samples.len());
        if kept < samples.len() {
            self.0.dropped.fetch_add((samples.len() - kept) as u64, Ordering::Relaxed);
        }
        if let Some(kept) = samples.get(..kept) {
            waiting.extend(kept.iter().copied());
        }
        drop(waiting);
        self.0.ready.notify_one();
    }

    /// Whether the capture is still sending.
    pub(crate) fn running(&self) -> bool {
        self.0.running.load(Ordering::Relaxed)
    }

    /// The samples dropped because the writer was behind.
    pub(crate) fn dropped(&self) -> u64 {
        self.0.dropped.load(Ordering::Relaxed)
    }

    /// Ends the capture: no sample pushed afterwards is kept.
    pub(crate) fn close(&self) {
        self.0.running.store(false, Ordering::Relaxed);
        self.0.ready.notify_all();
    }

    /// What the device said went wrong, when it did.
    pub(crate) fn failure(&self) -> Option<String> {
        self.0.failure.lock().ok().and_then(|failure| failure.clone())
    }

    /// Remembers the first thing the device said went wrong, then ends the capture.
    pub(crate) fn fail(&self, message: String) {
        if let Ok(mut failure) = self.0.failure.lock()
            && failure.is_none()
        {
            *failure = Some(message);
        }
        self.close();
    }

    /// Takes every sample waiting, waiting up to `timeout` for the first one.
    pub(crate) fn drain(&self, timeout: Duration) -> Vec<f32> {
        let Ok(mut waiting) = self.0.samples.lock() else { return Vec::new() };
        if waiting.is_empty() && self.running() {
            match self.0.ready.wait_timeout(waiting, timeout) {
                Ok((next, _)) => waiting = next,
                Err(poisoned) => waiting = poisoned.into_inner().0,
            }
        }
        Vec::from(std::mem::take(&mut *waiting))
    }
}

/// A source of samples: the microphone in the app, a test signal in tests.
pub(crate) trait Capture {
    /// Opens the device and fills `sink` with its samples, telling how they come.
    fn start(&mut self, sink: SampleSink) -> Result<RecordFormat, RecorderError>;

    /// Closes the device.
    fn stop(&mut self);
}

/// The system's default input device.
#[derive(Default)]
pub(crate) struct Microphone {
    stream: Option<Stream>,
}

impl Capture for Microphone {
    fn start(&mut self, sink: SampleSink) -> Result<RecordFormat, RecorderError> {
        self.stop();
        let host = cpal::default_host();
        let device = host.default_input_device().ok_or(RecorderError::NoInputDevice)?;
        let supported = device.default_input_config().map_err(|error| RecorderError::Device(error.to_string()))?;
        let format = RecordFormat { sample_rate: supported.sample_rate().0, channels: supported.channels() };
        let config = supported.config();
        let stream = match supported.sample_format() {
            SampleFormat::F32 => open::<f32>(&device, &config, &sink)?,
            SampleFormat::I16 => open::<i16>(&device, &config, &sink)?,
            SampleFormat::U16 => open::<u16>(&device, &config, &sink)?,
            SampleFormat::I32 => open::<i32>(&device, &config, &sink)?,
            other => return Err(RecorderError::UnsupportedFormat(format!("{other:?}"))),
        };
        stream.play().map_err(|error| RecorderError::Device(error.to_string()))?;
        self.stream = Some(stream);
        Ok(format)
    }

    fn stop(&mut self) {
        self.stream = None;
    }
}

/// Builds the input stream of `device`, converting whatever it speaks to `f32`.
fn open<T>(device: &cpal::Device, config: &StreamConfig, sink: &SampleSink) -> Result<Stream, RecorderError>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let data = sink.clone();
    let failure = sink.clone();
    device
        .build_input_stream::<T, _, _>(
            config,
            move |input: &[T], _: &cpal::InputCallbackInfo| {
                let mut converted = [0.0f32; CHUNK];
                for chunk in input.chunks(CHUNK) {
                    for (slot, sample) in converted.iter_mut().zip(chunk.iter()) {
                        *slot = f32::from_sample(*sample);
                    }
                    if let Some(samples) = converted.get(..chunk.len()) {
                        data.push(samples);
                    }
                }
            },
            move |error| failure.fail(error.to_string()),
            None,
        )
        .map_err(|error| RecorderError::Device(error.to_string()))
}
