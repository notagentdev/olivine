//! Headless tests of the footnotes panel: a real window on a vault in a
//! temporary folder, clicked and typed into the way a user does. The rows are
//! worked out in `footnotes.rs`, which tests them on their own texts.

use gpui::{Entity, Focusable, TestAppContext};

use crate::footnotes::rows;
use crate::root::Launch;
use crate::settings::{self, RightTab};
use crate::ui_tests::{Fixture, advance, bounds, click, opening, repaint, start, text, workspace};
use crate::workspace::Workspace;

/// The rows of the panel: the label, the text drawn under it, whether the
/// footnote is unused.
fn panel_rows(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<(String, String, bool)> {
    let panel = cx.read(|app| workspace.read(app).footnotes_for_test().clone());
    cx.read(|app| panel.read(app).rows_for_test())
}

/// The rows of a text, as the tests of the panel write them down.
fn rows_of(text: &str) -> Vec<(String, String, bool)> {
    rows(text).into_iter().map(|row| (row.label.clone(), row.shown().to_owned(), row.unused())).collect()
}

/// How many times the rows were worked out since the workspace opened.
fn computed(cx: &TestAppContext, workspace: &Entity<Workspace>) -> usize {
    let panel = cx.read(|app| workspace.read(app).footnotes_for_test().clone());
    cx.read(|app| panel.read(app).computed_for_test())
}

/// How many rows the last frame drew, for a note too long to draw at once.
fn drawn(cx: &TestAppContext, workspace: &Entity<Workspace>) -> usize {
    let panel = cx.read(|app| workspace.read(app).footnotes_for_test().clone());
    cx.read(|app| panel.read(app).drawn_for_test())
}

fn right_tab(cx: &TestAppContext, workspace: &Entity<Workspace>) -> RightTab {
    cx.read(|app| workspace.read(app).right_tab_for_test())
}

/// A note with two footnotes, each defined and referred to.
const TWO: &str = "a[^1] b[^note]\n\n[^1]: one\n[^note]: two\n";

#[gpui::test]
fn the_rows_are_the_definitions_in_the_order_of_the_note() {
    assert_eq!(
        rows_of(TWO),
        vec![("1".to_string(), "one".to_string(), false), ("note".to_string(), "two".to_string(), false)]
    );
}

#[gpui::test]
fn a_definition_of_several_lines_shows_its_first_line() {
    let text = "a[^1]\n\n[^1]: one\n    two\n    three\n";
    assert_eq!(rows_of(text), vec![("1".to_string(), "one".to_string(), false)]);
}

#[gpui::test]
fn an_undefined_footnote_is_last_and_an_unused_one_is_marked() {
    assert_eq!(
        rows_of("a[^1] [^x]\n\n[^1]: one\n[^2]: two\n"),
        vec![
            ("1".to_string(), "one".to_string(), false),
            ("2".to_string(), "two".to_string(), true),
            ("x".to_string(), "No definition".to_string(), false),
        ]
    );
}

#[gpui::test]
fn a_label_is_compared_without_case() {
    assert_eq!(rows_of("a[^A]\n\n[^a]: text\n"), vec![("a".to_string(), "text".to_string(), false)]);
}

#[gpui::test]
fn a_footnote_in_code_is_no_footnote() {
    assert!(rows_of("```\n[^1]\n```\n").is_empty(), "a code block");
    assert!(rows_of("`[^1]`\n").is_empty(), "inline code");
}

#[gpui::test]
fn the_fifth_tab_shows_the_panel_and_the_settings_keep_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", TWO)]);
    let dir = tempfile::tempdir().expect("a temporary folder");
    let file = dir.path().join("olivin").join("settings.json");
    {
        let (root, cx) = start(cx, &fixture, opening(&fixture));
        let id = workspace(cx, &root);
        let path = file.clone();
        id.update(cx, |workspace, cx| workspace.set_settings_file(path, cx));
        click(cx, "row-0");
        repaint(cx);
        click(cx, "right-tab-footnotes");
        repaint(cx);
        assert_eq!(right_tab(cx, &id), RightTab::Footnotes);
        assert_eq!(panel_rows(cx, &id).len(), 2);
        bounds(cx, "footnote-row-0");
        assert!(
            bounds(cx, "footnote-row-0").origin.y > bounds(cx, "right-tab-footnotes").origin.y,
            "the rows are under the strip of tabs"
        );
        assert_eq!(settings::load_from(&file).right_tab, RightTab::Footnotes, "the tab is kept");
    }

    // A window opened later on the same file shows the tab it kept.
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let id = workspace(cx, &root);
    id.update(cx, |workspace, cx| workspace.set_settings_file(file, cx));
    click(cx, "row-0");
    repaint(cx);
    assert_eq!(right_tab(cx, &id), RightTab::Footnotes);
    bounds(cx, "footnote-row-0");
}

