//! What a command changed: the text files of a folder, looked at again and compared. Pure: no threads.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use crate::Change;
use crate::session::read_regular;

/// The largest file whose text is kept.
const MAX_FILE: u64 = 1024 * 1024;
/// The most text kept in all, in bytes.
const MAX_ALL: usize = 256 * 1024 * 1024;

struct File {
    /// `None`: unknown, the next look reads the file again.
    time: Option<SystemTime>,
    len: u64,
    /// `None`: not UTF-8, too large or beyond `MAX_ALL`; such a file has no change.
    text: Option<String>,
}

/// The text files of a folder at the last look. Paths are absolute, below the folder as it was given.
pub(crate) struct Snapshot {
    folder: PathBuf,
    files: HashMap<PathBuf, File>,
    /// Bytes of text kept.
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
            used = used.saturating_sub(known.and_then(|known| known.text.as_ref()).map_or(0, String::len));
            let text = (len <= MAX_FILE && used.saturating_add(len as usize) <= MAX_ALL)
                .then(|| read_regular(&path))
                .flatten()
                .filter(|text| text.len() as u64 <= MAX_FILE);
            used += text.as_ref().map_or(0, String::len);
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
            if let Some(File { text: Some(before), .. }) = self.remove(&path) {
                changes.push(Change { path, before: Some(before), after: None });
            }
        }
        for (path, file) in scan.files {
            if quiet.contains(&path) {
                continue;
            }
            let change = match (self.remove(&path), &file.text) {
                (None, Some(after)) => Some(Change { path: path.clone(), before: None, after: Some(after.clone()) }),
                (Some(File { text: Some(before), .. }), Some(after)) if before != *after => {
                    Some(Change { path: path.clone(), before: Some(before), after: Some(after.clone()) })
                }
                _ => None,
            };
            changes.extend(change);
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
            self.insert(path.to_owned(), File { time: None, len: 0, text: Some(text) });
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
            self.insert(path, File { time: None, len: 0, text: Some(after.clone()) });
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
        self.size += file.text.as_ref().map_or(0, String::len);
        if let Some(old) = self.files.insert(path, file) {
            self.size = self.size.saturating_sub(old.text.as_ref().map_or(0, String::len));
        }
    }

    fn remove(&mut self, path: &Path) -> Option<File> {
        let old = self.files.remove(path)?;
        self.size = self.size.saturating_sub(old.text.as_ref().map_or(0, String::len));
        Some(old)
    }
}
