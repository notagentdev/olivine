//! The part of a vault's graph around one file. See `docs/contracts.md`.

use std::collections::{BTreeMap, BTreeSet};

use olivin_core::{GraphData, VaultPath};

use super::{GraphOptions, LinkIndex, NodeEntry, assemble, pair};

impl LinkIndex {
    /// The part of `graph(options)` within `depth` edges of `center`, either way.
    pub fn local_graph(&self, center: &VaultPath, depth: u32, options: &GraphOptions) -> GraphData {
        let Some(start) = self.file_at(center.as_str()) else { return GraphData::default() };
        if self.node_entry(start.as_str(), options).is_none() {
            return GraphData::default();
        }

        // Breadth first, so every node is found at its shortest distance; the
        // node ids are the ones `graph(options)` would give them.
        let start = start.as_str().to_string();
        let mut seen = BTreeSet::from([start.clone()]);
        let mut frontier = vec![start];
        for _ in 0..depth {
            let mut next = Vec::new();
            for id in &frontier {
                for to in self.neighbours(id, options) {
                    if seen.insert(to.clone()) {
                        next.push(to);
                    }
                }
            }
            frontier = next;
        }

        let mut nodes: BTreeMap<String, NodeEntry> = BTreeMap::new();
        for id in &seen {
            if let Some(entry) = self.node_entry(id, options) {
                nodes.insert(id.clone(), entry);
            }
        }

        // Every edge of the whole graph has a note at one end, and that note is
        // in `seen`, so walking the notes of `seen` finds all of them.
        let mut pairs = BTreeSet::new();
        for id in &seen {
            let Some(path) = self.file_at(id) else { continue };
            let Some(note) = self.notes.get(&path) else { continue };
            for (to, _) in self.note_edges(&path, note, options) {
                if nodes.contains_key(&to) {
                    pair(&mut pairs, id, &to);
                }
            }
        }

        if !options.orphans {
            let linked: BTreeSet<&String> = pairs.iter().flat_map(|(a, b)| [a, b]).collect();
            nodes.retain(|id, _| linked.contains(id));
        }

        assemble(nodes, pairs)
    }

    /// The nodes with an edge to `id` in `graph(options)`, whichever way it runs.
    fn neighbours(&self, id: &str, options: &GraphOptions) -> Vec<String> {
        let mut out = BTreeSet::new();
        if let Some(path) = self.file_at(id)
            && let Some(note) = self.notes.get(&path)
        {
            out.extend(self.note_edges(&path, note, options).into_iter().map(|(to, _)| to));
        }
        out.extend(self.notes_reaching(id, options).into_iter().map(|from| from.as_str().to_string()));
        out.into_iter().collect()
    }

    /// The notes whose edges in `graph(options)` include the node `id`, sorted.
    fn notes_reaching(&self, id: &str, options: &GraphOptions) -> Vec<&VaultPath> {
        let candidates: BTreeSet<&VaultPath> = if let Some(path) = self.file_at(id) {
            return self.notes_linking_to(&path);
        } else if let Some(target) = id.strip_prefix('?') {
            self.by_target.get(target).into_iter().flatten().collect()
        } else if let Some(tag) = id.strip_prefix('#') {
            self.by_tag.get(&tag.to_lowercase()).into_iter().flatten().collect()
        } else {
            return Vec::new();
        };
        candidates
            .into_iter()
            .filter(|from| {
                self.notes
                    .get(*from)
                    .is_some_and(|note| self.note_edges(from, note, options).iter().any(|(to, _)| to == id))
            })
            .collect()
    }
}
