//! Writes the output of a running terminal to its snapshot, at most once a second and in the background, and
//! gives the output of an earlier run back to a new grid.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use alacritty_terminal::term::TermMode;
use parking_lot::Mutex;

use crate::snapshot::{self, Snapshot};

/// The underline colour of the line "Restored": no program sets it on text that has no underline.
pub const RESTORED_MARK: (u8, u8, u8) = (1, 2, 3);

/// Turns off what the old program may have left on, so the new shell starts clean. The cursor is saved around the
/// two commands that move it.
pub(crate) const RESET: &[u8] = b"\x18\x1b[?1049l\x1b[?1047l\x1b[?47l\x1b[?1l\x1b>\x1b[?1000l\x1b[?1002l\x1b[?1003l\
\x1b[?1004l\x1b[?1005l\x1b[?1006l\x1b[?1007h\x1b[?2004l\x1b[?25h\x1b[?7h\x1b[4l\x1b[20l\x1b[<65535u\x1b[=0u\
\x1b7\x1b[?6l\x1b[r\x1b8\x1b(B\x1b)B\x0f\x1b[0m\x1b]104\x07\x1b]110\x07\x1b]111\x07\x1b]112\x07\x1b[0 q";

/// The line between old and new output.
pub(crate) fn marker() -> Vec<u8> {
    let (r, g, b) = RESTORED_MARK;
    format!("\x1b[58:2::{r}:{g}:{b}mRestored\x1b[0m\r\n").into_bytes()
}

/// The sequences that turn on again what a program that still runs had on.
pub(crate) fn modes(mode: TermMode) -> String {
    let mut out = String::new();
    for (flag, sequence) in [
        (TermMode::ALT_SCREEN, "\x1b[?1049h"),
        (TermMode::APP_CURSOR, "\x1b[?1h"),
        (TermMode::APP_KEYPAD, "\x1b="),
        (TermMode::MOUSE_REPORT_CLICK, "\x1b[?1000h"),
        (TermMode::MOUSE_DRAG, "\x1b[?1002h"),
        (TermMode::MOUSE_MOTION, "\x1b[?1003h"),
        (TermMode::FOCUS_IN_OUT, "\x1b[?1004h"),
        (TermMode::UTF8_MOUSE, "\x1b[?1005h"),
        (TermMode::SGR_MOUSE, "\x1b[?1006h"),
        (TermMode::BRACKETED_PASTE, "\x1b[?2004h"),
    ] {
        if mode.contains(flag) {
            out.push_str(sequence);
        }
    }
    if !mode.contains(TermMode::SHOW_CURSOR) {
        out.push_str("\x1b[?25l");
    }
    let kitty = [
        TermMode::DISAMBIGUATE_ESC_CODES,
        TermMode::REPORT_EVENT_TYPES,
        TermMode::REPORT_ALTERNATE_KEYS,
        TermMode::REPORT_ALL_KEYS_AS_ESC,
        TermMode::REPORT_ASSOCIATED_TEXT,
    ];
    let flags =
        kitty.iter().enumerate().filter(|(_, flag)| mode.contains(**flag)).fold(0, |all, (at, _)| all | 1 << at);
    if flags > 0 {
        out.push_str(&format!("\x1b[>{flags}u"));
    }
    out
}

/// Drops what is drawn on the alternate screen: it is no part of the history, and a full screen program repaints
/// it for hours without ever ending a line.
#[derive(Default)]
pub(crate) struct Filter {
    alternate: bool,
    /// An escape sequence that the last read cut.
    held: Vec<u8>,
}

impl Filter {
    pub(crate) fn push(&mut self, bytes: &[u8], out: &mut Vec<u8>) {
        for &byte in bytes {
            if byte == 0x1b {
                self.pass(out);
                self.held.push(byte);
                continue;
            }
            if self.held.is_empty() {
                if !self.alternate {
                    out.push(byte);
                }
                continue;
            }
            self.held.push(byte);
            let complete = match self.held.as_slice() {
                [_, b'['] => false,
                [_, b'[', .., last] => (0x40..=0x7e).contains(last) || self.held.len() > 64,
                _ => true,
            };
            if complete {
                self.finish(out);
            }
        }
    }

    fn finish(&mut self, out: &mut Vec<u8>) {
        if let [_, b'[', b'?', parameters @ .., end @ (b'h' | b'l')] = self.held.as_slice()
            && parameters.split(|byte| *byte == b';').any(|one| matches!(one, b"47" | b"1047" | b"1049"))
        {
            self.alternate = *end == b'h';
            self.held.clear();
            return;
        }
        if self.held.ends_with(b"\x1bc") {
            self.alternate = false;
        }
        self.pass(out);
    }

    fn pass(&mut self, out: &mut Vec<u8>) {
        if !self.alternate {
            out.extend_from_slice(&self.held);
        }
        self.held.clear();
    }
}

#[derive(Default)]
pub(crate) struct Pending {
    filter: Filter,
    bytes: Vec<u8>,
}

struct Disk {
    /// Line feeds in the file.
    lines: usize,
    /// Output bytes in the file.
    bytes: usize,
    state: String,
    /// The last folder the shell was seen in: a shell that ended has none.
    cwd: String,
    /// Off when the user does not restore terminals, or closed the tab.
    saving: bool,
}

/// What the writer asks the terminal at each write.
pub(crate) struct Now {
    pub cols: u16,
    pub rows: u16,
    pub mode: TermMode,
    pub cwd: Option<PathBuf>,
}

pub(crate) struct Recorder {
    file: PathBuf,
    /// Lines kept in the file: the user can change it while the shell runs.
    max_lines: AtomicUsize,
    pending: Mutex<Pending>,
    disk: Mutex<Disk>,
}

