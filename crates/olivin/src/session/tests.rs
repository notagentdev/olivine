use std::fs;
use std::path::Path;

use olivin_index::GraphOptions;
use tempfile::{TempDir, tempdir};

use super::*;

fn path(text: &str) -> VaultPath {
    VaultPath::new(text).unwrap()
}

fn write(root: &Path, relative: &str, text: &str) {
    let file = path(relative).to_fs(root);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

fn loaded(root: &Path) -> Session {
    Session::load(root).unwrap().0
}

fn names(session: &Session) -> Vec<String> {
    session.entries().iter().map(|entry| entry.path.as_str().to_string()).collect()
}

fn backlinks(session: &Session, of: &str) -> Vec<String> {
    session.index().backlinks(&path(of)).into_iter().map(VaultPath::as_str).map(str::to_string).collect()
}

fn node_ids(session: &Session) -> Vec<String> {
    session.graph(&GraphOptions::default()).nodes.into_iter().map(|node| node.id).collect()
}

/// The edges of the graph as pairs of node ids, so tests read like the vault.
fn edges(session: &Session) -> Vec<(String, String)> {
    let graph = session.graph(&GraphOptions::default());
    let mut edges: Vec<(String, String)> = graph
        .edges
        .iter()
        .map(|edge| {
            let source = graph.nodes[edge.source as usize].id.clone();
            let target = graph.nodes[edge.target as usize].id.clone();
            if source < target { (source, target) } else { (target, source) }
        })
        .collect();
    edges.sort();
    edges
}

fn edge(from: &str, to: &str) -> (String, String) {
    if from < to { (from.to_string(), to.to_string()) } else { (to.to_string(), from.to_string()) }
}

/// A vault with nested folders, links, an attachment, a canvas, a dot folder and
/// a note that is not valid UTF-8.
fn sample_vault() -> TempDir {
    let dir = tempdir().unwrap();
    let root = dir.path();
    write(root, "notes/a.md", "# Alpha\n\nSee [[notes/b]] and #tag.\n");
    write(root, "notes/b.md", "Back to [[a]].\n");
    write(root, "notes/deep/c.md", "Nested.\n");
    write(root, "img/picture.png", "not really a png");
    write(root, "board.canvas", "");
    write(root, ".obsidian/config.json", "{}");
    fs::write(root.join("notes/broken.md"), [0xff, 0xfe, 0x00, 0x41]).unwrap();
    dir
}

#[test]
fn load_reads_a_whole_vault() {
    let dir = sample_vault();
    let (session, warnings) = Session::load(dir.path()).unwrap();

    assert_eq!(
        names(&session),
        vec![
            "board.canvas",
            "img",
            "img/picture.png",
            "notes",
            "notes/a.md",
            "notes/b.md",
            "notes/broken.md",
            "notes/deep",
            "notes/deep/c.md",
        ]
    );
    assert!(session.entries().iter().find(|entry| entry.path.as_str() == "notes").unwrap().is_dir);

    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("notes/broken.md"), "{warnings:?}");

    assert_eq!(backlinks(&session, "notes/b.md"), vec!["notes/a.md"]);
    assert_eq!(backlinks(&session, "notes/a.md"), vec!["notes/b.md"]);
    assert!(backlinks(&session, "notes/broken.md").is_empty());
    assert_eq!(session.index().outgoing(&path("notes/a.md")), vec![&path("notes/b.md")]);

    assert_eq!(
        node_ids(&session),
        vec!["board.canvas", "notes/a.md", "notes/b.md", "notes/broken.md", "notes/deep/c.md"]
    );
    assert_eq!(edges(&session), vec![edge("notes/a.md", "notes/b.md")]);

    assert_eq!(session.vault().name(), dir.path().file_name().unwrap().to_string_lossy());
    assert_eq!(session.read_note(&path("notes/b.md")).unwrap(), "Back to [[a]].\n");
}

#[test]
fn load_skips_a_note_that_is_not_utf8_and_keeps_the_rest() {
    let dir = tempdir().unwrap();
    write(dir.path(), "good.md", "fine\n");
    fs::write(dir.path().join("bad.md"), [0x80, 0x81]).unwrap();

    let (session, warnings) = Session::load(dir.path()).unwrap();
    assert_eq!(names(&session), vec!["bad.md", "good.md"]);
    assert_eq!(warnings.len(), 1);
    assert_eq!(node_ids(&session), vec!["bad.md", "good.md"]);
    assert!(backlinks(&session, "bad.md").is_empty());
}

#[test]
fn load_of_a_missing_folder_is_an_error() {
    let dir = tempdir().unwrap();
    match Session::load(dir.path().join("nowhere")) {
        Err(error) => {
            assert!(error.to_string().contains("not a directory"), "{error}");
            assert!(std::error::Error::source(&error).is_some());
        }
        Ok(_) => panic!("a missing folder is not a vault"),
    }
}

