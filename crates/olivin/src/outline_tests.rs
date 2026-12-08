//! Headless tests of the right panel's tabs and of the outline: a real window on
//! a vault in a temporary folder, clicked and typed into the way a user does.
//! The outline's rows are computed in `outline.rs`, which tests them on their own.

use gpui::{Entity, TestAppContext, point, px};

use crate::root::Launch;
use crate::settings::{self, RightTab};
use crate::ui_tests::{
    Fixture, advance, bounds, click, drag, links_shown, opening, panel_widths, repaint, start, text, workspace,
};
use crate::workspace::Workspace;

/// The rows of the outline: the text of each heading and how far it is indented.
fn rows(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<(String, usize)> {
    let panel = cx.read(|app| workspace.read(app).outline_for_test().clone());
    cx.read(|app| panel.read(app).rows_for_test())
}

/// What the rows of a note are, as the tests write them down.
fn rows_of(texts: &[(&str, usize)]) -> Vec<(String, usize)> {
    texts.iter().map(|(text, depth)| ((*text).to_string(), *depth)).collect()
}

/// How many rows the last frame drew, for a note too long to draw at once.
fn drawn(cx: &TestAppContext, workspace: &Entity<Workspace>) -> usize {
    let panel = cx.read(|app| workspace.read(app).outline_for_test().clone());
    cx.read(|app| panel.read(app).drawn_for_test())
}

/// The note whose headings the outline shows.
fn note(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<String> {
    let panel = cx.read(|app| workspace.read(app).outline_for_test().clone());
    cx.read(|app| panel.read(app).note_for_test())
}

/// Whether the heading at `index` in the note is folded away.
fn folded(cx: &TestAppContext, workspace: &Entity<Workspace>, index: usize) -> bool {
    let panel = cx.read(|app| workspace.read(app).outline_for_test().clone());
    cx.read(|app| panel.read(app).folded_for_test(index))
}

fn right_tab(cx: &TestAppContext, workspace: &Entity<Workspace>) -> RightTab {
    cx.read(|app| workspace.read(app).right_tab_for_test())
}

#[gpui::test]
fn the_outline_tab_lists_the_headings_indented_by_level(cx: &mut TestAppContext) {
    // The highest level of this note is `##`, so its `##` rows stand at the left.
    let fixture = Fixture::new(&[("a.md", "## Alpha\n### One\n### Two\n## Beta\n")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let id = workspace(cx, &root);
    repaint(cx);
    bounds(cx, "backlinks-heading");

    click(cx, "right-tab-outline");
    repaint(cx);
    assert_eq!(right_tab(cx, &id), RightTab::Outline);
    assert_eq!(rows(cx, &id), rows_of(&[("Alpha", 0), ("One", 1), ("Two", 1), ("Beta", 0)]));
    bounds(cx, "outline-row-0");
    bounds(cx, "outline-row-3");
    assert!(
        bounds(cx, "outline-row-0").origin.y > bounds(cx, "right-tab-outline").origin.y,
        "the rows are under the strip of tabs"
    );

    // Back to the links panel: it is the panel it was.
    click(cx, "right-tab-links");
    repaint(cx);
    assert_eq!(right_tab(cx, &id), RightTab::Links);
    bounds(cx, "backlinks-heading");
}

#[gpui::test]
fn a_heading_row_puts_the_caret_on_that_heading(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "## Alpha\n## Beta\n## Gamma\n")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let id = workspace(cx, &root);
    click(cx, "right-tab-outline");
    repaint(cx);

    click(cx, "outline-row-1");
    repaint(cx);
    cx.simulate_input("new ");
    repaint(cx);
    assert_eq!(
        text(cx, &id).as_deref(),
        Some("## Alpha\nnew ## Beta\n## Gamma\n"),
        "the typing went in at the heading"
    );
}

#[gpui::test]
fn a_typed_heading_reaches_the_outline_after_300_ms(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "## One\n")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let id = workspace(cx, &root);
    click(cx, "right-tab-outline");
    repaint(cx);
    assert_eq!(rows(cx, &id), rows_of(&[("One", 0)]));

    // The row puts the caret at the start of the note, where the heading goes.
    click(cx, "outline-row-0");
    repaint(cx);
    cx.simulate_input("## Zero\n");
    repaint(cx);
    assert_eq!(rows(cx, &id), rows_of(&[("One", 0)]), "not on every key");

    advance(cx, 200);
    assert_eq!(rows(cx, &id), rows_of(&[("One", 0)]), "not before the 300 ms are over");
    advance(cx, 150);
    assert_eq!(rows(cx, &id), rows_of(&[("Zero", 0), ("One", 0)]));
}

#[gpui::test]
fn a_rename_keeps_the_outline_and_its_folds(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "## Alpha\n### One\n## Beta\n")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let id = workspace(cx, &root);
    click(cx, "right-tab-outline");
    repaint(cx);
    click(cx, "outline-fold-0");
    repaint(cx);
    assert!(folded(cx, &id, 0));

    cx.simulate_keystrokes("f2");
    cx.simulate_input("z");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);

    assert_eq!(note(cx, &id).as_deref(), Some("z.md"), "the outline follows the note");
    assert_eq!(rows(cx, &id), rows_of(&[("Alpha", 0), ("Beta", 0)]), "with the fold it had");
    assert!(folded(cx, &id, 0));
}

