//! The link index of a vault: what a link means, which notes link where, and the graph of it all.
//!
//! See `docs/contracts.md` for the public API this crate provides. The index
//! stores only what each note says and resolves links on demand, so it cannot
//! drift out of step with the files it knows about.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use olivin_core::{FileKind, GraphData, GraphEdge, GraphNode, NodeKind, ParsedNote, VaultPath};

mod names;
mod search;

pub use names::{NameMatch, match_names};
pub use search::{LineHit, SearchIndex, SearchResult};

/// What [`LinkIndex::graph`] includes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GraphOptions {
    /// Nodes for link targets that no file in the vault provides.
    pub unresolved: bool,
    /// Nodes for tags, linked to every note that carries them.
    pub tags: bool,
    /// Nodes for linked files that are neither notes nor canvases.
    pub attachments: bool,
    /// Notes and canvases that have no edge at all.
    pub orphans: bool,
}

impl Default for GraphOptions {
    fn default() -> Self {
        Self { unresolved: true, tags: false, attachments: false, orphans: true }
    }
}

/// The links of a vault: resolution, backlinks and the graph.
#[derive(Default)]
pub struct LinkIndex {
    /// Every file the index was told about, of any kind.
    files: BTreeSet<VaultPath>,
    /// What each note says. Sorted, so building the graph is deterministic.
    notes: BTreeMap<VaultPath, ParsedNote>,
    /// Lower-cased file name and stem to the files carrying it, so a target
    /// costs a few lookups instead of a scan of the whole vault.
    by_segment: HashMap<String, BTreeSet<VaultPath>>,
    /// Lower-cased alias to the notes carrying it, for the alias fallback.
    by_alias: HashMap<String, BTreeSet<VaultPath>>,
}

impl LinkIndex {
    pub fn new() -> Self {
        Self::default()
    }

    /// Declares that a file of any kind exists.
    pub fn add_file(&mut self, path: VaultPath) {
        if !self.files.insert(path.clone()) {
            return;
        }
        for key in segment_keys(&path) {
            self.by_segment.entry(key).or_default().insert(path.clone());
        }
    }

    /// Sets or replaces what a note contains.
    pub fn set_note(&mut self, path: VaultPath, parsed: ParsedNote) {
        self.add_file(path.clone());
        if let Some(old) = self.notes.remove(&path) {
            for alias in old.aliases {
                self.unindex_alias(&alias, &path);
            }
        }
        for alias in &parsed.aliases {
            self.index_alias(alias, &path);
        }
        self.notes.insert(path, parsed);
    }

    /// Forgets a file and what it links to; links to it become unresolved.
    pub fn remove(&mut self, path: &VaultPath) {
        if self.files.remove(path) {
            for key in segment_keys(path) {
                if let Some(paths) = self.by_segment.get_mut(&key) {
                    paths.remove(path);
                    if paths.is_empty() {
                        self.by_segment.remove(&key);
                    }
                }
            }
        }
        if let Some(note) = self.notes.remove(path) {
            for alias in note.aliases {
                self.unindex_alias(&alias, path);
            }
        }
    }

    /// The file a link target means, the way Obsidian resolves it.
    pub fn resolve(&self, target: &str, from: &VaultPath) -> Option<&VaultPath> {
        let target = normalize(target);
        if target.is_empty() {
            return self.files.get(from);
        }
        self.resolve_file(&target, from).or_else(|| self.resolve_alias(&target, from))
    }

    /// The files `path` links to: resolved, without duplicates, without itself, sorted.
    pub fn outgoing(&self, path: &VaultPath) -> Vec<&VaultPath> {
        let Some(note) = self.notes.get(path) else {
            return Vec::new();
        };
        let mut out = BTreeSet::new();
        for link in &note.links {
            if let Some(target) = self.resolve(&link.target, path)
                && target != path
            {
                out.insert(target);
            }
        }
        out.into_iter().collect()
    }

    /// The notes that link to `path`, sorted.
    pub fn backlinks(&self, path: &VaultPath) -> Vec<&VaultPath> {
        let mut out = BTreeSet::new();
        for (from, note) in &self.notes {
            if from == path {
                continue;
            }
            if note.links.iter().any(|link| self.resolve(&link.target, from) == Some(path)) {
                out.insert(from);
            }
        }
        out.into_iter().collect()
    }

