//! Headless tests of what a Vim command asks of the app: writing a note, closing its tab, opening another note
//! and the marks of the window.

use std::fs;

use gpui::{Entity, TestAppContext, VisualTestContext};
use serde_json::json;

use crate::root::Launch;
use crate::ui_tests::{Fixture, active_path, disk, opening, repaint, start, titles, workspace};
use crate::workspace::Workspace;

fn open<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    files: &[&str],
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let launch = Launch { open: files.iter().map(|name| format!("{name}.md")).collect(), ..opening(fixture) };
    let (root, cx) = start(cx, fixture, launch);
    let workspace = workspace(cx, &root);
    let file = fixture.dir.path().join("settings.json");
    fs::write(&file, json!({ "vim_keys": true }).to_string()).expect("the settings file");
    workspace.update(cx, |workspace, cx| workspace.set_settings_file(file, cx));
    repaint(cx);
    (workspace, cx)
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    for key in keys.split_whitespace() {
        cx.simulate_keystrokes(key);
        repaint(cx);
    }
}

#[gpui::test]
fn zz_writes_the_note_and_closes_its_tab(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "first")]);
    let (workspace, cx) = open(cx, &fixture, &["a"]);
    press(cx, "A");
    cx.simulate_input(" more");
    press(cx, "escape Z Z");
    assert!(titles(cx, &workspace).is_empty(), "the tab is closed");
    assert_eq!(disk(&fixture, "a.md"), "first more");
}

#[gpui::test]
fn the_line_at_the_foot_writes_the_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "first")]);
    let (workspace, cx) = open(cx, &fixture, &["a"]);
    press(cx, "A");
    cx.simulate_input(" more");
    press(cx, "escape : w enter");
    assert_eq!(titles(cx, &workspace), ["a".to_string()]);
    assert_eq!(disk(&fixture, "a.md"), "first more");
}

#[gpui::test]
fn edit_opens_the_note_it_names(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "first"), ("b.md", "second")]);
    let (workspace, cx) = open(cx, &fixture, &["a"]);
    press(cx, ": e space b enter");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("b.md"));
    press(cx, ": b n enter");
    assert_eq!(titles(cx, &workspace), ["b".to_string(), "a".to_string()]);
}

#[gpui::test]
fn an_upper_case_mark_opens_the_note_it_was_set_in(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "first\nsecond"), ("b.md", "other")]);
    let (workspace, cx) = open(cx, &fixture, &["a"]);
    press(cx, "j m A");
    press(cx, ": e space b enter");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("b.md"));
    press(cx, "' A");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("a.md"));
}
