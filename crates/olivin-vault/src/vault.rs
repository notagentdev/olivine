use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use olivin_core::{FileKind, VaultPath};

use crate::config::AttachmentPlace;
use crate::error::VaultError;
use crate::watch::{self, VaultEvent, Watcher};

/// Where `delete` puts things: inside the vault, so the caller can still undo.
const TRASH: &str = ".trash";

/// One file or folder found by [`Vault::scan`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: VaultPath,
    pub is_dir: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Times {
    pub modified: Option<SystemTime>,
    pub created: Option<SystemTime>,
}

/// Text read from a vault path, with the disk version observed before the read.
#[derive(Debug)]
pub struct ReadVersion {
    path: VaultPath,
    absolute: PathBuf,
    text: String,
    metadata: fs::Metadata,
    #[cfg(windows)]
    handle: Option<same_file::Handle>,
}

impl ReadVersion {
    pub fn text(&self) -> &str {
        &self.text
    }

    fn unchanged(&self, metadata: &fs::Metadata) -> Option<bool> {
        if self.metadata.len() != metadata.len() || self.metadata.created().ok() != metadata.created().ok() {
            return Some(false);
        }
        if self.metadata.modified().ok()? != metadata.modified().ok()? {
            return Some(false);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let before = &self.metadata;
            Some(
                (before.dev(), before.ino(), before.ctime(), before.ctime_nsec())
                    == (metadata.dev(), metadata.ino(), metadata.ctime(), metadata.ctime_nsec()),
            )
        }
        #[cfg(windows)]
        {
            let original = self.handle.as_ref()?;
            let current = same_file::Handle::from_path(&self.absolute).ok()?;
            Some(original == &current)
        }
    }
}

/// Where a deleted file goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Trash {
    /// `.trash/` of the vault.
    #[default]
    Vault,
    /// The trash of the system.
    System,
    /// Nowhere: the file is removed for good.
    Permanent,
}

/// A folder of notes on disk: the only place in Olivine that touches a vault's files.
#[derive(Debug)]
pub struct Vault {
    root: PathBuf,
    name: String,
}

