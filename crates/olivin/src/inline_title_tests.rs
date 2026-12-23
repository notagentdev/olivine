use std::fs;

use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px};

use super::*;
use crate::root::Launch;
use crate::ui_tests::{
    Fixture, bounds, click, disk, repaint, right_click, row_of, rows, start, status, titles, workspace,
};

const PROPERTIES: &str = "---\ntag: one\n---\n";
const TEXT: &str = "---\ntag: one\n---\nFirst line\nSecond line\n";

fn open<'a>(cx: &'a mut TestAppContext, properties: &str) -> (Fixture, Entity<Workspace>, &'a mut VisualTestContext) {
    let fixture = Fixture::new(&[("a.md", TEXT), ("taken.md", "Unchanged")]);
    let settings = fixture.dir.path().join("settings.json");
    fs::write(&settings, serde_json::json!({"inline_title": true, "properties_in_document": properties}).to_string())
        .unwrap();
    let (root, cx) = start(cx, &fixture, Launch::default());
    cx.update(|window, app| {
        window.activate_window();
        root.update(app, |root, _| root.set_settings_path_for_test(settings));
    });
    click(cx, &format!("vault {}", fixture.root.display()));
    let workspace = workspace(cx, &root);
    click(cx, &row_of(cx, &workspace, "a.md"));
    bounds(cx, "inline-title");
    (fixture, workspace, cx)
}

fn editors(cx: &VisualTestContext, workspace: &Entity<Workspace>) -> (Entity<Editor>, Entity<Editor>) {
    cx.read(|app| {
        let tab = workspace.read(app).tabs.first().unwrap();
        let TabKind::Note(note) = &tab.kind else { panic!("a note tab") };
        (tab.inline_title.as_ref().unwrap().field.clone(), note.clone())
    })
}

fn text(cx: &VisualTestContext, field: &Entity<Editor>) -> String {
    field.read_with(cx, |field, _| field.text().to_owned())
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

fn type_title(cx: &mut VisualTestContext, name: &str) {
    click(cx, "inline-title");
    press(cx, "secondary-a");
    if name.is_empty() {
        press(cx, "backspace");
    } else {
        cx.simulate_input(name);
        repaint(cx);
    }
}

#[gpui::test]
fn inline_title_renames_on_enter_and_blur_and_restores_invalid_or_cancelled_edits(cx: &mut TestAppContext) {
    let (fixture, workspace, cx) = open(cx, "hidden");
    let (field, note) = editors(cx, &workspace);
    assert_eq!(text(cx, &field), "a");
    type_title(cx, "renamed");
    assert_eq!(text(cx, &field), "renamed");
    press(cx, "enter");
    assert_eq!(text(cx, &field), "renamed");
    assert_eq!(titles(cx, &workspace), ["renamed"]);
    assert_eq!(rows(cx, &workspace), ["renamed.md", "taken.md"]);
    assert_eq!(disk(&fixture, "renamed.md"), TEXT);
    assert!(!fixture.root.join("a.md").exists());
    assert_eq!(note.read_with(cx, |note, _| note.cursor()), 0);
    assert!(cx.update(|window, app| note.focus_handle(app).is_focused(window)));

    for (name, key) in [("cancelled", "escape"), ("", "enter"), ("renamed", "enter")] {
        type_title(cx, name);
        press(cx, key);
        assert_eq!(text(cx, &field), "renamed");
        assert_eq!(status(cx, &workspace), None);
        assert!(cx.update(|window, app| note.focus_handle(app).is_focused(window)));
    }
    type_title(cx, "taken");
    press(cx, "enter");
    assert_eq!(text(cx, &field), "renamed");
    let message = status(cx, &workspace).expect("refusal in the status bar");
    assert!(message.contains("cannot rename"), "{message}");
    assert_eq!(disk(&fixture, "taken.md"), "Unchanged");

    type_title(cx, "blurred");
    let title = bounds(cx, "inline-title");
    cx.simulate_click(point(title.left() + px(2.), title.bottom() + px(4.)), Modifiers::none());
    repaint(cx);
    assert_eq!(text(cx, &field), "blurred");
    assert_eq!(titles(cx, &workspace), ["blurred"]);
    assert_eq!(disk(&fixture, "blurred.md"), TEXT);
}

#[gpui::test]
fn inline_title_keys_move_between_the_title_and_first_drawn_line(cx: &mut TestAppContext) {
    let (fixture, workspace, cx) = open(cx, "hidden");
    let (field, note) = editors(cx, &workspace);
    let title = bounds(cx, "inline-title");
    cx.simulate_click(point(title.left() + px(1.), title.bottom() + px(2.)), Modifiers::none());
    repaint(cx);
    assert_eq!(note.read_with(cx, |note, _| note.cursor()), PROPERTIES.len());
    press(cx, "up");
    assert!(cx.update(|window, app| field.focus_handle(app).is_focused(window)));
    assert_eq!(field.read_with(cx, |field, _| field.cursor()), 1);
    cx.simulate_input(" new");
    press(cx, "down");
    assert!(cx.update(|window, app| note.focus_handle(app).is_focused(window)));
    assert_eq!(note.read_with(cx, |note, _| note.cursor()), 0);
    assert_eq!(text(cx, &field), "a new");
    assert_eq!(disk(&fixture, "a new.md"), TEXT);
}

#[gpui::test]
fn inline_title_follows_tree_and_peer_renames_and_is_read_only_in_reading_view(cx: &mut TestAppContext) {
    let (fixture, workspace, cx) = open(cx, "source");
    let (first, note) = editors(cx, &workspace);
    let title = bounds(cx, "inline-title");
    cx.simulate_click(point(title.left() + px(1.), title.bottom() + px(2.)), Modifiers::none());
    repaint(cx);
    assert_eq!(note.read_with(cx, |note, _| note.cursor()), 0, "front matter starts below the title");

    press(cx, "secondary-p");
    cx.simulate_input("Split right");
    repaint(cx);
    press(cx, "enter");
    let second = cx.read(|app| workspace.read(app).tabs.last().unwrap().inline_title.as_ref().unwrap().field.clone());
    assert_ne!(first, second);
    assert_eq!(text(cx, &second), "a");
    click(cx, "tab-0-label");
    repaint(cx);
    right_click(cx, &row_of(cx, &workspace, "a.md"));
    click(cx, "menu-item-9");
    cx.simulate_input("from tree");
    press(cx, "enter");
    assert_eq!(text(cx, &first), "from tree");
    assert_eq!(text(cx, &second), "from tree");

    type_title(cx, "from title");
    press(cx, "enter");
    assert_eq!(text(cx, &first), "from title");
    assert_eq!(text(cx, &second), "from title");
    right_click(cx, "group-1-tab-0-label");
    click(cx, "tab-menu-item-6");
    repaint(cx);
    click(cx, "editor-mode");
    repaint(cx);
    assert_eq!(note.read_with(cx, |note, _| note.mode()), Mode::Source);
    bounds(cx, "inline-title");
    click(cx, "editor-mode");
    repaint(cx);
    assert_eq!(note.read_with(cx, |note, _| note.mode()), Mode::Reading);
    type_title(cx, "ignored");
    press(cx, "enter");
    assert_eq!(text(cx, &first), "from title");
    assert_eq!(disk(&fixture, "from title.md"), TEXT);
}