/// A line can be long, and a program repainting one line with a carriage return can keep ending none, so the file
/// is bounded in bytes too: a kilobyte for every line, and never less than a megabyte.
fn max_bytes(max_lines: usize) -> usize {
    max_lines.saturating_mul(1024).max(1 << 20)
}

impl Recorder {
    pub(crate) fn new(file: PathBuf, max_lines: usize, old: Option<&Snapshot>, cwd: String) -> Self {
        let disk = Disk {
            lines: old.map_or(0, |old| snapshot::count_lines(&old.bytes)),
            bytes: old.map_or(0, |old| old.bytes.len()),
            state: String::new(),
            cwd,
            saving: true,
        };
        Self { file, max_lines: AtomicUsize::new(max_lines), pending: Mutex::default(), disk: Mutex::new(disk) }
    }

    /// Sets how many lines to keep; a smaller file is written at the next one.
    pub(crate) fn set_max_lines(&self, max_lines: usize) {
        self.max_lines.store(max_lines, Ordering::Relaxed);
    }

    pub(crate) fn record(&self, bytes: &[u8]) {
        let pending = &mut *self.pending.lock();
        pending.filter.push(bytes, &mut pending.bytes);
    }

    /// Writes what arrived since the last write; nothing happens when nothing did.
    pub(crate) fn flush(&self, now: impl FnOnce() -> Now) {
        let mut disk = self.disk.lock();
        let bytes = std::mem::take(&mut self.pending.lock().bytes);
        if bytes.is_empty() || !disk.saving {
            // Nothing arrived, or nothing may be written: the output is dropped, so it never piles up.
            return;
        }
        let max_lines = self.max_lines.load(Ordering::Relaxed);
        if max_lines == 0 {
            snapshot::clear(&self.file);
            return;
        }
        let max_bytes = max_bytes(max_lines);
        let now = now();
        let lines = disk.lines + snapshot::count_lines(&bytes);
        let written = if lines > max_lines.saturating_mul(2)
            || disk.bytes.saturating_add(bytes.len()) > max_bytes.saturating_mul(2)
        {
            // Twice what is kept: write anew. Otherwise only the new output is written.
            let mut all = snapshot::load(&self.file).map(|old| old.bytes).unwrap_or_default();
            all.extend_from_slice(&bytes);
            let kept = snapshot::tail(&all, max_lines, max_bytes);
            disk.lines = snapshot::count_lines(kept);
            disk.bytes = kept.len();
            let mut file = snapshot::header(now.cols, now.rows).to_vec();
            file.extend_from_slice(kept);
            snapshot::replace(&self.file, &file)
        } else {
            disk.lines = lines;
            disk.bytes += bytes.len();
            snapshot::append(&self.file, now.cols, now.rows, &bytes)
        };
        if let Err(error) = written {
            log::warn!("cannot save the output of a terminal: {error}");
        }
        if let Some(cwd) = now.cwd.as_deref().and_then(|cwd| cwd.to_str()) {
            cwd.clone_into(&mut disk.cwd);
        }
        let state = format!("{}\n{}", modes(now.mode), disk.cwd);
        if state != disk.state && snapshot::replace(&snapshot::state_file(&self.file), state.as_bytes()).is_ok() {
            disk.state = state;
        }
    }

    /// Stops writing and deletes the file, or starts again.
    pub(crate) fn set_saving(&self, saving: bool) {
        let mut disk = self.disk.lock();
        if disk.saving != saving {
            disk.saving = saving;
            disk.lines = 0;
            disk.bytes = 0;
            disk.state.clear();
            *self.pending.lock() = Pending::default();
            snapshot::clear(&self.file);
        }
    }
}

/// Calls `write` once a second until the sender is dropped.
pub(crate) fn every_second(mut write: impl FnMut() + Send + 'static) -> Option<mpsc::Sender<()>> {
    let (stop, stopped) = mpsc::channel();
    thread::Builder::new()
        .name("terminal-snapshot".into())
        .spawn(move || {
            while stopped.recv_timeout(Duration::from_secs(1)) == Err(RecvTimeoutError::Timeout) {
                write();
            }
        })
        .ok()?;
    Some(stop)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One second of a program that repaints one line, which never ends: `max_lines` alone bounds nothing.
    fn repaint(recorder: &Recorder, chunks: usize) {
        let now = || Now { cols: 80, rows: 24, mode: TermMode::empty(), cwd: None };
        let chunk = vec![b'x'; 64 * 1024];
        for _ in 0..chunks {
            recorder.record(&chunk);
            recorder.flush(now);
        }
    }

    #[test]
    fn a_line_that_never_ends_does_not_grow_the_file_without_bound() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("1.snap");
        let recorder = Recorder::new(file.clone(), 100, None, String::new());
        repaint(&recorder, 100);
        let saved = std::fs::metadata(&file).unwrap().len();
        let bound = (2 * (1 << 20) + snapshot::HEADER) as u64;
        assert!(saved <= bound, "{saved} bytes for one line");
    }

    #[test]
    fn a_new_limit_shrinks_the_file_at_the_next_write() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("1.snap");
        let recorder = Recorder::new(file.clone(), 1000, None, String::new());
        let now = || Now { cols: 80, rows: 24, mode: TermMode::empty(), cwd: None };
        recorder.record(b"one\r\ntwo\r\nthree\r\nfour\r\n");
        recorder.flush(now);
        recorder.set_max_lines(1);
        recorder.record(b"five\r\n");
        recorder.flush(now);
        let snapshot = snapshot::load(&file).unwrap();
        assert_eq!(snapshot.bytes, b"five\r\n".to_vec());
    }
}