impl Vault {
    /// Opens the folder at `root`. The root is canonicalized, so every path this
    /// vault reports matches what a file system watcher reports.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self, VaultError> {
        let requested = root.into();
        let canonical = requested.canonicalize().map_err(|_| VaultError::NotADirectory(requested.clone()))?;
        if !canonical.is_dir() {
            return Err(VaultError::NotADirectory(requested));
        }
        let name = match canonical.file_name() {
            Some(name) => name.to_string_lossy().into_owned(),
            None => canonical.display().to_string(),
        };
        Ok(Self { root: canonical, name })
    }

    /// The canonical vault root.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The name of the vault folder.
    pub fn name(&self) -> String {
        self.name.clone()
    }

    /// Every file and folder below the root, sorted by path. Dot entries are
    /// skipped together with everything below them, and symlinks are not followed.
    pub fn scan(&self) -> Result<Vec<Entry>, VaultError> {
        Ok(walk_sorted(&self.root, &self.root)?)
    }

    pub fn times(&self, path: &VaultPath) -> Times {
        self.times_with(path, |path| fs::symlink_metadata(path))
    }

    pub(crate) fn times_with(
        &self,
        path: &VaultPath,
        mut stat: impl FnMut(&Path) -> io::Result<fs::Metadata>,
    ) -> Times {
        let mut current = self.root.clone();
        let mut last = None;
        for part in path.as_str().split('/') {
            current.push(part);
            match stat(&current) {
                Ok(metadata) if !metadata.is_symlink() => last = Some(metadata),
                _ => return Times::default(),
            }
        }
        last.map(|metadata| Times { modified: metadata.modified().ok(), created: metadata.created().ok() })
            .unwrap_or_default()
    }

    pub fn read(&self, path: &VaultPath) -> Result<String, VaultError> {
        Ok(fs::read_to_string(path.to_fs(&self.root))?)
    }

    pub fn read_bytes(&self, path: &VaultPath) -> Result<Vec<u8>, VaultError> {
        Ok(fs::read(path.to_fs(&self.root))?)
    }

    /// Writes `text` atomically: a temporary dot file in the same folder, then a
    /// rename over the target, so a crash never leaves a half-written note.
    pub fn write(&self, path: &VaultPath, text: &str) -> Result<(), VaultError> {
        self.write_bytes(path, text.as_bytes())
    }

    /// Writes `text` as [`Vault::write`] does, but only if the file holds `expected`.
    /// A missing file returns the original read error. A change by another program
    /// between the read and the write is not detected.
    pub fn replace(&self, path: &VaultPath, expected: &str, text: &str) -> Result<(), VaultError> {
        if self.read(path)? != expected {
            return Err(VaultError::Changed(path.clone()));
        }
        self.write(path, text)
    }

    /// Reads a note once for a subsequent [`Vault::replace_read`] call.
    pub fn read_for_replace(&self, path: &VaultPath) -> Result<ReadVersion, VaultError> {
        let absolute = path.to_fs(&self.root);
        let mut file = File::open(&absolute)?;
        let metadata = file.metadata()?;
        let mut text = String::new();
        text.try_reserve_exact(usize::try_from(metadata.len()).unwrap_or_default()).map_err(io::Error::other)?;
        file.read_to_string(&mut text)?;
        #[cfg(windows)]
        let handle = same_file::Handle::from_file(file).ok();
        Ok(ReadVersion {
            path: path.clone(),
            absolute,
            text,
            metadata,
            #[cfg(windows)]
            handle,
        })
    }

    /// Writes atomically if the version read from this vault is still current.
    /// Checks file identity and timestamps instead of rereading the text when
    /// that metadata is available. Changes that leave the metadata unchanged
    /// or occur after the check are not detected. Use [`Vault::replace`] when
    /// a fresh text comparison is required.
    pub fn replace_read(&self, version: ReadVersion, text: &str) -> Result<(), VaultError> {
        self.replace_read_with(version, text, |path| self.read(path))
    }

    pub(crate) fn replace_read_with(
        &self,
        version: ReadVersion,
        text: &str,
        reread: impl FnOnce(&VaultPath) -> Result<String, VaultError>,
    ) -> Result<(), VaultError> {
        if version.path.to_fs(&self.root) != version.absolute {
            return Err(VaultError::Changed(version.path));
        }
        let metadata = fs::metadata(&version.absolute)?;
        let unchanged = match version.unchanged(&metadata) {
            Some(matches) => matches,
            None => reread(&version.path)? == version.text,
        };
        if !unchanged {
            return Err(VaultError::Changed(version.path));
        }
        self.write(&version.path, text)
    }

    /// Writes `bytes` atomically, as [`Vault::write`] does.
    pub fn write_bytes(&self, path: &VaultPath, bytes: &[u8]) -> Result<(), VaultError> {
        Ok(atomic_write(&path.to_fs(&self.root), bytes)?)
    }

    /// The free path for a new attachment of `note` named `name` (a file name with
    /// its extension): in the folder `place` means, as `name 1.ext`, `name 2.ext`, …
    /// when the name is taken. Creates nothing.
    pub fn attachment_path(
        &self,
        note: &VaultPath,
        name: &str,
        place: &AttachmentPlace,
    ) -> Result<VaultPath, VaultError> {
        let invalid = || VaultError::InvalidName(name.to_string());
        if name.trim().is_empty()
            || name.contains(['/', '\\'])
            || VaultPath::new(name).is_none_or(|valid| valid.as_str() != name)
        {
            return Err(invalid());
        }
        let folder = match place {
            AttachmentPlace::VaultRoot => None,
            AttachmentPlace::Folder(folder) => Some(folder.clone()),
            AttachmentPlace::SameFolder => note.parent(),
            AttachmentPlace::Subfolder(sub) => Some(
                match note.parent() {
                    Some(parent) => parent.join(sub),
                    None => VaultPath::new(sub),
                }
                .ok_or_else(|| VaultError::InvalidName(sub.clone()))?,
            ),
        };
        (0..)
            .map(|suffix| {
                let file_name = numbered(name, suffix);
                match &folder {
                    Some(folder) => folder.join(&file_name),
                    None => VaultPath::new(&file_name),
                }
            })
            .find_map(|candidate| match candidate {
                Some(path) => match path.to_fs(&self.root).try_exists() {
                    Ok(true) => None,
                    Ok(false) => Some(Ok(path)),
                    Err(error) => Some(Err(error.into())),
                },
                None => Some(Err(invalid())),
            })
            .unwrap_or_else(|| Err(invalid()))
    }

    /// Copies a file from anywhere on the disk to where `attachment_path` puts it
    /// and returns its path in the vault. A file already inside the vault is not copied.
    pub fn import_file(&self, file: &Path, note: &VaultPath, place: &AttachmentPlace) -> Result<VaultPath, VaultError> {
        if let Some(inside) = file.canonicalize().ok().and_then(|file| VaultPath::from_fs(&self.root, &file)) {
            return Ok(inside);
        }
        let name = file.file_name().and_then(OsStr::to_str).unwrap_or_default();
        let target = self.attachment_path(note, name, place)?;
        // Copied, not read: an attachment can be a video of several GiB.
        atomic_with(&target.to_fs(&self.root), |temporary| {
            fs::copy(file, temporary)?;
            OpenOptions::new().write(true).open(temporary)?.sync_all()
        })?;
        Ok(target)
    }

    /// The notes below `folder`, sorted by path. Empty when the folder is not there.
    /// Only that folder is read, not the whole vault.
    pub fn templates(&self, folder: &VaultPath) -> Result<Vec<VaultPath>, VaultError> {
        let folder = folder.to_fs(&self.root);
        // No folder, no note: a missing folder, a file in its place or a symlink to
        // one is "nothing there", not an error. A symlink is not a folder here and
        // is never followed.
        if !fs::symlink_metadata(&folder).is_ok_and(|metadata| metadata.is_dir()) {
            return Ok(Vec::new());
        }
        Ok(walk_sorted(&self.root, &folder)?
            .into_iter()
            .filter(|entry| !entry.is_dir && entry.path.kind() == FileKind::Note)
            .map(|entry| entry.path)
            .collect())
    }

    /// Writes `text` to a file that is not there yet, with the folders its path needs.
    /// Nothing is written when a file or a folder has the path, so of two callers that
    /// create the same path at once exactly one succeeds.
    pub fn create_new(&self, path: &VaultPath, text: &str) -> Result<(), VaultError> {
        self.create_new_bytes(path, text.as_bytes())
    }

    /// Writes `bytes` with the same no-overwrite rules as [`Vault::create_new`].
    pub fn create_new_bytes(&self, path: &VaultPath, bytes: &[u8]) -> Result<(), VaultError> {
        let target = path.to_fs(&self.root);
        if target.try_exists()? {
            return Err(VaultError::AlreadyExists(path.clone()));
        }
        if has_a_symlink(&self.root, path) {
            return Err(VaultError::Io(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "path leaves the vault through a symlink",
            )));
        }
        create_file(&target, bytes).map_err(|error| match error.kind() {
            io::ErrorKind::AlreadyExists | io::ErrorKind::IsADirectory => VaultError::AlreadyExists(path.clone()),
            _ => error.into(),
        })
    }

    /// Creates an empty note from a name without extension, adding ` 1`, ` 2`, …
    /// until the name is free.
    pub fn create_note(&self, folder: Option<&VaultPath>, name: &str) -> Result<VaultPath, VaultError> {
        let given = name;
        let name = name.trim();
        if name.is_empty() || name.contains(['/', '\\']) || name == "." || name == ".." {
            return Err(VaultError::InvalidName(given.to_string()));
        }
        let mut suffix = 0;
        loop {
            let file_name = numbered(&format!("{name}.md"), suffix);
            let Some(path) = VaultPath::new(&match folder {
                Some(folder) => format!("{}/{file_name}", folder.as_str()),
                None => file_name,
            }) else {
                return Err(VaultError::InvalidName(given.to_string()));
            };
            let absolute = path.to_fs(&self.root);
            match create_empty(&absolute) {
                Ok(()) => return Ok(path),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => suffix += 1,
                Err(error) => return Err(error.into()),
            }
        }
    }

    pub fn create_folder(&self, path: &VaultPath) -> Result<(), VaultError> {
        Ok(fs::create_dir_all(path.to_fs(&self.root))?)
    }

    /// Moves a file or folder, creating missing parent folders. Links in other
    /// notes are not rewritten.
    pub fn rename(&self, from: &VaultPath, to: &VaultPath) -> Result<(), VaultError> {
        let source = from.to_fs(&self.root);
        let target = to.to_fs(&self.root);
        if target.try_exists()? {
            if from != to
                && from.parent() == to.parent()
                && from.file_name().to_lowercase() == to.file_name().to_lowercase()
                && same_file(&source, &target).unwrap_or(false)
            {
                return rename_case(&source, &target, to);
            }
            return Err(VaultError::AlreadyExists(to.clone()));
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        Ok(fs::rename(source, target)?)
    }

    /// Moves a file or folder into `.trash/`, never deleting it for good. A name
    /// already in the trash gets a numeric suffix.
    pub fn delete(&self, path: &VaultPath) -> Result<(), VaultError> {
        self.delete_as(path, Trash::Vault)
    }

    /// Deletes a file or folder, to where `trash` says. A file that is not
    /// there is an error of every trash.
    pub fn delete_as(&self, path: &VaultPath, trash: Trash) -> Result<(), VaultError> {
        let on_disk = path.to_fs(&self.root);
        match trash {
            Trash::Vault => {
                let folder = self.root.join(TRASH);
                fs::create_dir_all(&folder)?;
                let name = path.file_name();
                let mut candidate = name.to_string();
                let mut suffix = 1;
                while folder.join(&candidate).try_exists()? {
                    candidate = suffixed(name, suffix);
                    suffix += 1;
                }
                Ok(fs::rename(on_disk, folder.join(candidate))?)
            }
            Trash::System => trash::delete(&on_disk).map_err(|error| io::Error::other(error).into()),
            Trash::Permanent if on_disk.is_dir() => Ok(fs::remove_dir_all(on_disk)?),
            Trash::Permanent => Ok(fs::remove_file(on_disk)?),
        }
    }

    /// Reports changes below the root, on another thread.
    pub fn watch(&self, on_event: impl Fn(VaultEvent) + Send + 'static) -> Result<Watcher, VaultError> {
        watch::spawn(self.root.clone(), on_event)
    }
}

