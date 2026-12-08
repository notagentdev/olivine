//! Headless tests of the app's real windows: a [`Root`] drawn by gpui's test
//! support, on a vault in a temporary folder.
//!
//! Every test clicks, types and moves the clock the way a user would, so a
//! broken wiring between the views and the [`Session`](crate::Session) shows up
//! here rather than in the app. The views themselves (editor, whiteboard, graph)
//! are tested in their own crates.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{Entity, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, TestAppContext, VisualTestContext};
use olivin_canvas::CanvasDoc;
use olivin_core::{Link, LinkKind, VaultPath};
use olivin_editor::{Editor, EditorEvent};
use olivin_graph_view::GraphViewEvent;
use olivin_vault::{VaultEvent, VaultRegistry};
use tempfile::TempDir;

use crate::links::LinksPanel;
use crate::root::{Launch, Root};
use crate::workspace::Workspace;

/// A vault in a temporary folder, plus the file a registry of vaults is kept in.
///
/// The registry lives inside the same temporary folder, and the vault in a
/// `vault/` subfolder, so the app never reads or writes the user's own list.
struct Fixture {
    dir: TempDir,
    /// The vault folder, canonicalized: a registry stores the canonical path.
    root: PathBuf,
}

impl Fixture {
    fn new(files: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let vault = dir.path().join("vault");
        fs::create_dir_all(&vault).expect("the vault folder");
        for (rel, text) in files {
            write(&vault, rel, text);
        }
        let root = vault.canonicalize().expect("a canonical vault path");
        Self { dir, root }
    }

    /// A registry that already knows this vault, as a user's would.
    fn registry(&self) -> VaultRegistry {
        let mut registry = VaultRegistry::load_from(self.dir.path().join("vaults.json"));
        registry.touch(&self.root).expect("remember the vault");
        registry
    }
}

/// The vault folder that is not there, for the picker test.
fn missing_folder(fixture: &Fixture) -> PathBuf {
    fixture.dir.path().join("missing")
}

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("the file's folder");
    }
    fs::write(&path, text).expect("write a test file");
}

fn disk(fixture: &Fixture, rel: &str) -> String {
    fs::read_to_string(fixture.root.join(rel)).expect("read a test file")
}

fn path(rel: &str) -> VaultPath {
    VaultPath::new(rel).expect("a vault path")
}

fn opening(fixture: &Fixture) -> Launch {
    Launch { vault: Some(fixture.root.clone()), ..Launch::default() }
}

/// Opens a window on the fixture's vault (or on the picker) and waits for it.
fn start<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    launch: Launch,
) -> (Entity<Root>, &'a mut VisualTestContext) {
    cx.update(|cx| {
        olivin_ui::init(cx);
        olivin_editor::init(cx);
        olivin_whiteboard::init(cx);
        crate::init(cx);
    });
    let registry = fixture.registry();
    let (root, cx) = cx.add_window_view(|window, cx| Root::with(launch, registry, window, cx));
    cx.run_until_parked();
    (root, cx)
}

fn workspace(cx: &TestAppContext, root: &Entity<Root>) -> Entity<Workspace> {
    cx.read(|app| root.read(app).workspace_for_test().cloned()).expect("a vault is open")
}

fn has_workspace(cx: &TestAppContext, root: &Entity<Root>) -> bool {
    cx.read(|app| root.read(app).workspace_for_test().is_some())
}

fn has_picker(cx: &TestAppContext, root: &Entity<Root>) -> bool {
    cx.read(|app| root.read(app).picker_for_test().is_some())
}

fn picker_error(cx: &TestAppContext, root: &Entity<Root>) -> Option<String> {
    cx.read(|app| {
        let picker = root.read(app).picker_for_test()?;
        picker.read(app).error_for_test().map(str::to_string)
    })
}

