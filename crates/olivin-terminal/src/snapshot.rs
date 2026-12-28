// Ported from NotTerm (MIT), crates/notterm-terminal/src/scrollback_snapshot.rs.

//! The output a shell wrote, kept on disk and fed to a new grid after a restart. The bytes are the stream that fed
//! the emulator, so colours, wide characters and links come back as they were; the shell never sees them.
//!
//! A file: `[OLV1][u16 BE cols][u16 BE rows][output bytes]`. New output is appended. Next to it, `<file>.state`
//! holds what changes without output: the modes a live program left on (first line) and the folder of the shell.

use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 4] = b"OLV1";
/// Magic, columns and rows.
pub(crate) const HEADER: usize = 8;

/// A file read back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub cols: u16,
    pub rows: u16,
    pub bytes: Vec<u8>,
}

pub(crate) fn header(cols: u16, rows: u16) -> [u8; HEADER] {
    let [c0, c1] = cols.to_be_bytes();
    let [r0, r1] = rows.to_be_bytes();
    let [a, b, c, d] = *MAGIC;
    [a, b, c, d, c0, c1, r0, r1]
}

/// The contents of a file; `None` for a file of another format, a cut header or no output.
pub fn decode(raw: &[u8]) -> Option<Snapshot> {
    let (fixed, bytes) = raw.split_first_chunk::<HEADER>()?;
    let [a, b, c, d, c0, c1, r0, r1] = *fixed;
    let (cols, rows) = (u16::from_be_bytes([c0, c1]), u16::from_be_bytes([r0, r1]));
    if [a, b, c, d] != *MAGIC || cols == 0 || rows == 0 || bytes.is_empty() {
        return None;
    }
    Some(Snapshot { cols, rows, bytes: bytes.to_vec() })
}

/// The end of `bytes` that holds its last `max_lines` lines. The cut is after a line feed, so it never splits a
/// character.
pub fn tail_lines(bytes: &[u8], max_lines: usize) -> &[u8] {
    if max_lines == 0 {
        return &[];
    }
    let end = bytes.iter().rposition(|byte| *byte != b'\n').map_or(0, |at| at + 1);
    let mut seen = 0;
    for (at, byte) in bytes.get(..end).unwrap_or_default().iter().enumerate().rev() {
        if *byte == b'\n' {
            seen += 1;
            if seen >= max_lines {
                return bytes.get(at + 1..).unwrap_or_default();
            }
        }
    }
    bytes
}

/// The end of `bytes` that holds its last `max_lines` lines and no more than `max_bytes` bytes. A line can be very
/// long without ever ending or being redrawn, so a line count alone bounds nothing: the cut is at the start of a
/// character, so the grid never sees half of one.
pub fn tail(bytes: &[u8], max_lines: usize, max_bytes: usize) -> &[u8] {
    let kept = tail_lines(bytes, max_lines);
    let Some(start) = kept.len().checked_sub(max_bytes) else { return kept };
    let rest = kept.get(start..).unwrap_or_default();
    // Continuation bytes are the middle of a character: skip them and the cut is where a character starts again.
    let cut = rest.iter().position(|byte| byte & 0b1100_0000 != 0b1000_0000).unwrap_or(rest.len());
    kept.get(start + cut..).unwrap_or_default()
}

pub(crate) fn count_lines(bytes: &[u8]) -> usize {
    bytes.iter().filter(|byte| **byte == b'\n').count()
}

/// Makes the folder of `path`, private to the user: what a terminal showed can be a secret.
fn make_folder(path: &Path) -> io::Result<()> {
    let Some(folder) = path.parent() else { return Ok(()) };
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)
}

fn private() -> std::fs::OpenOptions {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

/// Writes `bytes` to `path` through a temporary file, so a crash leaves the old file or the new one.
pub(crate) fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    make_folder(path)?;
    let temporary = temporary(path);
    let written = private().truncate(true).open(&temporary).and_then(|mut file| file.write_all(bytes));
    written.and_then(|()| std::fs::rename(&temporary, path)).inspect_err(|_| {
        let _ = std::fs::remove_file(&temporary);
    })
}

/// Adds `bytes` to the end of the file at `path`, making it with its header when it is not there, and sets the size
/// the output was last written for.
pub(crate) fn append(path: &Path, cols: u16, rows: u16, bytes: &[u8]) -> io::Result<()> {
    make_folder(path)?;
    let mut file = private().truncate(false).open(path)?;
    file.write_all(&header(cols, rows))?;
    file.seek(SeekFrom::End(0))?;
    file.write_all(bytes)
}

fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

fn temporary(path: &Path) -> PathBuf {
    beside(path, ".tmp")
}

pub(crate) fn state_file(path: &Path) -> PathBuf {
    beside(path, ".state")
}

/// The file at `path`, if it is there and whole.
pub fn load(path: &Path) -> Option<Snapshot> {
    decode(&std::fs::read(path).ok()?)
}

/// Deletes the file at `path`, its state and temporary files; nothing happens when there is none.
pub fn clear(path: &Path) {
    let state = state_file(path);
    for file in [temporary(path), temporary(&state), state, path.to_owned()] {
        let _ = std::fs::remove_file(file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snapshot_is_appended_to_and_keeps_the_latest_size() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("folder").join("1.snap");
        append(&path, 80, 24, b"one\r\n").unwrap();
        append(&path, 100, 30, "漢\r\n".as_bytes()).unwrap();
        let snapshot = load(&path).unwrap();
        assert_eq!((snapshot.cols, snapshot.rows), (100, 30));
        assert_eq!(snapshot.bytes, "one\r\n漢\r\n".as_bytes());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &Path| path.metadata().unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&path), 0o600);
            assert_eq!(mode(path.parent().unwrap()), 0o700);
        }
        clear(&path);
        assert!(!path.exists());
    }

    #[test]
    fn a_damaged_snapshot_is_nothing() {
        assert!(decode(b"").is_none());
        assert!(decode(b"VRN4\0P\0\x18old format").is_none());
        assert!(decode(b"OLV1\0P").is_none());
        assert!(decode(b"OLV1\0\0\0\x18no columns").is_none());
        assert!(decode(&header(80, 24)).is_none());
    }

    #[test]
    fn snapshot_tail_lines_never_cuts_inside_a_line() {
        assert_eq!(tail_lines(b"a\nb\nc", 2), b"b\nc");
        assert_eq!(tail_lines(b"a\nb\nc\n\n\n", 1), b"c\n\n\n");
        assert_eq!(tail_lines(b"a\nb", 5), b"a\nb");
        assert_eq!(tail_lines(b"a\nb", 0), b"");
        assert_eq!(tail_lines("漢\n字\n".as_bytes(), 1), "字\n".as_bytes());
    }

    #[test]
    fn snapshot_tail_bounds_a_line_that_never_ends() {
        assert_eq!(tail(b"a\nb\nc", 5, 100), b"a\nb\nc");
        let line = "字".repeat(1000);
        let kept = std::str::from_utf8(tail(line.as_bytes(), 10, 1000)).unwrap();
        assert!(kept.len() <= 1000);
        assert!(kept.len() >= 997);
        assert!(kept.starts_with('字') && kept.ends_with('字'));
        // The cut lands in the middle of a character here, and backs up to its start.
        let kept = std::str::from_utf8(tail(line.as_bytes(), 10, 1001)).unwrap();
        assert!(kept.len() <= 1001 && kept.chars().all(|ch| ch == '字'));
    }
}
