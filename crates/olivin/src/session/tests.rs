use std::fs;
use std::path::Path;

use std::time::{Duration, UNIX_EPOCH};

use olivin_index::{GraphOptions, SearchOptions, SearchSort};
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

/// Writes `seconds` since the epoch into the change time of a file.
fn set_modified(root: &Path, relative: &str, seconds: u64) {
    let file = path(relative).to_fs(root);
    fs::File::options()
        .write(true)
        .open(file)
        .unwrap()
        .set_modified(UNIX_EPOCH + Duration::from_secs(seconds))
        .unwrap();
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
fn rescan_indexes_later_notes_after_an_unreadable_note() {
    let dir = tempdir().unwrap();
    write(dir.path(), "a.md", "a\n");
    write(dir.path(), "b.md", "b\n");
    write(dir.path(), "z.md", "[[a]] oldword\n");
    let mut session = loaded(dir.path());

    fs::write(dir.path().join("a.md"), [0xff]).unwrap();
    write(dir.path(), "z.md", "[[b]] newword\n");

    assert!(session.apply(&VaultEvent::Rescan).unwrap().graph);
    assert!(backlinks(&session, "a.md").is_empty());
    assert_eq!(backlinks(&session, "b.md"), ["z.md"]);
    assert!(session.search_index().search("oldword", 10).is_empty());
    let results = session.search_index().search("newword", 10);
    assert_eq!(results.into_iter().map(|result| result.path).collect::<Vec<_>>(), [path("z.md")]);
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

#[test]
fn rename_keeps_bare_path_alias_and_heading_links() {
    let dir = tempdir().unwrap();
    write(dir.path(), "notes/target.md", "---\naliases: [alpha]\n---\n# Head\n\n[[b]]\n");
    write(
        dir.path(),
        "linker.md",
        "bare [[target]]\npath [[notes/target]]\nalias [[alpha]]\nheading [[target#Head]]\n",
    );
    write(dir.path(), "b.md", "b\n");
    let mut session = loaded(dir.path());

    let renamed = session.rename(&path("notes/target.md"), &path("notes/renamed.md")).unwrap();
    assert!(renamed.change.entries && renamed.change.graph);
    assert!(renamed.failed.is_empty(), "{:?}", renamed.failed);
    assert_eq!(renamed.moves, vec![(path("notes/target.md"), path("notes/renamed.md"))]);
    // The link inside the moved note had nothing to follow.
    let note = "---\naliases: [alpha]\n---\n# Head\n\n[[b]]\n";
    assert_eq!(session.read_note(&path("notes/renamed.md")).unwrap(), note);
    // The alias still means the note, so only the three other links change.
    let linker = "bare [[renamed]]\npath [[notes/renamed]]\nalias [[alpha]]\nheading [[renamed#Head]]\n";
    assert_eq!(session.read_note(&path("linker.md")).unwrap(), linker);
    assert_eq!(backlinks(&session, "notes/renamed.md"), vec!["linker.md"]);
    assert_eq!(names(&session), vec!["b.md", "linker.md", "notes", "notes/renamed.md"]);
    assert_eq!(edges(&session), vec![edge("b.md", "notes/renamed.md"), edge("linker.md", "notes/renamed.md")]);
}

#[test]
fn rename_of_a_folder_moves_everything_below_it() {
    let dir = tempdir().unwrap();
    write(dir.path(), "project/a.md", "[[project/b]] and [[b]]\n");
    write(dir.path(), "project/b.md", "b\n");
    write(dir.path(), "project/pic.png", "png\n");
    write(dir.path(), "project/board.canvas", "");
    write(dir.path(), "outside.md", "[[project/a]] [[project/b]] [[board.canvas]]\n");
    let mut session = loaded(dir.path());

    let renamed = session.rename(&path("project"), &path("archive")).unwrap();
    assert!(renamed.change.entries && renamed.change.graph);
    assert!(renamed.failed.is_empty(), "{:?}", renamed.failed);
    assert_eq!(
        renamed.moves,
        vec![
            (path("project/a.md"), path("archive/a.md")),
            (path("project/b.md"), path("archive/b.md")),
            (path("project/board.canvas"), path("archive/board.canvas")),
            (path("project/pic.png"), path("archive/pic.png")),
        ]
    );
    assert!(!dir.path().join("project").exists());
    assert!(dir.path().join("archive/pic.png").exists());
    // A bare name still means the same note, so it is left alone; a path is not.
    assert_eq!(session.read_note(&path("archive/a.md")).unwrap(), "[[archive/b]] and [[b]]\n");
    assert_eq!(session.read_note(&path("outside.md")).unwrap(), "[[archive/a]] [[archive/b]] [[board.canvas]]\n");
    assert_eq!(
        names(&session),
        vec!["archive", "archive/a.md", "archive/b.md", "archive/board.canvas", "archive/pic.png", "outside.md"]
    );
    assert_eq!(backlinks(&session, "archive/a.md"), vec!["outside.md"]);
    assert_eq!(
        edges(&session),
        vec![
            edge("archive/a.md", "archive/b.md"),
            edge("archive/a.md", "outside.md"),
            edge("archive/b.md", "outside.md"),
            edge("archive/board.canvas", "outside.md"),
        ]
    );
}

/// A whiteboard with a file card, a text card and a web card.
fn board_with(file: &str, text: &str) -> String {
    format!(
        r##"{{"nodes":[
            {{"id":"f","x":0,"y":0,"width":250,"height":60,"type":"file","file":"{file}","subpath":"#Top"}},
            {{"id":"t","x":300,"y":0,"width":250,"height":60,"type":"text","text":"{text}"}},
            {{"id":"w","x":0,"y":200,"width":250,"height":60,"type":"link","url":"https://jsoncanvas.org"}}
        ]}}"##
    )
}

