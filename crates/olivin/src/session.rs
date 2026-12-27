//! An open vault: its entries, its link index and its graph, kept in step with
//! the files on disk.
//!
//! Nothing here touches a window, so a whole vault can be loaded and exercised on
//! a background thread.

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::io;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use olivin_canvas::{CanvasDoc, NodeType};
use olivin_core::{FileKind, GraphData, ParsedNote, VaultPath};
use olivin_index::{FileFacts, FileTimes, GraphOptions, LinkEdit, LinkIndex, Query, SearchIndex, Stop, match_names};
use olivin_markdown::parse;
use olivin_vault::{Entry, Trash, Vault, VaultConfig, VaultError, VaultEvent};

use crate::properties_all::facts;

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

/// What a [`Session::rename`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Renamed {
    /// What the session now differs in; a rename always changes the entries.
    pub change: Change,
    /// Every file that moved, as it was named before and after.
    pub moves: Vec<(VaultPath, VaultPath)>,
    /// The notes whose links could not be kept, with the reason. The rename is
    /// not undone for them: everything else happened.
    pub failed: Vec<(VaultPath, String)>,
}

/// A file whose path a name search matches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileMatch {
    /// The file; never a folder.
    pub path: VaultPath,
    /// Where the query's characters matched in `path.as_str()`, in bytes, for
    /// highlighting.
    pub positions: Vec<usize>,
}

/// What the index holds for one note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NoteState {
    /// A hash of the parts that shape the graph, so a re-parse tells whether the
    /// graph changed without a diff.
    graph: u64,
    /// A hash of the whole text, so a rename can tell whether the link ranges
    /// the index holds still fit the file on disk.
    text: u64,
}

/// An open vault with everything the app knows about it.
pub struct Session {
    vault: Vault,
    /// What the vault says about itself: `<vault>/.olivin/config.json`.
    config: VaultConfig,
    /// Every file and folder below the root, sorted by path.
    entries: Vec<Entry>,
    index: Arc<LinkIndex>,
    /// What the index holds for each note.
    notes: BTreeMap<VaultPath, NoteState>,
    /// The text of every note, for full-text search.
    texts: SearchIndex,
    /// Every file (not folder) of the vault, sorted by path, so a name search
    /// does not collect them on every keystroke.
    files: Vec<VaultPath>,
    /// Whether [`Session::rename`] rewrites the links to what it moves.
    update_links: bool,
    pub(crate) all_file_types: bool,
}

/// As [`Session::matching`], for another thread: a regular expression of `query`
/// has the time it needs, until `stop` ends the call.
pub(crate) fn matching_until(index: &SearchIndex, files: &[VaultPath], query: &Query, stop: &Stop) -> Vec<VaultPath> {
    with_other_files(index.matching_until(query, stop), files, query)
}

/// The notes of `found` and the files that are no notes and match `query`, sorted by path.
fn with_other_files(mut found: Vec<VaultPath>, files: &[VaultPath], query: &Query) -> Vec<VaultPath> {
    // Notes are searched with their text and tags by the search index.
    let others = files.iter().filter(|file| file.kind() != FileKind::Note);
    found.extend(others.filter(|file| query.matches(&FileFacts { path: file, text: None, tags: &[] })).cloned());
    found.sort();
    found.dedup();
    found
}

impl Session {
    /// Opens the vault at `root` and reads every note in it.
    ///
    /// A note that cannot be read is skipped and named in the warnings; one bad
    /// file never stops a vault from opening.
    pub fn load(root: impl Into<PathBuf>) -> Result<(Self, Vec<String>), SessionError> {
        let vault = Vault::open(root)?;
        let config = VaultConfig::load(&vault);
        let entries = vault.scan()?;
        let mut index = LinkIndex::new();
        for entry in &entries {
            if !entry.is_dir {
                index.add_file(entry.path.clone());
            }
        }
        let mut notes = BTreeMap::new();
        let mut texts = SearchIndex::new();
        let mut warnings = Vec::new();
        for entry in &entries {
            if entry.is_dir || entry.path.kind() != FileKind::Note {
                continue;
            }
            match vault.read(&entry.path) {
                Ok(text) => {
                    let parsed = parse(&text);
                    notes.insert(entry.path.clone(), NoteState { graph: graph_key(&parsed), text: text_key(&text) });
                    texts.set_tags(&entry.path, parsed.tags.clone());
                    texts.set_properties(&entry.path, facts(&text));
                    index.set_note(entry.path.clone(), parsed);
                    texts.set(entry.path.clone(), &text);
                    let times = vault.times(&entry.path);
                    texts.set_times(&entry.path, FileTimes { modified: times.modified, created: times.created });
                }
                Err(error) => warnings.push(format!("{}: {error}", entry.path)),
            }
        }
        let files = entries.iter().filter(|entry| !entry.is_dir).map(|entry| entry.path.clone()).collect();
        Ok((
            Self {
                vault,
                config,
                entries,
                index: Arc::new(index),
                notes,
                texts,
                files,
                update_links: true,
                all_file_types: true,
            },
            warnings,
        ))
    }

