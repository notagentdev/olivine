//! The graph's settings, kept in `<vault>/.olivin/graph.json`: the groups, the
//! filters, what the graph shows and how strongly it pulls.
//!
//! The whole file is held as JSON, so keys this version does not know are written
//! back. A missing or broken file, or a value that is not a number, means the
//! first value. Contract: `docs/contracts.md`.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use olivin_core::{GraphData, GraphEdge, NodeKind};
use olivin_graph_view::{GraphDisplay, GraphForces};
use olivin_index::GraphOptions;
use olivin_ui::Hue;
use serde_json::{Map, Value, json};

/// A group of graph nodes, picked by a search term and drawn in a colour.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphGroup {
    pub query: String,
    pub hue: Hue,
}

/// Everything the box of filters holds: what the file keeps and what the graph
/// view is drawn with.
#[derive(Clone, Default, PartialEq, Debug)]
pub(crate) struct GraphSettings {
    /// Which kinds of node the graph keeps.
    pub(crate) options: GraphOptions,
    /// The "Search files" term; empty when every note is shown.
    pub(crate) term: String,
    pub(crate) groups: Vec<GraphGroup>,
    pub(crate) display: GraphDisplay,
    pub(crate) forces: GraphForces,
}

/// Where a vault keeps its graph settings.
pub(crate) fn path(root: &Path) -> PathBuf {
    root.join(".olivin").join("graph.json")
}

/// The colour of a group whose colour the file does not name.
pub(crate) fn first_hue() -> Hue {
    Hue::ALL.first().copied().unwrap_or(Hue::Red)
}

/// The file of the graph settings, and whether a write is waiting.
pub(crate) struct GraphFile {
    file: PathBuf,
    json: Map<String, Value>,
    /// Bumped by every change, so a timer can tell it was overtaken.
    generation: u64,
    dirty: bool,
    /// The generation last written: of two writes the older never lands after the newer.
    written: Arc<Mutex<u64>>,
}

/// A write that can run on any thread.
pub(crate) struct GraphWrite {
    file: PathBuf,
    bytes: Vec<u8>,
    generation: u64,
    written: Arc<Mutex<u64>>,
}

impl GraphWrite {
    pub(crate) fn run(self) -> io::Result<()> {
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        if *written != 0 && *written >= self.generation {
            return Ok(());
        }
        if let Some(folder) = self.file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let temporary = self.file.with_extension("json.tmp");
        std::fs::write(&temporary, &self.bytes).and_then(|()| std::fs::rename(&temporary, &self.file)).inspect_err(
            |_| {
                let _ = std::fs::remove_file(&temporary);
            },
        )?;
        *written = self.generation;
        Ok(())
    }
}

impl GraphFile {
    /// Reads the file of the vault at `root`: a missing or broken file means the first values.
    pub(crate) fn load(root: &Path) -> Self {
        let file = path(root);
        let json = match std::fs::read(&file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()) {
            Some(Value::Object(json)) => json,
            _ => Map::new(),
        };
        Self { file, json, generation: 0, dirty: false, written: Arc::new(Mutex::new(0)) }
    }

    /// What the file says now, with the first value wherever it says nothing usable.
    pub(crate) fn settings(&self) -> GraphSettings {
        let display = GraphDisplay::default();
        let forces = GraphForces::default();
        let options = GraphOptions::default();
        let filters = self.json.get("filters");
        let look = self.json.get("display");
        let pull = self.json.get("forces");
        GraphSettings {
            options: GraphOptions {
                tags: flag(filters, "tags", options.tags),
                unresolved: flag(filters, "unresolved", options.unresolved),
                orphans: flag(filters, "orphans", options.orphans),
                attachments: flag(filters, "attachments", options.attachments),
                incoming: flag(filters, "incoming", options.incoming),
                outgoing: flag(filters, "outgoing", options.outgoing),
                neighbours: flag(filters, "neighbours", options.neighbours),
            },
            term: text(filters, "search"),
            groups: self.groups(),
            display: GraphDisplay {
                arrows: flag(look, "arrows", display.arrows),
                text_fade: number(look, "text_fade", display.text_fade, -3.0, 3.0),
                node_size: number(look, "node_size", display.node_size, 0.1, 5.0),
                link_thickness: number(look, "link_thickness", display.link_thickness, 0.1, 5.0),
            },
            forces: GraphForces {
                center: number(pull, "center", forces.center, 0.0, 4.0),
                repel: number(pull, "repel", forces.repel, 0.0, 4.0),
                link: number(pull, "link", forces.link, 0.0, 4.0),
                distance: number(pull, "distance", forces.distance, 0.0, 4.0),
            },
        }
    }