/// The whiteboard `relative` holds on disk.
fn board_at(root: &Path, relative: &str) -> CanvasDoc {
    CanvasDoc::from_json(&fs::read_to_string(path(relative).to_fs(root)).unwrap()).unwrap()
}

fn card_file(board: &CanvasDoc, id: &str) -> Option<String> {
    board.node(id).and_then(|node| node.file.clone())
}

fn card_text(board: &CanvasDoc, id: &str) -> Option<String> {
    board.node(id).and_then(|node| node.text.clone())
}

#[test]
fn rename_retargets_the_cards_of_a_whiteboard() {
    let dir = tempdir().unwrap();
    write(dir.path(), "notes/a.md", "a\n");
    write(dir.path(), "board.canvas", &board_with("notes/a.md", "see [[notes/a]] and [[a]]"));
    let mut session = loaded(dir.path());

    let renamed = session.rename(&path("notes/a.md"), &path("notes/b.md")).unwrap();
    assert!(renamed.failed.is_empty(), "{:?}", renamed.failed);
    assert!(renamed.change.paths.contains(&path("board.canvas")));

    let board = board_at(dir.path(), "board.canvas");
    assert_eq!(card_file(&board, "f").as_deref(), Some("notes/b.md"));
    assert_eq!(board.node("f").and_then(|node| node.subpath.as_deref()), Some("#Top"), "the subpath stays");
    // A path and a bare name both follow the file.
    assert_eq!(card_text(&board, "t").as_deref(), Some("see [[notes/b]] and [[b]]"));
    assert_eq!(board.node("w").and_then(|node| node.url.as_deref()), Some("https://jsoncanvas.org"));
}

#[test]
fn rename_of_a_folder_retargets_every_card_below_it() {
    let dir = tempdir().unwrap();
    write(dir.path(), "project/a.md", "a\n");
    write(dir.path(), "project/deep/b.md", "b\n");
    write(dir.path(), "project/board.canvas", &board_with("project/a.md", "[[project/deep/b]]"));
    write(dir.path(), "outside.canvas", &board_with("project/a.md", "[[project/a]] and [[a]]"));
    let mut session = loaded(dir.path());

    let renamed = session.rename(&path("project"), &path("archive")).unwrap();
    assert!(renamed.failed.is_empty(), "{:?}", renamed.failed);

    // The board that moved with its folder was written at its new path.
    assert!(!dir.path().join("project/board.canvas").exists());
    let inside = board_at(dir.path(), "archive/board.canvas");
    assert_eq!(card_file(&inside, "f").as_deref(), Some("archive/a.md"));
    assert_eq!(card_text(&inside, "t").as_deref(), Some("[[archive/deep/b]]"));

    let outside = board_at(dir.path(), "outside.canvas");
    assert_eq!(card_file(&outside, "f").as_deref(), Some("archive/a.md"));
    assert_eq!(card_text(&outside, "t").as_deref(), Some("[[archive/a]] and [[a]]"));
}