fn tabs(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<(String, bool)> {
    cx.read(|app| workspace.read(app).tabs_for_test())
}

fn titles(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<String> {
    tabs(cx, workspace).into_iter().map(|(title, _)| title).collect()
}

fn active(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<usize> {
    cx.read(|app| workspace.read(app).active_for_test())
}

fn active_path(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<String> {
    cx.read(|app| workspace.read(app).active_path_for_test())
}

fn status(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<String> {
    cx.read(|app| workspace.read(app).status_for_test().map(str::to_string))
}

fn text(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<String> {
    cx.read(|app| workspace.read(app).text_for_test(app))
}

fn nodes(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<usize> {
    cx.read(|app| workspace.read(app).nodes_for_test(app))
}

/// The id the graph tab marks, or `None` when no graph tab is open.
fn highlighted_node(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<String> {
    let graph = cx.read(|app| workspace.read(app).graph_for_test().cloned())?;
    cx.read(|app| graph.read(app).highlighted().map(str::to_owned))
}

fn rows(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<String> {
    cx.read(|app| workspace.read(app).sidebar_for_test().read(app).rows_for_test())
}

fn active_row(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<String> {
    cx.read(|app| workspace.read(app).sidebar_for_test().read(app).active_for_test())
}

fn links(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Entity<LinksPanel> {
    cx.read(|app| workspace.read(app).links_for_test().clone())
}

/// The file the links panel shows, or `None` when it says there is no note.
fn links_note(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<String> {
    let panel = links(cx, workspace);
    cx.read(|app| panel.read(app).note_for_test())
}

fn backlinks(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<String> {
    let panel = links(cx, workspace);
    cx.read(|app| panel.read(app).backlinks_for_test())
}

fn outgoing(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<String> {
    let panel = links(cx, workspace);
    cx.read(|app| panel.read(app).outgoing_for_test())
}

fn headings(cx: &TestAppContext, workspace: &Entity<Workspace>) -> (String, String) {
    let panel = links(cx, workspace);
    cx.read(|app| panel.read(app).headings_for_test())
}

fn links_shown(cx: &TestAppContext, workspace: &Entity<Workspace>) -> bool {
    cx.read(|app| workspace.read(app).links_shown_for_test())
}

/// The width of the area the document is drawn in.
fn document_width(cx: &mut VisualTestContext) -> gpui::Pixels {
    bounds(cx, "document").size.width
}

/// A selector gpui can keep for the rest of the test.
fn selector(key: &str) -> &'static str {
    Box::leak(key.to_string().into_boxed_str())
}

fn bounds(cx: &mut VisualTestContext, key: &str) -> gpui::Bounds<gpui::Pixels> {
    cx.debug_bounds(selector(key)).unwrap_or_else(|| panic!("no element called {key:?} in the window"))
}

/// Repaints the window: gpui only hands out bounds and input handlers after a frame.
fn repaint(cx: &mut VisualTestContext) {
    cx.update(|_, _| {});
    cx.run_until_parked();
}

/// Lets the virtual clock move on, so due timers (autosave) run.
fn advance(cx: &mut VisualTestContext, millis: u64) {
    cx.executor().advance_clock(Duration::from_millis(millis));
    cx.run_until_parked();
    repaint(cx);
}

fn click(cx: &mut VisualTestContext, key: &str) {
    let center = bounds(cx, key).center();
    cx.simulate_click(center, Modifiers::default());
    cx.run_until_parked();
}

fn double_click(cx: &mut VisualTestContext, key: &str) {
    let position = bounds(cx, key).center();
    for click_count in 1..=2 {
        cx.simulate_event(MouseDownEvent {
            position,
            modifiers: Modifiers::default(),
            button: MouseButton::Left,
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            position,
            modifiers: Modifiers::default(),
            button: MouseButton::Left,
            click_count,
        });
    }
}

/// Hands the workspace the events the file watcher would report.
fn apply(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, events: Vec<VaultEvent>) {
    cx.update(|_, app| {
        workspace.update(app, |workspace, cx| workspace.apply_events_for_test(events, cx));
    });
    repaint(cx);
}

fn link(target: &str) -> Link {
    Link { kind: LinkKind::Wiki, target: target.to_string(), heading: None, alias: None, embed: false, range: 0..0 }
}

/// What a secondary click on `[[target]]` in `editor` does, without the click:
/// the editor's own hit testing is tested in `olivin-editor`.
fn open_link(cx: &mut VisualTestContext, editor: &Entity<Editor>, target: &str) {
    let link = link(target);
    cx.update(|_, app| {
        editor.update(app, |_, cx| cx.emit(EditorEvent::OpenLink(link.clone())));
    });
    repaint(cx);
}

/// What clicking a node of the graph does, without the click: node positions
/// are private to `olivin-graph-view`.
fn activate_node(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, id: &str) {
    let graph = cx.read(|app| workspace.read(app).graph_for_test().cloned()).expect("a graph tab");
    cx.update(|_, app| {
        graph.update(app, |_, cx| cx.emit(GraphViewEvent::NodeActivated(id.to_string())));
    });
    repaint(cx);
}

#[gpui::test]
fn a_vault_on_the_command_line_opens(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("notes/b.md", "two")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));

    assert!(has_workspace(cx, &root));
    assert_eq!(cx.window_title().as_deref(), Some("Olivin — vault"));
    let workspace = workspace(cx, &root);
    assert!(tabs(cx, &workspace).is_empty());
    assert_eq!(rows(cx, &workspace), ["notes", "a.md"]);
    assert_eq!(status(cx, &workspace), None);
}

#[gpui::test]
fn a_folder_that_is_not_there_shows_the_picker_with_the_reason(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let missing = missing_folder(&fixture);
    let (root, cx) = start(cx, &fixture, Launch { vault: Some(missing.clone()), ..Launch::default() });

    assert!(has_picker(cx, &root));
    assert!(!has_workspace(cx, &root));
    assert_eq!(cx.window_title().as_deref(), Some("Olivin"));
    let error = picker_error(cx, &root).expect("the picker says what went wrong");
    assert!(error.contains("is not a folder"), "{error}");
}

#[gpui::test]
fn a_known_vault_opens_from_the_picker(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (root, cx) = start(cx, &fixture, Launch::default());

    assert!(has_picker(cx, &root));
    assert_eq!(picker_error(cx, &root), None);
    click(cx, &format!("vault {}", fixture.root.display()));

    assert!(has_workspace(cx, &root));
    assert_eq!(cx.window_title().as_deref(), Some("Olivin — vault"));
    assert_eq!(rows(cx, &workspace(cx, &root)), ["a.md"]);
}

#[gpui::test]
fn sidebar_rows_open_notes_and_folders_expand(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("notes/b.md", "two")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    assert_eq!(rows(cx, &workspace), ["notes", "a.md"]);

    click(cx, "row-0");
    assert_eq!(rows(cx, &workspace), ["notes", "notes/b.md", "a.md"]);

    click(cx, "row-1");
    assert_eq!(titles(cx, &workspace), ["b"]);
    assert_eq!(active(cx, &workspace), Some(0));
    assert_eq!(active_row(cx, &workspace).as_deref(), Some("notes/b.md"));
    assert_eq!(text(cx, &workspace).as_deref(), Some("two"));

    // The same file again activates its tab instead of opening another one.
    click(cx, "row-1");
    assert_eq!(titles(cx, &workspace), ["b"]);

    click(cx, "row-2");
    assert_eq!(titles(cx, &workspace), ["b", "a"]);
    assert_eq!(active(cx, &workspace), Some(1));

    click(cx, "row-0");
    assert_eq!(rows(cx, &workspace), ["notes", "a.md"]);
}

#[gpui::test]
fn typing_marks_the_tab_dirty_and_autosaves(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "first")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    assert_eq!(tabs(cx, &workspace), [("a".to_string(), false)]);

    repaint(cx);
    cx.simulate_input("abc");
    repaint(cx);
    let typed = text(cx, &workspace).expect("a note tab");
    assert!(typed.contains("abc"), "{typed:?}");
    assert_eq!(tabs(cx, &workspace), [("a".to_string(), true)]);
    assert_eq!(disk(&fixture, "a.md"), "first");

    // Nothing is written before the second is over.
    advance(cx, 500);
    assert_eq!(tabs(cx, &workspace), [("a".to_string(), true)]);
    assert_eq!(disk(&fixture, "a.md"), "first");

    advance(cx, 600);
    assert_eq!(tabs(cx, &workspace), [("a".to_string(), false)]);
    assert_eq!(disk(&fixture, "a.md"), typed);

    // Typing again starts the second over instead of saving on the old deadline.
    repaint(cx);
    cx.simulate_input("d");
    repaint(cx);
    assert_eq!(tabs(cx, &workspace), [("a".to_string(), true)]);
    advance(cx, 500);
    assert_eq!(tabs(cx, &workspace), [("a".to_string(), true)]);
    assert_eq!(disk(&fixture, "a.md"), typed);

    advance(cx, 600);
    let later = text(cx, &workspace).expect("a note tab");
    assert_ne!(later, typed);
    assert_eq!(tabs(cx, &workspace), [("a".to_string(), false)]);
    assert_eq!(disk(&fixture, "a.md"), later);
}

#[gpui::test]
fn secondary_s_saves_now(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "first")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);

    repaint(cx);
    cx.simulate_input("now");
    repaint(cx);
    assert_eq!(tabs(cx, &workspace), [("a".to_string(), true)]);
    assert_eq!(disk(&fixture, "a.md"), "first");

    cx.simulate_keystrokes("secondary-s");
    repaint(cx);
    let typed = text(cx, &workspace).expect("a note tab");
    assert_eq!(tabs(cx, &workspace), [("a".to_string(), false)]);
    assert_eq!(disk(&fixture, "a.md"), typed);
}

#[gpui::test]
fn tabs_switch_close_and_save_before_closing(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);

    click(cx, "row-0");
    click(cx, "row-1");
    assert_eq!(titles(cx, &workspace), ["a", "b"]);
    assert_eq!(active(cx, &workspace), Some(1));

    click(cx, "tab-0-label");
    assert_eq!(active(cx, &workspace), Some(0));
    assert_eq!(text(cx, &workspace).as_deref(), Some("one"));

    click(cx, "tab-1-close");
    assert_eq!(titles(cx, &workspace), ["a"]);
    assert_eq!(active(cx, &workspace), Some(0));

    // A tab with unsaved edits is written before it is closed.
    click(cx, "row-1");
    repaint(cx);
    cx.simulate_input("!");
    repaint(cx);
    assert_eq!(tabs(cx, &workspace), [("a".to_string(), false), ("b".to_string(), true)]);
    let edited = text(cx, &workspace).expect("a note tab");
    assert_ne!(edited, "two");
    click(cx, "tab-1-close");
    assert_eq!(titles(cx, &workspace), ["a"]);
    assert_eq!(active(cx, &workspace), Some(0));
    assert_eq!(disk(&fixture, "b.md"), edited);

    // Closing the active tab leaves its neighbour active.
    click(cx, "row-1");
    assert_eq!(active(cx, &workspace), Some(1));
    click(cx, "tab-1-close");
    assert_eq!(titles(cx, &workspace), ["a"]);
    assert_eq!(active(cx, &workspace), Some(0));
}

#[gpui::test]
fn links_open_an_existing_note_or_create_a_missing_one(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "see [[b]] and [[missing]]"), ("b.md", "the b note")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    let note = cx.read(|app| workspace.read(app).note_for_test().expect("a note tab").clone());

    open_link(cx, &note, "b");
    assert_eq!(titles(cx, &workspace), ["a", "b"]);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("b.md"));
    assert_eq!(text(cx, &workspace).as_deref(), Some("the b note"));

    open_link(cx, &note, "missing");
    assert_eq!(titles(cx, &workspace), ["a", "b", "missing"]);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("missing.md"));
    assert_eq!(disk(&fixture, "missing.md"), "");
}

#[gpui::test]
fn new_note_and_new_whiteboard_buttons_create_files(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    assert!(rows(cx, &workspace).is_empty());

    click(cx, "New note");
    assert_eq!(titles(cx, &workspace), ["Untitled"]);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("Untitled.md"));
    assert_eq!(disk(&fixture, "Untitled.md"), "");
    assert_eq!(rows(cx, &workspace), ["Untitled.md"]);

    click(cx, "New whiteboard");
    assert_eq!(titles(cx, &workspace), ["Untitled", "Untitled.canvas"]);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("Untitled.canvas"));
    assert_eq!(disk(&fixture, "Untitled.canvas"), "");
    assert_eq!(rows(cx, &workspace), ["Untitled.md", "Untitled.canvas"]);
}

#[gpui::test]
fn a_whiteboard_double_click_adds_a_card_and_saves_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", "")]);
    let launch = Launch { open: vec!["board.canvas".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    assert_eq!(titles(cx, &workspace), ["board.canvas"]);
    assert_eq!(nodes(cx, &workspace), Some(0));

    double_click(cx, "document");
    assert_eq!(nodes(cx, &workspace), Some(1));
    assert_eq!(tabs(cx, &workspace), [("board.canvas".to_string(), true)]);

    advance(cx, 1100);
    let saved = CanvasDoc::from_json(&disk(&fixture, "board.canvas")).expect("the saved board");
    assert_eq!(saved.nodes.len(), 1);
    assert_eq!(tabs(cx, &workspace), [("board.canvas".to_string(), false)]);
}

#[gpui::test]
fn the_graph_tab_opens_and_activates_nodes(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);

    click(cx, "Graph");
    assert_eq!(titles(cx, &workspace), ["Graph"]);
    assert_eq!(active(cx, &workspace), Some(0));
    for _ in 0..3 {
        repaint(cx);
    }

    activate_node(cx, &workspace, "b.md");
    assert_eq!(titles(cx, &workspace), ["Graph", "b"]);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("b.md"));

    click(cx, "tab-0-label");
    activate_node(cx, &workspace, "?fresh");
    assert_eq!(titles(cx, &workspace), ["Graph", "b", "fresh"]);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("fresh.md"));
    assert_eq!(disk(&fixture, "fresh.md"), "");
}