#[gpui::test]
fn a_row_goes_to_the_definition_and_its_button_to_the_reference(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", TWO)]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let id = workspace(cx, &root);
    click(cx, "right-tab-footnotes");
    repaint(cx);

    click(cx, "footnote-row-1");
    repaint(cx);
    cx.simulate_input("X");
    repaint(cx);
    assert_eq!(text(cx, &id).as_deref(), Some("a[^1] b[^note]\n\n[^1]: one\n[^note]: Xtwo\n"));

    click(cx, "footnote-reference-0");
    repaint(cx);
    cx.simulate_input("Y");
    repaint(cx);
    assert_eq!(
        text(cx, &id).as_deref(),
        Some("aY[^1] b[^note]\n\n[^1]: one\n[^note]: Xtwo\n"),
        "the caret is at the first reference"
    );
}

#[gpui::test]
fn a_row_without_a_definition_goes_to_its_reference(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "here [^x] and [^x]\n")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let id = workspace(cx, &root);
    click(cx, "right-tab-footnotes");
    repaint(cx);
    assert_eq!(panel_rows(cx, &id), vec![("x".to_string(), "No definition".to_string(), false)]);

    click(cx, "footnote-row-0");
    repaint(cx);
    cx.simulate_input("X");
    repaint(cx);
    assert_eq!(text(cx, &id).as_deref(), Some("here X[^x] and [^x]\n"), "at its first reference");
}

#[gpui::test]
fn a_new_definition_reaches_the_panel_after_300_ms(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "a[^1]\n\n[^1]: one")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let id = workspace(cx, &root);
    click(cx, "right-tab-footnotes");
    repaint(cx);
    assert_eq!(panel_rows(cx, &id).len(), 1);

    click(cx, "footnote-row-0");
    repaint(cx);
    cx.simulate_keystrokes("end");
    cx.simulate_input("\n[^2]: two");
    repaint(cx);
    assert_eq!(panel_rows(cx, &id).len(), 1, "not on every key");

    advance(cx, 350);
    assert_eq!(
        panel_rows(cx, &id),
        vec![("1".to_string(), "one".to_string(), false), ("2".to_string(), "two".to_string(), true)]
    );
}

#[gpui::test]
fn another_note_shows_its_rows_and_a_board_shows_none(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", TWO), ("b.md", "b[^other]\n\n[^other]: three\n")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let id = workspace(cx, &root);
    click(cx, "right-tab-footnotes");
    repaint(cx);
    assert_eq!(panel_rows(cx, &id).len(), 2);

    click(cx, "row-1");
    repaint(cx);
    assert_eq!(panel_rows(cx, &id), vec![("other".to_string(), "three".to_string(), false)]);

    click(cx, "tab-0-label");
    repaint(cx);
    assert_eq!(panel_rows(cx, &id).len(), 2);

    // A whiteboard is no note: there are no footnotes to show.
    cx.simulate_keystrokes("secondary-shift-n");
    repaint(cx);
    assert!(panel_rows(cx, &id).is_empty());
    bounds(cx, "no-footnotes");
}

#[gpui::test]
fn frames_and_keys_that_change_nothing_work_out_no_rows(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", TWO)]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let id = workspace(cx, &root);
    click(cx, "right-tab-footnotes");
    repaint(cx);
    let worked_out = computed(cx, &id);
    for _ in 0..20 {
        repaint(cx);
    }
    assert_eq!(computed(cx, &id), worked_out, "20 frames work out nothing");

    // A key while another tab of the right panel is shown works out nothing either.
    click(cx, "right-tab-links");
    repaint(cx);
    let before = text(cx, &id);
    cx.simulate_input("X");
    repaint(cx);
    advance(cx, 350);
    assert_ne!(text(cx, &id), before, "the key went into the note");
    assert_eq!(computed(cx, &id), worked_out, "the footnote rows are not worked out for it");
}

