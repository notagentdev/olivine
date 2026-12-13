//! The file tree the sidebar shows: one row per visible entry, in display order.
//!
//! The tree is prepared once per change of the entries, because the sidebar asks
//! for its rows on every redraw.

use std::borrow::Cow;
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

/// The entries of a vault, sorted into a tree once.
pub struct Tree<'a> {
    entries: Cow<'a, [Entry]>,
    children: Vec<Vec<usize>>,
    roots: Vec<usize>,
}

impl<'a> Tree<'a> {
    pub fn new(entries: &'a [Entry], sort: TreeSort, times: &TimesByPath) -> Self {
        Self::build(Cow::Borrowed(entries), sort, times)
    }

    pub(crate) fn from_entries(entries: Vec<Entry>, sort: TreeSort, times: &TimesByPath) -> Tree<'static> {
        Tree::build(Cow::Owned(entries), sort, times)
    }

    fn build(entries: Cow<'a, [Entry]>, sort: TreeSort, times: &TimesByPath) -> Self {
        let mut tree = Self { entries, children: Vec::new(), roots: Vec::new() };
        tree.resort(sort, times);
        tree
    }

    pub(crate) fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub(crate) fn resort(&mut self, sort: TreeSort, times: &TimesByPath) {
        #[cfg(test)]
        BUILDS.set(BUILDS.get() + 1);
        let positions: HashMap<&VaultPath, usize> =
            self.entries.iter().enumerate().map(|(at, entry)| (&entry.path, at)).collect();

        // Sorting once groups siblings, with folders before files in each group.
        let mut order: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .map(|(at, entry)| {
                let parent = entry.path.parent().and_then(|parent| positions.get(&parent).copied());
                let group = (parent, !entry.is_dir);
                let sort = if entry.is_dir { TreeSort::Name } else { sort };
                let name = display_name(entry);
                (group, sort, sort.timestamp(&entry.path, times), name.to_lowercase(), name, at)
            })
            .collect();
        order.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.compare((a.2, (&a.3, a.4)), (b.2, (&b.3, b.4)))));

        self.roots.clear();
        self.children = vec![Vec::new(); self.entries.len()];
        for ((parent, _), _, _, _, _, at) in order {
            match parent.and_then(|parent| self.children.get_mut(parent)) {
                Some(children) => children.push(at),
                None => self.roots.push(at),
            }
        }
    }

    /// The rows the sidebar shows, top to bottom: only entries whose every parent
    /// folder is expanded, and the children of an expanded folder.
    pub fn rows(&self, expanded: &HashSet<VaultPath>) -> Vec<Row<'_>> {
        let mut rows = Vec::with_capacity(self.entries.len());
        let mut stack: Vec<(usize, usize)> = self.roots.iter().rev().map(|&at| (at, 0)).collect();
        while let Some((at, depth)) = stack.pop() {
            let Some(entry) = self.entries.get(at) else { continue };
            let is_expanded = entry.is_dir && expanded.contains(&entry.path);
            rows.push(Row {
                path: &entry.path,
                name: display_name(entry),
                depth,
                is_dir: entry.is_dir,
                expanded: is_expanded,
            });
            if is_expanded && let Some(children) = self.children.get(at) {
                stack.extend(children.iter().rev().map(|&child| (child, depth + 1)));
            }
        }
        rows
    }
}

fn display_name(entry: &Entry) -> &str {
    if !entry.is_dir && entry.path.kind() == FileKind::Note { entry.path.stem() } else { entry.path.file_name() }
}

#[cfg(test)]
thread_local! {
    pub(crate) static BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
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
