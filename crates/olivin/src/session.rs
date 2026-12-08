//! An open vault: its entries, its link index and its graph, kept in step with
//! the files on disk.
//!
//! Nothing here touches a window, so a whole vault can be loaded and exercised on
//! a background thread.

use std::collections::BTreeMap;
use std::collections::hash_map::DefaultHasher;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

use olivin_core::{FileKind, GraphData, ParsedNote, VaultPath};
use olivin_index::{GraphOptions, LinkIndex};
use olivin_markdown::parse;
use olivin_vault::{Entry, Vault, VaultError, VaultEvent};

/// What an operation on a [`Session`] changed, so the UI can refresh only that.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    /// The file tree differs from before.
    pub entries: bool,
    /// The graph differs: the set of files, or the links, tags or aliases of a note.
    pub graph: bool,
    /// The paths that were touched, as they were named to the session.
    pub paths: Vec<VaultPath>,
}

impl Change {
    /// Whether nothing at all changed.
    pub fn is_empty(&self) -> bool {
        !self.entries && !self.graph
    }
}

/// An open vault with everything the app knows about it.
pub struct Session {
    vault: Vault,
    /// Every file and folder below the root, sorted by path.
    entries: Vec<Entry>,
    index: LinkIndex,
    /// What the index holds for each note, hashed over the parts that shape the
    /// graph, so a re-parse tells whether the graph changed without a diff.
    notes: BTreeMap<VaultPath, u64>,
}

impl Session {
    /// Opens the vault at `root` and reads every note in it.
    ///
    /// A note that cannot be read is skipped and named in the warnings; one bad
    /// file never stops a vault from opening.
    pub fn load(root: impl Into<PathBuf>) -> Result<(Self, Vec<String>), SessionError> {
        let vault = Vault::open(root)?;
        let entries = vault.scan()?;
        let mut index = LinkIndex::new();
        for entry in &entries {
            if !entry.is_dir {
                index.add_file(entry.path.clone());
            }
        }
        let mut notes = BTreeMap::new();
        let mut warnings = Vec::new();
        for entry in &entries {
            if entry.is_dir || entry.path.kind() != FileKind::Note {
                continue;
            }
            match vault.read(&entry.path) {
                Ok(text) => {
                    let parsed = parse(&text);
                    notes.insert(entry.path.clone(), graph_key(&parsed));
                    index.set_note(entry.path.clone(), parsed);
                }
                Err(error) => warnings.push(format!("{}: {error}", entry.path)),
            }
        }
        Ok((Self { vault, entries, index, notes }, warnings))
    }

    /// The vault on disk: its root, its name, and where to start watching.
    pub fn vault(&self) -> &Vault {
        &self.vault
    }

    /// Every file and folder below the root, sorted by path.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// What every known note says.
    pub fn index(&self) -> &LinkIndex {
        &self.index
    }

    /// The graph of the vault, for the graph view.
    pub fn graph(&self, options: &GraphOptions) -> GraphData {
        self.index.graph(options)
    }

    pub fn read_note(&self, path: &VaultPath) -> Result<String, SessionError> {
        Ok(self.vault.read(path)?)
    }

    /// Writes a note and updates the index with what the new text says.
    pub fn save_note(&mut self, path: &VaultPath, text: &str) -> Result<Change, SessionError> {
        self.vault.write(path, text)?;
        let mut change = Change { paths: vec![path.clone()], ..Change::default() };
        change.entries = self.insert_entry(path.clone(), false);
        change.graph = change.entries | self.set_note(path.clone(), parse(text));
        Ok(change)
    }

    /// Writes a file that is not a note, such as a canvas: it joins the entries
    /// and the index, and is not parsed.
    pub fn save_file(&mut self, path: &VaultPath, text: &str) -> Result<Change, SessionError> {
        self.vault.write(path, text)?;
        let is_new = self.insert_entry(path.clone(), false);
        self.index.add_file(path.clone());
        Ok(Change { entries: is_new, graph: is_new, paths: vec![path.clone()] })
    }

    /// Creates an empty note under a free name.
    pub fn create_note(&mut self, folder: Option<&VaultPath>, name: &str) -> Result<VaultPath, SessionError> {
        let path = self.vault.create_note(folder, name)?;
        self.apply(&VaultEvent::Changed(path.clone()))?;
        Ok(path)
    }

    /// Creates an empty canvas under a free name, the way `create_note` finds one
    /// for notes.
    pub fn create_canvas(&mut self, folder: Option<&VaultPath>, name: &str) -> Result<VaultPath, SessionError> {
        let name = name.trim();
        if name.is_empty() || name.contains(['/', '\\']) || name == "." || name == ".." {
            return Err(VaultError::InvalidName(name.to_string()).into());
        }
        let mut suffix = 0;
        let path = loop {
            let file_name = match suffix {
                0 => format!("{name}.canvas"),
                suffix => format!("{name} {suffix}.canvas"),
            };
            let candidate = match folder {
                Some(folder) => folder.join(&file_name),
                None => VaultPath::new(&file_name),
            };
            let candidate = candidate.ok_or_else(|| VaultError::InvalidName(name.to_string()))?;
            if !candidate.to_fs(self.vault.root()).try_exists()? {
                break candidate;
            }
            suffix += 1;
        };
        // An empty file is a canvas without nodes; `CanvasDoc::from_json` reads it.
        self.vault.write(&path, "")?;
        self.apply(&VaultEvent::Changed(path.clone()))?;
        Ok(path)
    }

