//! Headless tests of the app's real windows: a [`Root`] drawn by gpui's test
//! support, on a vault in a temporary folder.
//!
//! Every test clicks, types and moves the clock the way a user would, so a
//! broken wiring between the views and the [`Session`](crate::Session) shows up
//! here rather than in the app. The views themselves (editor, whiteboard, graph)
//! are tested in their own crates.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{
    Entity, Hsla, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, TestAppContext, VisualTestContext, point, px,
    size,
};
use olivin_canvas::CanvasDoc;
use olivin_core::{Camera, Link, LinkKind, VaultPath};
use olivin_editor::{Editor, EditorEvent, Embed, Mode};
use olivin_graph_view::{GraphViewEvent, NodeGroup};
use olivin_ui::Hue;
use olivin_vault::{VaultEvent, VaultRegistry};
use olivin_whiteboard::WhiteboardView;
use tempfile::TempDir;

use crate::graph_bar::GraphMode;
use crate::links::LinksPanel;
use crate::root::{Launch, Root};
use crate::workspace::Workspace;

/// A vault in a temporary folder, plus the file a registry of vaults is kept in.
///
/// The registry lives inside the same temporary folder, and the vault in a
/// `vault/` subfolder, so the app never reads or writes the user's own list.
pub(crate) struct Fixture {
    pub(crate) dir: TempDir,
    /// The vault folder, canonicalized: a registry stores the canonical path.
    pub(crate) root: PathBuf,
}