    /// The vault on disk: its root, its name, and where to start watching.
    pub fn vault(&self) -> &Vault {
        &self.vault
    }

    /// The configuration of the vault: where attachments and new notes go, daily
    /// notes, templates, file recovery.
    pub fn config(&self) -> &VaultConfig {
        &self.config
    }

    /// Writes what `config` changes to the vault and holds the result from now
    /// on: what somebody else changed in the file since it was read stays. When
    /// the file cannot be written the session keeps what it had.
    pub fn set_config(&mut self, config: VaultConfig) -> Result<(), SessionError> {
        self.config = config.save_changes(&self.config, &self.vault)?;
        Ok(())
    }

    /// Reads the configuration again. True when it says something else now; a
    /// file that is missing or broken changes nothing.
    pub fn reload_config(&mut self) -> bool {
        let Ok(Some(config)) = VaultConfig::read(&self.vault) else { return false };
        let changed = config != self.config;
        self.config = config;
        changed
    }

    /// Every file and folder below the root, sorted by path.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// What every known note says.
    pub fn index(&self) -> &LinkIndex {
        &self.index
    }

    pub(crate) fn file_paths(&self) -> &[VaultPath] {
        &self.files
    }

    pub(crate) fn link_snapshot(&self) -> Arc<LinkIndex> {
        self.index.clone()
    }

    /// The graph of the vault, for the graph view.
    pub fn graph(&self, options: &GraphOptions) -> GraphData {
        self.exclude_graph_files(self.index.graph(options))
    }

    pub(crate) fn local_graph(&self, center: &VaultPath, depth: u32, options: &GraphOptions) -> GraphData {
        if self.config.is_excluded(center) {
            return GraphData::default();
        }
        self.exclude_graph_files(self.index.local_graph(center, depth, options))
    }

    fn exclude_graph_files(&self, graph: GraphData) -> GraphData {
        if self.config.excluded.is_empty() {
            return graph;
        }
        let kept = graph
            .nodes
            .iter()
            .map(|node| {
                matches!(node.kind, olivin_core::NodeKind::Tag | olivin_core::NodeKind::Unresolved)
                    || VaultPath::new(&node.id).is_none_or(|path| !self.config.is_excluded(&path))
            })
            .collect();
        let mut graph = crate::graph_groups::keep_nodes(graph, kept);
        for node in &mut graph.nodes {
            node.degree = 0;
        }
        for edge in &graph.edges {
            for id in [edge.source, edge.target] {
                if let Some(node) = graph.nodes.get_mut(id as usize) {
                    node.degree += 1;
                }
            }
        }
        graph
    }

    pub fn read_note(&self, path: &VaultPath) -> Result<String, SessionError> {
        Ok(self.vault.read(path)?)
    }

    pub(crate) fn set_search_boosts(&mut self, boosts: olivin_index::Boosts) {
        self.texts.set_boosts(boosts);
    }

    pub(crate) fn search_index(&self) -> &SearchIndex {
        &self.texts
    }

    /// Snapshot for the search panel and unlinked mentions, before either ranks or limits results.
    pub(crate) fn visible_search_index(&self) -> SearchIndex {
        let mut index = self.texts.clone();
        if !self.config.excluded.is_empty() {
            for path in self.notes.keys().filter(|path| self.config.is_excluded(path)) {
                index.remove(path);
            }
        }
        index
    }

    /// The search index alone, for a search that runs off the main thread: the
    /// graph's "Search files" field.
    pub(crate) fn matching_index(&self) -> SearchIndex {
        self.texts.clone()
    }