#[gpui::test]
fn the_open_note_is_the_highlighted_graph_node(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);

    click(cx, "row-0");
    click(cx, "Graph");
    assert_eq!(titles(cx, &workspace), ["a", "Graph"]);
    assert_eq!(highlighted_node(cx, &workspace), None, "the graph tab is no file, so it highlights none");

    click(cx, "tab-0-label");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("a.md"));
    assert_eq!(highlighted_node(cx, &workspace).as_deref(), Some("a.md"));

    click(cx, "tab-1-label");
    assert_eq!(active_path(cx, &workspace), None, "the graph tab is shown");
    assert_eq!(highlighted_node(cx, &workspace), None);

    click(cx, "row-1");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("b.md"));
    assert_eq!(highlighted_node(cx, &workspace).as_deref(), Some("b.md"), "another note moves the mark");

    click(cx, "tab-0-label");
    assert_eq!(highlighted_node(cx, &workspace).as_deref(), Some("a.md"));
}

#[gpui::test]
fn disk_changes_reload_a_clean_tab_and_keep_edits_in_a_dirty_one(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);

    // A tab without unsaved edits takes the text from disk.
    write(&fixture.root, "a.md", "two");
    apply(cx, &workspace, vec![VaultEvent::Changed(path("a.md"))]);
    assert_eq!(text(cx, &workspace).as_deref(), Some("two"));
    assert_eq!(tabs(cx, &workspace), [("a".to_string(), false)]);

    // A tab with unsaved edits keeps them, and the status bar says why.
    repaint(cx);
    cx.simulate_input("!");
    repaint(cx);
    let mine = text(cx, &workspace).expect("a note tab");
    write(&fixture.root, "a.md", "three");
    apply(cx, &workspace, vec![VaultEvent::Changed(path("a.md"))]);
    assert_eq!(text(cx, &workspace), Some(mine.clone()));
    assert_eq!(status(cx, &workspace).as_deref(), Some("a.md changed on disk"));

    // A file that appeared on disk joins the tree.
    write(&fixture.root, "fresh.md", "new");
    apply(cx, &workspace, vec![VaultEvent::Changed(path("fresh.md"))]);
    assert_eq!(rows(cx, &workspace), ["a.md", "fresh.md"]);

    // A file removed under an open tab keeps its tab, marked so it is not lost.
    fs::remove_file(fixture.root.join("a.md")).expect("remove the note");
    apply(cx, &workspace, vec![VaultEvent::Removed(path("a.md"))]);
    assert_eq!(tabs(cx, &workspace), [("a".to_string(), true)]);
    assert_eq!(text(cx, &workspace), Some(mine));
    assert_eq!(status(cx, &workspace).as_deref(), Some("a.md was removed on disk"));
}