#[test]
fn save_note_updates_the_graph_once() {
    let dir = tempdir().unwrap();
    write(dir.path(), "a.md", "Nothing yet.\n");
    write(dir.path(), "b.md", "The target.\n");
    let mut session = loaded(dir.path());
    assert!(edges(&session).is_empty());

    let change = session.save_note(&path("a.md"), "Now to [[b]].\n").unwrap();
    assert!(!change.entries);
    assert!(change.graph);
    assert_eq!(change.paths, vec![path("a.md")]);
    assert_eq!(session.read_note(&path("a.md")).unwrap(), "Now to [[b]].\n");
    assert_eq!(edges(&session), vec![edge("a.md", "b.md")]);

    let change = session.save_note(&path("a.md"), "Now to [[b]].\n").unwrap();
    assert!(change.is_empty(), "{change:?}");

    let change = session.save_note(&path("a.md"), "No links any more.\n").unwrap();
    assert!(change.graph);
    assert!(edges(&session).is_empty());
}

#[test]
fn save_note_creates_a_new_note() {
    let dir = tempdir().unwrap();
    let mut session = loaded(dir.path());

    let change = session.save_note(&path("notes/new.md"), "# New\n").unwrap();
    assert!(change.entries && change.graph);
    assert_eq!(names(&session), vec!["notes", "notes/new.md"]);
    assert_eq!(node_ids(&session), vec!["notes/new.md"]);
}