    /// The files whose path, text or tags match `query`, sorted by path: the
    /// nodes of a graph group.
    pub fn matching(&self, query: &Query) -> Vec<VaultPath> {
        if query.is_empty() {
            return Vec::new();
        }
        with_other_files(self.texts.matching(query), &self.files, query)
    }

    /// The files whose path matches typing `query`, best first, at most `limit`:
    /// what the quick switcher offers. `positions` are byte offsets in
    /// `path.as_str()`.
    pub fn find_files(&self, query: &str, limit: usize) -> Vec<FileMatch> {
        let names: Vec<&str> = self.files.iter().map(VaultPath::as_str).collect();
        match_names(query, &names, limit)
            .into_iter()
            .filter_map(|found| {
                Some(FileMatch { path: self.files.get(found.index)?.clone(), positions: found.positions })
            })
            .collect()
    }

    pub(crate) fn lists_file(&self, path: &VaultPath) -> bool {
        self.all_file_types || crate::workspace::file_view::opens_in_app(path)
    }

    pub(crate) fn switcher_matches(&self, query: &str, limit: usize) -> Vec<FileMatch> {
        if self.all_file_types && self.config.excluded.is_empty() {
            return self.find_files(query, limit);
        }
        let mut matches = self.find_files(query, self.files.len());
        matches.retain(|row| self.lists_file(&row.path));
        matches.sort_by_key(|row| self.config.is_excluded(&row.path));
        matches.truncate(limit);
        matches
    }

    /// Writes a note and updates the index with what the new text says.
    pub fn save_note(&mut self, path: &VaultPath, text: &str) -> Result<Change, SessionError> {
        self.vault.write(path, text)?;
        Ok(self.wrote(path, text))
    }

    /// Updates the entries and index with a note's current text.
    fn wrote(&mut self, path: &VaultPath, text: &str) -> Change {
        let mut change = Change { paths: vec![path.clone()], ..Change::default() };
        change.entries = self.insert_entry(path.clone(), false);
        change.graph = change.entries | self.set_note(path.clone(), text);
        change
    }

    /// Writes a file that is not there yet and refuses with `AlreadyExists` if the path is taken.
    pub fn create_new(&mut self, path: &VaultPath, text: &str) -> Result<Change, SessionError> {
        self.vault.create_new(path, text)?;
        Ok(self.saved_document(path, text))
    }

    pub(crate) fn create_numbered(
        &mut self,
        folder: Option<&VaultPath>,
        stem: &str,
        extension: &str,
        text: &str,
    ) -> Result<(VaultPath, Change), SessionError> {
        for suffix in 0.. {
            let name = if suffix == 0 { format!("{stem}.{extension}") } else { format!("{stem} {suffix}.{extension}") };
            let path = match folder {
                Some(folder) => folder.join(&name),
                None => VaultPath::new(&name),
            }
            .ok_or_else(|| VaultError::InvalidName(name.clone()))?;
            match self.create_new(&path, text) {
                Ok(change) => return Ok((path, change)),
                Err(SessionError::Vault(VaultError::AlreadyExists(_))) => {}
                Err(error) => return Err(error),
            }
        }
        Err(VaultError::InvalidName(stem.to_owned()).into())
    }

    /// Writes a file that is not a note, such as a canvas: it joins the entries
    /// and the index, and is not parsed.
    pub fn save_file(&mut self, path: &VaultPath, text: &str) -> Result<Change, SessionError> {
        if path.kind() == FileKind::Note {
            return self.save_note(path, text);
        }
        self.vault.write(path, text)?;
        Ok(self.saved_document(path, text))
    }

    /// Records a tab save, including when its text was already on disk.
    pub(crate) fn saved_document(&mut self, path: &VaultPath, text: &str) -> Change {
        if path.kind() == FileKind::Note {
            return self.wrote(path, text);
        }
        let is_new = self.insert_entry(path.clone(), false);
        Arc::make_mut(&mut self.index).add_file(path.clone());
        Change { entries: is_new, graph: is_new, paths: vec![path.clone()] }
    }

    /// Creates an empty note under a free name.
    pub fn create_note(&mut self, folder: Option<&VaultPath>, name: &str) -> Result<VaultPath, SessionError> {
        let path = self.vault.create_note(folder, name)?;
        self.apply(&VaultEvent::Changed(path.clone()))?;
        Ok(path)
    }