impl Fixture {
    pub(crate) fn new(files: &[(&str, &str)]) -> Self {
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

pub(crate) fn disk(fixture: &Fixture, rel: &str) -> String {
    fs::read_to_string(fixture.root.join(rel)).expect("read a test file")
}

pub(crate) fn path(rel: &str) -> VaultPath {
    VaultPath::new(rel).expect("a vault path")
}

pub(crate) fn opening(fixture: &Fixture) -> Launch {
    Launch { vault: Some(fixture.root.clone()), ..Launch::default() }
}

/// Opens a window on the fixture's vault (or on the picker) and waits for it.
pub(crate) fn start<'a>(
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

pub(crate) fn workspace(cx: &TestAppContext, root: &Entity<Root>) -> Entity<Workspace> {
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

pub(crate) fn tabs(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<(String, bool)> {
    cx.read(|app| workspace.read(app).tabs_for_test())
}

pub(crate) fn titles(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<String> {
    tabs(cx, workspace).into_iter().map(|(title, _)| title).collect()
}

fn active(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<usize> {
    cx.read(|app| workspace.read(app).active_for_test())
}

pub(crate) fn active_path(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<String> {
    cx.read(|app| workspace.read(app).active_path_for_test())
}

pub(crate) fn status(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<String> {
    cx.read(|app| workspace.read(app).status_for_test().map(str::to_string))
}

pub(crate) fn text(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<String> {
    cx.read(|app| workspace.read(app).text_for_test(app))
}

/// The editing mode of every open note editor, in tab order.
pub(crate) fn editor_modes(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<Mode> {
    cx.read(|app| workspace.read(app).note_modes_for_test(app))
}

fn nodes(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<usize> {
    cx.read(|app| workspace.read(app).nodes_for_test(app))
}

/// The id the graph tab marks, or `None` when no graph tab is open.
fn highlighted_node(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<String> {
    let graph = cx.read(|app| workspace.read(app).graph_for_test().cloned())?;
    cx.read(|app| graph.read(app).highlighted().map(str::to_owned))
}

pub(crate) fn rows(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<String> {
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

pub(crate) fn backlinks(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<String> {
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

/// Whether each list of the links panel is folded away, in order.
fn folded(cx: &TestAppContext, workspace: &Entity<Workspace>) -> (bool, bool) {
    let panel = links(cx, workspace);
    cx.read(|app| panel.read(app).folded_for_test())
}

pub(crate) fn links_shown(cx: &TestAppContext, workspace: &Entity<Workspace>) -> bool {
    cx.read(|app| workspace.read(app).links_shown_for_test())
}

/// The width of the area the document is drawn in.
fn document_width(cx: &mut VisualTestContext) -> gpui::Pixels {
    bounds(cx, "document").size.width
}

/// A selector gpui can keep for the rest of the test.
pub(crate) fn selector(key: &str) -> &'static str {
    Box::leak(key.to_string().into_boxed_str())
}

pub(crate) fn bounds(cx: &mut VisualTestContext, key: &str) -> gpui::Bounds<gpui::Pixels> {
    cx.debug_bounds(selector(key)).unwrap_or_else(|| panic!("no element called {key:?} in the window"))
}

/// Repaints the window: gpui only hands out bounds and input handlers after a frame.
pub(crate) fn repaint(cx: &mut VisualTestContext) {
    cx.update(|_, _| {});
    cx.run_until_parked();
}

/// Lets the virtual clock move on, so due timers (autosave) run.
pub(crate) fn advance(cx: &mut VisualTestContext, millis: u64) {
    cx.executor().advance_clock(Duration::from_millis(millis));
    cx.run_until_parked();
    repaint(cx);
}

pub(crate) fn click(cx: &mut VisualTestContext, key: &str) {
    let center = bounds(cx, key).center();
    cx.simulate_click(center, Modifiers::default());
    cx.run_until_parked();
}

/// Presses the left button at `from`, moves to `to` and lets go: a drag.
pub(crate) fn drag(cx: &mut VisualTestContext, from: gpui::Point<gpui::Pixels>, to: gpui::Point<gpui::Pixels>) {
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    repaint(cx);
}

/// The widths of the sidebar (or the search panel in its place) and of the
/// links panel, as whole pixels.
pub(crate) fn panel_widths(cx: &TestAppContext, workspace: &Entity<Workspace>) -> (i32, i32) {
    let (sidebar, links) = cx.read(|app| workspace.read(app).panel_widths_for_test());
    (sidebar.round() as i32, links.round() as i32)
}

pub(crate) fn double_click(cx: &mut VisualTestContext, key: &str) {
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
pub(crate) fn apply(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, events: Vec<VaultEvent>) {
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
    assert_eq!(cx.window_title().as_deref(), Some("Olivine — vault"));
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
    assert_eq!(cx.window_title().as_deref(), Some("Olivine"));
    let error = picker_error(cx, &root).expect("the picker says what went wrong");
    assert!(error.contains("is not a folder"), "{error}");
}

#[gpui::test]
fn a_known_vault_opens_from_the_picker(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (root, cx) = start(cx, &fixture, Launch::default());

    assert!(has_picker(cx, &root));
    assert_eq!(picker_error(cx, &root), None);
    let vault = format!("vault {}", fixture.root.display());
    assert!(bounds(cx, &vault).top() >= px(40.));
    click(cx, &vault);

    assert!(has_workspace(cx, &root));
    assert_eq!(cx.window_title().as_deref(), Some("Olivine — vault"));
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
fn a_file_that_comes_back_wins_over_a_tab_without_edits(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    fs::remove_file(fixture.root.join("a.md")).expect("remove the note");
    apply(cx, &workspace, vec![VaultEvent::Removed(path("a.md"))]);
    assert_eq!(tabs(cx, &workspace), [("a".to_string(), true)]);
    write(&fixture.root, "a.md", "newer");
    apply(cx, &workspace, vec![VaultEvent::Changed(path("a.md"))]);
    assert_eq!(text(cx, &workspace).as_deref(), Some("newer"));
    assert_eq!(tabs(cx, &workspace), [("a".to_string(), false)]);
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
    assert_eq!(cx.window_title().as_deref(), Some("Olivine"));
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
    assert_eq!(headings(cx, &workspace), ("Linked mentions (1)".to_string(), "Outgoing links (2)".to_string()));
    bounds(cx, "backlinks-0");
    bounds(cx, "links-0");
    bounds(cx, "links-1");

    // An empty list says so instead of drawing rows.
    click(cx, "row-2");
    assert_eq!(links_note(cx, &workspace).as_deref(), Some("b.md"));
    assert_eq!(outgoing(cx, &workspace), ["a"]);
    assert_eq!(headings(cx, &workspace).0, "Linked mentions (1)");
    assert_eq!(headings(cx, &workspace).1, "Outgoing links (1)");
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
    assert_eq!(headings(cx, &workspace), ("Linked mentions (0)".to_string(), "Outgoing links (1)".to_string()));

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
fn a_links_heading_hides_and_shows_its_rows(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "see [[b]]"), ("b.md", "back to [[a]]")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (_root, cx) = start(cx, &fixture, launch);
    repaint(cx);
    bounds(cx, "backlinks-0");
    bounds(cx, "links-0");

    let workspace = workspace(cx, &_root);
    assert_eq!(folded(cx, &workspace), (false, false));

    click(cx, "backlinks-heading");
    assert_eq!(folded(cx, &workspace), (true, false), "the mentions are folded away");
    bounds(cx, "links-0");

    click(cx, "backlinks-heading");
    assert_eq!(folded(cx, &workspace), (false, false), "and back");
    bounds(cx, "backlinks-0");

    click(cx, "links-heading");
    assert_eq!(folded(cx, &workspace), (false, true), "the links are folded away too");
    click(cx, "links-heading");
    assert_eq!(folded(cx, &workspace), (false, false));
    bounds(cx, "links-0");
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
    assert_eq!(headings(cx, &workspace).0, "Linked mentions (1)");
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
    // gpui never clears its debug bounds, so the bounds of the panel's count stay known after
    // the panel is gone (docs/gpui.md, "Headless UI tests", 16). The room it gave up is the proof.
    assert!(document_width(cx) > narrow, "the panel is gone and the document takes the room");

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

/// A vault with a chain of notes, a tag, an unresolved link, an attachment, a
/// lone note, and a whiteboard whose file cards point at notes (one of them
/// missing).
fn graph_vault() -> Fixture {
    Fixture::new(&[
        ("a.md", "see [[b]]"),
        ("b.md", "see [[c]]"),
        ("c.md", "see [[d]]"),
        ("d.md", "the end"),
        ("lonely.md", "no links"),
        ("tagged.md", "#idea"),
        ("dangling.md", "see [[gone]]"),
        ("pic.md", "![[assets/pic.png]]"),
        ("assets/pic.png", ""),
        ("board.canvas", BOARD),
    ])
}

const BOARD: &str = r#"{"nodes":[
  {"id":"card-a","x":0,"y":0,"width":300,"height":200,"type":"file","file":"a.md"},
  {"id":"card-c","x":320,"y":0,"width":300,"height":200,"type":"file","file":"c.md"},
  {"id":"card-missing","x":640,"y":0,"width":300,"height":200,"type":"file","file":"missing.md"},
  {"id":"card-text","x":0,"y":220,"width":300,"height":200,"type":"text","text":"a card"}
],"edges":[]}"#;

/// The ids of the graph the view was last given, sorted.
fn graph_ids(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<String> {
    cx.read(|app| workspace.read(app).graph_ids_for_test())
}

/// How many times the graph view was given a graph: each one is a redraw.
fn graph_sets(cx: &TestAppContext, workspace: &Entity<Workspace>) -> usize {
    cx.read(|app| workspace.read(app).graph_sets_for_test())
}

fn graph_mode(cx: &TestAppContext, workspace: &Entity<Workspace>) -> GraphMode {
    cx.read(|app| workspace.read(app).graph_mode_for_test())
}

/// What the bar says in the centre.
fn centre(cx: &TestAppContext, workspace: &Entity<Workspace>) -> String {
    cx.read(|app| workspace.read(app).graph_bar_for_test().read(app).centre_for_test())
}

/// Where the graph view shows its world.
fn camera(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Camera {
    let graph = cx.read(|app| workspace.read(app).graph_for_test().cloned()).expect("a graph tab");
    cx.read(|app| graph.read(app).camera())
}

/// Whether the box of graph filters is open.
fn bar_open(cx: &TestAppContext, workspace: &Entity<Workspace>) -> bool {
    cx.read(|app| workspace.read(app).graph_bar_for_test().read(app).open_for_test())
}

/// Hands the camera to the test, so the graph view stops gliding towards a fit
/// and only a press can move it.
fn take_camera(cx: &mut TestAppContext, workspace: &Entity<Workspace>) {
    let graph = cx.read(|app| workspace.read(app).graph_for_test().cloned()).expect("a graph tab");
    cx.update(|app| {
        let camera = graph.read(app).camera();
        graph.update(app, |view, cx| view.set_camera(camera, cx));
    });
    cx.run_until_parked();
}

/// The box of graph controls, open, as it is drawn.
fn graph_box(cx: &mut VisualTestContext) -> gpui::Bounds<gpui::Pixels> {
    bounds(cx, "graph-controls-box")
}

/// The groups the graph view draws, in the order the workspace gave them.
fn node_groups(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<NodeGroup> {
    let graph = cx.read(|app| workspace.read(app).graph_for_test().cloned()).expect("a graph tab");
    cx.read(|app| graph.read(app).groups().to_vec())
}

/// The colour of `hue` in the theme in use.
fn palette(cx: &TestAppContext, hue: Hue) -> Hsla {
    cx.read(|app| olivin_ui::theme(app).hue(hue))
}

/// Adds a group in the box and types `term` into its field.
fn add_group(cx: &mut VisualTestContext, index: usize, term: &str) {
    click(cx, "graph-new-group");
    let field = format!("graph-group-{index}-term");
    click(cx, &field);
    cx.simulate_input(term);
    repaint(cx);
}

fn board_texts(cx: &TestAppContext, workspace: &Entity<Workspace>) -> HashMap<String, String> {
    cx.read(|app| workspace.read(app).board_texts_for_test())
}

fn whiteboard(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Entity<WhiteboardView> {
    cx.read(|app| workspace.read(app).whiteboard_for_test().cloned()).expect("a whiteboard tab")
}

/// Whether an element with this key has been drawn. Debug bounds outlive the
/// frame they were drawn in, so this cannot say that an element is gone: click
/// where it was instead, a press only lands on what the last frame drew.
fn shown(cx: &mut VisualTestContext, key: &str) -> bool {
    cx.debug_bounds(selector(key)).is_some()
}

/// A right click on the centre of `key`: how the file tree opens its menu.
pub(crate) fn right_click(cx: &mut VisualTestContext, key: &str) {
    let position = bounds(cx, key).center();
    cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
    repaint(cx);
}

/// The row of the file tree called `name`.
pub(crate) fn row_of(cx: &TestAppContext, workspace: &Entity<Workspace>, name: &str) -> String {
    let rows = rows(cx, workspace);
    match rows.iter().position(|row| row == name) {
        Some(index) => format!("row-{index}"),
        None => panic!("no row called {name:?} in {rows:?}"),
    }
}

pub(crate) fn switcher_shown(cx: &TestAppContext, workspace: &Entity<Workspace>) -> bool {
    cx.read(|app| workspace.read(app).switcher_for_test().is_some())
}

fn search_shown(cx: &TestAppContext, workspace: &Entity<Workspace>) -> bool {
    cx.read(|app| workspace.read(app).search_for_test().is_some())
}

/// How many files the switcher offers, when it is shown.
fn switcher_count(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<usize> {
    let panel = cx.read(|app| workspace.read(app).switcher_for_test().cloned())?;
    Some(cx.read(|app| panel.read(app).count_for_test()))
}

/// The labels of the open file tree menu.
fn menu(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<&'static str> {
    cx.read(|app| workspace.read(app).sidebar_for_test().read(app).menu_for_test())
}

/// The text the search panel holds.
fn search_query(cx: &TestAppContext, workspace: &Entity<Workspace>) -> String {
    cx.read(|app| workspace.read(app).search_query_for_test(app))
}

/// What the search panel says above its rows, when it is shown.
fn search_count(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<String> {
    let panel = cx.read(|app| workspace.read(app).search_for_test().cloned())?;
    cx.read(|app| panel.read(app).count_for_test())
}

#[gpui::test]
fn the_graph_bar_filters_the_vault_graph(cx: &mut TestAppContext) {
    let fixture = graph_vault();
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    click(cx, "Graph");
    assert_eq!(graph_mode(cx, &workspace), GraphMode::Vault);
    assert_eq!(
        graph_ids(cx, &workspace),
        ["?gone", "a.md", "b.md", "board.canvas", "c.md", "d.md", "dangling.md", "lonely.md", "pic.md", "tagged.md"]
    );

    // The graph view keeps its nodes in place: a filter gives it a new graph
    // instead of opening another tab.
    let view = cx.read(|app| workspace.read(app).graph_for_test().cloned()).expect("a graph tab");
    let sets = graph_sets(cx, &workspace);

    // The switches are behind the gear in the corner.
    click(cx, "graph-controls");
    click(cx, "graph-tags");
    assert_eq!(graph_ids(cx, &workspace).len(), 11);
    assert!(graph_ids(cx, &workspace).iter().any(|id| id == "#idea"));
    click(cx, "graph-tags");
    assert_eq!(graph_ids(cx, &workspace).len(), 10);

    click(cx, "graph-unresolved");
    assert_eq!(graph_ids(cx, &workspace).len(), 9);
    assert!(!graph_ids(cx, &workspace).iter().any(|id| id == "?gone"));
    click(cx, "graph-unresolved");

    // Without orphans, the notes nothing links to and that link to nothing go.
    click(cx, "graph-orphans");
    assert_eq!(graph_ids(cx, &workspace), ["?gone", "a.md", "b.md", "c.md", "d.md", "dangling.md"]);
    click(cx, "graph-orphans");

    click(cx, "graph-attachments");
    assert!(graph_ids(cx, &workspace).iter().any(|id| id == "assets/pic.png"));
    assert_eq!(graph_ids(cx, &workspace).len(), 11);
    click(cx, "graph-attachments");
    assert_eq!(graph_ids(cx, &workspace).len(), 10);

    assert_eq!(titles(cx, &workspace), ["Graph"]);
    assert_eq!(cx.read(|app| workspace.read(app).graph_for_test().cloned()), Some(view), "still the same graph view");
    assert_eq!(graph_sets(cx, &workspace), sets + 8, "one redraw per switch, and no new tab");
}

#[gpui::test]
fn the_note_graph_shows_the_centre_and_the_depth(cx: &mut TestAppContext) {
    let fixture = graph_vault();
    let launch = Launch { open: vec!["a.md".to_string(), "c.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    click(cx, "Graph");
    assert!(cx.debug_bounds(selector("graph-centre")).is_none(), "the vault graph centres nothing");

    // The note the window shows is the centre.
    click(cx, "graph-controls");
    click(cx, "graph-note");
    bounds(cx, "graph-centre");
    assert_eq!(graph_mode(cx, &workspace), GraphMode::Note);
    assert_eq!(centre(cx, &workspace), "c");
    assert_eq!(graph_ids(cx, &workspace), ["b.md", "c.md", "d.md"]);

    click(cx, "graph-depth-2");
    assert_eq!(graph_ids(cx, &workspace), ["a.md", "b.md", "c.md", "d.md"]);
    click(cx, "graph-depth-3");
    assert_eq!(graph_ids(cx, &workspace), ["a.md", "b.md", "c.md", "d.md"]);
    for _ in 0..4 {
        click(cx, "graph-depth-more");
    }
    bounds(cx, "graph-depth-7");
    assert_eq!(cx.read(|app| workspace.read(app).graph_bar_for_test().read(app).depth_for_test()), 7);

    // Another note in front moves the centre; the graph follows once shown.
    click(cx, "graph-depth-1");
    click(cx, "tab-0-label");
    click(cx, "tab-2-label");
    assert_eq!(centre(cx, &workspace), "a");
    assert_eq!(graph_ids(cx, &workspace), ["a.md", "b.md"]);

    // The depth choices are only there for a note graph.
    click(cx, "graph-vault");
    assert_eq!(graph_mode(cx, &workspace), GraphMode::Vault);
    assert_eq!(graph_ids(cx, &workspace).len(), 10);
}

#[gpui::test]
fn a_note_graph_without_a_note_is_empty_and_says_so(cx: &mut TestAppContext) {
    let fixture = graph_vault();
    let launch = Launch { graph: true, ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    assert_eq!(titles(cx, &workspace), ["Graph"]);
    assert_eq!(active(cx, &workspace), Some(0));
    repaint(cx);

    click(cx, "graph-controls");
    click(cx, "graph-note");
    assert!(graph_ids(cx, &workspace).is_empty());
    assert_eq!(centre(cx, &workspace), "No note");
    bounds(cx, "graph-centre");

    click(cx, "graph-vault");
    assert_eq!(graph_ids(cx, &workspace).len(), 10);
}

#[gpui::test]
fn secondary_shift_g_toggles_the_graph_mode(cx: &mut TestAppContext) {
    let fixture = graph_vault();
    let launch = Launch { open: vec!["a.md".to_string()], graph: true, ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    assert_eq!(titles(cx, &workspace), ["a", "Graph"]);
    assert_eq!(active(cx, &workspace), Some(1));

    // The graph view has focus when it opens: the key still arrives.
    cx.simulate_keystrokes("secondary-shift-g");
    repaint(cx);
    assert_eq!(graph_mode(cx, &workspace), GraphMode::Note);
    assert_eq!(centre(cx, &workspace), "a");
    assert_eq!(graph_ids(cx, &workspace), ["a.md", "b.md"]);

    cx.simulate_keystrokes("secondary-shift-g");
    repaint(cx);
    assert_eq!(graph_mode(cx, &workspace), GraphMode::Vault);
    assert_eq!(graph_ids(cx, &workspace).len(), 10);

    // The key needs a graph on screen: everywhere else it does nothing.
    click(cx, "tab-0-label");
    assert_eq!(graph_mode(cx, &workspace), GraphMode::Vault);
    cx.simulate_keystrokes("secondary-shift-g");
    repaint(cx);
    assert_eq!(graph_mode(cx, &workspace), GraphMode::Vault);
}

#[gpui::test]
fn the_note_graph_follows_a_save(cx: &mut TestAppContext) {
    let fixture = graph_vault();
    let launch = Launch { open: vec!["a.md".to_string()], graph: true, ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    click(cx, "graph-controls");
    click(cx, "graph-note");
    assert_eq!(graph_ids(cx, &workspace), ["a.md", "b.md"]);

    // A link typed into the note reaches the graph once the note is saved.
    click(cx, "tab-0-label");
    repaint(cx);
    cx.simulate_input(" [[d]]");
    repaint(cx);
    click(cx, "tab-1-label");
    assert_eq!(graph_ids(cx, &workspace), ["a.md", "b.md"], "not before the save");
    advance(cx, 1100);
    assert_eq!(graph_ids(cx, &workspace), ["a.md", "b.md", "d.md"]);
    assert_eq!(graph_mode(cx, &workspace), GraphMode::Note);
    assert_eq!(centre(cx, &workspace), "a");
}

#[gpui::test]
fn the_graph_controls_sit_in_the_corner_and_open_and_close(cx: &mut TestAppContext) {
    let fixture = graph_vault();
    let launch = Launch { graph: true, ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    let document = bounds(cx, "document");

    // Closed, it is one button, 8 from the top and the right of the document.
    let closed = bounds(cx, "graph-controls");
    assert_eq!(closed.top(), document.top() + px(8.));
    assert_eq!(closed.right(), document.right() - px(8.));
    assert!(cx.debug_bounds(selector("graph-controls-box")).is_none(), "no box behind it");

    // Open, it is a box of 240 in the same corner, with a way to close it.
    click(cx, "graph-controls");
    let open = graph_box(cx);
    assert_eq!(open.size.width, px(240.));
    assert_eq!(open.top(), document.top() + px(8.));
    assert_eq!(open.right(), document.right() - px(8.));
    bounds(cx, "graph-controls-close");
    assert!(bar_open(cx, &workspace));

    click(cx, "graph-controls-close");
    assert!(!bar_open(cx, &workspace), "closed again");
    assert_eq!(bounds(cx, "graph-controls").size, closed.size, "back to one button");
}

#[gpui::test]
fn a_press_on_the_graph_controls_does_not_reach_the_graph(cx: &mut TestAppContext) {
    let fixture = graph_vault();
    let launch = Launch { graph: true, ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    take_camera(cx, &workspace);
    click(cx, "graph-controls");
    let box_ = graph_box(cx);
    let before = camera(cx, &workspace);

    // A drag on the title row, beside the switch rows: the graph under the box
    // would pan if the press reached it.
    let start = box_.origin + point(px(40.), px(14.));
    let end = start + point(px(60.), px(40.));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    repaint(cx);
    assert_eq!(camera(cx, &workspace), before, "the box keeps the press to itself");
}

#[gpui::test]
fn a_switch_changes_the_nodes_and_leaves_the_camera_alone(cx: &mut TestAppContext) {
    let fixture = graph_vault();
    let launch = Launch { graph: true, ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    take_camera(cx, &workspace);
    click(cx, "graph-controls");
    let (ids, before) = (graph_ids(cx, &workspace).len(), camera(cx, &workspace));

    click(cx, "graph-tags");
    assert_eq!(graph_ids(cx, &workspace).len(), ids + 1, "the tag joins the graph");
    assert_eq!(camera(cx, &workspace), before, "and the view does not jump");
}

#[gpui::test]
fn the_status_box_and_the_graph_controls_do_not_overlap(cx: &mut TestAppContext) {
    let fixture = graph_vault();
    let launch = Launch { graph: true, ..opening(&fixture) };
    let (_root, cx) = start(cx, &fixture, launch);
    cx.simulate_resize(size(px(800.), px(600.)));
    repaint(cx);
    click(cx, "graph-controls");

    let status = bounds(cx, "status");
    let open = graph_box(cx);
    assert!(!open.intersects(&status), "the box {open:?} touches the status box {status:?}");
}

#[gpui::test]
fn a_group_takes_the_notes_its_search_term_finds(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("a.md", "see [[b]]"),
        ("notes/b.md", "in a folder"),
        ("notes/c.md", "also in a folder"),
        ("d.md", "elsewhere"),
    ]);
    let launch = Launch { graph: true, ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    click(cx, "graph-controls");
    assert!(node_groups(cx, &workspace).is_empty(), "no groups yet");

    // A new group: a dot, a field and a way to remove it, with no nodes but a
    // colour of its own.
    click(cx, "graph-new-group");
    bounds(cx, "graph-group-0-color");
    bounds(cx, "graph-group-0-term");
    bounds(cx, "graph-group-0-remove");
    let empty = node_groups(cx, &workspace);
    assert_eq!(empty.len(), 1);
    assert!(empty[0].ids.is_empty(), "an empty term has no nodes");
    assert_eq!(empty[0].color, palette(cx, Hue::Red), "a new group takes the first unused hue");

    // The term keeps the notes in the folder, in the colour of the group's hue.
    click(cx, "graph-group-0-term");
    cx.simulate_input("path:notes");
    repaint(cx);
    let groups = node_groups(cx, &workspace);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].ids, ["notes/b.md", "notes/c.md"]);
    assert_eq!(groups[0].color, palette(cx, Hue::Red));
}

#[gpui::test]
fn the_dot_opens_the_colours_and_a_pick_recolours_the_group(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("notes/a.md", "one")]);
    let (root, cx) = start(cx, &fixture, Launch { graph: true, ..opening(&fixture) });
    let workspace = workspace(cx, &root);
    repaint(cx);
    click(cx, "graph-controls");
    add_group(cx, 0, "path:notes");
    let closed = graph_box(cx).size.height;

    // The dot opens one dot per colour of the palette.
    click(cx, "graph-group-0-color");
    for hue in Hue::ALL {
        bounds(cx, &format!("graph-group-0-hue-{}", hue.as_str()));
    }
    assert!(graph_box(cx).size.height > closed, "the row of colours opened");

    // A click sets the colour and closes the row.
    click(cx, "graph-group-0-hue-pink");
    assert_eq!(node_groups(cx, &workspace)[0].color, palette(cx, Hue::Pink));
    assert_eq!(graph_box(cx).size.height, closed, "the row of colours closed");
}

#[gpui::test]
fn a_note_in_two_groups_is_in_both_lists_in_their_order(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("notes/a.md", "one"), ("notes/b.md", "two"), ("other/c.md", "three")]);
    let (root, cx) = start(cx, &fixture, Launch { graph: true, ..opening(&fixture) });
    let workspace = workspace(cx, &root);
    repaint(cx);
    click(cx, "graph-controls");
    add_group(cx, 0, "path:notes");
    add_group(cx, 1, "path:notes/a");

    // Each group keeps its own list: the view lets the first win.
    let groups = node_groups(cx, &workspace);
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].ids, ["notes/a.md", "notes/b.md"]);
    assert_eq!(groups[1].ids, ["notes/a.md"]);
    assert_eq!(groups[0].color, palette(cx, Hue::Red));
    assert_eq!(groups[1].color, palette(cx, Hue::Orange), "the second group takes the next unused hue");
}

#[gpui::test]
fn removing_a_group_takes_its_nodes_and_its_colour_from_the_graph(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("notes/a.md", "one")]);
    let (root, cx) = start(cx, &fixture, Launch { graph: true, ..opening(&fixture) });
    let workspace = workspace(cx, &root);
    repaint(cx);
    click(cx, "graph-controls");
    add_group(cx, 0, "path:notes");
    assert_eq!(node_groups(cx, &workspace)[0].ids, ["notes/a.md"]);

    click(cx, "graph-group-0-remove");
    assert!(node_groups(cx, &workspace).is_empty(), "the group and its colour are gone");
}

#[gpui::test]
fn a_tag_group_follows_the_tags_of_a_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", ""), ("b.md", "#idea")]);
    let launch = Launch { open: vec!["a.md".to_string()], graph: true, ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    click(cx, "graph-controls");
    add_group(cx, 0, "tag:idea");
    assert_eq!(node_groups(cx, &workspace)[0].ids, ["b.md"]);

    // A tag typed into the open note joins the group once the note is saved.
    click(cx, "tab-0-label");
    repaint(cx);
    cx.simulate_input("#idea");
    repaint(cx);
    assert_eq!(node_groups(cx, &workspace)[0].ids, ["b.md"], "not before the save");
    advance(cx, 1100);
    assert_eq!(node_groups(cx, &workspace)[0].ids, ["a.md", "b.md"]);

    // Deleting the tag takes the note out again.
    click(cx, "tab-0-label");
    repaint(cx);
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("no tag");
    advance(cx, 1100);
    assert_eq!(node_groups(cx, &workspace)[0].ids, ["b.md"]);
}

#[gpui::test]
fn a_change_of_the_theme_recolours_the_groups(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("notes/a.md", "one")]);
    let (root, cx) = start(cx, &fixture, Launch { graph: true, ..opening(&fixture) });
    let workspace = workspace(cx, &root);
    repaint(cx);
    click(cx, "graph-controls");
    add_group(cx, 0, "path:notes");
    let dark = palette(cx, Hue::Red);
    assert_eq!(node_groups(cx, &workspace)[0].color, dark);

    click(cx, "ribbon-theme");
    repaint(cx);
    let light = palette(cx, Hue::Red);
    assert_ne!(light, dark, "the other theme has other colours");
    assert_eq!(node_groups(cx, &workspace)[0].color, light);
}

#[gpui::test]
fn the_groups_of_a_vault_are_kept_with_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("notes/a.md", "one"), ("b.md", "two")]);
    let launch = Launch { graph: true, ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let first = workspace(cx, &root);
    repaint(cx);
    click(cx, "graph-controls");
    add_group(cx, 0, "path:notes");
    click(cx, "graph-group-0-color");
    click(cx, "graph-group-0-hue-purple");
    assert_eq!(node_groups(cx, &first)[0].color, palette(cx, Hue::Purple));

    // The groups live in the vault's own folder, which the tree does not show.
    let saved = disk(&fixture, ".olivin/graph.json");
    let json: serde_json::Value = serde_json::from_str(&saved).expect("a JSON file");
    assert_eq!(json["groups"][0]["query"], "path:notes");
    assert_eq!(json["groups"][0]["color"], "purple");
    let rows = rows(cx, &first);
    assert!(rows.iter().all(|row| !row.contains(".olivin")), "{rows:?}");

    // A window opened again on the same vault draws the same groups.
    let (second, cx) = start(&mut cx.cx, &fixture, opening(&fixture));
    let again = workspace(cx, &second);
    click(cx, "Graph");
    let groups = node_groups(cx, &again);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].ids, ["notes/a.md"]);
    assert_eq!(groups[0].color, palette(cx, Hue::Purple));
}

#[gpui::test]
fn a_whiteboard_shows_the_text_of_its_file_cards(cx: &mut TestAppContext) {
    let fixture = graph_vault();
    let launch = Launch { open: vec!["board.canvas".to_string(), "a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);

    let texts = board_texts(cx, &workspace);
    assert_eq!(texts.get("a.md").map(String::as_str), Some("see [[b]]"));
    assert_eq!(texts.get("c.md").map(String::as_str), Some("see [[d]]"));
    assert!(!texts.contains_key("missing.md"), "a card whose file cannot be read has no text");
    assert_eq!(status(cx, &workspace), None, "and that is not an error");

    // Saving the note in its tab updates the card.
    repaint(cx);
    cx.simulate_input(" more");
    repaint(cx);
    let typed = text(cx, &workspace).expect("the note tab");
    assert_ne!(typed, "see [[b]]");
    advance(cx, 1100);
    assert_eq!(board_texts(cx, &workspace).get("a.md"), Some(&typed));

    // A change on disk does too.
    write(&fixture.root, "c.md", "changed on disk");
    apply(cx, &workspace, vec![VaultEvent::Changed(path("c.md"))]);
    assert_eq!(board_texts(cx, &workspace).get("c.md").map(String::as_str), Some("changed on disk"));
    assert_eq!(status(cx, &workspace), None);

    // A file card added on the board gets its text as well.
    let board = whiteboard(cx, &workspace);
    cx.update(|_, app| {
        board.update(app, |view, cx| view.add_file_card("d.md".to_string(), cx));
    });
    repaint(cx);
    assert_eq!(board_texts(cx, &workspace).get("d.md").map(String::as_str), Some("the end"));
    assert_eq!(status(cx, &workspace), None);
}

#[gpui::test]
fn the_quick_switcher_opens_a_note_by_name(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("notes/b.md", "two")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);
    assert!(!switcher_shown(cx, &workspace));

    cx.simulate_keystrokes("secondary-o");
    repaint(cx);
    assert!(switcher_shown(cx, &workspace));
    bounds(cx, "switcher");

    cx.simulate_input("b");
    repaint(cx);
    assert!(shown(cx, "switcher-row-0"));

    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert!(!switcher_shown(cx, &workspace));
    assert_eq!(titles(cx, &workspace), ["b"]);
    assert_eq!(text(cx, &workspace).as_deref(), Some("two"));

    // The same key with the switcher open closes it again.
    cx.simulate_keystrokes("secondary-o");
    repaint(cx);
    assert!(switcher_shown(cx, &workspace));
    cx.simulate_keystrokes("secondary-o");
    repaint(cx);
    assert!(!switcher_shown(cx, &workspace));
}

#[gpui::test]
fn the_quick_switcher_creates_a_note_that_is_not_there(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    cx.simulate_keystrokes("secondary-o");
    repaint(cx);
    cx.simulate_input("New idea");
    repaint(cx);
    assert_eq!(switcher_count(cx, &workspace), Some(0), "nothing matches yet");

    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert!(!switcher_shown(cx, &workspace));
    assert_eq!(titles(cx, &workspace), ["New idea"]);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("New idea.md"));
    assert_eq!(disk(&fixture, "New idea.md"), "");
    assert_eq!(status(cx, &workspace), None);
}

#[gpui::test]
fn leaving_the_switcher_gives_the_keys_back_to_the_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);

    cx.simulate_keystrokes("secondary-o");
    repaint(cx);
    assert!(switcher_shown(cx, &workspace));

    cx.simulate_keystrokes("escape");
    repaint(cx);
    assert!(!switcher_shown(cx, &workspace));

    // The next letter is a note edit, not a search.
    cx.simulate_input("z");
    repaint(cx);
    let typed = text(cx, &workspace).expect("a note tab");
    assert!(typed.contains('z'), "{typed:?}");
    assert_eq!(tabs(cx, &workspace), [("a".to_string(), true)]);
}

#[gpui::test]
fn a_press_beside_the_switcher_closes_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    cx.simulate_keystrokes("secondary-o");
    repaint(cx);
    assert!(switcher_shown(cx, &workspace));

    // The dimmed area over the file tree: the press lands on the backdrop.
    cx.simulate_click(point(px(4.0), px(4.0)), Modifiers::none());
    repaint(cx);
    assert!(!switcher_shown(cx, &workspace));
    assert!(tabs(cx, &workspace).is_empty(), "and it opened nothing");
}

#[gpui::test]
fn a_press_on_the_switcher_box_keeps_it_open(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    cx.simulate_keystrokes("secondary-o");
    repaint(cx);
    assert!(switcher_shown(cx, &workspace));

    // The field, left of its text: the press lands on the box, not on the layer under it.
    let field = bounds(cx, "switcher").origin + point(px(20.), px(20.));
    cx.simulate_click(field, Modifiers::none());
    repaint(cx);
    assert!(switcher_shown(cx, &workspace));
    assert!(tabs(cx, &workspace).is_empty(), "and it opened nothing");
}

#[gpui::test]
fn the_switcher_is_640_wide_until_the_window_is_narrow(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    cx.simulate_keystrokes("secondary-o");
    repaint(cx);
    assert_eq!(bounds(cx, "switcher").size.width, px(640.));

    // Narrower than the box plus its margins: it keeps 16 at each side.
    cx.simulate_resize(size(px(500.), px(800.)));
    repaint(cx);
    let narrow = bounds(cx, "switcher").size.width;
    assert_eq!(narrow, px(500. - 32.));
    assert!(narrow <= px(500. - 32.), "the box fits in the window");
    assert!(switcher_shown(cx, &workspace));
}

#[gpui::test]
fn secondary_shift_f_searches_the_vault(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "first line\nalpha here\nlast\n"), ("b.md", "alpha too")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    assert!(!search_shown(cx, &workspace));

    cx.simulate_keystrokes("secondary-shift-f");
    repaint(cx);
    assert!(search_shown(cx, &workspace));

    // The panel has the keys, not the note behind it.
    cx.simulate_input("alpha");
    repaint(cx);
    assert_eq!(search_query(cx, &workspace), "alpha");
    assert_eq!(search_count(cx, &workspace).as_deref(), Some("2 notes"));
    bounds(cx, "search-row-0");
    bounds(cx, "search-row-1");
    assert_eq!(text(cx, &workspace).as_deref(), Some("first line\nalpha here\nlast\n"));

    // The panel goes away and the tree answers a press where it stands.
    cx.simulate_keystrokes("escape");
    repaint(cx);
    assert!(!search_shown(cx, &workspace));
    click(cx, &row_of(cx, &workspace, "b.md"));
    assert_eq!(titles(cx, &workspace), ["a", "b"]);
}

#[gpui::test]
fn a_search_row_opens_the_note_at_that_line(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "first line\nalpha here\nlast\n"), ("b.md", "nothing")]);
    let task = Launch { open: vec!["b.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, task);
    let workspace = workspace(cx, &root);
    repaint(cx);

    cx.simulate_keystrokes("secondary-shift-f");
    repaint(cx);
    cx.simulate_input("alpha");
    repaint(cx);
    assert_eq!(search_count(cx, &workspace).as_deref(), Some("1 note"));

    // Row 0 is the note, row 1 its matching line: opening it puts the caret there.
    click(cx, "search-row-1");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("a.md"));
    assert!(search_shown(cx, &workspace), "the panel stays");

    cx.simulate_input("X");
    repaint(cx);
    assert_eq!(text(cx, &workspace).as_deref(), Some("first line\nXalpha here\nlast\n"));
}

#[gpui::test]
fn the_search_button_toggles_the_panel(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);
    let row = bounds(cx, "row-0").center();

    click(cx, "search-toggle");
    repaint(cx);
    assert!(search_shown(cx, &workspace));
    bounds(cx, "search-field");

    // A press where the tree was lands on the search panel, not on the note row.
    cx.simulate_click(row, Modifiers::none());
    repaint(cx);
    assert!(tabs(cx, &workspace).is_empty());

    click(cx, "search-toggle");
    repaint(cx);
    assert!(!search_shown(cx, &workspace));
    click(cx, "files-toggle");
    repaint(cx);
    click(cx, "row-0");
    assert_eq!(titles(cx, &workspace), ["a"]);
}

#[gpui::test]
fn a_save_renews_the_results_of_the_shown_search(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);

    cx.simulate_input(" needle");
    repaint(cx);
    assert_eq!(tabs(cx, &workspace), [("a".to_string(), true)]);

    cx.simulate_keystrokes("secondary-shift-f");
    repaint(cx);
    cx.simulate_input("needle");
    repaint(cx);
    assert_eq!(search_count(cx, &workspace).as_deref(), Some("No results"), "not on disk yet");

    // The note is written a second after the last edit, and the search follows it.
    advance(cx, 1500);
    assert_eq!(tabs(cx, &workspace), [("a".to_string(), false)]);
    assert_eq!(search_count(cx, &workspace).as_deref(), Some("1 note"));
    bounds(cx, "search-row-1");
}

#[gpui::test]
fn f2_renames_the_file_of_the_active_tab(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);

    cx.simulate_keystrokes("f2");
    repaint(cx);

    // The field holds the stem, selected, so typing replaces it.
    cx.simulate_input("b");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);

    assert_eq!(titles(cx, &workspace), ["b"]);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("b.md"));
    assert_eq!(disk(&fixture, "b.md"), "one");
    assert_eq!(rows(cx, &workspace), ["b.md"]);
}

#[gpui::test]
fn renaming_a_note_moves_its_tabs_links_and_backlinks(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "see [[a]]")]);
    let launch = Launch { open: vec!["a.md".to_string(), "b.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    assert_eq!(active(cx, &workspace), Some(1));
    click(cx, "tab-0-label");

    right_click(cx, &row_of(cx, &workspace, "a.md"));
    click(cx, "menu-item-9");
    cx.simulate_input("z");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);

    // On disk, and in the note that linked to it.
    assert_eq!(disk(&fixture, "z.md"), "one");
    assert!(!fixture.root.join("a.md").exists());
    assert_eq!(disk(&fixture, "b.md"), "see [[z]]");
    assert_eq!(titles(cx, &workspace), ["z", "b"]);
    assert_eq!(active(cx, &workspace), Some(0));
    assert_eq!(text(cx, &workspace).as_deref(), Some("one"));
    assert_eq!(status(cx, &workspace), None);

    // The open tab followed the link to disk.
    click(cx, "tab-1-label");
    assert_eq!(text(cx, &workspace).as_deref(), Some("see [[z]]"));

    // And the links panel followed both sides of the rename.
    click(cx, "tab-0-label");
    assert_eq!(links_note(cx, &workspace).as_deref(), Some("z.md"));
    assert_eq!(backlinks(cx, &workspace), ["b"]);
}