    /// The groups of the file; a row without a term is skipped.
    fn groups(&self) -> Vec<GraphGroup> {
        let Some(groups) = self.json.get("groups").and_then(Value::as_array) else { return Vec::new() };
        groups.iter().filter_map(read_group).collect()
    }

    /// Makes `settings` what the file says; whether that changed anything. The keys of
    /// an object it replaces that it does not name stay with the object.
    pub(crate) fn set(&mut self, settings: &GraphSettings) -> bool {
        let mut changed = false;
        changed |= insert(&mut self.json, "groups", groups_value(&settings.groups));
        changed |= insert(&mut self.json, "filters", filters_value(settings));
        changed |= insert(&mut self.json, "display", display_value(&settings.display));
        changed |= insert(&mut self.json, "forces", forces_value(&settings.forces));
        if changed {
            self.dirty = true;
        }
        changed
    }

    /// Says a write is due, and names it so a timer can tell it was overtaken.
    pub(crate) fn touch(&mut self) -> u64 {
        self.generation += 1;
        self.dirty = true;
        self.generation
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// The bytes to write, when something is waiting.
    pub(crate) fn write(&self) -> Option<GraphWrite> {
        if !self.dirty {
            return None;
        }
        let mut bytes = serde_json::to_vec_pretty(&Value::Object(self.json.clone())).ok()?;
        bytes.push(b'\n');
        Some(GraphWrite { file: self.file.clone(), bytes, generation: self.generation, written: self.written.clone() })
    }

    /// A write of `generation` was written to disk.
    pub(crate) fn wrote(&mut self, generation: u64) {
        self.dirty &= self.generation != generation;
    }
}

/// One group of the file; a row without a term is skipped.
fn read_group(json: &Value) -> Option<GraphGroup> {
    let query = json.get("query").and_then(Value::as_str)?.to_owned();
    let hue = json.get("color").and_then(Value::as_str).and_then(Hue::from_name);
    Some(GraphGroup { query, hue: hue.unwrap_or_else(first_hue) })
}

/// A flag of a block of the file; missing or not a flag means `first`.
fn flag(block: Option<&Value>, key: &str, first: bool) -> bool {
    block.and_then(|block| block.get(key)).and_then(Value::as_bool).unwrap_or(first)
}

/// A text of a block of the file; missing or not a text means nothing.
fn text(block: Option<&Value>, key: &str) -> String {
    block.and_then(|block| block.get(key)).and_then(Value::as_str).unwrap_or_default().to_owned()
}

/// A number of a block of the file; missing or not a number means `first`, and
/// a number outside the range of its slider is kept at the edge of it.
fn number(block: Option<&Value>, key: &str, first: f32, min: f32, max: f32) -> f32 {
    block
        .and_then(|block| block.get(key))
        .and_then(Value::as_f64)
        .map(|value| (value as f32).clamp(min, max))
        .unwrap_or(first)
}

/// A number as the file writes it: two decimals, so a step of 0.1 stays 0.1.
fn rounded(value: f32) -> Value {
    Value::from((f64::from(value) * 100.0).round() / 100.0)
}

fn groups_value(groups: &[GraphGroup]) -> Value {
    Value::Array(groups.iter().map(|group| json!({ "query": group.query, "color": group.hue.as_str() })).collect())
}

fn filters_value(settings: &GraphSettings) -> Value {
    json!({
        "tags": settings.options.tags,
        "unresolved": settings.options.unresolved,
        "orphans": settings.options.orphans,
        "attachments": settings.options.attachments,
        "incoming": settings.options.incoming,
        "outgoing": settings.options.outgoing,
        "neighbours": settings.options.neighbours,
        "search": settings.term,
    })
}

fn display_value(display: &GraphDisplay) -> Value {
    json!({
        "arrows": display.arrows,
        "text_fade": rounded(display.text_fade),
        "node_size": rounded(display.node_size),
        "link_thickness": rounded(display.link_thickness),
    })
}

fn forces_value(forces: &GraphForces) -> Value {
    json!({
        "center": rounded(forces.center),
        "repel": rounded(forces.repel),
        "link": rounded(forces.link),
        "distance": rounded(forces.distance),
    })
}

/// Puts `value` at `key`, keeping the keys of an object it replaces that it does not
/// name; whether that changed anything.
fn insert(json: &mut Map<String, Value>, key: &str, mut value: Value) -> bool {
    if let (Some(Value::Object(old)), Value::Object(new)) = (json.get(key), &mut value) {
        for (name, kept) in old {
            if !new.contains_key(name) {
                new.insert(name.clone(), kept.clone());
            }
        }
    }
    if json.get(key) == Some(&value) {
        return false;
    }
    json.insert(key.to_owned(), value);
    true
}

/// What a search term leaves of `graph`: the notes it matched, and the tags,
/// attachments and missing targets a matched note links to.
pub(crate) fn keep_matching(graph: GraphData, notes: &BTreeSet<String>) -> GraphData {
    let kind: Vec<bool> =
        graph.nodes.iter().map(|node| node.kind == NodeKind::Note && notes.contains(node.id.as_str())).collect();
    let mut kept = kind.clone();
    // A tag, an attachment or a target that is not there comes with a note that links
    // to it; a note that the term does not match never comes.
    for edge in &graph.edges {
        let (source, target) = (edge.source as usize, edge.target as usize);
        for (from, to) in [(source, target), (target, source)] {
            let (Some(true), Some(false), Some(node)) = (kind.get(from), kind.get(to), graph.nodes.get(to)) else {
                continue;
            };
            if node.kind != NodeKind::Note
                && let Some(flag) = kept.get_mut(to)
            {
                *flag = true;
            }
        }
    }
    keep_nodes(graph, kept)
}

/// Removes unwanted nodes and remaps edges to the remaining indices.
pub(crate) fn keep_nodes(graph: GraphData, kept: Vec<bool>) -> GraphData {
    let mut index: Vec<Option<u32>> = Vec::with_capacity(kept.len());
    let mut nodes = Vec::new();
    for (node, keep) in graph.nodes.into_iter().zip(kept) {
        index.push(if keep {
            nodes.push(node);
            Some(nodes.len() as u32 - 1)
        } else {
            None
        });
    }
    let edges = graph
        .edges
        .into_iter()
        .filter_map(|edge| {
            let source = index.get(edge.source as usize).copied().flatten()?;
            let target = index.get(edge.target as usize).copied().flatten()?;
            Some(GraphEdge { source, target })
        })
        .collect();
    GraphData { nodes, edges }
}

#[cfg(test)]
mod tests {
    use olivin_core::GraphNode;