/// Whether both paths resolve to the same file or directory, by file system identity.
#[cfg(unix)]
pub fn same_file(a: &Path, b: &Path) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let (a, b) = (fs::metadata(a)?, fs::metadata(b)?);
    Ok((a.dev(), a.ino()) == (b.dev(), b.ino()))
}

/// Whether both paths resolve to the same file or directory, by file system identity.
#[cfg(windows)]
pub fn same_file(a: &Path, b: &Path) -> io::Result<bool> {
    // Stable std does not expose the Windows file index.
    same_file::is_same_file(a, b)
}

fn entry_exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn rename_case(source: &Path, target: &Path, to: &VaultPath) -> Result<(), VaultError> {
    let parent = source.parent().ok_or_else(|| io::Error::other("source has no parent folder"))?;
    // Some file systems treat a direct rename to the same file as a no-op.
    let staging = tempfile::Builder::new().prefix(".olivin-rename-").tempdir_in(parent)?;
    let pending = staging.path().join("entry");
    fs::rename(source, &pending)?;
    let result = (|| {
        // If the target still exists it is a separate entry (e.g. a hard link).
        if entry_exists(target)? {
            return Err(VaultError::AlreadyExists(to.clone()));
        }
        Ok(fs::rename(&pending, target)?)
    })();
    if let Err(error) = result {
        if matches!(entry_exists(source), Ok(false)) && fs::rename(&pending, source).is_ok() {
            return Err(error);
        }
        // If restoring the old name is impossible, leave the original intact.
        let _ = staging.keep();
        return Err(io::Error::other(format!("{error}; the original is at {}", pending.display())).into());
    }
    Ok(())
}