    /// Applies what the file watcher reports. The app's own saves come back as
    /// events, so an event that changes nothing is reported as such.
    pub fn apply(&mut self, event: &VaultEvent) -> Result<Change, SessionError> {
        match event {
            VaultEvent::Changed(path) => self.changed(path),
            VaultEvent::Removed(path) => self.removed(path),
            VaultEvent::Rescan => self.rescan(),
        }
    }

    fn changed(&mut self, path: &VaultPath) -> Result<Change, SessionError> {
        let mut change = Change { paths: vec![path.clone()], ..Change::default() };
        let is_dir = std::fs::metadata(path.to_fs(self.vault.root())).is_ok_and(|meta| meta.is_dir());
        change.entries = self.insert_entry(path.clone(), is_dir);
        change.graph = change.entries;
        if is_dir {
            return Ok(change);
        }
        self.index.add_file(path.clone());
        if path.kind() == FileKind::Note {
            let text = self.vault.read(path)?;
            change.graph |= self.set_note(path.clone(), parse(&text));
        }
        Ok(change)
    }

    fn removed(&mut self, path: &VaultPath) -> Result<Change, SessionError> {
        let mut change = Change::default();
        let (start, end) = self.subtree(path);
        change.entries = start < end;
        for entry in self.entries.drain(start..end) {
            change.paths.push(entry.path.clone());
            if !entry.is_dir {
                change.graph = true;
                self.index.remove(&entry.path);
                self.notes.remove(&entry.path);
            }
        }
        Ok(change)
    }

    fn rescan(&mut self) -> Result<Change, SessionError> {
        let scanned = self.vault.scan()?;
        let mut change = Change::default();
        for entry in &self.entries {
            if !contains(&scanned, &entry.path) {
                change.entries = true;
                change.paths.push(entry.path.clone());
                if !entry.is_dir {
                    change.graph = true;
                    self.index.remove(&entry.path);
                    self.notes.remove(&entry.path);
                }
            }
        }
        for entry in &scanned {
            if !contains(&self.entries, &entry.path) {
                change.entries = true;
                change.paths.push(entry.path.clone());
                if !entry.is_dir {
                    change.graph = true;
                    self.index.add_file(entry.path.clone());
                }
            }
        }
        self.entries = scanned;
        // The contents of a note can change without an event: re-read them all.
        let notes: Vec<VaultPath> = self
            .entries
            .iter()
            .filter(|entry| !entry.is_dir && entry.path.kind() == FileKind::Note)
            .map(|entry| entry.path.clone())
            .collect();
        for path in notes {
            let text = self.vault.read(&path)?;
            change.graph |= self.set_note(path, parse(&text));
        }
        Ok(change)
    }

    /// Puts `parsed` in the index and tells whether that changed the graph.
    fn set_note(&mut self, path: VaultPath, parsed: ParsedNote) -> bool {
        let key = graph_key(&parsed);
        self.index.set_note(path.clone(), parsed);
        self.notes.insert(path, key) != Some(key)
    }

    /// Adds `path` and its missing parent folders to the entries. True if any of
    /// them was new.
    fn insert_entry(&mut self, path: VaultPath, is_dir: bool) -> bool {
        let mut added = false;
        let mut child = Some((path, is_dir));
        while let Some((path, is_dir)) = child {
            let at = self.entries.partition_point(|entry| entry.path < path);
            match self.entries.get(at) {
                Some(entry) if entry.path == path => {}
                _ => {
                    self.entries.insert(at, Entry { path: path.clone(), is_dir });
                    added = true;
                }
            }
            child = path.parent().map(|parent| (parent, true));
        }
        added
    }

    /// The range of entries that is `path` itself or lies below it. The entries
    /// are sorted, so that range is contiguous.
    fn subtree(&self, path: &VaultPath) -> (usize, usize) {
        let prefix = format!("{}/", path.as_str());
        let start = self.entries.partition_point(|entry| entry.path < *path);
        let mut end = start;
        while let Some(entry) = self.entries.get(end)
            && (entry.path == *path || entry.path.as_str().starts_with(prefix.as_str()))
        {
            end += 1;
        }
        (start, end)
    }
}

/// Everything that can go wrong while working with an open vault.
#[derive(Debug)]
pub enum SessionError {
    Vault(VaultError),
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Vault(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for SessionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Vault(error) => Some(error),
        }
    }
}

impl From<VaultError> for SessionError {
    fn from(error: VaultError) -> Self {
        Self::Vault(error)
    }
}

impl From<std::io::Error> for SessionError {
    fn from(error: std::io::Error) -> Self {
        Self::Vault(error.into())
    }
}

/// Whether `entries`, which are sorted by path, hold `path`.
fn contains(entries: &[Entry], path: &VaultPath) -> bool {
    entries.binary_search_by(|entry| entry.path.cmp(path)).is_ok()
}

/// The parts of a parsed note that shape the graph: the files it links to, its
/// tags, and the aliases other notes can link to it by. Title, headings and link
/// ranges do not.
fn graph_key(note: &ParsedNote) -> u64 {
    let mut hasher = DefaultHasher::new();
    note.aliases.hash(&mut hasher);
    note.tags.hash(&mut hasher);
    note.links.iter().map(|link| &link.target).collect::<Vec<_>>().hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests;