#[gpui::test]
fn a_chevron_folds_the_headings_below_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "## Alpha\n### One\n### Two\n## Beta\n")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let id = workspace(cx, &root);
    click(cx, "right-tab-outline");
    repaint(cx);
    assert_eq!(rows(cx, &id), rows_of(&[("Alpha", 0), ("One", 1), ("Two", 1), ("Beta", 0)]));

    click(cx, "outline-fold-0");
    repaint(cx);
    assert_eq!(rows(cx, &id), rows_of(&[("Alpha", 0), ("Beta", 0)]), "the two under Alpha are folded away");
    assert!(folded(cx, &id, 0), "the fold is the one of the heading, not of the row");

    click(cx, "outline-fold-0");
    repaint(cx);
    assert_eq!(rows(cx, &id), rows_of(&[("Alpha", 0), ("One", 1), ("Two", 1), ("Beta", 0)]), "and back");
    assert!(!folded(cx, &id, 0));
}

#[gpui::test]
fn another_note_shows_its_headings_and_a_board_shows_none(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "## A1\n"), ("b.md", "## B1\n")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let id = workspace(cx, &root);
    click(cx, "right-tab-outline");
    repaint(cx);
    assert_eq!(rows(cx, &id), rows_of(&[("A1", 0)]));

    assert_eq!(note(cx, &id).as_deref(), Some("a.md"));
    click(cx, "row-1");
    repaint(cx);
    assert_eq!(rows(cx, &id), rows_of(&[("B1", 0)]), "the note of the active tab");
    assert_eq!(note(cx, &id).as_deref(), Some("b.md"));

    click(cx, "tab-0-label");
    repaint(cx);
    assert_eq!(rows(cx, &id), rows_of(&[("A1", 0)]));

    // A whiteboard is no note: there are no headings to show.
    cx.simulate_keystrokes("secondary-shift-n");
    repaint(cx);
    assert!(rows(cx, &id).is_empty());
    assert_eq!(note(cx, &id), None);
    bounds(cx, "no-headings");
}

#[gpui::test]
fn the_outline_tab_is_kept_and_a_new_window_opens_on_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "## One\n")]);
    let dir = tempfile::tempdir().expect("a temporary folder");
    let file = dir.path().join("olivin").join("settings.json");
    {
        let (root, cx) = start(cx, &fixture, opening(&fixture));
        let id = workspace(cx, &root);
        let path = file.clone();
        id.update(cx, |workspace, cx| workspace.set_settings_file(path, cx));
        repaint(cx);
        assert_eq!(right_tab(cx, &id), RightTab::Links, "the app starts on the links panel");

        click(cx, "row-0");
        click(cx, "right-tab-outline");
        repaint(cx);
        assert_eq!(settings::load_from(&file).right_tab, RightTab::Outline, "the tab is kept");
    }

    // A window opened later on the same file shows the tab it kept.
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let id = workspace(cx, &root);
    id.update(cx, |workspace, cx| workspace.set_settings_file(file, cx));
    repaint(cx);
    assert_eq!(right_tab(cx, &id), RightTab::Outline);
    click(cx, "row-0");
    repaint(cx);
    bounds(cx, "outline-row-0");
}

#[gpui::test]
fn the_panel_toggle_and_the_splitter_work_with_the_outline_open(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "## One\n")]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let id = workspace(cx, &root);
    click(cx, "right-tab-outline");
    repaint(cx);
    bounds(cx, "outline-row-0");
    let wide = bounds(cx, "document").size.width;

    click(cx, "links-toggle");
    repaint(cx);
    assert!(!links_shown(cx, &id));
    assert!(bounds(cx, "document").size.width > wide, "the document takes the room of the panel");

    click(cx, "links-toggle");
    repaint(cx);
    assert!(links_shown(cx, &id));
    assert_eq!(right_tab(cx, &id), RightTab::Outline, "the toggle keeps the tab");
    bounds(cx, "outline-row-0");
    assert_eq!(bounds(cx, "document").size.width, wide);

    // The splitter keeps its width for the outline as it does for the links.
    assert_eq!(panel_widths(cx, &id), (260, 240));
    let splitter = bounds(cx, "splitter-right").center();
    drag(cx, splitter, point(splitter.x - px(50.), splitter.y));
    assert_eq!(panel_widths(cx, &id), (260, 290));
    bounds(cx, "outline-row-0");
}

#[gpui::test]
fn a_note_of_5000_headings_draws_only_the_rows_on_screen(cx: &mut TestAppContext) {
    let note: String = (0..5000).map(|index| format!("## Heading {index}\n")).collect();
    let fixture = Fixture::new(&[("a.md", &note)]);
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let id = workspace(cx, &root);
    click(cx, "right-tab-outline");
    repaint(cx);

    assert_eq!(rows(cx, &id).len(), 5000, "every heading has a row");
    let shown = drawn(cx, &id);
    assert!(shown > 1 && shown < 100, "{shown} rows drawn of 5000");
}
