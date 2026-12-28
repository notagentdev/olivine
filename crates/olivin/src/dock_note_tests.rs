//! Headless tests of the note beside the document: a real window on a vault in a temporary folder.
//!
//! Every test drives the window the way a user does, through the command palette, clicks and keys, and reads the
//! result back from the workspace: the note of the dock is one of the tabs, so the tests check that the tab and its
//! save path go on while the dock shows it.

use gpui::{Entity, Focusable, TestAppContext, VisualTestContext, px, size};
use olivin_editor::Editor;

use crate::root::Launch;
use crate::ui_tests::{
    Fixture, active_path, advance, bounds, click, disk, opening, path, repaint, start, status, text, titles, workspace,
};
use crate::workspace::Workspace;

fn open<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    files: &[&str],
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let launch = Launch { open: files.iter().map(|name| format!("{name}.md")).collect(), ..opening(fixture) };
    let (root, cx) = start(cx, fixture, launch);
    cx.simulate_resize(size(px(1260.), px(800.)));
    repaint(cx);
    (workspace(cx, &root), cx)
}

fn keys(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

/// Runs a command of the palette by its title, as the user does.
fn command(cx: &mut VisualTestContext, title: &str) {
    keys(cx, "secondary-p");
    cx.simulate_input(title);
    repaint(cx);
    keys(cx, "enter");
}

fn dock(cx: &mut VisualTestContext) {
    command(cx, "Dock this note beside the document");
}

/// The path of the note of the dock, as the dock's header reads it.
fn docked(cx: &TestAppContext, ws: &Entity<Workspace>) -> Option<String> {
    ws.read_with(cx, |ws, _| ws.dock_note_for_test())
}

/// The editor the dock draws.
fn dock_view(cx: &TestAppContext, ws: &Entity<Workspace>) -> Option<Entity<Editor>> {
    ws.read_with(cx, |ws, _| ws.dock_note_view_for_test())
}

fn note_views(cx: &TestAppContext, ws: &Entity<Workspace>) -> Vec<Entity<Editor>> {
    ws.read_with(cx, |ws, _| ws.note_views_for_test())
}

fn panel_note(cx: &TestAppContext, ws: &Entity<Workspace>) -> Option<String> {
    ws.read_with(cx, |ws, _| ws.panel_note_for_test())
}

fn dock_is_drawn(cx: &mut VisualTestContext, ws: &Entity<Workspace>) -> bool {
    // A selector can still carry the bounds of an earlier frame.
    cx.update(|window, cx| ws.update(cx, |ws, cx| ws.dock_row_for_test(window, cx)))
}

fn fixture() -> Fixture {
    Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")])
}

#[gpui::test]
fn the_command_puts_the_note_of_the_document_beside_it(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));
    let views = note_views(cx, &ws);
    assert_eq!(views.len(), 2);

    dock(cx);

    assert_eq!(docked(cx, &ws).as_deref(), Some("b"), "the dock shows the note that was in the document");
    assert_eq!(titles(cx, &ws), ["a", "b"], "the tab of the note stays where it was");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"), "its neighbour takes the document");
    assert_eq!(text(cx, &ws).as_deref(), Some("one"));

    bounds(cx, "dock-note-body");
    bounds(cx, "dock-note-title");
    bounds(cx, "dock-note-centre");
    bounds(cx, "dock-note-close");

    assert_eq!(note_views(cx, &ws), views, "the dock drew no copy of the editor");
    assert_eq!(dock_view(cx, &ws).as_ref(), views.get(1), "the dock draws the editor of the tab of the note");
}

#[gpui::test]
fn the_note_of_the_dock_saves_along_the_usual_path_of_a_tab(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    dock(cx);
    assert_eq!(docked(cx, &ws).as_deref(), Some("b"));
    let view = dock_view(cx, &ws).expect("the dock draws the note");

    // The keyboard goes to the note of the dock, as it would to any tab.
    cx.update(|window, app| {
        view.update(app, |view, cx| {
            window.focus(&view.focus_handle(cx));
            view.move_to_end(cx);
        })
    });
    repaint(cx);
    cx.simulate_input(" more");
    repaint(cx);
    advance(cx, 1_200);

    assert_eq!(disk(&fixture, "b.md"), "two more", "the note of the dock took the typing");
    assert_eq!(disk(&fixture, "a.md"), "one", "the note of the document was left alone");
    assert_eq!(ws.read_with(cx, |ws, _| ws.note_writes_for_test()), 1, "the ordinary save wrote the note");
}