#[gpui::test]
fn a_name_that_cannot_be_a_link_is_refused(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);

    right_click(cx, &row_of(cx, &workspace, "a.md"));
    click(cx, "menu-item-9");
    cx.simulate_input("a#b");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);

    let said = status(cx, &workspace).expect("a refusal in the status bar");
    assert!(said.contains("cannot rename"), "{said}");
    assert_eq!(disk(&fixture, "a.md"), "one");
    assert_eq!(titles(cx, &workspace), ["a"]);
    assert_eq!(rows(cx, &workspace), ["a.md"]);
}

#[gpui::test]
fn a_rename_saves_the_open_tabs_first(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);

    cx.simulate_input("!");
    repaint(cx);
    let typed = text(cx, &workspace).expect("a note tab");
    assert_eq!(tabs(cx, &workspace), [("a".to_string(), true)]);
    assert_eq!(disk(&fixture, "a.md"), "one");

    right_click(cx, &row_of(cx, &workspace, "a.md"));
    click(cx, "menu-item-9");
    cx.simulate_input("b");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);

    assert_eq!(disk(&fixture, "b.md"), typed);
    assert_eq!(tabs(cx, &workspace), [("b".to_string(), false)]);
}

#[gpui::test]
fn renaming_a_folder_moves_the_notes_open_inside_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("notes/a.md", "one")]);
    let launch = Launch { open: vec!["notes/a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);

    right_click(cx, &row_of(cx, &workspace, "notes"));
    click(cx, "menu-item-7");
    cx.simulate_input("drafts");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);

    assert_eq!(disk(&fixture, "drafts/a.md"), "one");
    assert!(!fixture.root.join("notes").exists());
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("drafts/a.md"));
    assert_eq!(titles(cx, &workspace), ["a"]);
    assert_eq!(rows(cx, &workspace), ["drafts", "drafts/a.md"]);
    assert_eq!(status(cx, &workspace), None);
}