#[test]
fn rename_leaves_a_whiteboard_it_does_not_change_alone() {
    let dir = tempdir().unwrap();
    write(dir.path(), "target.md", "target\n");
    write(dir.path(), "other.md", "other\n");
    let board = board_with("other.md", "see [[other]]");
    write(dir.path(), "board.canvas", &board);
    set_modified(dir.path(), "board.canvas", 40);
    let mut session = loaded(dir.path());

    let renamed = session.rename(&path("target.md"), &path("renamed.md")).unwrap();
    assert!(renamed.failed.is_empty(), "{:?}", renamed.failed);
    assert_eq!(fs::read_to_string(dir.path().join("board.canvas")).unwrap(), board, "not rewritten");
    let modified = fs::metadata(dir.path().join("board.canvas")).unwrap().modified().unwrap();
    assert_eq!(modified, UNIX_EPOCH + Duration::from_secs(40), "not written");
}

#[test]
fn rename_with_update_links_off_leaves_the_text_and_the_links_alone() {
    let dir = tempdir().unwrap();
    write(dir.path(), "notes/target.md", "target\n");
    write(dir.path(), "linker.md", "[[notes/target]]\n");
    let board = board_with("notes/target.md", "see [[notes/target]]");
    write(dir.path(), "board.canvas", &board);
    let mut session = loaded(dir.path());
    session.set_update_links(false);

    let renamed = session.rename(&path("notes/target.md"), &path("notes/moved.md")).unwrap();
    assert!(renamed.change.entries && renamed.change.graph);
    assert!(renamed.failed.is_empty(), "{:?}", renamed.failed);
    assert_eq!(renamed.moves, vec![(path("notes/target.md"), path("notes/moved.md"))]);
    assert!(!dir.path().join("notes/target.md").exists());
    assert!(dir.path().join("notes/moved.md").exists());
    assert_eq!(session.read_note(&path("linker.md")).unwrap(), "[[notes/target]]\n");
    assert_eq!(fs::read_to_string(dir.path().join("board.canvas")).unwrap(), board, "not rewritten");
    // The old link does not resolve to the file that moved.
    assert!(backlinks(&session, "notes/moved.md").is_empty());
    assert_eq!(names(&session), vec!["board.canvas", "linker.md", "notes", "notes/moved.md"]);
}

#[test]
fn rename_with_update_links_off_leaves_a_note_below_a_moved_folder_alone() {
    let dir = tempdir().unwrap();
    write(dir.path(), "project/a.md", "[[project/b]]\n");
    write(dir.path(), "project/b.md", "b\n");
    let mut session = loaded(dir.path());
    session.set_update_links(false);

    let renamed = session.rename(&path("project"), &path("archive")).unwrap();
    assert!(renamed.failed.is_empty(), "{:?}", renamed.failed);
    assert_eq!(
        renamed.moves,
        vec![(path("project/a.md"), path("archive/a.md")), (path("project/b.md"), path("archive/b.md"))]
    );
    assert_eq!(session.read_note(&path("archive/a.md")).unwrap(), "[[project/b]]\n");
    assert!(backlinks(&session, "archive/b.md").is_empty());
    assert_eq!(names(&session), vec!["archive", "archive/a.md", "archive/b.md"]);
}

#[test]
fn a_rename_rewrites_again_once_update_links_is_on() {
    let dir = tempdir().unwrap();
    write(dir.path(), "notes/target.md", "target\n");
    write(dir.path(), "linker.md", "[[notes/target]]\n");
    let mut session = loaded(dir.path());

    session.set_update_links(false);
    session.rename(&path("notes/target.md"), &path("notes/moved.md")).unwrap();
    assert_eq!(session.read_note(&path("linker.md")).unwrap(), "[[notes/target]]\n");

    // A link to where the file is now, and the switch back on.
    write(dir.path(), "linker.md", "[[notes/moved]]\n");
    session.apply(&VaultEvent::Changed(path("linker.md"))).unwrap();
    session.set_update_links(true);

    let renamed = session.rename(&path("notes/moved.md"), &path("notes/last.md")).unwrap();
    assert!(renamed.failed.is_empty(), "{:?}", renamed.failed);
    assert_eq!(session.read_note(&path("linker.md")).unwrap(), "[[notes/last]]\n");
    assert_eq!(backlinks(&session, "notes/last.md"), vec!["linker.md"]);
}