#[gpui::test]
fn a_note_of_5000_footnotes_draws_only_the_rows_on_screen(cx: &mut TestAppContext) {
    let note: String = (0..5000).map(|index| format!("[^{index}]: text {index}\n")).collect();
    let fixture = Fixture::new(&[("a.md", &note)]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let id = workspace(cx, &root);
    click(cx, "right-tab-footnotes");
    repaint(cx);

    assert_eq!(panel_rows(cx, &id).len(), 5000, "every footnote has a row");
    let shown = drawn(cx, &id);
    assert!(shown > 1 && shown < 100, "{shown} rows drawn of 5000");
}

#[test]
fn inline_footnotes_keep_source_order_without_colliding_with_named_notes() {
    let source = "^[one] [^1]\n\n[^1]: named\n\n^[two [nested]]\n\n`^[skip]` \\^[skip]";
    assert_eq!(
        rows_of(source),
        vec![
            ("^1".into(), "one".into(), false),
            ("1".into(), "named".into(), false),
            ("^2".into(), "two [nested]".into(), false)
        ]
    );
}

#[gpui::test]
fn editing_an_inline_footnote_validates_the_body_and_is_undoable(cx: &mut TestAppContext) {
    let source = "Intro ^[first] end\n";
    let fixture = Fixture::new(&[("a.md", source)]);
    let launch = Launch { open: vec!["a.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let id = workspace(cx, &root);
    click(cx, "right-tab-footnotes");
    repaint(cx);
    click(cx, "footnote-edit-0");
    repaint(cx);
    cx.simulate_input("bad] tail");
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(text(cx, &id).as_deref(), Some(source));
    let panel = id.read_with(cx, |ws, _| ws.footnotes_for_test().clone());
    assert!(panel.read_with(cx, |panel, _| panel.editing_for_test()));
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("l’été");
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(text(cx, &id).as_deref(), Some("Intro ^[l’été] end\n"));
    assert!(!panel.read_with(cx, |panel, _| panel.editing_for_test()));
    cx.update(|window, app| {
        let source = id.read(app).note_for_test().unwrap();
        assert!(source.focus_handle(app).is_focused(window));
    });
    cx.simulate_keystrokes("secondary-z");
    repaint(cx);
    assert_eq!(text(cx, &id).as_deref(), Some(source));
}

#[gpui::test]
fn the_footnote_panel_cancels_or_saves_a_definition_and_keeps_adjacent_text(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", TWO)]);
    let launch = Launch { open: vec!["a.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let id = workspace(cx, &root);
    click(cx, "right-tab-footnotes");
    repaint(cx);
    for cancel in ["footnote-cancel", "escape"] {
        click(cx, "footnote-edit-0");
        repaint(cx);
        cx.simulate_input("discarded");
        if cancel == "escape" {
            cx.simulate_keystrokes("escape");
        } else {
            click(cx, cancel);
        }
        repaint(cx);
        assert_eq!(text(cx, &id).as_deref(), Some(TWO));
        assert!(!cx.read(|app| id.read(app).footnotes_for_test().read(app).editing_for_test()));
    }
    click(cx, "footnote-edit-0");
    repaint(cx);
    cx.simulate_input("new");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("continued");
    click(cx, "footnote-save");
    repaint(cx);
    assert_eq!(text(cx, &id).as_deref(), Some("a[^1] b[^note]\n\n[^1]: new\n    continued\n[^note]: two\n"));
}

#[gpui::test]
fn editing_an_inline_footnote_never_overwrites_a_newer_definition(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "Intro ^[first] end\n")]);
    let launch = Launch { open: vec!["a.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let id = workspace(cx, &root);
    click(cx, "right-tab-footnotes");
    repaint(cx);
    click(cx, "footnote-edit-0");
    repaint(cx);
    cx.simulate_input("draft");
    let source = cx.read(|app| id.read(app).note_for_test().unwrap().clone());
    let updated = "Intro ^[newer] end\n";
    source.update(cx, |editor, cx| editor.set_text(updated.to_owned(), cx));
    repaint(cx);
    click(cx, "footnote-save");
    repaint(cx);
    assert_eq!(text(cx, &id).as_deref(), Some(updated));
    bounds(cx, "footnote-cancel");
    click(cx, "footnote-cancel");
    repaint(cx);
    assert_eq!(text(cx, &id).as_deref(), Some(updated));
}