#[gpui::test]
fn deleting_a_note_closes_its_tab_and_trashes_the_file(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);

    right_click(cx, &row_of(cx, &workspace, "a.md"));
    click(cx, "menu-item-10");
    repaint(cx);

    assert!(tabs(cx, &workspace).is_empty());
    assert_eq!(status(cx, &workspace).as_deref(), Some("Moved a.md to the trash"));
    assert_eq!(disk(&fixture, ".trash/a.md"), "one");
    assert_eq!(rows(cx, &workspace), ["b.md"]);
}

#[gpui::test]
fn deleting_a_folder_closes_the_notes_open_inside_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("notes/a.md", "one"), ("notes/b.md", "two"), ("c.md", "three")]);
    let launch = Launch {
        open: vec!["notes/a.md".to_string(), "notes/b.md".to_string(), "c.md".to_string()],
        ..opening(&fixture)
    };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    assert_eq!(titles(cx, &workspace), ["a", "b", "c"]);

    right_click(cx, &row_of(cx, &workspace, "notes"));
    click(cx, "menu-item-8");
    repaint(cx);

    assert_eq!(titles(cx, &workspace), ["c"]);
    assert_eq!(status(cx, &workspace).as_deref(), Some("Moved notes to the trash"));
    assert_eq!(disk(&fixture, ".trash/notes/a.md"), "one");
    assert_eq!(disk(&fixture, ".trash/notes/b.md"), "two");
    assert_eq!(rows(cx, &workspace), ["c.md"]);
}