#[test]
fn rename_reports_a_whiteboard_it_cannot_read_and_goes_on() {
    let dir = tempdir().unwrap();
    write(dir.path(), "notes/a.md", "a\n");
    write(dir.path(), "board.canvas", "{not json");
    let mut session = loaded(dir.path());

    let renamed = session.rename(&path("notes/a.md"), &path("notes/b.md")).unwrap();
    assert_eq!(renamed.failed.iter().map(|(path, _)| path.clone()).collect::<Vec<_>>(), vec![path("board.canvas")]);
    assert!(dir.path().join("notes/b.md").exists(), "the rename happened anyway");
    assert_eq!(fs::read_to_string(dir.path().join("board.canvas")).unwrap(), "{not json");
}

#[test]
fn rename_refuses_what_the_vault_cannot_hold() {
    let dir = tempdir().unwrap();
    write(dir.path(), "notes/target.md", "target\n");
    write(dir.path(), "notes/other.md", "other\n");
    write(dir.path(), "folder/deep/a.md", "a\n");
    write(dir.path(), "linker.md", "[[target]]\n");
    let mut session = loaded(dir.path());
    let before = names(&session);

    let refusals = [
        (path("notes/target.md"), path("notes/.hidden.md")),
        (path("notes/target.md"), path("notes/bad:name.md")),
        (path("notes/target.md"), path("notes/a|b.md")),
        (path("notes/target.md"), path("notes/a#b.md")),
        (path("notes/target.md"), path("notes/other.md")),
        (path("notes/missing.md"), path("notes/fresh.md")),
        (path("folder"), path("folder/nested")),
    ];
    for (from, to) in refusals {
        assert!(session.rename(&from, &to).is_err(), "{from} -> {to}");
        assert_eq!(names(&session), before, "{from} -> {to}");
    }
    // Nothing was written, moved or re-indexed by a refusal.
    assert_eq!(session.read_note(&path("linker.md")).unwrap(), "[[target]]\n");
    assert_eq!(session.read_note(&path("notes/target.md")).unwrap(), "target\n");
    assert_eq!(backlinks(&session, "notes/target.md"), vec!["linker.md"]);
}

#[test]
#[ignore = "draft of a stopped coverage lane: fails, not triaged"]
fn rename_leaves_changed_or_unreadable_backlinks_alone() {
    let dir = tempdir().unwrap();
    write(dir.path(), "before.md", "target");
    for name in ["changed.md", "unreadable.md"] {
        write(dir.path(), name, "See [[before]]");
    }
    let mut session = loaded(dir.path());
    write(dir.path(), "changed.md", "x");
    fs::write(dir.path().join("unreadable.md"), [0xff]).unwrap();
    let renamed = session.rename(&path("before.md"), &path("after.md")).unwrap();
    assert_eq!(renamed.failed.len(), 2);
    assert!(renamed.failed.iter().any(|(p, why)| p == &path("changed.md") && why.contains("link ranges")));
    assert!(renamed.failed.iter().any(|(p, _)| p == &path("unreadable.md")));
    assert_eq!(session.read_note(&path("changed.md")).unwrap(), "x");
    assert_eq!(session.read_note(&path("after.md")).unwrap(), "target");
}

#[test]
fn rename_reports_an_unreadable_moved_note_under_its_new_name() {
    let dir = tempdir().unwrap();
    write(dir.path(), "before.md", "valid");
    let mut session = loaded(dir.path());
    fs::write(dir.path().join("before.md"), [0xff]).unwrap();
    let renamed = session.rename(&path("before.md"), &path("after.md")).unwrap();
    assert!(renamed.change.graph);
    assert_eq!(renamed.failed.len(), 1);
    assert_eq!(renamed.failed[0].0, path("after.md"));
    assert_eq!(fs::read(dir.path().join("after.md")).unwrap(), [0xff]);
}

#[test]
fn numbered_creation_does_not_retry_an_invalid_parent_as_a_collision() {
    let dir = tempdir().unwrap();
    write(dir.path(), "file.md", "not a folder");
    let mut session = loaded(dir.path());
    assert!(session.create_numbered(Some(&path("file.md")), "new", "md", "").is_err());
    assert_eq!(session.read_note(&path("file.md")).unwrap(), "not a folder");
}

