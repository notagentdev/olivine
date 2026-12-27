//! What a command changed: the text files of a folder, looked at again and compared. Pure: no threads.

use std::collections::{HashMap, HashSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use crate::Change;
use crate::session::read_regular;

/// The most text kept in memory, in bytes; the text of further files is kept in temporary files.
const IN_MEMORY: usize = 256 * 1024 * 1024;

enum Text {
    Memory(String),
    /// Deleted when it is dropped.
    Disk(tempfile::TempPath),
}

impl Text {
    /// `used`: the bytes kept in memory already. `None`: the temporary file cannot be written.
    fn keep(text: String, used: usize) -> Option<Self> {
        if used.saturating_add(text.len()) <= IN_MEMORY {
            return Some(Text::Memory(text));
        }
        let mut file = tempfile::NamedTempFile::new().ok()?;
        file.write_all(text.as_bytes()).ok()?;
        Some(Text::Disk(file.into_temp_path()))
    }

    fn read(self) -> Option<String> {
        match self {
            Text::Memory(text) => Some(text),
            Text::Disk(path) => std::fs::read_to_string(&path).ok(),
        }
    }

    fn copy(&self) -> Option<String> {
        match self {
            Text::Memory(text) => Some(text.clone()),
            Text::Disk(path) => std::fs::read_to_string(path).ok(),
        }
    }

    /// The bytes it takes in memory.
    fn size(&self) -> usize {
        match self {
            Text::Memory(text) => text.len(),
            Text::Disk(_) => 0,
        }
    }
}

struct File {
    /// `None`: unknown, the next look reads the file again.
    time: Option<SystemTime>,
    len: u64,
    /// `None`: not UTF-8; such a file has no change.
    text: Option<Text>,
}

impl File {
    fn size(&self) -> usize {
        self.text.as_ref().map_or(0, Text::size)
    }
}

/// The text files of a folder at the last look. Paths are absolute, below the folder as it was given.
pub(crate) struct Snapshot {
    folder: PathBuf,
    files: HashMap<PathBuf, File>,
    /// Bytes of text kept in memory.
    size: usize,
    /// False until the first look: that one reports nothing.
    looked: bool,
    /// Files Olivine wrote itself since the last look: not reported by the next one.
    quiet: HashSet<PathBuf>,
}

/// What a look found, before it becomes the state.
pub(crate) struct Scan {
    files: Vec<(PathBuf, File)>,
    gone: Vec<PathBuf>,
}

impl Snapshot {
    /// No look yet: the first `take` reports nothing.
    pub(crate) fn new(folder: PathBuf) -> Self {
        Snapshot { folder, files: HashMap::new(), size: 0, looked: false, quiet: HashSet::new() }
    }

    /// The first look at a folder.
    #[cfg(test)]
    pub(crate) fn look(folder: &Path) -> Self {
        let mut snapshot = Snapshot::new(folder.to_owned());
        snapshot.look_again();
        snapshot
    }

    /// The changes since the last look; the folder as it is now becomes the state.
    #[cfg(test)]
    pub(crate) fn look_again(&mut self) -> Vec<Change> {
        self.scan(&AtomicBool::new(false)).map(|scan| self.take(scan)).unwrap_or_default()
    }

    /// Bytes of text kept.
    #[cfg(test)]
    pub(crate) fn size(&self) -> usize {
        self.size
    }

    /// Looks at the folder without changing the state: only files whose time or length changed are read.
    /// `None` when `stop` was set during the look.
    pub(crate) fn scan(&self, stop: &AtomicBool) -> Option<Scan> {
        let mut found = Vec::new();
        let mut passed = Vec::new();
        let mut folders = vec![self.folder.clone()];
        while let Some(folder) = folders.pop() {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            let Ok(entries) = std::fs::read_dir(&folder) else {
                passed.push(folder);
                continue;
            };
            for entry in entries.flatten() {
                // Names that begin with a dot and links are left out; a link is never followed.
                if entry.file_name().as_encoded_bytes().first() == Some(&b'.') {
                    continue;
                }
                let Ok(kind) = entry.file_type() else { continue };
                if kind.is_dir() {
                    folders.push(entry.path());
                } else if kind.is_file()
                    && let Ok(meta) = entry.metadata()
                {
                    found.push((entry.path(), meta.modified().ok(), meta.len()));
                }
            }
        }
        let mut used = self.size;
        let mut seen = HashSet::with_capacity(found.len());
        let mut files = Vec::new();
        for (path, time, len) in found {
            let known = self.files.get(&path);
            if let Some(known) = known
                && known.time.is_some()
                && known.time == time
                && known.len == len
            {
                seen.insert(path);
                continue;
            }
            used = used.saturating_sub(known.map_or(0, File::size));
            let text = read_regular(&path).and_then(|text| Text::keep(text, used));
            used += text.as_ref().map_or(0, Text::size);
            seen.insert(path.clone());
            files.push((path, File { time, len, text }));
        }
        // A folder that cannot be read is passed over: its files are not gone.
        let gone = self
            .files
            .keys()
            .filter(|path| !seen.contains(*path) && !passed.iter().any(|folder| path.starts_with(folder)))
            .cloned()
            .collect();
        Some(Scan { files, gone })
    }

    /// The scan becomes the state: the changes since the last look, sorted by path.
    pub(crate) fn take(&mut self, scan: Scan) -> Vec<Change> {
        let quiet = std::mem::take(&mut self.quiet);
        let report = std::mem::replace(&mut self.looked, true);
        let mut changes = Vec::new();
        for path in scan.gone {
            if quiet.contains(&path) {
                continue;
            }
            if let Some(before) = self.remove(&path).and_then(|file| file.text?.read()) {
                changes.push(Change { path, before: Some(before), after: None });
            }
        }
        for (path, file) in scan.files {
            if quiet.contains(&path) {
                continue;
            }
            let known = self.remove(&path);
            let new = known.is_none();
            let before = known.and_then(|file| file.text?.read());
            // The first look reports nothing: a text on the disk is not read back for it.
            if report
                && (new || before.is_some())
                && let Some(after) = file.text.as_ref().and_then(Text::copy)
                && before.as_ref() != Some(&after)
            {
                changes.push(Change { path: path.clone(), before, after: Some(after) });
            }
            self.insert(path, file);
        }
        if !report {
            return Vec::new();
        }
        changes.sort_by(|a, b| a.path.cmp(&b.path));
        changes
    }

    /// Olivine wrote the file itself: no change of the agent, also when a look runs at that moment.
    pub(crate) fn saved(&mut self, path: &Path, text: String) {
        if self.wanted(path) {
            self.insert(path.to_owned(), File { time: None, len: 0, text: Text::keep(text, self.size) });
            self.quiet.insert(path.to_owned());
        }
    }

    /// A change a driver reported, made by a tool: no command made it.
    pub(crate) fn taken(&mut self, change: &Change) {
        // The program may name the folder by another path than the app.
        let Ok(inside) = crate::relative(&change.path, &self.folder) else { return };
        let path = self.folder.join(inside);
        if !self.wanted(&path) {
            return;
        }
        self.remove(&path);
        if let Some(after) = &change.after {
            self.insert(path, File { time: None, len: 0, text: Text::keep(after.clone(), self.size) });
        }
    }

    /// A file a look would see: below the folder, no name with a dot.
    fn wanted(&self, path: &Path) -> bool {
        path.strip_prefix(&self.folder).is_ok_and(|below| {
            below.components().all(|part| {
                matches!(part, std::path::Component::Normal(name) if name.as_encoded_bytes().first() != Some(&b'.'))
            })
        })
    }

    fn insert(&mut self, path: PathBuf, file: File) {
        self.size += file.size();
        if let Some(old) = self.files.insert(path, file) {
            self.size = self.size.saturating_sub(old.size());
        }
    }

    fn remove(&mut self, path: &Path) -> Option<File> {
        let old = self.files.remove(path)?;
        self.size = self.size.saturating_sub(old.size());
        Some(old)
    }
}