#[gpui::test]
fn a_new_note_and_a_new_folder_are_named_where_they_are_made(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("notes/a.md", "one")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    // A note under the folder, opened and waiting for its name.
    click(cx, "row-0");
    right_click(cx, &row_of(cx, &workspace, "notes"));
    click(cx, "menu-item-0");
    repaint(cx);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("notes/Untitled.md"));
    cx.simulate_input("idea");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(disk(&fixture, "notes/idea.md"), "");
    assert!(!fixture.root.join("notes/Untitled.md").exists());
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("notes/idea.md"));

    // And a folder beside it, waiting for its name too.
    right_click(cx, &row_of(cx, &workspace, "notes"));
    click(cx, "menu-item-1");
    repaint(cx);
    assert!(fixture.root.join("notes/New folder").is_dir());
    cx.simulate_input("drafts");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert!(fixture.root.join("notes/drafts").is_dir());
    assert!(!fixture.root.join("notes/New folder").exists());
    assert_eq!(rows(cx, &workspace), ["notes", "notes/drafts", "notes/a.md", "notes/idea.md"]);
}

#[gpui::test]
fn adding_a_note_to_the_whiteboard_makes_a_card_that_saves(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("board.canvas", r#"{"nodes":[],"edges":[]}"#)]);
    let launch = Launch { open: vec!["a.md".to_string(), "board.canvas".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("board.canvas"));
    assert_eq!(nodes(cx, &workspace), Some(0));

    right_click(cx, &row_of(cx, &workspace, "a.md"));
    click(cx, "menu-item-6");
    repaint(cx);
    assert_eq!(nodes(cx, &workspace), Some(1));
    assert_eq!(board_texts(cx, &workspace).get("a.md").map(String::as_str), Some("one"));

    // The board is written a second after the card was added.
    advance(cx, 1500);
    assert!(disk(&fixture, "board.canvas").contains("a.md"));

    // With a note in front there is nothing to add to.
    click(cx, "tab-0-label");
    repaint(cx);
    right_click(cx, &row_of(cx, &workspace, "a.md"));
    assert_eq!(
        menu(cx, &workspace),
        [
            "Open in new tab",
            "Open to the right",
            "Make a copy",
            "Move file to…",
            "Bookmark",
            "Merge entire file with…",
            "Copy path",
            "Open in default app",
            "Show in system explorer",
            "Rename",
            "Delete",
            "Copy path as URL",
            "Open in new window",
        ]
    );
    assert_eq!(nodes(cx, &workspace), None);
}

#[gpui::test]
fn the_watcher_changes_nothing_right_after_a_rename_or_a_delete(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "see [[a]]")]);
    let launch = Launch { open: vec!["a.md".to_string(), "b.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);

    right_click(cx, &row_of(cx, &workspace, "a.md"));
    click(cx, "menu-item-9");
    cx.simulate_input("z");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(titles(cx, &workspace), ["z", "b"]);
    // The note that linked to the renamed one was rewritten on disk and reloaded.
    assert_eq!(text(cx, &workspace).as_deref(), Some("see [[z]]"));

    // The news about the files the rename itself wrote changes nothing on screen.
    let before = active(cx, &workspace).and_then(|index| titles(cx, &workspace).get(index).cloned());
    apply(cx, &workspace, vec![VaultEvent::Changed(path("z.md")), VaultEvent::Changed(path("b.md"))]);
    assert_eq!(titles(cx, &workspace), ["z", "b"]);
    assert_eq!(active(cx, &workspace).and_then(|index| titles(cx, &workspace).get(index).cloned()), before);
    assert_eq!(text(cx, &workspace).as_deref(), Some("see [[z]]"));
    assert_eq!(status(cx, &workspace), None);

    // A delete, and the news of it.
    right_click(cx, &row_of(cx, &workspace, "b.md"));
    click(cx, "menu-item-10");
    repaint(cx);
    assert_eq!(titles(cx, &workspace), ["z"]);
    assert_eq!(active(cx, &workspace), Some(0));
    apply(cx, &workspace, vec![VaultEvent::Removed(path("b.md"))]);
    assert_eq!(titles(cx, &workspace), ["z"]);
    assert_eq!(active(cx, &workspace), Some(0));
    assert_eq!(text(cx, &workspace).as_deref(), Some("one"));
    assert_eq!(status(cx, &workspace).as_deref(), Some("Moved b.md to the trash"));
}

/// The breadcrumb the view header shows for the active tab.
fn breadcrumb(cx: &TestAppContext, workspace: &Entity<Workspace>) -> String {
    cx.read(|app| workspace.read(app).breadcrumb_for_test())
}

/// What the status box says, the last message first.
fn status_entries(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<String> {
    cx.read(|app| workspace.read(app).status_entries_for_test(app))
}

fn appearance(cx: &TestAppContext) -> olivin_ui::Appearance {
    cx.read(|app| olivin_ui::theme(app).appearance)
}

pub(crate) fn theme_mode(cx: &TestAppContext) -> olivin_ui::ThemeMode {
    cx.read(olivin_ui::theme_mode)
}

#[gpui::test]
fn the_ribbon_buttons_do_their_job(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    click(cx, "ribbon-switcher");
    repaint(cx);
    assert!(switcher_shown(cx, &workspace));
    cx.simulate_keystrokes("escape");
    repaint(cx);
    assert!(!switcher_shown(cx, &workspace));

    click(cx, "ribbon-graph");
    repaint(cx);
    assert_eq!(titles(cx, &workspace), ["Graph"]);
    assert_eq!(active_path(cx, &workspace), None);

    click(cx, "ribbon-whiteboard");
    repaint(cx);
    assert_eq!(titles(cx, &workspace), ["Graph", "Untitled.canvas"]);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("Untitled.canvas"));
    assert!(fixture.root.join("Untitled.canvas").is_file(), "the whiteboard is on disk");
}

#[gpui::test]
fn the_theme_button_and_its_key_step_the_theme(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (_root, cx) = start(cx, &fixture, opening(&fixture));
    repaint(cx);

    // The tests start dark, as `olivin_ui::init` leaves them.
    assert_eq!(theme_mode(cx), olivin_ui::ThemeMode::Dark);
    assert_eq!(appearance(cx), olivin_ui::Appearance::Dark);

    click(cx, "ribbon-theme");
    repaint(cx);
    assert_eq!(theme_mode(cx), olivin_ui::ThemeMode::Light);
    assert_eq!(appearance(cx), olivin_ui::Appearance::Light);

    // The tooltip says which mode the theme is in now.
    assert!(cx.debug_bounds(selector("ribbon-theme")).is_some());

    cx.simulate_keystrokes("secondary-shift-t");
    repaint(cx);
    assert_eq!(theme_mode(cx), olivin_ui::ThemeMode::System);

    cx.simulate_keystrokes("secondary-shift-t");
    repaint(cx);
    assert_eq!(theme_mode(cx), olivin_ui::ThemeMode::Dark);
    assert_eq!(appearance(cx), olivin_ui::Appearance::Dark);
}

#[gpui::test]
fn the_editor_mode_button_and_its_key_switch_the_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    let file = fixture.dir.path().join("olivin").join("settings.json");
    fs::create_dir_all(file.parent().expect("the settings folder")).expect("the settings folder");
    fs::write(&file, r#"{"theme": "dark", "editor_mode": "source"}"#).expect("the settings file");
    workspace.update(cx, |workspace, cx| workspace.set_settings_file(file.clone(), cx));
    repaint(cx);

    // The note the app opened before it read the file takes the mode from it.
    assert_eq!(editor_modes(cx, &workspace), [Mode::Source]);

    click(cx, "editor-mode");
    repaint(cx);
    assert_eq!(editor_modes(cx, &workspace), [Mode::Reading]);
    assert_eq!(crate::settings::load_from(&file).editor_mode, Mode::Reading, "the button saves the mode");

    click(cx, "editor-mode");
    repaint(cx);
    assert_eq!(editor_modes(cx, &workspace), [Mode::LivePreview]);
    assert_eq!(crate::settings::load_from(&file).editor_mode, Mode::LivePreview);

    cx.simulate_keystrokes("secondary-e");
    repaint(cx);
    assert_eq!(editor_modes(cx, &workspace), [Mode::Source]);

    cx.simulate_keystrokes("secondary-e");
    repaint(cx);
    assert_eq!(editor_modes(cx, &workspace), [Mode::Reading]);
}

#[gpui::test]
fn three_clicks_go_through_live_preview_source_and_reading(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    let file = fixture.dir.path().join("olivin").join("settings.json");
    fs::create_dir_all(file.parent().expect("the settings folder")).expect("the settings folder");
    workspace.update(cx, |workspace, cx| workspace.set_settings_file(file.clone(), cx));
    repaint(cx);
    assert_eq!(editor_modes(cx, &workspace), [Mode::LivePreview]);

    click(cx, "editor-mode");
    repaint(cx);
    assert_eq!(editor_modes(cx, &workspace), [Mode::Source]);
    click(cx, "editor-mode");
    repaint(cx);
    assert_eq!(editor_modes(cx, &workspace), [Mode::Reading]);
    assert!(fs::read_to_string(&file).unwrap_or_default().contains("\"reading\""), "the file holds reading");
    click(cx, "editor-mode");
    repaint(cx);
    assert_eq!(editor_modes(cx, &workspace), [Mode::LivePreview]);
}

#[gpui::test]
fn a_switch_reaches_every_note_and_the_ones_opened_later(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let launch = Launch { open: vec!["a.md".to_string(), "b.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    assert_eq!(editor_modes(cx, &workspace), [Mode::LivePreview, Mode::LivePreview]);

    click(cx, "editor-mode");
    repaint(cx);
    assert_eq!(editor_modes(cx, &workspace), [Mode::Source, Mode::Source], "every open note switches");

    click(cx, "row-2");
    repaint(cx);
    assert_eq!(
        editor_modes(cx, &workspace),
        [Mode::Source, Mode::Source, Mode::Source],
        "a note opened later opens in the mode in use"
    );
}

#[gpui::test]
fn a_switch_keeps_the_text_the_caret_and_the_unsaved_state(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "first")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    cx.simulate_input("!");
    repaint(cx);
    let typed = text(cx, &workspace).expect("a note tab");
    assert_eq!(tabs(cx, &workspace), [("a".to_string(), true)]);
    assert_eq!(disk(&fixture, "a.md"), "first");

    let note = cx.read(|app| workspace.read(app).note_for_test().cloned()).expect("a note tab");
    note.update(cx, |note, cx| note.move_to(0, cx));
    click(cx, "editor-mode");
    repaint(cx);

    assert_eq!(editor_modes(cx, &workspace), [Mode::Source]);
    assert_eq!(text(cx, &workspace), Some(typed.clone()), "the text stays");
    assert_eq!(tabs(cx, &workspace), [("a".to_string(), true)], "the edit stays unsaved");
    assert_eq!(disk(&fixture, "a.md"), "first", "nothing is written");

    // The press leaves the keys in the note, at the caret.
    cx.simulate_input("A");
    repaint(cx);
    assert_eq!(text(cx, &workspace), Some(format!("A{typed}")), "typing goes on at the caret");
}

#[gpui::test]
fn the_editor_mode_button_is_only_there_for_a_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("board.canvas", r#"{"nodes":[],"edges":[]}"#)]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);
    assert!(!shown(cx, "editor-mode"), "no tab is open, so there is no note");

    click(cx, "row-0");
    repaint(cx);
    assert!(shown(cx, "editor-mode"), "a note has an editing mode");
    let button = bounds(cx, "editor-mode").center();

    // A press where the button was only lands on what the last frame drew.
    click(cx, "row-1");
    repaint(cx);
    assert_eq!(titles(cx, &workspace), ["a", "board.canvas"]);
    cx.simulate_click(button, Modifiers::none());
    repaint(cx);
    assert_eq!(editor_modes(cx, &workspace), [Mode::LivePreview], "a whiteboard has no editing mode");

    click(cx, "Graph");
    repaint(cx);
    assert_eq!(titles(cx, &workspace), ["a", "board.canvas", "Graph"]);
    cx.simulate_click(button, Modifiers::none());
    repaint(cx);
    assert_eq!(editor_modes(cx, &workspace), [Mode::LivePreview], "neither has the graph");

    click(cx, "tab-0-label");
    repaint(cx);
    assert!(shown(cx, "editor-mode"), "the note brings it back");
}

#[gpui::test]
fn the_button_after_the_tabs_makes_a_new_tab(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);

    click(cx, "new-tab");
    repaint(cx);
    assert_eq!(titles(cx, &workspace), ["a", "New tab"]);
    assert_eq!(active(cx, &workspace), Some(1));
    assert_eq!(active_path(cx, &workspace), None);
}

#[gpui::test]
fn back_and_forward_walk_the_places_the_user_opened(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    assert_eq!(active(cx, &workspace), Some(0));

    click(cx, "row-1");
    repaint(cx);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("b.md"));

    click(cx, "nav-back");
    repaint(cx);
    assert_eq!(active(cx, &workspace), Some(0));
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("a.md"));

    click(cx, "nav-forward");
    repaint(cx);
    assert_eq!(active(cx, &workspace), Some(1));
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("b.md"));

    // Neither key goes past either end.
    click(cx, "nav-forward");
    repaint(cx);
    assert_eq!(active(cx, &workspace), Some(1));
}