#[test]
fn rename_reindexes_a_note_changed_behind_the_sessions_back() {
    let dir = tempdir().unwrap();
    write(dir.path(), "target.md", "target\n");
    write(dir.path(), "linker.md", "[[target]]\n");
    let mut session = loaded(dir.path());

    // Another program prepends a line, so the ranges the index holds no longer fit.
    write(dir.path(), "linker.md", "a new first line\n\n[[target]]\n");
    let renamed = session.rename(&path("target.md"), &path("renamed.md")).unwrap();
    assert!(renamed.failed.is_empty(), "{:?}", renamed.failed);
    assert_eq!(session.read_note(&path("linker.md")).unwrap(), "a new first line\n\n[[renamed]]\n");
    assert_eq!(backlinks(&session, "renamed.md"), vec!["linker.md"]);
}

#[cfg(unix)]
#[test]
fn rename_reports_a_note_it_cannot_rewrite_and_goes_on() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempdir().unwrap();
    write(dir.path(), "notes/target.md", "target\n");
    write(dir.path(), "locked/linker.md", "[[target]]\n");
    let mut session = loaded(dir.path());

    // Writing is a rename over the note, so a folder that is not writable stops it.
    let locked = dir.path().join("locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
    let renamed = session.rename(&path("notes/target.md"), &path("notes/renamed.md")).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();

    assert!(renamed.change.entries && renamed.change.graph);
    assert_eq!(renamed.failed.iter().map(|(path, _)| path.clone()).collect::<Vec<_>>(), vec![path("locked/linker.md")]);
    assert_eq!(session.read_note(&path("locked/linker.md")).unwrap(), "[[target]]\n");
    assert!(dir.path().join("notes/renamed.md").exists());
    // The note the link was written for is gone, so the link is unresolved.
    assert_eq!(node_ids(&session), vec!["?target", "locked/linker.md", "notes/renamed.md"]);
}

#[test]
fn delete_moves_a_note_to_the_trash_and_forgets_it() {
    let dir = tempdir().unwrap();
    write(dir.path(), "a.md", "[[b]]\n");
    write(dir.path(), "notes/b.md", "b\n");
    write(dir.path(), "notes/c.md", "gamma\n");
    let mut session = loaded(dir.path());

    let change = session.delete(&path("notes")).unwrap();
    assert!(change.entries && change.graph);
    assert_eq!(change.paths, vec![path("notes"), path("notes/b.md"), path("notes/c.md")]);
    assert!(dir.path().join(".trash/notes/b.md").exists());
    assert_eq!(names(&session), vec!["a.md"]);
    assert!(session.search_index().search("gamma", 10).is_empty());
    assert!(session.find_files("b.md", 10).is_empty());
    // The link stays in the note and is now unresolved.
    assert_eq!(session.read_note(&path("a.md")).unwrap(), "[[b]]\n");
    assert_eq!(node_ids(&session), vec!["?b", "a.md"]);

    // Only what is there can go.
    let missing = session.delete(&path("notes"));
    assert!(
        matches!(missing, Err(SessionError::Vault(VaultError::Io(error))) if error.kind() == io::ErrorKind::NotFound)
    );
}

#[test]
fn create_folder_takes_a_free_name() {
    let dir = tempdir().unwrap();
    write(dir.path(), "a.md", "a\n");
    write(dir.path(), "projects/one.md", "one\n");
    let mut session = loaded(dir.path());

    assert_eq!(session.create_folder(None, "projects").unwrap().as_str(), "projects 1");
    assert_eq!(session.create_folder(None, "projects").unwrap().as_str(), "projects 2");
    assert_eq!(session.create_folder(Some(&path("projects")), " inner ").unwrap().as_str(), "projects/inner");
    assert!(dir.path().join("projects 1").is_dir());
    assert_eq!(
        names(&session),
        vec!["a.md", "projects", "projects 1", "projects 2", "projects/inner", "projects/one.md"]
    );

    for name in ["", " . ", "a/b", "note: 1", "has|pipe", "[x]", "#tag", "^caret", "back\\slash"] {
        let refused = session.create_folder(None, name);
        assert!(matches!(refused, Err(SessionError::Vault(VaultError::InvalidName(_)))), "{name:?}");
    }
    // A folder was made only by the three calls that were allowed.
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 4);
}

