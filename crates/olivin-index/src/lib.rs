//! The link index of a vault: what a link means, which notes link where, and the graph of it all.
//!
//! See `docs/contracts.md` for the public API this crate provides. The index
//! stores only what each note says and resolves links on demand, so it cannot
//! drift out of step with the files it knows about.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use olivin_core::{FileKind, GraphData, GraphEdge, GraphNode, Heading, Link, NodeKind, ParsedNote, VaultPath};

use crate::tags::tag_prefixes;

mod edits;
mod local;
mod mentions;
mod names;
mod properties;
#[cfg(test)]
mod properties_tests;
mod query;
#[cfg(test)]
mod query_tests;
mod search;
mod tags;

pub use edits::{LinkEdit, LinkFormat, LinkStyle, NewLink};
pub use names::{NameMatch, match_names};
pub use properties::{PropertyCount, PropertyFact, PropertyKind};
pub use query::{FileFacts, Query, Stop};
pub use search::{
    Boosts, FieldWeights, FileTimes, LineHit, Recency, SearchIndex, SearchOptions, SearchOutcome, SearchResult,
    SearchSort,
};
pub use tags::TagCount;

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
    /// For [`LinkIndex::local_graph`]: links that lead to the centre or on to it.
    pub incoming: bool,
    /// For `local_graph`: links that lead away from the centre.
    pub outgoing: bool,
    /// For `local_graph`: links between the notes around the centre that lie on no way from it.
    pub neighbours: bool,
}

impl Default for GraphOptions {
    fn default() -> Self {
        Self {
            unresolved: true,
            tags: false,
            attachments: false,
            orphans: true,
            incoming: true,
            outgoing: true,
            neighbours: true,
        }
    }
}

