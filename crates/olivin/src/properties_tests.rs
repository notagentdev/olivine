//! Headless tests of the properties tab: a real window on a vault in a temporary
//! folder, clicked and typed into like a user does.

use std::fs;

use gpui::{Entity, Focusable, TestAppContext, VisualTestContext};
use olivin_core::Edit;

use crate::properties::PropertiesPanel;
use crate::root::Launch;
use crate::settings::{self, RightTab};
use crate::ui_tests::{Fixture, advance, click, disk, opening, repaint, selector, start, text, workspace};
use crate::workspace::Workspace;

const NOTE: &str = "---\ntitle: Hello\ncount: 3\ndone: true\nday: 2026-05-01\nat: 2026-05-01T10:30\ntags:\n  - a\n  - b\nmeta:\n  x: 1\n---\nBody\n";

struct Setup {
    fixture: Fixture,
    workspace: Entity<Workspace>,
}

/// A window on a vault with these files and notes open, the properties tab shown.
fn setup<'a>(cx: &'a mut TestAppContext, files: &[(&str, &str)], open: &[&str]) -> (Setup, &'a mut VisualTestContext) {
    let fixture = Fixture::new(files);
    let launch = Launch { open: open.iter().map(|path| path.to_string()).collect(), ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    // gpui tells a field it lost the focus only while its window is the active one.
    cx.update(|window, _| window.activate_window());
    repaint(cx);
    click(cx, "right-tab-properties");
    repaint(cx);
    (Setup { fixture, workspace }, cx)
}

fn panel(cx: &VisualTestContext, setup: &Setup) -> Entity<PropertiesPanel> {
    cx.read(|app| setup.workspace.read(app).properties_for_test().clone())
}

fn rows(cx: &VisualTestContext, setup: &Setup) -> Vec<(String, &'static str)> {
    let panel = panel(cx, setup);
    cx.read(|app| panel.read(app).rows_for_test())
}

fn note(cx: &VisualTestContext, setup: &Setup) -> String {
    text(cx, &setup.workspace).expect("a note tab")
}

/// Whether the element was drawn at some frame: gpui keeps the bounds of what is gone, so this cannot tell it went.
fn exists(cx: &mut VisualTestContext, key: &str) -> bool {
    cx.debug_bounds(selector(key)).is_some()
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

/// Types `text` into the field, replacing what it had, and presses enter.
fn type_in(cx: &mut VisualTestContext, field: &str, text: &str) {
    click(cx, field);
    repaint(cx);
    press(cx, "secondary-a");
    if text.is_empty() {
        press(cx, "backspace");
    } else {
        cx.simulate_input(text);
        repaint(cx);
    }
    press(cx, "enter");
}

/// Puts the focus into the note, as a click on it does.
fn focus_note(cx: &mut VisualTestContext, setup: &Setup) {
    let editor = cx.read(|app| setup.workspace.read(app).note_for_test().cloned()).expect("a note");
    cx.update(|window, app| window.focus(&editor.read(app).focus_handle(app)));
    repaint(cx);
}

#[gpui::test]
fn a_row_per_property_with_the_control_of_its_type(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", NOTE)], &["a.md"]);
    let expected = [
        ("title", "text"),
        ("count", "number"),
        ("done", "checkbox"),
        ("day", "date"),
        ("at", "datetime"),
        ("tags", "list"),
        ("meta", "other"),
    ];
    assert_eq!(rows(cx, &setup), expected.map(|(key, kind)| (key.to_owned(), kind)));
    for field in ["prop-value-title", "prop-value-count", "prop-value-day", "prop-value-at", "prop-add-tags"] {
        assert!(exists(cx, field), "{field}");
    }
    for control in ["prop-check-done", "prop-chip-tags-0", "prop-chip-tags-1", "prop-other-meta"] {
        assert!(exists(cx, control), "{control}");
    }
    assert!(!exists(cx, "prop-value-meta"), "a mapping is not a field");
    assert!(!exists(cx, "prop-check-title"));
    let tops: Vec<_> = expected
        .iter()
        .map(|(key, _)| f32::from(crate::ui_tests::bounds(cx, &format!("prop-row-{key}")).top()))
        .collect();
    assert!(tops.windows(2).all(|pair| pair[0] < pair[1]), "source order: {tops:?}");
}

#[gpui::test]
fn property_edit_merges_with_external_body_edit(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", NOTE)], &["a.md"]);
    setup
        .workspace
        .update(cx, |ws, cx| ws.set_snapshot_folder(setup.fixture.dir.path().join("copies"), 2_000_000_000, cx));
    type_in(cx, "prop-value-title", "World");
    let outside = NOTE.replace("Body\n", "Outside body\n");
    fs::write(setup.fixture.root.join("a.md"), &outside).unwrap();
    focus_note(cx, &setup);
    press(cx, "secondary-s");
    let expected = outside.replace("title: Hello", "title: World");
    assert_eq!(disk(&setup.fixture, "a.md"), expected);
    assert_eq!(note(cx, &setup), expected);
}

#[gpui::test]
fn body_edit_merges_with_external_property_edit(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", NOTE)], &["a.md"]);
    setup
        .workspace
        .update(cx, |ws, cx| ws.set_snapshot_folder(setup.fixture.dir.path().join("copies"), 2_000_000_000, cx));
    focus_note(cx, &setup);
    press(cx, "secondary-end");
    cx.simulate_input("Local body\n");
    repaint(cx);
    let local = note(cx, &setup);
    assert_eq!(local, format!("{NOTE}Local body\n"));
    let outside = NOTE.replace("title: Hello", "title: Outside");
    fs::write(setup.fixture.root.join("a.md"), &outside).unwrap();
    press(cx, "secondary-s");
    let expected = local.replace("title: Hello", "title: Outside");
    assert_eq!(disk(&setup.fixture, "a.md"), expected);
    assert_eq!(note(cx, &setup), expected);
}

#[gpui::test]
fn edited_datetimes_keep_their_type(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", NOTE)], &["a.md"]);
    type_in(cx, "prop-value-at", "2026-06-03T11:45");
    assert_eq!(note(cx, &setup), NOTE.replace("2026-05-01T10:30", "2026-06-03T11:45"));
    assert!(rows(cx, &setup).contains(&("at".into(), "datetime")));
}

#[gpui::test]
fn blurring_unconfirmed_keys_and_escaping_a_list_item_discard_drafts(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", NOTE)], &["a.md"]);
    for key in ["prop-key-title", "properties-add", "prop-add-tags"] {
        click(cx, key);
        repaint(cx);
        cx.simulate_input("draft");
        repaint(cx);
        if key == "prop-add-tags" {
            press(cx, "escape");
        }
        focus_note(cx, &setup);
        let panel = panel(cx, &setup);
        assert_eq!(cx.read(|app| panel.read(app).editing_for_test()), (None, false));
        assert_eq!(note(cx, &setup), NOTE);
    }
}

#[gpui::test]
fn enter_writes_a_text_as_one_step_of_undo(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", NOTE)], &["a.md"]);
    type_in(cx, "prop-value-title", "World");
    assert_eq!(note(cx, &setup), NOTE.replace("title: Hello", "title: World"));
    focus_note(cx, &setup);
    press(cx, "secondary-z");
    assert_eq!(note(cx, &setup), NOTE);
}

#[gpui::test]
fn a_field_that_loses_the_focus_writes(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", NOTE)], &["a.md"]);
    click(cx, "prop-value-title");
    press(cx, "secondary-a");
    cx.simulate_input("Blur");
    repaint(cx);
    assert_eq!(note(cx, &setup), NOTE, "not on every key");
    click(cx, "document");
    repaint(cx);
    assert_eq!(note(cx, &setup), NOTE.replace("title: Hello", "title: Blur"));
}

#[gpui::test]
fn escape_gives_the_old_value_back(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", NOTE)], &["a.md"]);
    click(cx, "prop-value-title");
    press(cx, "secondary-a");
    cx.simulate_input("nope");
    repaint(cx);
    press(cx, "escape");
    // The field holds the old text again, so leaving it writes nothing.
    click(cx, "document");
    repaint(cx);
    assert_eq!(note(cx, &setup), NOTE);
}

#[gpui::test]
fn a_value_the_type_cannot_hold_is_marked_and_not_written(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", NOTE)], &["a.md"]);
    let panel = panel(cx, &setup);
    type_in(cx, "prop-value-count", "abc");
    assert_eq!(note(cx, &setup), NOTE);
    assert!(cx.read(|app| panel.read(app).error_for_test("count")).0);
    type_in(cx, "prop-value-day", "2026-13-40");
    assert_eq!(note(cx, &setup), NOTE);
    assert!(cx.read(|app| panel.read(app).error_for_test("day")).0);
    // A value it can hold clears the mark and is written as its type.
    type_in(cx, "prop-value-count", "4.5");
    assert_eq!(note(cx, &setup), NOTE.replace("count: 3", "count: 4.5"));
    assert!(!cx.read(|app| panel.read(app).error_for_test("count")).0);
    type_in(cx, "prop-value-day", "2026-06-02");
    assert_eq!(note(cx, &setup), NOTE.replace("count: 3", "count: 4.5").replace("2026-05-01\n", "2026-06-02\n"));
}

#[gpui::test]
fn a_click_on_a_checkbox_flips_it(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", NOTE)], &["a.md"]);
    click(cx, "prop-check-done");
    repaint(cx);
    assert_eq!(note(cx, &setup), NOTE.replace("done: true", "done: false"));
    click(cx, "prop-check-done");
    repaint(cx);
    assert_eq!(note(cx, &setup), NOTE);
}

#[gpui::test]
fn a_list_adds_and_removes_items(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", NOTE), ("b.md", "---\ntags:\n  - x\n---\n")], &["a.md"]);
    type_in(cx, "prop-add-tags", "#c");
    assert_eq!(note(cx, &setup), NOTE.replace("  - b\n", "  - b\n  - c\n"));
    click(cx, "prop-chip-remove-tags-0");
    repaint(cx);
    assert_eq!(note(cx, &setup), NOTE.replace("  - a\n", "").replace("  - b\n", "  - b\n  - c\n"));
}

#[gpui::test]
fn the_last_item_removed_leaves_an_empty_list(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", "---\ntags:\n  - a\n---\nBody")], &["a.md"]);
    click(cx, "prop-chip-remove-tags-0");
    repaint(cx);
    assert_eq!(note(cx, &setup), "---\ntags: []\n---\nBody");
}

#[gpui::test]
fn a_key_is_renamed_or_refused(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", NOTE)], &["a.md"]);
    let panel = panel(cx, &setup);
    click(cx, "prop-key-title");
    repaint(cx);
    press(cx, "secondary-a");
    cx.simulate_input("count");
    repaint(cx);
    press(cx, "enter");
    assert_eq!(note(cx, &setup), NOTE, "a key the note has");
    assert!(cx.read(|app| panel.read(app).error_for_test("title")).1);
    assert!(exists(cx, "prop-key-field-title"), "the field stays");
    press(cx, "secondary-a");
    cx.simulate_input("name");
    repaint(cx);
    press(cx, "enter");
    assert_eq!(note(cx, &setup), NOTE.replace("title: Hello", "name: Hello"));
    assert_eq!(rows(cx, &setup).first().map(|row| row.0.as_str()), Some("name"));
    assert_eq!(cx.read(|app| panel.read(app).editing_for_test()), (None, false));
}

#[gpui::test]
fn an_empty_key_is_refused(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", NOTE)], &["a.md"]);
    let panel = panel(cx, &setup);
    click(cx, "prop-key-title");
    repaint(cx);
    press(cx, "secondary-a");
    press(cx, "backspace");
    press(cx, "enter");
    assert_eq!(note(cx, &setup), NOTE);
    assert!(cx.read(|app| panel.read(app).error_for_test("title")).1);
    press(cx, "escape");
    advance(cx, 10);
    assert_eq!(cx.read(|app| panel.read(app).editing_for_test()), (None, false));
}

#[gpui::test]
fn the_cross_of_a_row_removes_the_property(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", NOTE), ("b.md", "---\nk: v\n---\nBody")], &["a.md", "b.md"]);
    click(cx, "tab-0-label");
    repaint(cx);
    click(cx, "prop-remove-title");
    repaint(cx);
    assert_eq!(note(cx, &setup), NOTE.replace("title: Hello\n", ""));
    click(cx, "tab-1-label");
    repaint(cx);
    click(cx, "prop-remove-k");
    repaint(cx);
    assert_eq!(note(cx, &setup), "Body");
    assert!(exists(cx, "properties-none"));
}

#[gpui::test]
fn add_property_makes_a_text_and_focuses_its_value(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", "Body\n")], &["a.md"]);
    assert!(exists(cx, "properties-none"));
    click(cx, "properties-add");
    repaint(cx);
    // The new key field has the focus.
    cx.simulate_input("status");
    repaint(cx);
    press(cx, "enter");
    assert_eq!(note(cx, &setup), "---\nstatus: \"\"\n---\nBody\n");
    assert_eq!(rows(cx, &setup), [("status".to_owned(), "text")]);
    // The focus went to its value.
    cx.simulate_input("open");
    repaint(cx);
    press(cx, "enter");
    assert_eq!(note(cx, &setup), "---\nstatus: open\n---\nBody\n");
}

#[gpui::test]
fn add_property_makes_a_list_of_the_keys_that_are_lists(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", "---\nk: v\n---\n")], &["a.md"]);
    click(cx, "properties-add");
    repaint(cx);
    cx.simulate_input("tags");
    repaint(cx);
    press(cx, "enter");
    assert_eq!(note(cx, &setup), "---\nk: v\ntags: []\n---\n");
    cx.simulate_input("#x");
    repaint(cx);
    press(cx, "enter");
    assert_eq!(note(cx, &setup), "---\nk: v\ntags:\n  - x\n---\n");
    // A key the note has is refused, and escape closes the row.
    click(cx, "properties-add");
    repaint(cx);
    cx.simulate_input("k");
    repaint(cx);
    press(cx, "enter");
    assert!(cx.read(|app| panel(cx, &setup).read(app).new_error_for_test()));
    press(cx, "escape");
    let panel = panel(cx, &setup);
    assert_eq!(cx.read(|app| panel.read(app).editing_for_test()), (None, false));
}

#[gpui::test]
fn tab_goes_to_the_next_field(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", NOTE)], &["a.md"]);
    click(cx, "prop-value-title");
    press(cx, "secondary-a");
    cx.simulate_input("Tabbed");
    repaint(cx);
    press(cx, "tab");
    // Leaving the field wrote it, and the next one has the focus.
    assert_eq!(note(cx, &setup), NOTE.replace("title: Hello", "title: Tabbed"));
    press(cx, "secondary-a");
    cx.simulate_input("9");
    repaint(cx);
    press(cx, "enter");
    assert_eq!(note(cx, &setup), NOTE.replace("title: Hello", "title: Tabbed").replace("count: 3", "count: 9"));
}

#[gpui::test]
fn typing_in_the_note_changes_the_panel_after_the_delay(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", "---\ntitle: a\n---\nBody")], &["a.md"]);
    assert_eq!(rows(cx, &setup).len(), 1);
    let editor = cx.read(|app| setup.workspace.read(app).note_for_test().cloned()).expect("a note");
    editor.update(cx, |editor, cx| editor.edit(&Edit { range: 13..13, text: "k: v\n".into() }, cx));
    cx.run_until_parked();
    advance(cx, 100);
    assert_eq!(rows(cx, &setup).len(), 1, "not before the delay");
    advance(cx, 150);
    assert_eq!(rows(cx, &setup).len(), 2);
}

#[gpui::test]
fn nothing_is_read_while_the_tab_is_not_shown(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", "---\ntitle: a\n---\nBody")], &["a.md"]);
    click(cx, "right-tab-links");
    repaint(cx);
    let editor = cx.read(|app| setup.workspace.read(app).note_for_test().cloned()).expect("a note");
    editor.update(cx, |editor, cx| editor.edit(&Edit { range: 13..13, text: "k: v\n".into() }, cx));
    cx.run_until_parked();
    advance(cx, 400);
    assert_eq!(rows(cx, &setup).len(), 1, "still what it showed");
    click(cx, "right-tab-properties");
    repaint(cx);
    assert_eq!(rows(cx, &setup).len(), 2);
}

#[gpui::test]
fn the_fourth_tab_is_shown_and_kept(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", NOTE)]);
    let file = fixture.dir.path().join("settings.json");
    let launch = Launch { open: vec!["a.md".into()], ..opening(&fixture) };
    {
        let (root, cx) = start(cx, &fixture, launch.clone());
        let id = workspace(cx, &root);
        id.update(cx, |workspace, cx| workspace.set_settings_file(file.clone(), cx));
        click(cx, "right-tab-properties");
        repaint(cx);
        assert_eq!(cx.read(|app| id.read(app).right_tab_for_test()), RightTab::Properties);
        assert!(exists(cx, "prop-value-title"));
        assert_eq!(settings::load_from(&file).right_tab, RightTab::Properties);
        assert!(std::fs::read_to_string(&file).expect("settings").contains("\"right_tab\": \"properties\""));
    }
    let (root, cx) = start(cx, &fixture, launch);
    let id = workspace(cx, &root);
    id.update(cx, |workspace, cx| workspace.set_settings_file(file, cx));
    repaint(cx);
    assert!(exists(cx, "prop-value-title"), "shown again after a restart");
}

#[gpui::test]
fn the_panel_follows_the_active_tab(cx: &mut TestAppContext) {
    let files = [("a.md", "---\nk: v\n---\n"), ("b.md", "---\nn: 1\n---\n"), ("board.canvas", "")];
    let (setup, cx) = setup(cx, &files, &["a.md", "b.md", "board.canvas"]);
    // The board is the tab the vault opened last.
    assert!(exists(cx, "properties-no-note"));
    assert!(cx.read(|app| panel(cx, &setup).read(app).note_for_test().is_none()));
    click(cx, "tab-0-label");
    repaint(cx);
    assert_eq!(rows(cx, &setup), [("k".to_owned(), "text")]);
    click(cx, "tab-1-label");
    repaint(cx);
    assert_eq!(rows(cx, &setup), [("n".to_owned(), "number")]);
    click(cx, "tab-2-label");
    repaint(cx);
    assert!(exists(cx, "properties-no-note"));
    assert!(rows(cx, &setup).is_empty());
    let _ = &setup.fixture;
}