    use super::*;

    fn temporary() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let file = path(dir.path());
        (dir, file)
    }

    /// A graph file the test writes itself, folder and all.
    fn written(file: &Path, text: &str) {
        std::fs::create_dir_all(file.parent().expect("the file's folder")).expect("the graph folder");
        std::fs::write(file, text).expect("the file is written");
    }

    /// The file of the vault at `root`, as the app reads it.
    fn loaded(root: &Path) -> GraphFile {
        GraphFile::load(root)
    }

    fn settings() -> GraphSettings {
        GraphSettings {
            options: GraphOptions {
                tags: true,
                unresolved: false,
                orphans: false,
                attachments: true,
                ..GraphOptions::default()
            },
            term: "alpha".to_owned(),
            groups: vec![
                GraphGroup { query: "path:Projects".to_owned(), hue: Hue::Blue },
                GraphGroup { query: "tag:idea".to_owned(), hue: Hue::Pink },
            ],
            display: GraphDisplay { arrows: true, text_fade: -1.5, node_size: 2.3, link_thickness: 0.7 },
            forces: GraphForces { center: 2.0, repel: 0.5, link: 3.9, distance: 1.2 },
        }
    }

    /// Writes `settings` to the vault at `root` and reads them back through a fresh file.
    fn store(root: &Path, settings: &GraphSettings) {
        let mut graph = loaded(root);
        assert!(graph.set(settings), "the settings are new");
        graph.write().expect("a write is waiting").run().expect("the settings are written");
    }