/// True for a path with any segment that starts with a dot: invisible to `scan`
/// and to `watch`, and where `write` puts its temporary files.
pub(crate) fn is_hidden(path: &VaultPath) -> bool {
    path.as_str().split('/').any(|segment| segment.starts_with('.'))
}

/// Every file and folder below one folder, sorted by path, as `scan` lists the
/// whole vault. Every error of the walk is passed on.
fn walk_sorted(root: &Path, folder: &Path) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    walk(root, folder, &mut entries)?;
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(entries)
}

/// True when a symlink is one of the parts of `path`, so writing it would land
/// outside the vault.
fn has_a_symlink(root: &Path, path: &VaultPath) -> bool {
    let mut current = root.to_path_buf();
    path.as_str().split('/').any(|part| {
        current.push(part);
        fs::symlink_metadata(&current).is_ok_and(|metadata| metadata.file_type().is_symlink())
    })
}

fn walk(root: &Path, dir: &Path, entries: &mut Vec<Entry>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        // A symlink could point out of the vault: not followed, not listed.
        if file_type.is_symlink() {
            continue;
        }
        let Some(path) = VaultPath::from_fs(root, &entry.path()) else {
            continue;
        };
        if is_hidden(&path) {
            continue;
        }
        let is_dir = file_type.is_dir();
        entries.push(Entry { path, is_dir });
        if is_dir {
            walk(root, &entry.path(), entries)?;
        }
    }
    Ok(())
}

/// A file in the place of a folder is not a taken name of the target: `create_note` would count its suffix up
/// without end.
fn create_folders(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder).map_err(|error| match error.kind() {
        io::ErrorKind::AlreadyExists => io::Error::new(io::ErrorKind::NotADirectory, error),
        _ => error,
    })
}

fn create_empty(target: &Path) -> io::Result<()> {
    if let Some(parent) = target.parent() {
        create_folders(parent)?;
    }
    OpenOptions::new().write(true).create_new(true).open(target)?;
    Ok(())
}