    /// Creates a folder under a free name: `name` if it is free, else `name 1`,
    /// `name 2`, … A name that cannot be written as a link target is refused.
    pub fn create_folder(&mut self, parent: Option<&VaultPath>, name: &str) -> Result<VaultPath, SessionError> {
        let name = name.trim();
        if !name_is_free(name) {
            return Err(VaultError::InvalidName(name.to_string()).into());
        }
        let mut suffix = 0;
        let path = loop {
            let folder = match suffix {
                0 => name.to_string(),
                suffix => format!("{name} {suffix}"),
            };
            let candidate = match parent {
                Some(parent) => parent.join(&folder),
                None => VaultPath::new(&folder),
            };
            let candidate = candidate.ok_or_else(|| VaultError::InvalidName(name.to_string()))?;
            if !candidate.to_fs(self.vault.root()).try_exists()? {
                break candidate;
            }
            suffix += 1;
        };
        self.vault.create_folder(&path)?;
        self.apply(&VaultEvent::Changed(path.clone()))?;
        Ok(path)
    }

    pub(crate) fn update_links(&self) -> bool {
        self.update_links
    }

    /// Whether `rename` rewrites the links to what it moves. `true` at the start.
    pub fn set_update_links(&mut self, on: bool) {
        self.update_links = on;
    }

    /// Renames or moves a file or a folder and keeps the links that point at it.
    ///
    /// A folder moves with everything below it, and every link that would
    /// otherwise break is rewritten in the note that holds it. `moves` names the
    /// files that moved and `failed` the notes whose links could not be kept; the
    /// rename is not undone for those. The session afterwards describes the vault
    /// as it is on disk.
    ///
    /// With [`Session::set_update_links`] off, nothing is rewritten and `failed`
    /// stays empty; the links to what moved are left as they are.
    ///
    /// A name is refused before anything is touched when its last part starts
    /// with `.` or holds `/ \ | # ^ [ ] :` or a control character (it could not
    /// be written as a link target, or it would hide the file), and when `to`
    /// exists, `from` does not, or `to` lies inside `from`.
    pub fn rename(&mut self, from: &VaultPath, to: &VaultPath) -> Result<Renamed, SessionError> {
        if !name_is_free(to.file_name()) {
            return Err(VaultError::InvalidName(to.file_name().to_string()).into());
        }
        let taken = self.entries.binary_search_by(|entry| entry.path.cmp(to)).is_ok()
            || to.to_fs(self.vault.root()).try_exists()?;
        if taken {
            return Err(VaultError::AlreadyExists(to.clone()).into());
        }
        let below = self.subtree(from);
        if below.is_empty() {
            return Err(
                VaultError::Io(io::Error::new(io::ErrorKind::NotFound, format!("{from} does not exist"))).into()
            );
        }
        if to.as_str().starts_with(&format!("{}/", from.as_str())) {
            return Err(
                VaultError::Io(io::Error::new(io::ErrorKind::InvalidInput, format!("{to} is inside {from}"))).into()
            );
        }

        let mut moves = Vec::new();
        for entry in &below {
            if entry.is_dir {
                continue;
            }
            let target = moved_below(&entry.path, from, to);
            moves.push((entry.path.clone(), target));
        }

        // The original and rewritten texts, by the path each note has after the move.
        let mut failed = Vec::new();
        let mut written = BTreeMap::new();
        let mut canvases = BTreeMap::new();
        if self.update_links {
            for (path, edits) in self.link_edits(&moves) {
                let new_path = moved_to(&moves, &path);
                let text = match self.vault.read(&path) {
                    Ok(text) => text,
                    Err(error) => {
                        failed.push((path.clone(), error.to_string()));
                        continue;
                    }
                };
                match rewritten(&text, &edits) {
                    Some(replacement) => {
                        written.insert(new_path, (text, replacement));
                    }
                    None => failed.push((path.clone(), "the link ranges do not fit the note".to_string())),
                }
            }

            // A whiteboard holds links too: a file card's path and the links of its
            // text cards. Its new text is made before the move, like a note's.
            canvases = self.retargeted_canvases(&moves, &mut failed);
        }

        // The files move as one: moving a folder takes everything below it along.
        self.vault.rename(from, to)?;
        written.retain(|path, (expected, text)| match self.vault.replace(path, expected, text) {
            Ok(()) => true,
            Err(error) => {
                failed.push((path.clone(), error.to_string()));
                false
            }
        });
        canvases.retain(|old, (expected, text)| {
            let path = moved_to(&moves, old);
            match self.vault.replace(&path, expected, text) {
                Ok(()) => true,
                Err(error) => {
                    failed.push((path, error.to_string()));
                    false
                }
            }
        });

        // The session now describes the vault as it is on disk.
        let mut touched: BTreeSet<VaultPath> = BTreeSet::new();
        let mut graph = !written.is_empty() || moves.iter().any(|(old, _)| old.kind() != FileKind::Other);
        let drained = self.take_subtree(from);
        for entry in &drained {
            let new_path = moved_below(&entry.path, from, to);
            touched.insert(entry.path.clone());
            touched.insert(new_path.clone());
            if !entry.is_dir {
                self.forget(&entry.path);
            }
            self.insert_entry(new_path, entry.is_dir);
        }
        for (path, (_, text)) in &written {
            touched.insert(path.clone());
            self.set_note(path.clone(), text);
        }
        for old in canvases.keys() {
            touched.insert(old.clone());
            touched.insert(moved_to(&moves, old));
        }
        for (_, new) in &moves {
            if new.kind() != FileKind::Note {
                Arc::make_mut(&mut self.index).add_file(new.clone());
            } else if !written.contains_key(new) {
                // Not rewritten, so what it says is what the file holds now.
                match self.vault.read(new) {
                    Ok(text) => {
                        self.set_note(new.clone(), &text);
                    }
                    Err(error) => {
                        graph = true;
                        failed.push((new.clone(), error.to_string()));
                    }
                }
            }
        }
        let change = Change { entries: true, graph, paths: touched.into_iter().collect() };
        Ok(Renamed { change, moves, failed })
    }