#[gpui::test]
fn back_at_the_start_does_nothing_and_forward_reopens_a_closed_tab(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let launch = Launch { open: vec!["a.md".to_string(), "b.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    assert_eq!(titles(cx, &workspace), ["a", "b"]);
    assert_eq!(active(cx, &workspace), Some(1));

    // Nothing before the first place.
    click(cx, "nav-back");
    repaint(cx);
    assert_eq!(active(cx, &workspace), Some(0));
    click(cx, "nav-back");
    repaint(cx);
    assert_eq!(active(cx, &workspace), Some(0));

    // The place forward is still the closed tab: forward opens the file again.
    click(cx, "tab-1-close");
    repaint(cx);
    assert_eq!(titles(cx, &workspace), ["a"]);

    click(cx, "nav-forward");
    repaint(cx);
    assert_eq!(titles(cx, &workspace), ["a", "b"]);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("b.md"));
}

#[gpui::test]
fn opening_a_place_after_back_drops_the_forward_part(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let launch = Launch { open: vec!["a.md".to_string(), "b.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);

    click(cx, "nav-back");
    repaint(cx);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("a.md"));

    click(cx, "row-2");
    repaint(cx);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("c.md"));

    // b is no longer forward: c replaced it.
    click(cx, "nav-forward");
    repaint(cx);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("c.md"));
    click(cx, "nav-back");
    repaint(cx);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("a.md"));
}