    #[test]
    fn a_late_write_cannot_overwrite_a_newer_generation() {
        let (dir, _) = temporary();
        let mut file = loaded(dir.path());
        let mut value = settings();
        file.set(&value);
        file.touch();
        let old = file.write().unwrap();
        value.term = "β".into();
        file.set(&value);
        file.touch();
        file.write().unwrap().run().unwrap();
        old.run().unwrap();
        assert_eq!(loaded(dir.path()).settings(), value);
    }

    #[test]
    fn failed_replacement_removes_the_temporary_graph_file_and_can_retry() {
        let (dir, path) = temporary();
        let mut file = loaded(dir.path());
        file.set(&settings());
        file.touch();
        std::fs::create_dir_all(&path).unwrap();
        assert!(file.write().unwrap().run().is_err());
        assert!(!path.with_extension("json.tmp").exists());
        std::fs::remove_dir(path).unwrap();
        file.write().unwrap().run().unwrap();
        assert_eq!(loaded(dir.path()).settings(), settings());
    }

    #[test]
    fn the_settings_round_trip() {
        let (dir, _file) = temporary();
        let settings = settings();
        store(dir.path(), &settings);
        assert_eq!(loaded(dir.path()).settings(), settings);
    }

    #[test]
    fn a_missing_folder_is_created_on_save() {
        let (dir, _file) = temporary();
        assert!(!dir.path().join(".olivin").exists());
        let settings = settings();
        store(dir.path(), &settings);
        assert_eq!(loaded(dir.path()).settings(), settings);
    }

    #[test]
    fn a_broken_or_missing_file_means_the_first_values() {
        let (dir, file) = temporary();
        assert_eq!(loaded(dir.path()).settings(), GraphSettings::default(), "missing");
        written(&file, "{ not json");
        assert_eq!(loaded(dir.path()).settings(), GraphSettings::default(), "broken");
        written(&file, "{\"groups\": 3, \"display\": \"big\"}");
        assert_eq!(loaded(dir.path()).settings(), GraphSettings::default(), "blocks that are not blocks");
    }

    #[test]
    fn a_value_that_is_not_a_number_is_the_first_one() {
        let (dir, file) = temporary();
        written(&file, "{\"display\": {\"node_size\": \"big\"}, \"filters\": {\"tags\": 1, \"search\": 4}}");
        let settings = loaded(dir.path()).settings();
        assert_eq!(settings.display.node_size, 1.0, "a text is no size");
        assert!(!settings.options.tags, "a number is no flag");
        assert_eq!(settings.term, "", "so is no search term");
    }

    #[test]
    fn a_file_with_only_groups_reads_the_first_values_for_the_rest() {
        let (dir, file) = temporary();
        written(&file, "{\"groups\": [{\"query\": \"tag:idea\", \"color\": \"pink\"}]}");
        let settings = loaded(dir.path()).settings();
        assert_eq!(settings.groups, [GraphGroup { query: "tag:idea".to_owned(), hue: Hue::Pink }]);
        assert_eq!(settings.options, GraphOptions::default());
        assert_eq!(settings.display, GraphDisplay::default());
        assert_eq!(settings.forces, GraphForces::default());
        assert_eq!(settings.term, "");
    }