/// The links of a vault: resolution, backlinks and the graph.
#[derive(Clone, Default)]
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
    /// Lower-cased tag to the notes carrying it, and the same for every parent
    /// of a nested tag, so a tag and everything below it is one lookup.
    by_tag: HashMap<String, BTreeSet<VaultPath>>,
    /// Lower-cased last segment of a link target to the notes writing it, so
    /// backlinks cost a lookup instead of a scan of every link.
    by_target_last: HashMap<String, BTreeSet<VaultPath>>,
    /// Normalized link target to the notes writing it, to walk aliases backwards.
    by_target: HashMap<String, BTreeSet<VaultPath>>,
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
            self.unindex_note(&path, &old);
        }
        self.index_note(&path, &parsed);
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
            self.unindex_note(path, &note);
        }
    }

    /// The file a link target means, the way Obsidian resolves it.
    pub fn resolve(&self, target: &str, from: &VaultPath) -> Option<&VaultPath> {
        self.resolve_with(target, from, None)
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
        self.notes_linking_to(path)
    }

    /// The graph of the whole vault, as the graph view draws it.
    pub fn graph(&self, options: &GraphOptions) -> GraphData {
        let mut nodes: BTreeMap<String, NodeEntry> = BTreeMap::new();
        for path in &self.files {
            if let Some(entry) = file_node(path) {
                nodes.insert(path.as_str().to_string(), entry);
            }
        }

        let mut pairs = BTreeSet::new();
        for (path, note) in &self.notes {
            for (to, entry) in self.note_edges(path, note, options) {
                nodes.entry(to.clone()).or_insert(entry);
                pair(&mut pairs, path.as_str(), &to);
            }
        }

        if !options.orphans {
            let linked: BTreeSet<&String> = pairs.iter().flat_map(|(a, b)| [a, b]).collect();
            nodes.retain(|id, _| linked.contains(id));
            pairs.retain(|(a, b)| nodes.contains_key(a) && nodes.contains_key(b));
        }

        assemble(nodes, pairs)
    }

    /// The nodes one note reaches in `graph(options)`, and those nodes.
    fn note_edges(&self, path: &VaultPath, note: &ParsedNote, options: &GraphOptions) -> Vec<(String, NodeEntry)> {
        let mut ids = Vec::new();
        for link in &note.links {
            let target = normalize(&link.target);
            if target.is_empty() {
                continue;
            }
            match self.resolve_nonempty(&link.target, &target, path, None) {
                Some(file) => match file.kind() {
                    FileKind::Note | FileKind::Canvas => ids.push(file.as_str().to_string()),
                    FileKind::Other if options.attachments => ids.push(file.as_str().to_string()),
                    FileKind::Other => {}
                },
                None if options.unresolved => ids.push(format!("?{target}")),
                None => {}
            }
        }
        if options.tags {
            ids.extend(note.tags.iter().map(|tag| self.tag_id(tag)));
        }
        ids.into_iter().filter_map(|id| Some((id.clone(), self.node_entry(&id, options)?))).collect()
    }

    /// The node `id` stands for in `graph(options)`, if that graph shows it.
    fn node_entry(&self, id: &str, options: &GraphOptions) -> Option<NodeEntry> {
        if let Some(path) = self.file_at(id) {
            return match path.kind() {
                FileKind::Note | FileKind::Canvas => file_node(&path),
                FileKind::Other => options
                    .attachments
                    .then(|| NodeEntry { label: path.file_name().to_string(), kind: NodeKind::Attachment }),
            };
        }
        if let Some(target) = id.strip_prefix('?') {
            return options
                .unresolved
                .then(|| NodeEntry { label: self.unresolved_label(target), kind: NodeKind::Unresolved });
        }
        let tag = id.strip_prefix('#')?;
        options.tags.then(|| NodeEntry { label: self.tag_id(tag), kind: NodeKind::Tag })
    }

    /// The label of an unresolved target's node: the target as first written,
    /// in sorted note order.
    fn unresolved_label(&self, target: &str) -> String {
        let spelling = self
            .by_target
            .get(target)
            .and_then(|notes| notes.iter().next())
            .and_then(|path| self.notes.get(path))
            .and_then(|note| note.links.iter().find(|link| normalize(&link.target) == target));
        spelling.map_or_else(|| target.to_string(), |link| link.target.trim().to_string())
    }

    /// The node id of a tag: `#` plus its first spelling, in sorted note order.
    fn tag_id(&self, tag: &str) -> String {
        format!("#{}", self.tag_spelling(&tag.to_lowercase()).unwrap_or(tag))
    }

    /// The title of a note, as the `ParsedNote` last given for it said.
    pub fn title(&self, path: &VaultPath) -> Option<&str> {
        self.notes.get(path)?.title.as_deref()
    }

    /// The aliases of a note: the other names a link can reach it by.
    pub fn aliases(&self, path: &VaultPath) -> &[String] {
        self.notes.get(path).map_or(&[], |note| note.aliases.as_slice())
    }

    /// The headings of a note, in source order.
    pub fn headings(&self, path: &VaultPath) -> &[Heading] {
        self.notes.get(path).map_or(&[], |note| note.headings.as_slice())
    }

    /// The links a note writes, in source order, with their ranges in the text
    /// the `ParsedNote` last given for it was read from. Empty for a file that
    /// is no note.
    pub fn links(&self, path: &VaultPath) -> &[Link] {
        self.notes.get(path).map_or(&[], |note| note.links.as_slice())
    }

    /// `resolve`, seeing the vault as it is after `moves`.
    fn resolve_with<'a>(&'a self, raw: &str, from: &VaultPath, moves: Option<&'a Moves>) -> Option<&'a VaultPath> {
        let target = normalize(raw);
        if target.is_empty() {
            return self.files.get(from).map(|path| moves.map_or(path, |moves| moves.apply(path)));
        }
        self.resolve_nonempty(raw, &target, from, moves)
    }

    fn resolve_nonempty<'a>(
        &'a self,
        raw: &str,
        target: &str,
        from: &VaultPath,
        moves: Option<&'a Moves>,
    ) -> Option<&'a VaultPath> {
        let from = moves.map_or(from, |moves| moves.apply(from));
        if let Some(relative) = relative_path(raw, from)
            && let Some((Reverse(true), .., path)) = self.best_file(&relative, from, moves)
        {
            return Some(path);
        }
        self.best_file(target, from, moves).map(|(.., path)| path).or_else(|| self.resolve_alias(target, from, moves))
    }

    /// The best path match and its rank, which starts with whether the match is exact.
    fn best_file<'a>(&'a self, target: &str, from: &VaultPath, moves: Option<&'a Moves>) -> Option<Rank<'a>> {
        let target_md = format!("{target}.md");
        let last = last_segment(target).unwrap_or(target);
        let mut best: Option<Rank<'a>> = None;
        if let Some(paths) = self.by_segment.get(last) {
            for path in paths {
                keep_best(&mut best, moves.map_or(path, |moves| moves.apply(path)), target, &target_md, from);
            }
        }
        if let Some(moves) = moves
            && let Some(paths) = moves.by_segment.get(last)
        {
            for path in paths {
                keep_best(&mut best, path, target, &target_md, from);
            }
        }
        best
    }

    /// The note with an alias equal to `target`, or `None`.
    fn resolve_alias<'a>(&'a self, target: &str, from: &VaultPath, moves: Option<&'a Moves>) -> Option<&'a VaultPath> {
        self.by_alias
            .get(target)?
            .iter()
            .map(|path| moves.map_or(path, |moves| moves.apply(path)))
            .min_by_key(|path| (Reverse(path.parent() == from.parent()), segments(path), path.as_str().len(), *path))
    }

    /// The notes with a link that resolves to `path`, sorted, without `path`.
    fn notes_linking_to(&self, path: &VaultPath) -> Vec<&VaultPath> {
        let mut candidates: BTreeSet<&VaultPath> = BTreeSet::new();
        for key in segment_keys(path) {
            if let Some(notes) = self.by_target_last.get(&key) {
                candidates.extend(notes);
            }
        }
        if let Some(note) = self.notes.get(path) {
            for alias in &note.aliases {
                if let Some(notes) = self.by_target.get(&alias.to_lowercase()) {
                    candidates.extend(notes);
                }
            }
        }
        candidates
            .into_iter()
            .filter(|from| {
                *from != path && {
                    self.notes.get(from).is_some_and(|note| {
                        note.links.iter().any(|link| self.resolve(&link.target, from) == Some(path))
                    })
                }
            })
            .collect()
    }

    /// The file with node id `id`, if the index knows one.
    fn file_at(&self, id: &str) -> Option<VaultPath> {
        let path = VaultPath::new(id)?;
        self.files.contains(&path).then_some(path)
    }

    fn index_note(&mut self, path: &VaultPath, note: &ParsedNote) {
        for alias in &note.aliases {
            insert_key(&mut self.by_alias, alias.to_lowercase(), path);
        }
        for tag in &note.tags {
            for prefix in tag_prefixes(tag) {
                insert_key(&mut self.by_tag, prefix.to_lowercase(), path);
            }
        }
        for link in &note.links {
            let target = normalize(&link.target);
            if let Some(last) = last_segment(&target) {
                insert_key(&mut self.by_target_last, last.to_string(), path);
            }
            insert_key(&mut self.by_target, target, path);
        }
    }

    fn unindex_note(&mut self, path: &VaultPath, note: &ParsedNote) {
        for alias in &note.aliases {
            remove_key(&mut self.by_alias, &alias.to_lowercase(), path);
        }
        for tag in &note.tags {
            for prefix in tag_prefixes(tag) {
                remove_key(&mut self.by_tag, &prefix.to_lowercase(), path);
            }
        }
        for link in &note.links {
            let target = normalize(&link.target);
            if let Some(last) = last_segment(&target) {
                remove_key(&mut self.by_target_last, last, path);
            }
            remove_key(&mut self.by_target, &target, path);
        }
    }
}