#[gpui::test]
fn the_breadcrumb_names_the_folders_and_the_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("folder/sub/Note.md", "one")]);
    let launch = Launch { open: vec!["folder/sub/Note.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    assert_eq!(breadcrumb(cx, &workspace), "folder / sub / Note");

    click(cx, "ribbon-graph");
    repaint(cx);
    assert_eq!(breadcrumb(cx, &workspace), "Graph");
}

#[gpui::test]
fn the_status_box_counts_backlinks_words_and_characters(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "one two"), ("other.md", "see [[note]]")]);
    let launch = Launch { open: vec!["note.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    assert_eq!(status_entries(cx, &workspace), ["1 backlinks", "2 words", "7 characters"]);
    bounds(cx, "status");
}

#[gpui::test]
fn the_status_box_counts_the_cards_of_a_whiteboard(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("c.md", "three"), ("board.canvas", BOARD)]);
    let launch = Launch { open: vec!["board.canvas".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    assert_eq!(status_entries(cx, &workspace), ["4 cards"]);
}

#[gpui::test]
fn the_status_box_counts_the_nodes_and_links_of_the_graph(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "see [[b]]"), ("b.md", "two")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    click(cx, "ribbon-graph");
    repaint(cx);

    let entries = status_entries(cx, &workspace);
    assert_eq!(entries.len(), 2, "{entries:?}");
    let nodes = format!("{} nodes", graph_ids(cx, &workspace).len());
    assert_eq!(entries.first().map(String::as_str), Some(nodes.as_str()));
    assert_eq!(entries.get(1).map(String::as_str), Some("1 links"));
}

#[gpui::test]
fn the_files_and_search_buttons_switch_the_left_panel(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    click(cx, "search-toggle");
    repaint(cx);
    assert!(search_shown(cx, &workspace));

    click(cx, "files-toggle");
    repaint(cx);
    assert!(!search_shown(cx, &workspace));
    assert_eq!(rows(cx, &workspace), ["a.md"]);

    click(cx, "search-toggle");
    repaint(cx);
    assert!(search_shown(cx, &workspace));
}

#[gpui::test]
fn the_left_splitter_resizes_the_sidebar(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    assert_eq!(panel_widths(cx, &workspace), (260, 240));
    let document = document_width(cx);
    let header = bounds(cx, "header-left").size.width;
    let splitter = bounds(cx, "splitter-left").center();

    drag(cx, splitter, point(splitter.x + px(100.), splitter.y));

    assert_eq!(panel_widths(cx, &workspace), (360, 240), "the sidebar takes the room");
    assert_eq!(document_width(cx), document - px(100.), "the document gives it");
    assert_eq!(bounds(cx, "header-left").size.width, header + px(100.), "the header comes along");
    assert_eq!(bounds(cx, "splitter-left").center().x, splitter.x + px(100.));

    // The user makes the panel and the document as narrow as they want, down to what can still be grabbed.
    cx.simulate_resize(size(px(1000.), px(800.)));
    repaint(cx);
    let splitter = bounds(cx, "splitter-left").center();
    drag(cx, splitter, point(splitter.x - px(260.), splitter.y));
    assert_eq!(panel_widths(cx, &workspace), (100, 240));
    let splitter = bounds(cx, "splitter-left").center();
    drag(cx, splitter, point(px(60.), splitter.y));
    assert_eq!(panel_widths(cx, &workspace), (40, 240));
    let splitter = bounds(cx, "splitter-left").center();
    drag(cx, splitter, point(splitter.x + px(498.), splitter.y));
    assert_eq!(panel_widths(cx, &workspace), (538, 240));
    repaint(cx);
    assert_eq!(document_width(cx), px(160.), "the document stays as narrow as the user made it");
    let splitter = bounds(cx, "splitter-left").center();
    drag(cx, splitter, point(px(990.), splitter.y));
    assert_eq!(document_width(cx), px(40.));

    // A double click gives the panel its default width back.
    double_click(cx, "splitter-left");
    repaint(cx);
    assert_eq!(panel_widths(cx, &workspace), (260, 240));
}

