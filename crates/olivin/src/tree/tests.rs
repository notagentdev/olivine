use std::time::{Duration, Instant};

use super::*;
use crate::session::Session;

fn path(text: &str) -> VaultPath {
    VaultPath::new(text).unwrap()
}

fn entry(text: &str, is_dir: bool) -> Entry {
    Entry { path: path(text), is_dir }
}

fn expanded(paths: &[&str]) -> HashSet<VaultPath> {
    paths.iter().map(|text| path(text)).collect()
}

/// The rows as `depth name`, so a whole tree fits on one line per row.
fn rows(tree: &Tree<'_>, expanded: &HashSet<VaultPath>) -> Vec<(usize, String)> {
    tree.rows(expanded).into_iter().map(|row| (row.depth, row.name.to_string())).collect()
}

fn row(depth: usize, name: &str) -> (usize, String) {
    (depth, name.to_string())
}

fn by_name(entries: &[Entry]) -> Tree<'_> {
    Tree::new(entries, TreeSort::default(), &Default::default())
}

#[test]
fn rows_put_folders_first_and_sort_without_case() {
    let entries = vec![
        entry("b-tree", true),
        entry("b-tree/zeta.md", false),
        entry("b-tree/Alpha.md", false),
        entry("b-tree/beta", true),
        entry("b-tree/beta/inner.md", false),
        entry("a-note.md", false),
        entry("B-note.md", false),
        entry("image.png", false),
        entry("Board.canvas", false),
    ];
    let tree = by_name(&entries);

    assert_eq!(
        rows(&tree, &expanded(&[])),
        vec![row(0, "b-tree"), row(0, "a-note"), row(0, "B-note"), row(0, "Board.canvas"), row(0, "image.png")]
    );
    assert_eq!(
        rows(&tree, &expanded(&["b-tree"])),
        vec![
            row(0, "b-tree"),
            row(1, "beta"),
            row(1, "Alpha"),
            row(1, "zeta"),
            row(0, "a-note"),
            row(0, "B-note"),
            row(0, "Board.canvas"),
            row(0, "image.png"),
        ]
    );
    assert_eq!(
        rows(&tree, &expanded(&["b-tree", "b-tree/beta"])),
        vec![
            row(0, "b-tree"),
            row(1, "beta"),
            row(2, "inner"),
            row(1, "Alpha"),
            row(1, "zeta"),
            row(0, "a-note"),
            row(0, "B-note"),
            row(0, "Board.canvas"),
            row(0, "image.png"),
        ]
    );
}

#[test]
fn a_collapsed_folder_hides_everything_below_it() {
    let entries = vec![
        entry("one", true),
        entry("one/two", true),
        entry("one/two/three", true),
        entry("one/two/three/deep.md", false),
        entry("one/two/mid.md", false),
        entry("one/top.md", false),
    ];
    let tree = by_name(&entries);

    assert_eq!(rows(&tree, &expanded(&[])), vec![row(0, "one")]);
    assert_eq!(rows(&tree, &expanded(&["one/two", "one/two/three"])), vec![row(0, "one")]);
    assert_eq!(rows(&tree, &expanded(&["one"])), vec![row(0, "one"), row(1, "two"), row(1, "top")]);
    assert_eq!(
        rows(&tree, &expanded(&["one", "one/two", "one/two/three"])),
        vec![row(0, "one"), row(1, "two"), row(2, "three"), row(3, "deep"), row(2, "mid"), row(1, "top")]
    );
}

#[test]
fn a_row_carries_the_path_and_the_state_of_its_folder() {
    let entries = vec![entry("notes", true), entry("notes/note.md", false), entry("notes/board.canvas", false)];
    let tree = by_name(&entries);

    let rows = tree.rows(&expanded(&["notes"]));
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].path, &path("notes"));
    assert_eq!(rows[0].name, "notes");
    assert!(rows[0].is_dir && rows[0].expanded);
    assert_eq!(rows[1].name, "board.canvas");
    assert!(!rows[1].is_dir && !rows[1].expanded);
    assert_eq!(rows[2].name, "note");
}

#[test]
fn the_rows_of_a_real_vault_are_the_tree() {
    use std::fs;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for (relative, text) in [("notes/a.md", "a"), ("notes/deep/b.md", "b"), ("image.png", "png")] {
        let file = path(relative).to_fs(root);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    let (session, warnings) = Session::load(root).unwrap();
    assert!(warnings.is_empty());

    let tree = by_name(session.entries());
    assert_eq!(rows(&tree, &expanded(&[])), vec![row(0, "notes"), row(0, "image.png")]);
    assert_eq!(
        rows(&tree, &expanded(&["notes"])),
        vec![row(0, "notes"), row(1, "deep"), row(1, "a"), row(0, "image.png")]
    );
}

#[test]
fn five_thousand_entries_take_well_under_a_millisecond_per_call() {
    let mut entries = vec![entry("readme.md", false)];
    for folder in 0..100 {
        entries.push(entry(&format!("folder{folder:02}"), true));
        for note in 0..49 {
            entries.push(entry(&format!("folder{folder:02}/note{note:02}.md"), false));
        }
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    assert_eq!(entries.len(), 5001);

    let tree = by_name(&entries);
    let all: HashSet<VaultPath> = entries.iter().filter(|entry| entry.is_dir).map(|entry| entry.path.clone()).collect();

    const CALLS: u32 = 200;
    let start = Instant::now();
    for _ in 0..CALLS {
        assert_eq!(tree.rows(&all).len(), entries.len());
    }
    let per_call = start.elapsed() / CALLS;
    println!("tree rows of {} entries: {per_call:?} per call", entries.len());
    assert!(per_call < Duration::from_millis(1), "{per_call:?} per call is too slow");
}