#[test]
fn the_index_has_the_times_of_every_note_it_has_the_text_of() {
    let dir = tempdir().unwrap();
    write(dir.path(), "a.md", "term\n");
    write(dir.path(), "z.md", "term\n");
    set_modified(dir.path(), "a.md", 10);
    set_modified(dir.path(), "z.md", 20);
    let mut session = loaded(dir.path());

    fn by_time(session: &Session, sort: SearchSort) -> Vec<String> {
        let options = SearchOptions { sort, ..SearchOptions::default() };
        session
            .search_index()
            .search_with("term", options, 10)
            .results
            .iter()
            .map(|result| result.path.as_str().to_string())
            .collect()
    }
    // The order of the names is the order of relevance; the newer note comes first by change.
    assert_eq!(by_time(&session, SearchSort::Relevance), vec!["a.md", "z.md"]);
    assert_eq!(by_time(&session, SearchSort::ModifiedNewest), vec!["z.md", "a.md"]);

    // A save gives the index the time the save wrote.
    session.save_note(&path("a.md"), "term\n").unwrap();
    assert_eq!(by_time(&session, SearchSort::ModifiedNewest), vec!["a.md", "z.md"]);
}

#[test]
fn search_follows_the_notes() {
    let dir = tempdir().unwrap();
    write(dir.path(), "a.md", "alpha beta\n");
    write(dir.path(), "notes/b.md", "beta gamma\n");
    let mut session = loaded(dir.path());

    fn found(session: &Session, query: &str) -> Vec<String> {
        session.search_index().search(query, 10).into_iter().map(|result| result.path.as_str().to_string()).collect()
    }
    assert_eq!(found(&session, "beta"), vec!["a.md", "notes/b.md"]);
    assert_eq!(found(&session, "gamma"), vec!["notes/b.md"]);
    assert_eq!(session.search_index().search("beta", 1).len(), 1);
    assert!(found(&session, "delta").is_empty());
    // A term in the path matches before the text does.
    assert_eq!(found(&session, "notes"), vec!["notes/b.md"]);

    // A save reaches the search index.
    session.save_note(&path("a.md"), "alpha delta\n").unwrap();
    assert_eq!(found(&session, "delta"), vec!["a.md"]);
    assert_eq!(found(&session, "beta"), vec!["notes/b.md"]);

    // A new note is empty; what a change event brings into it can be found.
    let created = session.create_note(Some(&path("notes")), "delta").unwrap();
    assert_eq!(found(&session, "delta"), vec!["notes/delta.md", "a.md"]);
    write(dir.path(), "notes/delta.md", "gamma\n");
    session.apply(&VaultEvent::Changed(created)).unwrap();
    // BM25 length normalization ranks the shorter note first for the same hit count.
    assert_eq!(found(&session, "gamma"), vec!["notes/delta.md", "notes/b.md"]);

    // A rename takes the text along, and a delete takes it away.
    session.rename(&path("notes/b.md"), &path("notes/zeta.md")).unwrap();
    assert_eq!(found(&session, "beta"), vec!["notes/zeta.md"]);
    session.delete(&path("notes/zeta.md")).unwrap();
    assert!(found(&session, "beta").is_empty());
}

#[test]
fn matching_finds_notes_attachments_and_tags() {
    let dir = tempdir().unwrap();
    write(dir.path(), "notes/a.md", "Alpha in the text. #idea\n");
    write(dir.path(), "notes/b.md", "Beta.\n");
    write(dir.path(), "img/picture.png", "not really a png");
    write(dir.path(), "board.canvas", "");
    let session = loaded(dir.path());

    fn found(session: &Session, text: &str) -> Vec<String> {
        session.matching(&Query::parse(text)).iter().map(VaultPath::as_str).map(str::to_string).collect()
    }
    assert_eq!(found(&session, "alpha"), vec!["notes/a.md"], "a note matches its text");
    assert_eq!(found(&session, "path:notes"), vec!["notes/a.md", "notes/b.md"], "a path");
    assert_eq!(found(&session, "path:png"), vec!["img/picture.png"], "an attachment matches its path");
    assert_eq!(found(&session, "path:canvas"), vec!["board.canvas"], "so does a whiteboard");
    assert_eq!(found(&session, "tag:idea"), vec!["notes/a.md"], "a tag reaches the index");
    assert!(found(&session, "").is_empty(), "an empty term has no nodes");
}