#[gpui::test]
fn a_click_in_the_dock_gives_the_keyboard_to_its_note(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (_ws, cx) = open(cx, &fixture, &["a", "b"]);
    dock(cx);

    click(cx, "dock-note-body");
    repaint(cx);
    cx.simulate_input("more");
    repaint(cx);
    advance(cx, 1_200);

    assert_ne!(disk(&fixture, "b.md"), "two", "the click focused the note of the dock");
    assert_eq!(disk(&fixture, "a.md"), "one", "the note of the document took nothing");
}

#[gpui::test]
fn the_button_of_the_dock_returns_the_note_to_the_document(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    dock(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));

    click(cx, "dock-note-centre");
    repaint(cx);

    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"), "the note is back in the document");
    assert_eq!(text(cx, &ws).as_deref(), Some("two"));
    assert_eq!(docked(cx, &ws), None);
    assert!(!dock_is_drawn(cx, &ws), "the dock went away");
    assert_eq!(titles(cx, &ws), ["a", "b"], "no tab was closed or made");
}

#[gpui::test]
fn closing_the_dock_keeps_the_tab_of_its_note(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    dock(cx);
    assert!(dock_is_drawn(cx, &ws));

    click(cx, "dock-note-close");
    repaint(cx);

    assert_eq!(docked(cx, &ws), None);
    assert!(!dock_is_drawn(cx, &ws));
    assert_eq!(titles(cx, &ws), ["a", "b"], "the note keeps its tab");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
}

#[gpui::test]
fn the_tab_of_the_note_of_the_dock_brings_it_back_to_the_document(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    dock(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));

    click(cx, "tab-1-label");
    repaint(cx);

    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));
    assert_eq!(docked(cx, &ws), None, "a note cannot stand in the dock and in the document at once");
    assert!(!dock_is_drawn(cx, &ws));
}

#[gpui::test]
fn closing_the_tab_of_the_note_of_the_dock_empties_the_dock(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    dock(cx);

    click(cx, "tab-1-close");
    repaint(cx);

    assert_eq!(docked(cx, &ws), None);
    assert!(!dock_is_drawn(cx, &ws));
    assert_eq!(titles(cx, &ws), ["a"]);
}

#[gpui::test]
fn another_note_replaces_the_note_of_the_dock(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    dock(cx);
    assert_eq!(docked(cx, &ws).as_deref(), Some("b"));

    // The command takes the note in the document: `a`, since `b` left for the dock.
    dock(cx);

    assert_eq!(docked(cx, &ws).as_deref(), Some("a"));
    assert_eq!(titles(cx, &ws), ["a", "b"], "the first note of the dock keeps its tab");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"), "the notes changed places");
    assert_eq!(text(cx, &ws).as_deref(), Some("two"));
    bounds(cx, "dock-note-body");
}

#[gpui::test]
fn a_note_alone_in_its_group_leaves_a_new_tab_and_comes_back(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (ws, cx) = open(cx, &fixture, &["a"]);

    dock(cx);

    assert_eq!(docked(cx, &ws).as_deref(), Some("a"));
    assert_eq!(titles(cx, &ws), ["a", "New tab"], "the document needed a tab of its own");
    assert_eq!(active_path(cx, &ws), None);
    assert_eq!(panel_note(cx, &ws).as_deref(), Some("a.md"), "the panels describe the note of the dock");

    click(cx, "dock-note-centre");
    repaint(cx);

    assert_eq!(titles(cx, &ws), ["a"], "the new tab went with the note back to the document");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
    assert_eq!(docked(cx, &ws), None);
}

#[gpui::test]
fn a_window_without_a_note_says_there_is_none(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    cx.simulate_resize(size(px(1260.), px(800.)));
    repaint(cx);
    let ws = workspace(cx, &root);
    assert!(note_views(cx, &ws).is_empty());

    dock(cx);

    assert_eq!(docked(cx, &ws), None);
    assert!(!dock_is_drawn(cx, &ws));
    let message = status(cx, &ws).unwrap_or_default();
    assert!(message.contains("no note"), "the status bar said {message:?}");
}

#[gpui::test]
fn the_title_of_the_dock_follows_the_rename_of_its_note(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    dock(cx);
    assert_eq!(docked(cx, &ws).as_deref(), Some("b"));

    ws.update(cx, |ws, cx| {
        ws.relocate_result(&path("b.md"), &path("renamed.md"), "rename", cx).expect("a renamed note")
    });
    repaint(cx);

    assert_eq!(docked(cx, &ws).as_deref(), Some("renamed"), "the header of the dock reads the tab every frame");
    assert_eq!(disk(&fixture, "renamed.md"), "two", "the note of the dock is still its own file");
    bounds(cx, "dock-note-title");
    bounds(cx, "dock-note-body");
}