#[gpui::test]
fn the_right_splitter_resizes_the_links_panel(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    assert_eq!(panel_widths(cx, &workspace), (260, 240));
    let document = document_width(cx);
    let splitter = bounds(cx, "splitter-right").center();

    // The panel grows away from the document: it is left of its splitter.
    drag(cx, splitter, point(splitter.x - px(100.), splitter.y));

    assert_eq!(panel_widths(cx, &workspace), (260, 340), "the links panel takes the room");
    assert_eq!(document_width(cx), document - px(100.));
    assert_eq!(bounds(cx, "splitter-right").center().x, splitter.x - px(100.));

    cx.simulate_resize(size(px(1000.), px(800.)));
    repaint(cx);
    let splitter = bounds(cx, "splitter-right").center();
    drag(cx, splitter, point(px(990.), splitter.y));
    assert_eq!(panel_widths(cx, &workspace), (260, 40));
    let splitter = bounds(cx, "splitter-right").center();
    drag(cx, splitter, point(px(100.), splitter.y));
    assert_eq!(document_width(cx), px(40.));

    double_click(cx, "splitter-right");
    repaint(cx);
    assert_eq!(panel_widths(cx, &workspace), (260, 240));

    // A hidden links panel has no splitter to drag.
    // A hidden links panel keeps its width, and gives the room to the document.
    let document = document_width(cx);
    click(cx, "links-toggle");
    repaint(cx);
    assert!(!links_shown(cx, &workspace));
    assert_eq!(document_width(cx), document + px(240. + 9.));
    assert_eq!(panel_widths(cx, &workspace).1, 240);
}

#[gpui::test]
fn the_search_panel_and_the_file_tree_share_one_width(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    click(cx, "search-toggle");
    repaint(cx);
    let splitter = bounds(cx, "splitter-left").center();
    drag(cx, splitter, point(splitter.x + px(100.), splitter.y));
    assert_eq!(panel_widths(cx, &workspace).0, 360);

    click(cx, "files-toggle");
    repaint(cx);
    assert_eq!(panel_widths(cx, &workspace).0, 360, "the tree takes the room the search had");
    bounds(cx, "row-0");
}

#[gpui::test]
fn a_panel_is_as_wide_as_the_user_wants_and_gives_way_in_a_narrow_window(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    cx.simulate_resize(size(px(2000.), px(800.)));
    repaint(cx);
    let splitter = bounds(cx, "splitter-right").center();
    drag(cx, splitter, splitter - point(px(900.), px(0.)));
    repaint(cx);
    assert_eq!(panel_widths(cx, &ws), (260, 1140));
    let shown = |cx: &mut VisualTestContext| {
        let (left, right) = (bounds(cx, "splitter-left"), bounds(cx, "splitter-right"));
        (left.right(), right.left(), right.right())
    };

    cx.simulate_resize(size(px(1000.), px(800.)));
    repaint(cx);
    let (left, from, to) = shown(cx);
    assert_eq!(from - left, px(40.), "the document keeps its least width");
    assert!(px(1000.) - to >= px(180.));
    assert_eq!(panel_widths(cx, &ws), (260, 1140), "the width of the user is kept");
    let splitter = bounds(cx, "splitter-left").center();
    drag(cx, splitter, splitter - point(px(30.), px(0.)));
    repaint(cx);
    assert_eq!(panel_widths(cx, &ws), (230, 1140), "dragging the other side preserves the preferred width");

    cx.simulate_resize(size(px(2000.), px(800.)));
    repaint(cx);
    assert_eq!(px(2000.) - shown(cx).2, px(1140.));
}

#[gpui::test]
fn the_panel_widths_live_in_the_settings_file(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    let file = fixture.dir.path().join("olivin").join("settings.json");
    fs::create_dir_all(file.parent().expect("the settings folder")).expect("the settings folder");
    fs::write(&file, r#"{"theme": "dark", "sidebar_width": 300, "links_width": 200}"#).expect("the settings file");
    workspace.update(cx, |workspace, cx| workspace.set_settings_file(file.clone(), cx));
    repaint(cx);
    assert_eq!(panel_widths(cx, &workspace), (300, 200), "the window opens with the saved widths");

    let splitter = bounds(cx, "splitter-left").center();
    drag(cx, splitter, point(splitter.x + px(50.), splitter.y));
    assert_eq!(panel_widths(cx, &workspace), (350, 200));
    let saved = crate::settings::load_from(&file);
    assert_eq!((saved.sidebar_width, saved.links_width), (350., 200.), "a drag keeps the widths");
}

#[gpui::test]
fn dragging_a_tab_moves_it_and_keeps_the_open_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let launch = Launch { open: vec!["a.md".to_string(), "b.md".to_string(), "c.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    click(cx, "tab-1-label");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("b.md"));

    // Dragged past the last tab, the tab goes after it; the note stays open.
    let from = bounds(cx, "tab-0-label").center();
    let after = point(bounds(cx, "new-tab").origin.x - px(20.), from.y);
    drag(cx, from, after);

    assert_eq!(titles(cx, &workspace), ["b", "c", "a"]);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("b.md"), "a drag does not activate a tab");

    // The numbers follow the new order.
    cx.simulate_keystrokes("secondary-1");
    repaint(cx);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("b.md"));
    cx.simulate_keystrokes("secondary-2");
    repaint(cx);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("c.md"));
    cx.simulate_keystrokes("secondary-3");
    repaint(cx);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("a.md"));

    // A press that stays put is still a click.
    click(cx, "tab-1-label");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("c.md"));

    // A drag to the left moves the tab there too.
    let from = bounds(cx, "tab-2-label").center();
    let line = bounds(cx, "tab-0-label");
    drag(cx, from, point(line.origin.x + px(4.), from.y));
    assert_eq!(titles(cx, &workspace), ["a", "b", "c"]);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("c.md"), "a drag does not activate a tab");

    // A drop where the tab already is changes nothing, and activates nothing.
    let from = bounds(cx, "tab-0-label").center();
    let line = bounds(cx, "tab-0-label");
    drag(cx, from, point(line.origin.x + px(4.), from.y));
    assert_eq!(titles(cx, &workspace), ["a", "b", "c"]);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("c.md"), "a drag does not activate a tab");
}

/// The embeds last handed to an editor, in text order.
fn embeds(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<olivin_editor::Embed> {
    cx.read(|app| workspace.read(app).embeds_for_test().iter().map(|(_, embed)| embed.clone()).collect())
}

#[gpui::test]
fn an_opened_note_gets_what_its_embeds_show(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("host.md", "![[target]]\n\n![[pic.png]]\n\ntext ![[target]]"),
        ("target.md", "one"),
        ("pic.png", "png"),
        ("doc.pdf", "pdf"),
    ]);
    let launch = Launch { open: vec!["host.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);

    // The same link twice shows once, and a picture shows its file.
    let shown = embeds(cx, &workspace);
    assert_eq!(shown.len(), 2, "{shown:?}");
    assert_eq!(shown.first(), Some(&Embed::Note { name: "target".to_string(), text: "one".to_string() }));
    let Some(Embed::Image(file)) = shown.get(1) else { panic!("a picture: {shown:?}") };
    assert!(file.ends_with("pic.png"), "{file:?}");

    // Another note that changes on disk reaches the editor that embeds it.
    write(&fixture.root, "target.md", "# Two\n\nbody");
    apply(cx, &workspace, vec![VaultEvent::Changed(path("target.md"))]);
    assert_eq!(
        embeds(cx, &workspace).first(),
        Some(&Embed::Note { name: "target".to_string(), text: "# Two\n\nbody".to_string() })
    );

    // A link typed into the note shows its file's name, at the caret it was typed.
    repaint(cx);
    cx.simulate_input("![[doc.pdf#page=3&height=375]] ");
    repaint(cx);
    assert!(matches!(embeds(cx, &workspace).first(), Some(Embed::View(view)) if view.height == gpui::px(375.)));
}

#[gpui::test]
fn the_quick_switcher_and_the_palette_offer_every_match(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..120).map(|i| format!("match{i:03}.md")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), "")).collect();
    let fixture = Fixture::new(&files);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    cx.simulate_keystrokes("secondary-o");
    repaint(cx);
    cx.simulate_input("match");
    repaint(cx);
    assert_eq!(cx.read(|app| workspace.read(app).switcher_for_test().unwrap().read(app).count_for_test()), 120);
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes("secondary-p");
    repaint(cx);
    assert!(cx.read(|app| workspace.read(app).palette_for_test().unwrap().read(app).rows_for_test().len()) > 50);
}