#[gpui::test]
fn closing_the_vault_saves_the_open_tabs(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);

    repaint(cx);
    cx.simulate_input("more");
    repaint(cx);
    let typed = text(cx, &workspace).expect("a note tab");
    assert_ne!(typed, "one");

    click(cx, "Close vault");
    assert!(!has_workspace(cx, &root));
    assert!(has_picker(cx, &root));
    assert_eq!(cx.window_title().as_deref(), Some("Olivin"));
    assert_eq!(picker_error(cx, &root), None);
    assert_eq!(disk(&fixture, "a.md"), typed);
}

#[gpui::test]
fn the_links_panel_lists_the_notes_around_the_open_one(cx: &mut TestAppContext) {
    let fixture =
        Fixture::new(&[("a.md", "see [[b]] and [[notes/c]]"), ("b.md", "back to [[a]]"), ("notes/c.md", "nothing")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);

    assert_eq!(links_note(cx, &workspace).as_deref(), Some("a.md"));
    assert_eq!(backlinks(cx, &workspace), ["b"]);
    assert_eq!(outgoing(cx, &workspace), ["b", "c"]);
    assert_eq!(headings(cx, &workspace), ("Linked from (1)".to_string(), "Links to (2)".to_string()));
    bounds(cx, "backlinks-0");
    bounds(cx, "links-0");
    bounds(cx, "links-1");

    // An empty list says so instead of drawing rows.
    click(cx, "row-2");
    assert_eq!(links_note(cx, &workspace).as_deref(), Some("b.md"));
    assert_eq!(outgoing(cx, &workspace), ["a"]);
    assert_eq!(headings(cx, &workspace).0, "Linked from (1)");
    assert_eq!(headings(cx, &workspace).1, "Links to (1)");
}

#[gpui::test]
fn the_links_panel_follows_the_active_tab(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "see [[b]]"), ("b.md", "no links here")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);

    // No tab at all: there is no note to show links for.
    assert_eq!(links_note(cx, &workspace), None);
    bounds(cx, "no-note");
    assert!(cx.debug_bounds(selector("backlinks-count")).is_none());

    click(cx, "row-0");
    assert_eq!(links_note(cx, &workspace).as_deref(), Some("a.md"));
    assert!(backlinks(cx, &workspace).is_empty());
    assert_eq!(outgoing(cx, &workspace), ["b"]);
    assert_eq!(headings(cx, &workspace), ("Linked from (0)".to_string(), "Links to (1)".to_string()));

    click(cx, "row-1");
    assert_eq!(links_note(cx, &workspace).as_deref(), Some("b.md"));
    assert_eq!(backlinks(cx, &workspace), ["a"]);
    assert!(outgoing(cx, &workspace).is_empty());

    // The graph is no file, so it has no links either.
    click(cx, "Graph");
    assert_eq!(links_note(cx, &workspace), None);
    bounds(cx, "no-note");

    click(cx, "tab-1-label");
    assert_eq!(links_note(cx, &workspace).as_deref(), Some("b.md"));
    assert_eq!(backlinks(cx, &workspace), ["a"]);
}