    /// Moves a file or a folder into the vault's trash, never deleting it for
    /// good. Links to it are left alone and become unresolved. The session
    /// afterwards describes the vault as it is on disk.
    pub fn delete(&mut self, path: &VaultPath) -> Result<Change, SessionError> {
        self.delete_as(path, Trash::Vault)
    }

    /// The same as [`Session::delete`], but the caller picks where the file goes:
    /// the vault's trash, the system's, or nowhere at all.
    pub fn delete_as(&mut self, path: &VaultPath, trash: Trash) -> Result<Change, SessionError> {
        if self.subtree(path).is_empty() {
            return Err(
                VaultError::Io(io::Error::new(io::ErrorKind::NotFound, format!("{path} does not exist"))).into()
            );
        }
        self.vault.delete_as(path, trash)?;
        let gone = self.take_subtree(path);
        let mut change = Change { entries: !gone.is_empty(), ..Change::default() };
        for entry in gone {
            change.paths.push(entry.path.clone());
            if !entry.is_dir {
                change.graph = true;
                self.forget(&entry.path);
            }
        }
        Ok(change)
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
        Arc::make_mut(&mut self.index).add_file(path.clone());
        if path.kind() == FileKind::Note {
            let text = self.vault.read(path)?;
            change.graph |= self.set_note(path.clone(), &text);
        }
        Ok(change)
    }

    fn removed(&mut self, path: &VaultPath) -> Result<Change, SessionError> {
        let gone = self.take_subtree(path);
        let mut change = Change { entries: !gone.is_empty(), ..Change::default() };
        for entry in gone {
            change.paths.push(entry.path.clone());
            if !entry.is_dir {
                change.graph = true;
                self.forget(&entry.path);
            }
        }
        Ok(change)
    }

    fn rescan(&mut self) -> Result<Change, SessionError> {
        let scanned = self.vault.scan()?;
        let gone: Vec<Entry> = self.entries.iter().filter(|entry| !contains(&scanned, &entry.path)).cloned().collect();
        let mut change = Change::default();
        for entry in gone {
            change.entries = true;
            change.paths.push(entry.path.clone());
            if !entry.is_dir {
                change.graph = true;
                self.forget(&entry.path);
            }
        }
        for entry in &scanned {
            if !contains(&self.entries, &entry.path) {
                change.entries = true;
                change.paths.push(entry.path.clone());
                if !entry.is_dir {
                    change.graph = true;
                    Arc::make_mut(&mut self.index).add_file(entry.path.clone());
                }
            }
        }
        self.entries = scanned;
        self.files = self.entries.iter().filter(|entry| !entry.is_dir).map(|entry| entry.path.clone()).collect();
        // The contents of a note can change without an event: re-read them all.
        let notes: Vec<VaultPath> = self
            .entries
            .iter()
            .filter(|entry| !entry.is_dir && entry.path.kind() == FileKind::Note)
            .map(|entry| entry.path.clone())
            .collect();
        for path in notes {
            match self.vault.read(&path) {
                Ok(text) => change.graph |= self.set_note(path, &text),
                Err(error) => eprintln!("cannot read {path} during vault rescan: {error}"),
            }
        }
        Ok(change)
    }

