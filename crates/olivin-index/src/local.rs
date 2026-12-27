//! The part of a vault's graph around one file. See `docs/contracts.md`.

use std::collections::{BTreeMap, BTreeSet, HashMap};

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
        let mut frontier = vec![start.clone()];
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

        // The way each node is reached from the centre (forward along the links) and
        // reaches it (backwards), at its shortest distance.
        let out_dist = layers(&start, depth, |id| self.leaving(id, options));
        let in_dist = layers(&start, depth, |id| {
            self.notes_reaching(id, options).into_iter().map(|from| from.as_str().to_string()).collect()
        });

        // Every edge of the whole graph has a note at one end, and that note is
        // in `seen`, so walking the notes of `seen` finds all of them. An edge is
        // outgoing when it leads one step further from the centre, incoming when
        // it leads one step nearer to it, and a neighbour link otherwise.
        let mut pairs = BTreeSet::new();
        for id in &seen {
            for to in self.leaving(id, options) {
                if !seen.contains(&to) {
                    continue;
                }
                let outgoing = steps(&out_dist, id, &to);
                let incoming = steps(&in_dist, &to, id);
                let shown = if outgoing || incoming {
                    (outgoing && options.outgoing) || (incoming && options.incoming)
                } else {
                    options.neighbours
                };
                if shown {
                    pair(&mut pairs, id, &to);
                }
            }
        }

        // What the links that are shown still reach from the centre within the depth.
        let mut around: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (a, b) in &pairs {
            around.entry(a.as_str()).or_default().push(b.as_str());
            around.entry(b.as_str()).or_default().push(a.as_str());
        }
        let mut reached = BTreeSet::from([start.clone()]);
        let mut frontier = vec![start.as_str()];
        for _ in 0..depth {
            let mut next = Vec::new();
            for id in frontier {
                for &to in around.get(id).into_iter().flatten() {
                    if reached.insert(to.to_string()) {
                        next.push(to);
                    }
                }
            }
            frontier = next;
        }
        pairs.retain(|(a, b)| reached.contains(a) && reached.contains(b));
        let mut nodes: BTreeMap<String, NodeEntry> = BTreeMap::new();
        for id in reached {
            if let Some(entry) = self.node_entry(&id, options) {
                nodes.insert(id, entry);
            }
        }

        if !options.orphans {
            let linked: BTreeSet<&String> = pairs.iter().flat_map(|(a, b)| [a, b]).collect();
            nodes.retain(|id, _| linked.contains(id));
        }

        assemble(nodes, pairs)
    }

    /// The nodes the note `id` has an edge to in `graph(options)`.
    fn leaving(&self, id: &str, options: &GraphOptions) -> Vec<String> {
        let Some(path) = self.file_at(id) else { return Vec::new() };
        let Some(note) = self.notes.get(&path) else { return Vec::new() };
        self.note_edges(&path, note, options).into_iter().map(|(to, _)| to).collect()
    }

    /// The nodes with an edge to `id` in `graph(options)`, whichever way it runs.
    fn neighbours(&self, id: &str, options: &GraphOptions) -> Vec<String> {
        let mut out: BTreeSet<String> = self.leaving(id, options).into_iter().collect();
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

/// How many steps of `step` each node is from `start`, up to `depth`.
fn layers(start: &str, depth: u32, step: impl Fn(&str) -> Vec<String>) -> HashMap<String, u32> {
    let mut dist = HashMap::from([(start.to_string(), 0)]);
    let mut frontier = vec![start.to_string()];
    for level in 1..=depth {
        let mut next = Vec::new();
        for id in &frontier {
            for to in step(id) {
                if !dist.contains_key(&to) {
                    dist.insert(to.clone(), level);
                    next.push(to);
                }
            }
        }
        frontier = next;
    }
    dist
}

/// Whether `to` is one step further than `from` in `dist`.
fn steps(dist: &HashMap<String, u32>, from: &str, to: &str) -> bool {
    matches!((dist.get(from), dist.get(to)), (Some(a), Some(b)) if a + 1 == *b)
}
