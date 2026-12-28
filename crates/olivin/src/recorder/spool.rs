//! Writing the samples of a recording to its file, off the main thread.
//!
//! The writer decides when the recording ends, not the main thread: when the file cannot be
//! written any more, or reaches the most a WAV file can hold, it ends the capture itself, so the
//! device is closed and the app hears about it on its next tick instead of recording into
//! nothing.

use std::fs::File;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use async_channel::Receiver;

use super::RecorderError;
use super::capture::SampleSink;
use super::wav::{self, RecordFormat};

/// How long the writer waits for samples before it looks at the sink again.
const WAIT: Duration = Duration::from_millis(20);

/// What the status says when the file cannot grow any further.
pub(crate) const LIMIT: &str = "the recording reached its size limit";

/// The end of the writing: the sample bytes in the file, or what stopped it.
pub(crate) struct SpoolEnd {
    pub(crate) bytes: u64,
    pub(crate) failure: Option<String>,
}

/// How the writing ended.
enum Written {
    /// The capture closed: this many sample bytes are in the file.
    Stopped(u64),
    /// The file reached its limit: this many sample bytes are in the file.
    Limit(u64),
}

/// Starts writing the samples of `sink` to `path`, and tells at the end.
pub(crate) fn start(
    path: PathBuf,
    format: RecordFormat,
    sink: SampleSink,
) -> Result<Receiver<SpoolEnd>, RecorderError> {
    start_bounded(path, format, sink, wav::MAX_DATA)
}

/// Starts writing, and stops at `limit` sample bytes instead of the most a WAV file can hold.
pub(crate) fn start_bounded(
    path: PathBuf,
    format: RecordFormat,
    sink: SampleSink,
    limit: u64,
) -> Result<Receiver<SpoolEnd>, RecorderError> {
    let (sender, receiver) = async_channel::unbounded();
    std::thread::Builder::new()
        .name("recording".to_string())
        .spawn(move || {
            let end = write(&path, format, &sink, limit);
            match &end.failure {
                Some(failure) => sink.fail(failure.clone()),
                None => sink.close(),
            }
            sender.send_blocking(end).ok();
            sender.close();
        })
        .map_err(|error| RecorderError::Storage(error.to_string()))?;
    Ok(receiver)
}

/// Writes the samples as they come, then puts the real sizes in the header.
fn write(path: &Path, format: RecordFormat, sink: &SampleSink, limit: u64) -> SpoolEnd {
    match spool(path, format, sink, limit) {
        Ok(Written::Stopped(bytes)) => SpoolEnd { bytes, failure: None },
        Ok(Written::Limit(bytes)) => SpoolEnd { bytes, failure: Some(LIMIT.to_string()) },
        Err(failure) => SpoolEnd { bytes: 0, failure: Some(failure) },
    }
}

/// Writes until the capture closes or the room runs out: a failure is never swallowed, it
/// becomes the end of the writing.
fn spool(path: &Path, format: RecordFormat, sink: &SampleSink, limit: u64) -> Result<Written, String> {
    let mut file = File::create_new(path).map_err(|error| error.to_string())?;
    file.write_all(&wav::header(format, 0)).map_err(|error| error.to_string())?;
    let frame = format.frame_bytes().max(1);
    let mut data: u64 = 0;
    let end = loop {
        let room = usize::try_from(limit.saturating_sub(data)).unwrap_or(usize::MAX) / frame * frame;
        if room == 0 {
            break Written::Limit(data);
        }
        let samples = sink.drain(WAIT);
        if samples.is_empty() {
            if sink.running() {
                continue;
            }
            break Written::Stopped(data);
        }
        let bytes = wav::pcm16(&samples);
        let kept = bytes.len().min(room) / frame * frame;
        if kept == 0 {
            break Written::Limit(data);
        }
        let written = bytes.get(..kept).ok_or_else(|| "the writer cut the samples wrongly".to_string())?;
        file.write_all(written).map_err(|error| error.to_string())?;
        data += kept as u64;
    };
    close(&mut file, format, data)?;
    Ok(end)
}

/// Rewrites the header with the sizes the recording really has.
fn close(file: &mut File, format: RecordFormat, data: u64) -> Result<(), String> {
    let data = u32::try_from(data).map_err(|error| error.to_string())?;
    file.seek(SeekFrom::Start(0)).map_err(|error| error.to_string())?;
    file.write_all(&wav::header(format, data)).map_err(|error| error.to_string())?;
    file.sync_all().map_err(|error| error.to_string())
}