    /// Puts the text of a note in the link index and the search index, and tells
    /// whether that changed the graph.
    fn set_note(&mut self, path: VaultPath, text: &str) -> bool {
        let parsed: ParsedNote = parse(text);
        let state = NoteState { graph: graph_key(&parsed), text: text_key(text) };
        self.texts.set_tags(&path, parsed.tags.clone());
        self.texts.set_properties(&path, facts(text));
        Arc::make_mut(&mut self.index).set_note(path.clone(), parsed);
        self.texts.set(path.clone(), text);
        let times = self.vault.times(&path);
        self.texts.set_times(&path, FileTimes { modified: times.modified, created: times.created });
        self.notes.insert(path, state) != Some(state)
    }

    /// Whether the index holds `text` as what `path` says.
    fn sees(&self, path: &VaultPath, text: &str) -> bool {
        self.notes.get(path).is_some_and(|state| state.text == text_key(text))
    }

    /// Forgets everything the session holds about `path`: a file that went away.
    fn forget(&mut self, path: &VaultPath) {
        Arc::make_mut(&mut self.index).remove(path);
        self.notes.remove(path);
        self.texts.remove(path);
        if let Ok(at) = self.files.binary_search(path) {
            self.files.remove(at);
        }
    }

    /// The edits that keep the links working when `moves` happen, against the
    /// text the notes have on disk now.
    ///
    /// The ranges of [`LinkIndex::rename_edits`] refer to the text the index last
    /// saw, so a note that changed behind the session's back is indexed from disk
    /// and the edits asked for once more.
    pub(crate) fn link_edits(&mut self, moves: &[(VaultPath, VaultPath)]) -> Vec<(VaultPath, Vec<LinkEdit>)> {
        let edits = self.index.rename_edits(moves);
        let mut stale = false;
        for (path, _) in &edits {
            // A note that cannot be read is caught when it is rewritten.
            let Ok(text) = self.vault.read(path) else { continue };
            if self.sees(path, &text) {
                continue;
            }
            self.set_note(path.clone(), &text);
            stale = true;
        }
        if stale { self.index.rename_edits(moves) } else { edits }
    }

    /// Every whiteboard that `moves` change: its text now and its new text. Those that cannot be read go to `failed`.
    fn retargeted_canvases(
        &self,
        moves: &[(VaultPath, VaultPath)],
        failed: &mut Vec<(VaultPath, String)>,
    ) -> BTreeMap<VaultPath, (String, String)> {
        let mut canvases = BTreeMap::new();
        for entry in self.entries.iter().filter(|entry| !entry.is_dir && entry.path.kind() == FileKind::Canvas) {
            match self.retargeted_canvas(&entry.path, moves) {
                Ok(Some(texts)) => {
                    canvases.insert(entry.path.clone(), texts);
                }
                Ok(None) => {}
                Err(reason) => failed.push((entry.path.clone(), reason)),
            }
        }
        canvases
    }

    /// Points the cards of every whiteboard at `to` instead of the note `from`, which is about to go. The whiteboards
    /// that were written, and those that could not be, with the reason.
    pub fn retarget_boards(&mut self, from: &VaultPath, to: &VaultPath) -> (Change, Vec<(VaultPath, String)>) {
        let mut failed = Vec::new();
        let mut change = Change::default();
        for (path, (text, replacement)) in self.retargeted_canvases(&[(from.clone(), to.clone())], &mut failed) {
            match self.vault.replace(&path, &text, &replacement) {
                Ok(()) => change.paths.push(path),
                Err(error) => failed.push((path, error.to_string())),
            }
        }
        (change, failed)
    }