#[gpui::test]
fn a_links_row_opens_its_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "see [[b]]"), ("b.md", "back to [[a]]")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);

    click(cx, "links-0");
    assert_eq!(titles(cx, &workspace), ["a", "b"]);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("b.md"));
    assert_eq!(links_note(cx, &workspace).as_deref(), Some("b.md"));

    click(cx, "backlinks-0");
    assert_eq!(titles(cx, &workspace), ["a", "b"]);
    assert_eq!(active(cx, &workspace), Some(0));
}

#[gpui::test]
fn the_links_panel_refreshes_when_the_links_change(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "text"), ("b.md", ""), ("c.md", "")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    assert!(outgoing(cx, &workspace).is_empty());

    // A link typed into the open note shows up once the note is saved.
    repaint(cx);
    cx.simulate_input(" see [[b]]");
    repaint(cx);
    assert!(outgoing(cx, &workspace).is_empty(), "not before the note is saved");
    advance(cx, 1100);
    assert_eq!(outgoing(cx, &workspace), ["b"]);

    // A link another file gained on disk shows up in the backlinks.
    write(&fixture.root, "c.md", "points at [[a]]");
    apply(cx, &workspace, vec![VaultEvent::Changed(path("c.md"))]);
    assert_eq!(backlinks(cx, &workspace), ["c"]);
    assert_eq!(headings(cx, &workspace).0, "Linked from (1)");
}