/// Writes `bytes` to `target` through a temporary dot file in the same folder, so
/// `target` is either the old file or the complete new one.
pub(crate) fn atomic_write(target: &Path, bytes: &[u8]) -> io::Result<()> {
    atomic_with(target, |temporary| write_file(temporary, bytes))
}

/// Lets `fill` create a temporary dot file in the folder of `target`, then renames
/// it over `target`; the temporary file is removed when anything fails.
pub(crate) fn atomic_with(target: &Path, fill: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
    let temporary = temporary_beside(target)?;
    let written = fill(&temporary).and_then(|()| {
        keep_attributes(target, &temporary);
        fs::rename(&temporary, target)
    });
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

/// Gives `temporary` what `target` has besides its bytes: when it was created, its rights and, on Unix, its extended
/// attributes such as the tags of the Finder. The text counts more: what cannot be kept does not stop the write.
fn keep_attributes(target: &Path, temporary: &Path) {
    let Ok(metadata) = fs::metadata(target) else { return };
    #[cfg(any(target_os = "macos", windows))]
    if let Ok(created) = metadata.created()
        && let Ok(file) = OpenOptions::new().write(true).open(temporary)
    {
        #[cfg(target_os = "macos")]
        use std::os::macos::fs::FileTimesExt;
        #[cfg(windows)]
        use std::os::windows::fs::FileTimesExt;
        let _ = file.set_times(fs::FileTimes::new().set_created(created));
    }
    #[cfg(unix)]
    for name in xattr::list(target).into_iter().flatten() {
        if let Ok(Some(value)) = xattr::get(target, &name) {
            let _ = xattr::set(temporary, &name, &value);
        }
    }
    let _ = fs::set_permissions(temporary, metadata.permissions());
}

/// Writes `bytes` into a file that is not there yet, through a temporary dot file
/// beside it, so no other process reads a part of the text and a taken name is
/// never replaced.
fn create_file(target: &Path, bytes: &[u8]) -> io::Result<()> {
    let temporary = temporary_beside(target)?;
    // A hard link to the target name fails when the target is there, on every
    // platform the standard library knows.
    let linked = write_file(&temporary, bytes).and_then(|()| fs::hard_link(&temporary, target));
    // Gone in both ways, also when either step failed.
    let _ = fs::remove_file(&temporary);
    match linked {
        Ok(()) => Ok(()),
        Err(error) if matches!(error.kind(), io::ErrorKind::AlreadyExists | io::ErrorKind::IsADirectory) => Err(error),
        // A file system without hard links: create the target itself, so a taken
        // one is still refused.
        Err(_) => {
            let mut file = OpenOptions::new().write(true).create_new(true).open(target)?;
            write_into(&mut file, bytes)
        }
    }
}

#[test]
fn a_name_collision_after_staging_restores_the_original() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("source.md");
    let to = VaultPath::new("target.md").unwrap();
    let target = to.to_fs(dir.path());
    fs::write(&from, "source").unwrap();
    fs::write(&target, "target").unwrap();
    assert!(matches!(rename_case(&from, &target, &to), Err(VaultError::AlreadyExists(path)) if path == to));
    assert_eq!(fs::read_to_string(from).unwrap(), "source");
    assert_eq!(fs::read_to_string(target).unwrap(), "target");
}

#[test]
fn atomic_write_needs_a_parent_folder() {
    assert_eq!(temporary_beside(Path::new("")).unwrap_err().to_string(), "target has no parent folder");
}

/// A temporary dot file name in the folder of `target`, with those folders made.
fn temporary_beside(target: &Path) -> io::Result<PathBuf> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let Some(parent) = target.parent() else {
        return Err(io::Error::other("target has no parent folder"));
    };
    create_folders(parent)?;
    let name = target.file_name().unwrap_or_else(|| OsStr::new("file"));
    let mut temporary = std::ffi::OsString::from(".");
    temporary.push(name);
    temporary.push(format!(".{}-{}.tmp", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed)));
    Ok(parent.join(temporary))
}

fn write_file(target: &Path, bytes: &[u8]) -> io::Result<()> {
    write_into(&mut File::create(target)?, bytes)
}

fn write_into(file: &mut File, bytes: &[u8]) -> io::Result<()> {
    file.write_all(bytes)?;
    file.sync_all()
}

/// `name` itself for suffix 0, else `suffixed`.
fn numbered(name: &str, suffix: u32) -> String {
    if suffix == 0 { name.to_string() } else { suffixed(name, suffix) }
}

/// `b.md` with suffix 2 gives `b 2.md`, the same shape as `create_note` uses.
fn suffixed(name: &str, suffix: u32) -> String {
    match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => format!("{stem} {suffix}.{extension}"),
        _ => format!("{name} {suffix}"),
    }
}