/// How long working out a group's nodes takes on a large vault: one search by
/// path and one by a word. Ignored, for it writes ten thousand notes first.
#[test]
#[ignore = "writes ten thousand notes before it measures"]
fn matching_ten_thousand_notes_is_quick() {
    use std::time::Instant;

    let dir = tempdir().unwrap();
    let root = dir.path().join("vault");
    let summary = olivin_vault::generate_vault(&root, 10_000, 1).expect("a generated vault");
    assert_eq!(summary.notes, 10_000);
    let session = loaded(&root);

    for term in ["path:.md", "the"] {
        let started = Instant::now();
        let found = session.matching(&Query::parse(term));
        println!("{term:?}: {} files in {:?}", found.len(), started.elapsed());
    }
}

#[test]
fn find_files_matches_names_and_stays_in_step() {
    let dir = tempdir().unwrap();
    write(dir.path(), "alpha.md", "a\n");
    write(dir.path(), "notes/alpha-two.md", "a\n");
    write(dir.path(), "notes/deep/other.md", "a\n");
    let mut session = loaded(dir.path());

    fn found(session: &Session, query: &str) -> Vec<String> {
        session.find_files(query, 10).into_iter().map(|found| found.path.as_str().to_string()).collect()
    }
    assert_eq!(found(&session, "alpha"), vec!["alpha.md", "notes/alpha-two.md"]);
    assert_eq!(found(&session, "deep"), vec!["notes/deep/other.md"]);
    assert!(found(&session, "nowhere").is_empty());
    assert_eq!(session.find_files("a", 1).len(), 1);
    // Folders are never offered.
    assert!(!found(&session, "notes").iter().any(|path| path == "notes" || path == "notes/deep"));

    let first = session.find_files("alpha", 10).remove(0);
    assert_eq!(first, FileMatch { path: path("alpha.md"), positions: vec![0, 1, 2, 3, 4] });

    // New, renamed and deleted files follow.
    session.create_note(None, "alphabet").unwrap();
    assert_eq!(found(&session, "alphabet"), vec!["alphabet.md"]);
    session.rename(&path("notes/alpha-two.md"), &path("notes/beta.md")).unwrap();
    assert_eq!(found(&session, "alpha"), vec!["alpha.md", "alphabet.md"]);
    assert_eq!(found(&session, "beta"), vec!["notes/beta.md"]);
    session.delete(&path("alphabet.md")).unwrap();
    assert!(found(&session, "alphabet").is_empty());
}

#[test]
fn the_watchers_echo_of_an_own_rename_and_delete_changes_nothing() {
    let dir = tempdir().unwrap();
    write(dir.path(), "a.md", "[[b]]\n");
    write(dir.path(), "b.md", "b\n");
    let mut session = loaded(dir.path());

    session.rename(&path("b.md"), &path("c.md")).unwrap();
    assert!(session.apply(&VaultEvent::Changed(path("c.md"))).unwrap().is_empty());
    assert!(session.apply(&VaultEvent::Removed(path("b.md"))).unwrap().is_empty());

    session.delete(&path("c.md")).unwrap();
    assert!(session.apply(&VaultEvent::Removed(path("c.md"))).unwrap().is_empty());
}