/// A set of files moved somewhere else, as resolution sees it.
struct Moves {
    /// Old path to new path.
    by_path: HashMap<VaultPath, VaultPath>,
    /// Lower-cased file name and stem of the new paths, so a target naming a
    /// file by its new name still finds it.
    by_segment: HashMap<String, BTreeSet<VaultPath>>,
    /// Lower-cased file name and stem of every path involved, before and after.
    segments: HashSet<String>,
    /// Lower-cased aliases of the notes that move: a move can change which
    /// note an alias points at, in another note.
    aliases: HashSet<String>,
}

impl Moves {
    fn new(index: &LinkIndex, moves: &[(VaultPath, VaultPath)]) -> Self {
        let mut plan = Self {
            by_path: HashMap::with_capacity(moves.len()),
            by_segment: HashMap::new(),
            segments: HashSet::new(),
            aliases: HashSet::new(),
        };
        for (old, new) in moves {
            plan.by_path.insert(old.clone(), new.clone());
            for key in segment_keys(new) {
                plan.by_segment.entry(key).or_default().insert(new.clone());
            }
            for path in [old, new] {
                for key in segment_keys(path) {
                    plan.segments.insert(key);
                }
            }
            if let Some(note) = index.notes.get(old) {
                for alias in &note.aliases {
                    plan.aliases.insert(alias.to_lowercase());
                }
            }
        }
        plan
    }