#[gpui::test]
fn the_links_panel_hides_and_shows(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    assert!(links_shown(cx, &workspace), "shown at start");
    let narrow = document_width(cx);

    cx.simulate_keystrokes("secondary-shift-l");
    repaint(cx);
    assert!(!links_shown(cx, &workspace));
    assert!(cx.debug_bounds(selector("backlinks-count")).is_none(), "the panel is gone");
    assert!(document_width(cx) > narrow, "the document takes the room");

    cx.simulate_keystrokes("secondary-shift-l");
    repaint(cx);
    assert!(links_shown(cx, &workspace));
    assert_eq!(document_width(cx), narrow);

    click(cx, "links-toggle");
    assert!(!links_shown(cx, &workspace));
    click(cx, "links-toggle");
    assert!(links_shown(cx, &workspace));
}

#[gpui::test]
fn every_key_works_with_the_editor_focused(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);

    // Closing the last dirty tab writes it first, and leaves the keys working.
    cx.simulate_input("!");
    repaint(cx);
    let typed = text(cx, &workspace).expect("a note tab");
    assert_eq!(tabs(cx, &workspace), [("a".to_string(), true)]);
    cx.simulate_keystrokes("secondary-w");
    repaint(cx);
    assert!(tabs(cx, &workspace).is_empty());
    assert_eq!(disk(&fixture, "a.md"), typed);
    assert_eq!(links_note(cx, &workspace), None);

    // With no tab open, the keys that need one do nothing.
    cx.simulate_keystrokes("secondary-w");
    repaint(cx);
    assert!(tabs(cx, &workspace).is_empty());
    cx.simulate_keystrokes("secondary-9");
    repaint(cx);
    assert!(tabs(cx, &workspace).is_empty());

    cx.simulate_keystrokes("secondary-n");
    repaint(cx);
    assert_eq!(titles(cx, &workspace), ["Untitled"]);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("Untitled.md"));

    cx.simulate_keystrokes("secondary-shift-n");
    repaint(cx);
    assert_eq!(titles(cx, &workspace), ["Untitled", "Untitled.canvas"]);
    assert_eq!(active(cx, &workspace), Some(1));

    // A number above the tab count does nothing.
    cx.simulate_keystrokes("secondary-3");
    repaint(cx);
    assert_eq!(active(cx, &workspace), Some(1));

    cx.simulate_keystrokes("secondary-1");
    repaint(cx);
    assert_eq!(active(cx, &workspace), Some(0));
    cx.simulate_keystrokes("secondary-9");
    repaint(cx);
    assert_eq!(active(cx, &workspace), Some(1), "nine is the last tab");

    // The tab steps wrap at both ends.
    cx.simulate_keystrokes("secondary-alt-right");
    repaint(cx);
    assert_eq!(active(cx, &workspace), Some(0));
    cx.simulate_keystrokes("secondary-alt-left");
    repaint(cx);
    assert_eq!(active(cx, &workspace), Some(1));
    cx.simulate_keystrokes("secondary-alt-right");
    repaint(cx);
    assert_eq!(active(cx, &workspace), Some(0));

    cx.simulate_keystrokes("secondary-g");
    repaint(cx);
    assert_eq!(titles(cx, &workspace), ["Untitled", "Untitled.canvas", "Graph"]);
    assert_eq!(active(cx, &workspace), Some(2));

    cx.simulate_keystrokes("secondary-shift-l");
    repaint(cx);
    assert!(!links_shown(cx, &workspace));
    cx.simulate_keystrokes("secondary-shift-l");
    repaint(cx);
    assert!(links_shown(cx, &workspace));
}