    #[test]
    fn a_key_the_app_does_not_know_is_written_back() {
        let (dir, file) = temporary();
        written(&file, "{\"notes\": \"kept\", \"display\": {\"arrows\": false, \"spread\": 2}}");
        let mut graph = loaded(dir.path());
        let settings = graph.settings();
        assert!(graph.set(&settings), "the settings are new to the file");
        graph.set(&GraphSettings { display: GraphDisplay { arrows: true, ..GraphDisplay::default() }, ..settings });
        graph.write().expect("a write is waiting").run().expect("the settings are written");
        let json: Value = serde_json::from_slice(&std::fs::read(&file).expect("the file")).expect("json");
        assert_eq!(json.get("notes"), Some(&Value::from("kept")), "a key of the app's own");
        assert_eq!(
            json.get("display").and_then(|display| display.get("spread")),
            Some(&Value::from(2)),
            "a key of a block the app's own"
        );
    }

    #[test]
    fn an_unknown_colour_is_the_first_hue() {
        let (dir, file) = temporary();
        written(&file, "{\"groups\": [{\"query\": \"a\", \"color\": \"sepia\"}, {\"query\": \"b\"}]}");
        assert_eq!(
            loaded(dir.path()).settings().groups,
            [
                GraphGroup { query: "a".to_owned(), hue: Hue::ALL[0] },
                GraphGroup { query: "b".to_owned(), hue: Hue::ALL[0] }
            ]
        );
    }

    #[test]
    fn a_file_with_an_empty_list_has_no_groups() {
        let (dir, file) = temporary();
        written(&file, "{\"groups\": []}");
        assert!(loaded(dir.path()).settings().groups.is_empty());
    }

    #[test]
    fn setting_the_same_settings_writes_nothing() {
        let (dir, _file) = temporary();
        let mut graph = loaded(dir.path());
        assert!(graph.set(&settings()), "the first time");
        assert!(!graph.set(&settings()), "not the second");
    }

    fn node(id: &str, kind: NodeKind) -> GraphNode {
        GraphNode { id: id.to_owned(), label: id.to_owned(), kind, degree: 1 }
    }

    #[test]
    fn a_search_term_keeps_the_matched_notes_and_what_they_link_to() {
        let graph = GraphData {
            nodes: vec![
                node("a.md", NodeKind::Note),
                node("b.md", NodeKind::Note),
                node("#idea", NodeKind::Tag),
                node("pic.png", NodeKind::Attachment),
                node("?gone", NodeKind::Unresolved),
            ],
            edges: vec![
                GraphEdge { source: 0, target: 1 },
                GraphEdge { source: 0, target: 2 },
                GraphEdge { source: 1, target: 3 },
                GraphEdge { source: 1, target: 4 },
            ],
        };
        let notes = BTreeSet::from(["a.md".to_owned()]);
        let kept = keep_matching(graph, &notes);
        let ids: Vec<&str> = kept.nodes.iter().map(|node| node.id.as_str()).collect();
        assert_eq!(ids, ["a.md", "#idea"], "the note and the tag it links to");
        let ends: Vec<(&str, &str)> = kept
            .edges
            .iter()
            .filter_map(|edge| {
                let source = kept.nodes.get(edge.source as usize)?.id.as_str();
                let target = kept.nodes.get(edge.target as usize)?.id.as_str();
                Some((source, target))
            })
            .collect();
        assert_eq!(ends, [("a.md", "#idea")], "no edge to a node that went");
    }

    #[test]
    fn a_search_term_that_matches_nothing_leaves_nothing() {
        let graph = GraphData { nodes: vec![node("a.md", NodeKind::Note)], edges: Vec::new() };
        let kept = keep_matching(graph, &BTreeSet::new());
        assert!(kept.nodes.is_empty());
    }
}
