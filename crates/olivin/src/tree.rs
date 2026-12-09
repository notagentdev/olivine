//! The file tree the sidebar shows: one row per visible entry, in display order.
//!
//! The tree is prepared once per change of the entries, because the sidebar asks
//! for its rows on every redraw.

use std::collections::{HashMap, HashSet};

use olivin_core::{FileKind, VaultPath};
use olivin_vault::Entry;

use crate::tree_sort::{TimesByPath, TreeSort};

/// One visible line of the file tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row<'a> {
    pub path: &'a VaultPath,
    /// What to show: notes without their `.md`, everything else as the file name.
    pub name: &'a str,
    /// 0 for entries at the vault root level.
    pub depth: usize,
    pub is_dir: bool,
    pub expanded: bool,
}

struct Node<'a> {
    path: &'a VaultPath,
    name: &'a str,
    is_dir: bool,
    children: Vec<usize>,
}

/// The entries of a vault, sorted into a tree once.
pub struct Tree<'a> {
    nodes: Vec<Node<'a>>,
    roots: Vec<usize>,
}

impl<'a> Tree<'a> {
    pub fn new(entries: &'a [Entry], sort: TreeSort, times: &TimesByPath) -> Self {
        let mut nodes: Vec<Node<'a>> = entries
            .iter()
            .map(|entry| Node {
                path: &entry.path,
                name: if !entry.is_dir && entry.path.kind() == FileKind::Note {
                    entry.path.stem()
                } else {
                    entry.path.file_name()
                },
                is_dir: entry.is_dir,
                children: Vec::new(),
            })
            .collect();

        let positions: HashMap<&VaultPath, usize> =
            nodes.iter().enumerate().map(|(at, node)| (node.path, at)).collect();
        let parents: Vec<Option<usize>> =
            nodes.iter().map(|node| node.path.parent().and_then(|parent| positions.get(&parent).copied())).collect();

        // Sorting once groups siblings, with folders before files in each group.
        let mut order: Vec<_> = nodes
            .iter()
            .enumerate()
            .map(|(at, node)| {
                let group = (parents.get(at).copied().flatten(), !node.is_dir);
                let sort = if node.is_dir { TreeSort::Name } else { sort };
                (group, sort, sort.timestamp(node.path, times), node.name.to_lowercase(), node.name, at)
            })
            .collect();
        order.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.compare((a.2, (&a.3, a.4)), (b.2, (&b.3, b.4)))));

        let mut roots = Vec::new();
        for ((parent, _), _, _, _, _, at) in order {
            match parent.and_then(|parent| nodes.get_mut(parent)) {
                Some(parent) => parent.children.push(at),
                None => roots.push(at),
            }
        }
        Self { nodes, roots }
    }

    /// The rows the sidebar shows, top to bottom: only entries whose every parent
    /// folder is expanded, and the children of an expanded folder.
    pub fn rows(&self, expanded: &HashSet<VaultPath>) -> Vec<Row<'a>> {
        let mut rows = Vec::with_capacity(self.nodes.len());
        let mut stack: Vec<(usize, usize)> = self.roots.iter().rev().map(|&at| (at, 0)).collect();
        while let Some((at, depth)) = stack.pop() {
            let Some(node) = self.nodes.get(at) else { continue };
            let is_expanded = node.is_dir && expanded.contains(node.path);
            rows.push(Row { path: node.path, name: node.name, depth, is_dir: node.is_dir, expanded: is_expanded });
            if is_expanded {
                stack.extend(node.children.iter().rev().map(|&child| (child, depth + 1)));
            }
        }
        rows
    }
}

/// Whether `path` is `folder` itself or lies inside it.
pub(crate) fn inside(path: &VaultPath, folder: &VaultPath) -> bool {
    path == folder || path.as_str().starts_with(&format!("{}/", folder.as_str()))
}

#[cfg(test)]
mod inside_tests {
    use super::*;

    fn path(text: &str) -> VaultPath {
        let Some(path) = VaultPath::new(text) else { panic!("bad test path {text:?}") };
        path
    }

    #[test]
    fn inside_covers_a_folder_and_its_contents() {
        let a = path("a");
        assert!(inside(&path("a"), &a));
        assert!(inside(&path("a/b.md"), &a));
        assert!(inside(&path("a/b/c.md"), &a));
        assert!(!inside(&path("ab"), &a));
        assert!(!inside(&path("ab/c.md"), &a));
        assert!(!inside(&path("c/a.md"), &a));
    }
}

#[cfg(test)]
mod tests;