#[test]
fn save_file_keeps_a_canvas_without_parsing_it() {
    let dir = tempdir().unwrap();
    let mut session = loaded(dir.path());

    let change = session.save_file(&path("board.canvas"), r#"{"nodes":[],"edges":[]}"#).unwrap();
    assert!(change.entries && change.graph);
    assert_eq!(names(&session), vec!["board.canvas"]);
    assert_eq!(node_ids(&session), vec!["board.canvas"]);
    assert_eq!(session.read_note(&path("board.canvas")).unwrap(), r#"{"nodes":[],"edges":[]}"#);

    let change = session.save_file(&path("board.canvas"), r#"{"nodes":[],"edges":[]}"#).unwrap();
    assert!(change.is_empty(), "{change:?}");
}

#[test]
fn create_note_and_canvas_take_free_names() {
    let dir = tempdir().unwrap();
    write(dir.path(), "a.md", "a\n");
    let mut session = loaded(dir.path());

    assert_eq!(session.create_note(None, "a").unwrap().as_str(), "a 1.md");
    assert_eq!(session.create_note(None, "a").unwrap().as_str(), "a 2.md");
    assert_eq!(session.create_canvas(None, "b").unwrap().as_str(), "b.canvas");
    assert_eq!(session.create_canvas(None, "b").unwrap().as_str(), "b 1.canvas");
    assert_eq!(session.create_canvas(None, "b").unwrap().as_str(), "b 2.canvas");
    assert_eq!(session.create_canvas(Some(&path("notes/deep")), "b").unwrap().as_str(), "notes/deep/b.canvas");

    assert_eq!(
        names(&session),
        vec![
            "a 1.md",
            "a 2.md",
            "a.md",
            "b 1.canvas",
            "b 2.canvas",
            "b.canvas",
            "notes",
            "notes/deep",
            "notes/deep/b.canvas"
        ]
    );
    assert_eq!(
        node_ids(&session),
        vec!["a 1.md", "a 2.md", "a.md", "b 1.canvas", "b 2.canvas", "b.canvas", "notes/deep/b.canvas"]
    );

    assert!(matches!(
        session.create_canvas(None, "a/b"),
        Err(SessionError::Vault(VaultError::InvalidName(name))) if name == "a/b"
    ));
    assert!(fs::read_dir(dir.path().join("notes/deep")).unwrap().count() == 1);
}

#[test]
fn apply_follows_files_created_modified_and_deleted() {
    let dir = tempdir().unwrap();
    write(dir.path(), "a.md", "[[b]]\n");
    write(dir.path(), "b.md", "b\n");
    let mut session = loaded(dir.path());

    // A new file in a new folder: the folders join the entries too.
    write(dir.path(), "new/deep/c.md", "[[a]]\n");
    let change = session.apply(&VaultEvent::Changed(path("new/deep/c.md"))).unwrap();
    assert!(change.entries && change.graph);
    assert_eq!(change.paths, vec![path("new/deep/c.md")]);
    assert_eq!(names(&session), vec!["a.md", "b.md", "new", "new/deep", "new/deep/c.md"]);
    assert_eq!(backlinks(&session, "a.md"), vec!["new/deep/c.md"]);
    assert_eq!(edges(&session), vec![edge("a.md", "b.md"), edge("new/deep/c.md", "a.md")]);

    // A changed note is re-read.
    write(dir.path(), "b.md", "[[new/deep/c]]\n");
    let change = session.apply(&VaultEvent::Changed(path("b.md"))).unwrap();
    assert!(!change.entries);
    assert!(change.graph);
    assert_eq!(
        edges(&session),
        vec![edge("a.md", "b.md"), edge("a.md", "new/deep/c.md"), edge("b.md", "new/deep/c.md")]
    );

    // An event for a note nobody touched changes nothing.
    let change = session.apply(&VaultEvent::Changed(path("a.md"))).unwrap();
    assert!(change.is_empty(), "{change:?}");

    // Removing a folder takes everything below it with it.
    fs::remove_dir_all(dir.path().join("new")).unwrap();
    let change = session.apply(&VaultEvent::Removed(path("new"))).unwrap();
    assert!(change.entries && change.graph);
    assert_eq!(change.paths, vec![path("new"), path("new/deep"), path("new/deep/c.md")]);
    assert_eq!(names(&session), vec!["a.md", "b.md"]);
    assert!(backlinks(&session, "a.md").is_empty());
    // `b.md` still links to the note that went away, so that link is unresolved.
    assert_eq!(edges(&session), vec![edge("?new/deep/c", "b.md"), edge("a.md", "b.md")]);

    // A removed file leaves the entries and the index.
    fs::remove_file(dir.path().join("b.md")).unwrap();
    let change = session.apply(&VaultEvent::Removed(path("b.md"))).unwrap();
    assert!(change.entries && change.graph);
    assert_eq!(names(&session), vec!["a.md"]);
}

#[test]
fn apply_takes_a_rename_as_a_remove_and_a_change() {
    let dir = tempdir().unwrap();
    write(dir.path(), "a.md", "[[b]]\n");
    write(dir.path(), "b.md", "b\n");
    let mut session = loaded(dir.path());

    fs::rename(dir.path().join("b.md"), dir.path().join("c.md")).unwrap();
    let removed = session.apply(&VaultEvent::Removed(path("b.md"))).unwrap();
    let changed = session.apply(&VaultEvent::Changed(path("c.md"))).unwrap();
    assert!(removed.entries && removed.graph);
    assert!(changed.entries && changed.graph);
    assert_eq!(names(&session), vec!["a.md", "c.md"]);
    // The link in `a.md` was written for `b`, so it is unresolved again.
    assert!(session.graph(&GraphOptions::default()).nodes.iter().any(|node| node.id == "?b"));
}

#[test]
fn rescan_brings_everything_in_line() {
    let dir = tempdir().unwrap();
    write(dir.path(), "a.md", "[[b]]\n");
    write(dir.path(), "b.md", "b\n");
    write(dir.path(), "gone.md", "will go\n");
    let mut session = loaded(dir.path());

    // Changes nobody reported to the session.
    write(dir.path(), "a.md", "[[c]]\n");
    write(dir.path(), "c.md", "new\n");
    write(dir.path(), "folder/deep/d.md", "deeper\n");
    fs::remove_file(dir.path().join("gone.md")).unwrap();
    assert_eq!(session.index().backlinks(&path("b.md")).len(), 1);

    let change = session.apply(&VaultEvent::Rescan).unwrap();
    assert!(change.entries && change.graph);
    assert_eq!(names(&session), vec!["a.md", "b.md", "c.md", "folder", "folder/deep", "folder/deep/d.md"]);
    assert!(backlinks(&session, "b.md").is_empty());
    assert_eq!(backlinks(&session, "c.md"), vec!["a.md"]);
    assert_eq!(node_ids(&session), vec!["a.md", "b.md", "c.md", "folder/deep/d.md"]);

    // A rescan of a vault that did not change reports nothing.
    assert!(session.apply(&VaultEvent::Rescan).unwrap().is_empty());
}

#[test]
fn a_session_agrees_with_a_fresh_load() {
    let dir = tempdir().unwrap();
    write(dir.path(), "a.md", "[[b]]\n");
    write(dir.path(), "b.md", "b\n");
    let mut session = loaded(dir.path());

    session.save_note(&path("b.md"), "b with [[a]]\n").unwrap();
    session.create_note(None, "c").unwrap();
    session.create_canvas(Some(&path("boards")), "board").unwrap();
    session.save_file(&path("a.canvas"), "").unwrap();
    write(dir.path(), "a.md", "[[b]] and [[c]]\n");
    session.apply(&VaultEvent::Changed(path("a.md"))).unwrap();
    write(dir.path(), "notes/deep/d.md", "[[a]]\n");
    session.apply(&VaultEvent::Changed(path("notes/deep/d.md"))).unwrap();
    fs::remove_file(dir.path().join("c.md")).unwrap();
    session.apply(&VaultEvent::Removed(path("c.md"))).unwrap();
    session.apply(&VaultEvent::Rescan).unwrap();

    let fresh = loaded(dir.path());
    assert_eq!(names(&session), names(&fresh));
    assert_eq!(session.graph(&GraphOptions::default()), fresh.graph(&GraphOptions::default()));
    assert_eq!(backlinks(&session, "a.md"), backlinks(&fresh, "a.md"));
}

#[test]
fn a_session_can_be_moved_to_another_thread() {
    fn assert_send<T: Send>() {}
    assert_send::<Session>();
    assert_send::<Change>();
    assert_send::<SessionError>();

    let dir = tempdir().unwrap();
    write(dir.path(), "a.md", "[[b]]\n");
    let session = loaded(dir.path());
    let ids = std::thread::spawn(move || node_ids(&session)).join().unwrap();
    assert_eq!(ids, vec!["?b", "a.md"]);
}