#[gpui::test]
fn every_key_works_with_a_whiteboard_and_a_graph_focused(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", "")]);
    let launch = Launch { open: vec!["board.canvas".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("board.canvas"));
    assert_eq!(links_note(cx, &workspace), None, "a whiteboard has no links");

    cx.simulate_keystrokes("secondary-shift-l");
    repaint(cx);
    assert!(!links_shown(cx, &workspace));

    // The graph view was given focus by opening it: the keys still arrive.
    cx.simulate_keystrokes("secondary-g");
    repaint(cx);
    assert_eq!(titles(cx, &workspace), ["board.canvas", "Graph"]);
    assert_eq!(active(cx, &workspace), Some(1));

    cx.simulate_keystrokes("secondary-shift-l");
    repaint(cx);
    assert!(links_shown(cx, &workspace));

    cx.simulate_keystrokes("secondary-1");
    repaint(cx);
    assert_eq!(active(cx, &workspace), Some(0));

    cx.simulate_keystrokes("secondary-w");
    repaint(cx);
    assert_eq!(titles(cx, &workspace), ["Graph"]);
}

#[gpui::test]
fn quitting_saves_every_open_tab(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let launch = Launch { open: vec!["a.md".to_string(), "b.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    assert_eq!(active(cx, &workspace), Some(1));

    repaint(cx);
    cx.simulate_input("!");
    repaint(cx);
    let second = text(cx, &workspace).expect("a note tab");
    assert_ne!(second, "two");
    click(cx, "tab-0-label");
    repaint(cx);
    cx.simulate_input("?");
    repaint(cx);
    let first = text(cx, &workspace).expect("a note tab");
    assert_ne!(first, "one");
    assert_eq!(tabs(cx, &workspace), [("a".to_string(), true), ("b".to_string(), true)]);

    // What the quit action does before it asks the app to quit. The app is not
    // asked, or the test process would quit with it.
    cx.update(|_, app| crate::keys::save_everything(app));
    repaint(cx);
    assert_eq!(disk(&fixture, "a.md"), first);
    assert_eq!(disk(&fixture, "b.md"), second);
    assert_eq!(tabs(cx, &workspace), [("a".to_string(), false), ("b".to_string(), false)]);
}