    /// The graph of the whole vault, as the graph view draws it.
    pub fn graph(&self, options: &GraphOptions) -> GraphData {
        let mut nodes: BTreeMap<String, (String, NodeKind)> = BTreeMap::new();
        for path in &self.files {
            let kind = match path.kind() {
                FileKind::Note => NodeKind::Note,
                FileKind::Canvas => NodeKind::Canvas,
                FileKind::Other => continue,
            };
            nodes.insert(path.as_str().to_string(), (path.stem().to_string(), kind));
        }

        let mut pairs = BTreeSet::new();
        // Lower-cased tag to the id its node got from the first note carrying it.
        let mut tag_ids: HashMap<String, String> = HashMap::new();
        for (path, note) in &self.notes {
            let from = path.as_str();
            for link in &note.links {
                let target = normalize(&link.target);
                if target.is_empty() {
                    continue;
                }
                match self.resolve_file(&target, path).or_else(|| self.resolve_alias(&target, path)) {
                    Some(file) => match file.kind() {
                        FileKind::Note | FileKind::Canvas => pair(&mut pairs, from, file.as_str()),
                        FileKind::Other if options.attachments => {
                            nodes
                                .entry(file.as_str().to_string())
                                .or_insert_with(|| (file.file_name().to_string(), NodeKind::Attachment));
                            pair(&mut pairs, from, file.as_str());
                        }
                        FileKind::Other => {}
                    },
                    None if options.unresolved => {
                        let id = format!("?{target}");
                        nodes
                            .entry(id.clone())
                            .or_insert_with(|| (link.target.trim().to_string(), NodeKind::Unresolved));
                        pair(&mut pairs, from, &id);
                    }
                    None => {}
                }
            }
            if options.tags {
                for tag in &note.tags {
                    let id = tag_ids.entry(tag.to_lowercase()).or_insert_with(|| format!("#{tag}")).clone();
                    nodes.entry(id.clone()).or_insert_with(|| (id.clone(), NodeKind::Tag));
                    pair(&mut pairs, from, &id);
                }
            }
        }

        if !options.orphans {
            let linked: BTreeSet<&String> = pairs.iter().flat_map(|(a, b)| [a, b]).collect();
            nodes.retain(|id, _| linked.contains(id));
            pairs.retain(|(a, b)| nodes.contains_key(a) && nodes.contains_key(b));
        }

        let mut index: HashMap<&str, u32> = HashMap::new();
        let mut graph_nodes: Vec<GraphNode> = Vec::with_capacity(nodes.len());
        for (id, (label, kind)) in &nodes {
            index.insert(id.as_str(), graph_nodes.len() as u32);
            graph_nodes.push(GraphNode { id: id.clone(), label: label.clone(), kind: *kind, degree: 0 });
        }
        let mut edges = Vec::with_capacity(pairs.len());
        for (a, b) in &pairs {
            let (Some(&source), Some(&target)) = (index.get(a.as_str()), index.get(b.as_str())) else {
                continue;
            };
            if let Some(node) = graph_nodes.get_mut(source as usize) {
                node.degree += 1;
            }
            if let Some(node) = graph_nodes.get_mut(target as usize) {
                node.degree += 1;
            }
            edges.push(GraphEdge { source, target });
        }
        GraphData { nodes: graph_nodes, edges }
    }

    /// The file whose path matches `target`, or `None`.
    fn resolve_file(&self, target: &str, from: &VaultPath) -> Option<&VaultPath> {
        let target_md = format!("{target}.md");
        let last = target.rsplit('/').next().unwrap_or(target);
        let mut best: Option<_> = None;
        for path in self.by_segment.get(last)? {
            let note = path.kind() == FileKind::Note;
            let lower = path.as_str().to_lowercase();
            if !(ends_with_path(&lower, target) || (note && ends_with_path(&lower, &target_md))) {
                continue;
            }
            let exact = lower == target || (note && lower == target_md);
            let same_folder = path.parent() == from.parent();
            let rank = (Reverse(exact), Reverse(same_folder), segments(path), path.as_str().len(), path);
            if best.as_ref().is_none_or(|current| rank < *current) {
                best = Some(rank);
            }
        }
        best.map(|(_, _, _, _, path)| path)
    }

    /// The note with an alias equal to `target`, or `None`.
    fn resolve_alias(&self, target: &str, from: &VaultPath) -> Option<&VaultPath> {
        self.by_alias
            .get(target)?
            .iter()
            .min_by_key(|path| (Reverse(path.parent() == from.parent()), segments(path), path.as_str().len(), *path))
    }

    fn index_alias(&mut self, alias: &str, path: &VaultPath) {
        let key = alias.to_lowercase();
        if !key.is_empty() {
            self.by_alias.entry(key).or_default().insert(path.clone());
        }
    }

    fn unindex_alias(&mut self, alias: &str, path: &VaultPath) {
        let key = alias.to_lowercase();
        if let Some(paths) = self.by_alias.get_mut(&key) {
            paths.remove(path);
            if paths.is_empty() {
                self.by_alias.remove(&key);
            }
        }
    }
}

/// `target` with `\` as `/`, no empty or `.` segments and lower-cased.
fn normalize(target: &str) -> String {
    let mut out = String::with_capacity(target.len());
    for segment in target.trim().split(['/', '\\']) {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if !out.is_empty() {
            out.push('/');
        }
        out.push_str(segment);
    }
    out.to_lowercase()
}

/// Whether the lower-cased `path` equals `target` or ends with `/{target}`.
fn ends_with_path(path: &str, target: &str) -> bool {
    match path.strip_suffix(target) {
        Some(before) => before.is_empty() || before.ends_with('/'),
        None => false,
    }
}

fn segments(path: &VaultPath) -> usize {
    path.as_str().bytes().filter(|byte| *byte == b'/').count() + 1
}

/// The keys a file is found by: its lower-cased file name and stem.
fn segment_keys(path: &VaultPath) -> [String; 2] {
    [path.file_name().to_lowercase(), path.stem().to_lowercase()]
}

/// Records an undirected edge between two node ids, without self-loops.
fn pair(pairs: &mut BTreeSet<(String, String)>, a: &str, b: &str) {
    if a == b {
        return;
    }
    let (first, second) = if a < b { (a, b) } else { (b, a) };
    pairs.insert((first.to_string(), second.to_string()));
}

#[cfg(test)]
mod tests;