    /// A whiteboard's text as `path` holds it now, and that text with the links
    /// of its cards moved, or `None` when `moves` change nothing in it.
    ///
    /// The old text comes first so the caller can write the new one with a
    /// compare-and-swap after the move.
    fn retargeted_canvas(
        &self,
        path: &VaultPath,
        moves: &[(VaultPath, VaultPath)],
    ) -> Result<Option<(String, String)>, String> {
        let text = self.vault.read(path).map_err(|error| error.to_string())?;
        let mut doc = CanvasDoc::from_json(&text).map_err(|error| error.to_string())?;
        let flat: Vec<(&str, &str)> = moves.iter().map(|(old, new)| (old.as_str(), new.as_str())).collect();
        let mut changed = doc.retarget_files(&flat);
        let cards: Vec<(String, String)> = doc
            .nodes
            .iter()
            .filter(|node| node.kind == NodeType::Text)
            .filter_map(|node| node.text.clone().map(|text| (node.id.clone(), text)))
            .collect();
        for (id, card) in cards {
            let edits = self.index.rename_edits_in(path, &parse(&card).links, moves);
            if edits.is_empty() {
                continue;
            }
            let Some(new_card) = rewritten(&card, &edits) else {
                return Err(format!("the link ranges do not fit the card {id}"));
            };
            doc.set_text(&id, &new_card);
            changed += 1;
        }
        if changed == 0 {
            return Ok(None);
        }
        let replacement = doc.to_json().map_err(|error| error.to_string())?;
        Ok(Some((text, replacement)))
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
                    if !is_dir {
                        let at = self.files.partition_point(|file| *file < path);
                        self.files.insert(at, path.clone());
                    }
                    added = true;
                }
            }
            child = path.parent().map(|parent| (parent, true));
        }
        added
    }

    /// Where `path` itself is in the entries, and the range of what lies below it. The two need not touch: `Plan.md`
    /// and `Plan 2.md` sort between `Plan` and `Plan/a.md`.
    fn places(&self, path: &VaultPath) -> (Option<usize>, Range<usize>) {
        let own = self.entries.binary_search_by(|entry| entry.path.cmp(path)).ok();
        let prefix = format!("{}/", path.as_str());
        let start = self.entries.partition_point(|entry| entry.path.as_str() < prefix.as_str());
        let below = self.entries.iter().skip(start);
        let count = below.take_while(|entry| entry.path.as_str().starts_with(prefix.as_str())).count();
        (own, start..start + count)
    }

    /// The entry of `path`, then every entry below it.
    fn subtree(&self, path: &VaultPath) -> Vec<Entry> {
        let (own, below) = self.places(path);
        let own = own.and_then(|at| self.entries.get(at));
        own.into_iter().chain(self.entries.get(below).unwrap_or_default()).cloned().collect()
    }

    /// The same as [`Self::subtree`], taken out of the entries.
    fn take_subtree(&mut self, path: &VaultPath) -> Vec<Entry> {
        let (own, below) = self.places(path);
        let below: Vec<Entry> = self.entries.drain(below).collect();
        // It sorts before what lies below it, so its place still holds.
        own.map(|at| self.entries.remove(at)).into_iter().chain(below).collect()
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

/// Whether `name` can be a file name in a vault: empty, starting with `.` or
/// holding `/ \ | # ^ [ ] :` or a control character would hide the file or could
/// not be written as a link target.
pub(crate) fn name_is_free(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.chars().any(|ch| ch.is_control() || "/\\|#^[]:".contains(ch))
}

/// `path`, which lies below `from`, with `from` replaced by `to`.
fn moved_below(path: &VaultPath, from: &VaultPath, to: &VaultPath) -> VaultPath {
    let rest = path.as_str().strip_prefix(from.as_str()).unwrap_or_default();
    VaultPath::new(&format!("{}{rest}", to.as_str())).unwrap_or_else(|| to.clone())
}

/// Where `path` goes under `moves`, or `path` itself when it does not move.
fn moved_to(moves: &[(VaultPath, VaultPath)], path: &VaultPath) -> VaultPath {
    moves.iter().find(|(old, _)| old == path).map_or_else(|| path.clone(), |(_, new)| new.clone())
}

/// `text` with `edits` applied, or `None` when their ranges do not fit it.
pub(crate) fn rewritten(text: &str, edits: &[LinkEdit]) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for edit in edits {
        out.push_str(text.get(at..edit.range.start)?);
        out.push_str(&edit.text);
        at = edit.range.end;
    }
    out.push_str(text.get(at..)?);
    Some(out)
}

/// A hash of a note's whole text, so a rename can tell whether the link ranges
/// the index holds still fit the file on disk.
fn text_key(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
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