    /// Where `path` is after the moves.
    fn apply<'a>(&'a self, path: &'a VaultPath) -> &'a VaultPath {
        self.by_path.get(path).map_or(path, |new| new)
    }

    fn contains(&self, path: &VaultPath) -> bool {
        self.by_path.contains_key(path)
    }

    /// Whether a link with this target as written could now resolve differently.
    fn may_change(&self, target: &str) -> bool {
        if let Some(last) = last_segment(target)
            && self.segments.contains(&last.to_lowercase())
        {
            return true;
        }
        !self.aliases.is_empty() && self.aliases.contains(&normalize(target))
    }
}

/// How well a file answers a target; lower is better.
type Rank<'a> = (Reverse<bool>, Reverse<bool>, usize, usize, &'a VaultPath);

/// How well `path` answers `target`, or `None` if it does not match at all.
fn rank<'a>(path: &'a VaultPath, target: &str, target_md: &str, from: &VaultPath) -> Option<Rank<'a>> {
    let note = path.kind() == FileKind::Note;
    let lower = path.as_str().to_lowercase();
    if !(ends_with_path(&lower, target) || (note && ends_with_path(&lower, target_md))) {
        return None;
    }
    let exact = lower == target || (note && lower == target_md);
    let same_folder = path.parent() == from.parent();
    Some((Reverse(exact), Reverse(same_folder), segments(path), path.as_str().len(), path))
}

fn keep_best<'a>(best: &mut Option<Rank<'a>>, path: &'a VaultPath, target: &str, target_md: &str, from: &VaultPath) {
    let Some(rank) = rank(path, target, target_md, from) else { return };
    if best.as_ref().is_none_or(|current| rank < *current) {
        *best = Some(rank);
    }
}

/// A graph node's label and kind, keyed by its id.
#[derive(Clone)]
struct NodeEntry {
    label: String,
    kind: NodeKind,
}

/// The node of a file, or `None` for files the graph shows only when linked.
fn file_node(path: &VaultPath) -> Option<NodeEntry> {
    let kind = match path.kind() {
        FileKind::Note => NodeKind::Note,
        FileKind::Canvas => NodeKind::Canvas,
        FileKind::Other => return None,
    };
    Some(NodeEntry { label: path.stem().to_string(), kind })
}

/// Nodes and edges to the graph the view draws.
fn assemble(nodes: BTreeMap<String, NodeEntry>, pairs: BTreeSet<(String, String)>) -> GraphData {
    let mut index: HashMap<&str, u32> = HashMap::new();
    let mut graph_nodes: Vec<GraphNode> = Vec::with_capacity(nodes.len());
    for (id, entry) in &nodes {
        index.insert(id.as_str(), graph_nodes.len() as u32);
        graph_nodes.push(GraphNode { id: id.clone(), label: entry.label.clone(), kind: entry.kind, degree: 0 });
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

/// The normalized vault path of an explicitly relative file target, if it stays in the vault.
fn relative_path(target: &str, from: &VaultPath) -> Option<String> {
    let target = target.trim();
    let parts = target.split(['/', '\\']);
    if !matches!(parts.clone().next(), Some("." | "..")) || matches!(last_segment(target), None | Some("..")) {
        return None;
    }
    let mut path: Vec<_> = from.as_str().split('/').collect();
    path.pop();
    for segment in parts {
        match segment {
            "" | "." => {}
            ".." => {
                path.pop()?;
            }
            segment => path.push(segment),
        }
    }
    Some(path.join("/").to_lowercase())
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

/// The last segment of a link target, the one resolution looks files up by.
fn last_segment(target: &str) -> Option<&str> {
    target.trim().rsplit(['/', '\\']).find(|segment| !segment.is_empty() && *segment != ".")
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

fn insert_key(map: &mut HashMap<String, BTreeSet<VaultPath>>, key: String, path: &VaultPath) {
    if key.is_empty() {
        return;
    }
    map.entry(key).or_default().insert(path.clone());
}

fn remove_key(map: &mut HashMap<String, BTreeSet<VaultPath>>, key: &str, path: &VaultPath) {
    if let Some(paths) = map.get_mut(key) {
        paths.remove(path);
        if paths.is_empty() {
            map.remove(key);
        }
    }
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
mod mentions_tests;
#[cfg(test)]
mod tags_tests;
#[cfg(test)]
mod tests;
