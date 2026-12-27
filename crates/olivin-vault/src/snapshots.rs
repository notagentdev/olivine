use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use olivin_core::{FileKind, VaultPath};

use crate::{VaultError, vault::atomic_write};

pub struct Snapshots {
    dir: PathBuf,
    #[cfg(test)]
    hash: fn(&VaultPath) -> u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub path: VaultPath,
    pub taken: u64,
    pub bytes: u64,
}

fn entries(dir: &Path) -> io::Result<Vec<fs::DirEntry>> {
    match fs::read_dir(dir) {
        Ok(iter) => iter.collect(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

fn hash(path: &VaultPath) -> u64 {
    path.as_str().bytes().fold(0xcbf29ce484222325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3))
}

impl Snapshots {
    pub fn open(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            #[cfg(test)]
            hash,
        }
    }

    #[cfg(test)]
    pub(crate) fn with_hash(dir: impl Into<PathBuf>, hash: fn(&VaultPath) -> u64) -> Self {
        Self { dir: dir.into(), hash }
    }

    fn bucket(&self, path: &VaultPath) -> PathBuf {
        #[cfg(test)]
        let value = (self.hash)(path);
        #[cfg(not(test))]
        let value = hash(path);
        self.dir.join(format!("{value:016x}"))
    }

    fn folder(&self, path: &VaultPath, create: bool) -> io::Result<Option<PathBuf>> {
        let bucket = self.bucket(path);
        let mut used = Vec::new();
        for entry in entries(&bucket)? {
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let name = entry.file_name();
            if let Some(number) = name.to_str().and_then(|s| s.parse::<u64>().ok()) {
                used.push(number);
                match fs::read_to_string(entry.path().join("path")) {
                    Ok(found) if found == path.as_str() => return Ok(Some(entry.path())),
                    Ok(_) => {}
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e),
                }
            }
        }
        if !create {
            return Ok(None);
        }
        let number = (0..).find(|n| !used.contains(n)).ok_or_else(|| io::Error::other("no free snapshot folder"))?;
        let folder = bucket.join(number.to_string());
        fs::create_dir_all(&folder)?;
        atomic_write(&folder.join("path"), path.as_str().as_bytes())?;
        Ok(Some(folder))
    }

    fn list(&self, path: &VaultPath, folder: &Path) -> io::Result<Vec<Snapshot>> {
        let mut result = Vec::new();
        for entry in entries(folder)? {
            let name = entry.file_name();
            let Some(taken) =
                name.to_str().and_then(|s| s.strip_suffix(".snapshot")).and_then(|s| s.parse::<u64>().ok())
            else {
                continue;
            };
            if entry.file_type()?.is_file() {
                result.push(Snapshot { path: path.clone(), taken, bytes: entry.metadata()?.len() });
            }
        }
        result.sort_by_key(|snapshot| std::cmp::Reverse(snapshot.taken));
        Ok(result)
    }

    pub fn take(&self, path: &VaultPath, text: &str, now: u64, every: u64) -> Result<bool, VaultError> {
        if !Self::keeps(path, text) {
            return Ok(false);
        }
        self.keep(path, text.as_bytes(), now, Some(every))
    }

    /// Keeps the pre-edit text without waiting for the normal snapshot interval.
    /// Callers serialize writes to a store, as with `take` and `moved`.
    pub fn take_forced(&self, path: &VaultPath, text: &str, now: u64) -> Result<bool, VaultError> {
        if !Self::keeps(path, text) {
            return Ok(false);
        }
        self.keep(path, text.as_bytes(), now, None)
    }

    /// Keeps the bytes of a file that has no text form, such as a PDF, without waiting for an interval.
    /// Callers serialize writes to a store, as with the other `take` functions.
    pub fn take_bytes(&self, path: &VaultPath, bytes: &[u8], now: u64) -> Result<bool, VaultError> {
        self.keep(path, bytes, now, None)
    }

    /// Whether this path holds a document that can be snapshotted and restored as text.
    pub fn supports(path: &VaultPath) -> bool {
        path.kind() != FileKind::Other
            || path
                .extension()
                .is_some_and(|ext| ["base", "svg", "widget"].iter().any(|known| ext.eq_ignore_ascii_case(known)))
    }

    /// Whether this text of this path can be kept: like `supports`, but a `.svg` only if it is
    /// an Olivine drawing, not a picture.
    pub fn keeps(path: &VaultPath, text: &str) -> bool {
        Self::supports(path)
            && (!path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
                || text.contains("data-olivin-drawing"))
    }

    fn keep(&self, path: &VaultPath, bytes: &[u8], mut now: u64, every: Option<u64>) -> Result<bool, VaultError> {
        if let Some(folder) = self.folder(path, false)? {
            let mut candidates: Vec<_> = entries(&folder)?
                .into_iter()
                .filter_map(|entry| {
                    let taken = entry.file_name().to_str()?.strip_suffix(".snapshot")?.parse::<u64>().ok()?;
                    Some((taken, entry))
                })
                .collect();
            candidates.sort_by_key(|(taken, _)| std::cmp::Reverse(*taken));
            for (taken, entry) in candidates {
                if !entry.file_type()?.is_file() {
                    continue;
                }
                if every.is_some_and(|every| now.saturating_sub(taken) < every) || fs::read(entry.path())? == bytes {
                    return Ok(false);
                }
                break;
            }
        }
        let folder = self.folder(path, true)?.ok_or_else(|| io::Error::other("snapshot folder missing"))?;
        loop {
            let target = folder.join(format!("{now}.snapshot"));
            if every.is_none() {
                match fs::symlink_metadata(&target) {
                    Ok(_) => {
                        now = now.checked_add(1).ok_or_else(|| io::Error::other("no free snapshot time"))?;
                        continue;
                    }
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error.into()),
                }
            }
            atomic_write(&target, bytes)?;
            return Ok(true);
        }
    }

    pub fn of(&self, path: &VaultPath) -> Result<Vec<Snapshot>, VaultError> {
        match self.folder(path, false)? {
            Some(folder) => Ok(self.list(path, &folder)?),
            None => Ok(Vec::new()),
        }
    }

    pub fn text(&self, snapshot: &Snapshot) -> Result<String, VaultError> {
        let folder = self
            .folder(&snapshot.path, false)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "snapshot not found"))?;
        Ok(fs::read_to_string(folder.join(format!("{}.snapshot", snapshot.taken)))?)
    }

    pub fn bytes(&self, snapshot: &Snapshot) -> Result<Vec<u8>, VaultError> {
        let folder = self
            .folder(&snapshot.path, false)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "snapshot not found"))?;
        Ok(fs::read(folder.join(format!("{}.snapshot", snapshot.taken)))?)
    }

    pub fn notes(&self) -> Result<Vec<VaultPath>, VaultError> {
        let mut result = Vec::new();
        for bucket in entries(&self.dir)? {
            if !bucket.file_type()?.is_dir() {
                continue;
            }
            for entry in entries(&bucket.path())? {
                if !entry.file_type()?.is_dir() {
                    continue;
                }
                let content = match fs::read_to_string(entry.path().join("path")) {
                    Ok(content) => content,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                    Err(e) => return Err(e.into()),
                };
                if let Some(path) = VaultPath::new(&content)
                    && !self.list(&path, &entry.path())?.is_empty()
                {
                    result.push(path);
                }
            }
        }
        result.sort();
        Ok(result)
    }

    /// On a timestamp collision, the destination snapshot wins.
    pub fn moved(&self, from: &VaultPath, to: &VaultPath) -> Result<(), VaultError> {
        if from == to {
            return Ok(());
        }
        let prefix = format!("{}/", from.as_str());
        let mut moves: Vec<_> = self
            .notes()?
            .into_iter()
            .filter_map(|path| {
                let suffix = if path == *from { "" } else { path.as_str().strip_prefix(&prefix)? };
                let dest = if suffix.is_empty() { to.clone() } else { to.join(suffix)? };
                Some((path, dest))
            })
            .collect();
        if to.as_str().starts_with(&prefix) {
            moves.reverse();
        }
        for (source, dest) in moves {
            let source_folder =
                self.folder(&source, false)?.ok_or_else(|| io::Error::other("snapshot folder missing"))?;
            let target_folder = self.folder(&dest, true)?.ok_or_else(|| io::Error::other("snapshot folder missing"))?;
            for snapshot in self.list(&source, &source_folder)? {
                let name = format!("{}.snapshot", snapshot.taken);
                if !target_folder.join(&name).try_exists()? {
                    let content = fs::read(source_folder.join(&name))?;
                    atomic_write(&target_folder.join(&name), &content)?;
                }
                fs::remove_file(source_folder.join(name))?;
            }
            fs::remove_file(source_folder.join("path"))?;
            if entries(&source_folder)?.is_empty() {
                fs::remove_dir(source_folder)?;
            }
        }
        Ok(())
    }

    pub fn prune(&self, now: u64, keep: u64) -> Result<usize, VaultError> {
        let mut count = 0;
        for bucket in entries(&self.dir)? {
            if !bucket.file_type()?.is_dir() {
                fs::remove_file(bucket.path())?;
                continue;
            }
            for folder in entries(&bucket.path())? {
                if !folder.file_type()?.is_dir() {
                    fs::remove_file(folder.path())?;
                    continue;
                }
                let mut left = false;
                for file in entries(&folder.path())? {
                    let name = file.file_name();
                    if name == "path" {
                        continue;
                    }
                    let taken =
                        name.to_str().and_then(|s| s.strip_suffix(".snapshot")).and_then(|s| s.parse::<u64>().ok());
                    if let Some(taken) = taken
                        && file.file_type()?.is_file()
                    {
                        if taken.saturating_add(keep) < now {
                            fs::remove_file(file.path())?;
                            count += 1;
                        } else {
                            left = true;
                        }
                    } else if file.file_type()?.is_dir() {
                        fs::remove_dir_all(file.path())?;
                    } else {
                        fs::remove_file(file.path())?;
                    }
                }
                if !left {
                    fs::remove_dir_all(folder.path())?;
                }
            }
            if entries(&bucket.path())?.is_empty() {
                fs::remove_dir(bucket.path())?;
            }
        }
        Ok(count)
    }

    pub fn clear(&self) -> Result<(), VaultError> {
        match fs::remove_dir_all(&self.dir) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}