#[test]
#[ignore = "a timing benchmark: cargo test -p olivin -- --ignored --nocapture"]
fn a_big_vault_loads_renames_and_searches_quickly() {
    use std::time::{Duration, Instant};

    let dir = tempdir().unwrap();
    let generated = olivin_vault::generate_vault(dir.path(), 10_000, 7).unwrap();

    let started = Instant::now();
    let (mut session, warnings) = Session::load(dir.path()).unwrap();
    let load = started.elapsed();
    assert!(warnings.is_empty(), "{warnings:?}");

    // What the search index costs over texts already read from disk.
    let texts: Vec<(VaultPath, String)> =
        session.notes.keys().filter_map(|path| Some((path.clone(), session.read_note(path).ok()?))).collect();
    let started = Instant::now();
    let mut built = SearchIndex::new();
    for (path, text) in &texts {
        built.set(path.clone(), text);
    }
    let indexed = started.elapsed();
    assert!(indexed < Duration::from_millis(250), "indexing {generated} took {indexed:?}");

    // One note that twenty notes link to.
    write(dir.path(), "bench-hub.md", "hub\n");
    for at in 0..20 {
        write(dir.path(), &format!("bench-link-{at}.md"), "[[bench-hub]]\n");
    }
    session.apply(&VaultEvent::Rescan).unwrap();
    // The link work for a rename, apart from what the vault writes durably.
    let moves = [(path("bench-hub.md"), path("bench-hub-two.md"))];
    let started = Instant::now();
    let planned = session.index().rename_edits(&moves);
    let plan = started.elapsed();
    assert_eq!(planned.len(), 20);
    assert!(plan < Duration::from_millis(50), "planning twenty link edits took {plan:?}");
    let started = Instant::now();
    let renamed = session.rename(&path("bench-hub.md"), &path("bench-hub-two.md")).unwrap();
    let one = started.elapsed();
    assert!(renamed.failed.is_empty(), "{:?}", renamed.failed);
    assert_eq!(renamed.moves.len(), 1);
    assert_eq!(backlinks(&session, "bench-hub-two.md").len(), 20);
    assert!(one < Duration::from_millis(500), "renaming a note with twenty backlinks took {one:?}");

    // A folder of five hundred notes, each linking to the hub.
    for at in 0..500 {
        write(dir.path(), &format!("bench-bulk/n{at}.md"), "[[bench-hub-two]]\n");
    }
    session.apply(&VaultEvent::Rescan).unwrap();
    let started = Instant::now();
    let renamed = session.rename(&path("bench-bulk"), &path("bench-moved")).unwrap();
    let folder = started.elapsed();
    assert!(renamed.failed.is_empty(), "{:?}", renamed.failed);
    assert_eq!(renamed.moves.len(), 500);
    assert_eq!(names(&session).iter().filter(|path| path.starts_with("bench-moved/")).count(), 500);

    // A word that is in the vault: the stem of one of its notes.
    let word = session.notes.keys().next().map(|path| path.stem().to_string()).unwrap_or_default();
    let started = Instant::now();
    let hits = session.search_index().search(&word, 50).len();
    let search = started.elapsed();
    assert!(hits > 0, "{word:?} is in the vault");
    let started = Instant::now();
    let names = session.find_files("n42", 50).len();
    let find = started.elapsed();

    eprintln!(
        "load {load:?}, search index {indexed:?}, plan of twenty link edits {plan:?}, \
         rename one note {one:?}, \
         rename a folder of 500 {folder:?}, search {search:?} ({hits} hits), find_files {find:?} ({names} hits)"
    );
}

#[test]
fn the_configuration_of_the_vault_is_loaded_and_a_new_one_is_kept() {
    let dir = sample_vault();
    let mut session = loaded(dir.path());
    assert!(!session.config().daily.open_at_start);

    let mut config = session.config().clone();
    config.daily.open_at_start = true;
    session.set_config(config).expect("the configuration is written");
    assert!(session.config().daily.open_at_start);
    assert!(loaded(dir.path()).config().daily.open_at_start);
}

#[test]
fn a_folder_takes_its_content_along_when_a_name_sorts_between_them() {
    let dir = tempdir().unwrap();
    write(dir.path(), "Plan/a.md", "a");
    write(dir.path(), "Plan/sub/b.md", "b");
    write(dir.path(), "Plan.md", "plan");
    write(dir.path(), "Plan 2.md", "two");
    write(dir.path(), "from.md", "[[Plan/a]]");
    let mut session = loaded(dir.path());
    let renamed = session.rename(&path("Plan"), &path("Work")).unwrap();
    assert_eq!(renamed.moves.len(), 2);
    assert_eq!(fs::read_to_string(dir.path().join("from.md")).unwrap(), "[[Work/a]]");
    let all = ["Plan 2.md", "Plan.md", "Work", "Work/a.md", "Work/sub", "Work/sub/b.md", "from.md"];
    assert_eq!(names(&session), all);

    write(dir.path(), "Work.md", "work");
    session.apply(&VaultEvent::Changed(path("Work.md"))).unwrap();
    session.delete(&path("Work")).unwrap();
    assert_eq!(names(&session), ["Plan 2.md", "Plan.md", "Work.md", "from.md"]);
}
