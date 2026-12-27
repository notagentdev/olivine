//! The three-way merge of a note that changed both in the editor and on disk, tested on its own and
//! through saves and the dialog that settles a clash.

use std::fs;

use gpui::{Entity, TestAppContext, VisualTestContext};

use super::conflict::{Merge, merge};
use crate::root::Launch;
use crate::ui_tests::{Fixture, bounds, click, disk, opening, path, repaint, start, status, tabs, text, workspace};
use crate::workspace::Workspace;
use olivin_vault::Snapshots;

const NOW: u64 = 2_000_000_000;

fn launch<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    open: &[&str],
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let (root, cx) =
        start(cx, fixture, Launch { open: open.iter().map(|name| (*name).to_owned()).collect(), ..opening(fixture) });
    let workspace = workspace(cx, &root);
    workspace.update(cx, |workspace, cx| workspace.set_snapshot_folder(fixture.dir.path().join("copies"), NOW, cx));
    repaint(cx);
    (workspace, cx)
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

fn input(cx: &mut VisualTestContext, input: &str) {
    cx.simulate_input(input);
    repaint(cx);
}

fn click_on(cx: &mut VisualTestContext, id: &str) {
    click(cx, id);
    repaint(cx);
}

/// The versions of `a.md` the file recovery holds, newest first.
fn kept(fixture: &Fixture) -> Vec<String> {
    let store = Snapshots::open(fixture.dir.path().join("copies"));
    store.of(&path("a.md")).unwrap().iter().map(|copy| store.text(copy).unwrap()).collect()
}

fn merged(text: Merge) -> String {
    match text {
        Merge::Clean(text) => text,
        Merge::Conflicted { merged, regions } => panic!("expected a clean merge, got {regions} clashes: {merged:?}"),
    }
}

#[test]
fn edits_to_different_lines_merge() {
    let base = "one\ntwo\nthree\n";
    assert_eq!(merged(merge(base, "Xone\ntwo\nthree\n", "one\ntwo\nTHREE\n")), "Xone\ntwo\nTHREE\n");
    assert_eq!(merged(merge(base, "one\ntwo\nthree\nextra\n", "ONE\ntwo\nthree\n")), "ONE\ntwo\nthree\nextra\n");
}

#[test]
fn the_same_edit_on_both_sides_is_kept_once() {
    assert_eq!(merged(merge("a\nb\nc\n", "a\nB\nc\n", "a\nB\nc\n")), "a\nB\nc\n");
}

#[test]
fn lines_changed_in_the_same_place_are_marked() {
    let Merge::Conflicted { merged, regions } = merge("one", "zone", "outside") else { panic!("expected a clash") };
    assert_eq!(regions, 1);
    assert_eq!(merged, "<<<<<<< your edits\nzone\n=======\noutside\n>>>>>>> the version on disk");
}

#[test]
fn changes_on_neighbouring_lines_do_not_clash() {
    assert_eq!(merged(merge("a\nb\nc\nd\n", "a\nB\nc\nd\n", "a\nb\nC\nd\n")), "a\nB\nC\nd\n");
}

#[test]
fn the_line_ending_of_the_note_is_kept() {
    let base = "a\r\nb\r\nc\r\n";
    assert_eq!(merged(merge(base, "a\r\nX\r\nc\r\n", "a\r\nb\r\nY\r\n")), "a\r\nX\r\nY\r\n");
}

#[gpui::test]
fn a_save_merges_edits_that_fit_together(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one\ntwo\nthree\n")]);
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    input(cx, "X");
    assert_eq!(text(cx, &workspace).as_deref(), Some("Xone\ntwo\nthree\n"));
    fs::write(fixture.root.join("a.md"), "one\ntwo\nTHREE\n").unwrap();
    press(cx, "secondary-s");

    assert_eq!(disk(&fixture, "a.md"), "Xone\ntwo\nTHREE\n");
    assert_eq!(status(cx, &workspace), None);
    assert_eq!(tabs(cx, &workspace), [("a".into(), false)]);
    assert_eq!(workspace.read_with(cx, |workspace, _| workspace.note_writes_for_test()), 1);
    // The version from disk is kept, because it is not what the note showed.
    assert_eq!(kept(&fixture), ["one\ntwo\nTHREE\n".to_owned()]);
    assert_eq!(workspace.read_with(cx, |workspace, _| workspace.conflict_for_test()), None);
}

#[gpui::test]
fn a_merge_reaches_every_view_of_the_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one\ntwo\nthree\n")]);
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    press(cx, "secondary-p");
    input(cx, "Split right");
    press(cx, "enter");
    input(cx, "X");
    assert_eq!(text(cx, &workspace).as_deref(), Some("Xone\ntwo\nthree\n"));
    fs::write(fixture.root.join("a.md"), "one\ntwo\nTHREE\n").unwrap();
    press(cx, "secondary-s");

    assert_eq!(disk(&fixture, "a.md"), "Xone\ntwo\nTHREE\n");
    let views = workspace.read_with(cx, |workspace, _| workspace.note_views_for_test());
    assert_eq!(views.len(), 2);
    for view in views {
        assert_eq!(view.read_with(cx, |editor, _| editor.text().to_owned()), "Xone\ntwo\nTHREE\n");
    }
}

#[gpui::test]
fn a_clash_keeps_the_file_version_and_asks_the_user(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    input(cx, "z");
    fs::write(fixture.root.join("a.md"), "outside").unwrap();
    press(cx, "secondary-s");

    assert_eq!(disk(&fixture, "a.md"), "zone");
    assert_eq!(tabs(cx, &workspace), [("a".into(), false)]);
    assert_eq!(status(cx, &workspace).as_deref(), Some("a.md changed on disk; that version is in the file recovery"));
    assert_eq!(kept(&fixture), ["outside".to_owned()]);
    assert_eq!(workspace.read_with(cx, |workspace, _| workspace.conflict_for_test()), Some(("a.md".to_owned(), 1)));
    assert_eq!(
        workspace.read_with(cx, |workspace, _| workspace.conflict_versions_for_test()),
        Some((
            "zone".to_owned(),
            "outside".to_owned(),
            "<<<<<<< your edits\nzone\n=======\noutside\n>>>>>>> the version on disk".to_owned()
        ))
    );
    bounds(cx, "conflict-dialog");
}

#[gpui::test]
fn choosing_the_version_from_disk_brings_it_back(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    input(cx, "z");
    fs::write(fixture.root.join("a.md"), "outside").unwrap();
    press(cx, "secondary-s");
    click_on(cx, "conflict-use-disk");

    assert_eq!(disk(&fixture, "a.md"), "outside");
    assert_eq!(text(cx, &workspace).as_deref(), Some("outside"));
    assert_eq!(tabs(cx, &workspace), [("a".into(), false)]);
    let message = status(cx, &workspace).unwrap();
    assert!(message.contains("Restored a.md"), "{message}");
    assert!(message.contains("Your version is in file recovery"), "{message}");
    assert_eq!(workspace.read_with(cx, |workspace, _| workspace.conflict_for_test()), None);
    assert_eq!(kept(&fixture), ["zone".to_owned(), "outside".to_owned()]);
}

#[gpui::test]
fn keeping_both_versions_marks_the_note_and_leaves_it_dirty(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    input(cx, "z");
    fs::write(fixture.root.join("a.md"), "outside").unwrap();
    press(cx, "secondary-s");
    click_on(cx, "conflict-keep-both");

    let shown = text(cx, &workspace).unwrap();
    assert!(shown.contains("<<<<<<< your edits"), "{shown}");
    assert!(shown.contains("======="), "{shown}");
    assert!(shown.contains(">>>>>>> the version on disk"), "{shown}");
    assert!(shown.contains("zone"), "{shown}");
    assert!(shown.contains("outside"), "{shown}");
    assert_eq!(tabs(cx, &workspace), [("a".into(), true)]);
    assert_eq!(workspace.read_with(cx, |workspace, _| workspace.conflict_for_test()), None);
    // The file still holds the note's text until the user settles the marks and saves.
    assert_eq!(disk(&fixture, "a.md"), "zone");

    press(cx, "secondary-s");
    assert_eq!(disk(&fixture, "a.md"), shown);
    assert_eq!(tabs(cx, &workspace), [("a".into(), false)]);
}

#[gpui::test]
fn keeping_the_notes_version_leaves_the_file(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    input(cx, "z");
    fs::write(fixture.root.join("a.md"), "outside").unwrap();
    press(cx, "secondary-s");
    click_on(cx, "conflict-keep-mine");

    assert_eq!(disk(&fixture, "a.md"), "zone");
    assert_eq!(text(cx, &workspace).as_deref(), Some("zone"));
    assert_eq!(workspace.read_with(cx, |workspace, _| workspace.conflict_for_test()), None);
    let message = status(cx, &workspace).unwrap();
    assert!(message.contains("your version is kept"), "{message}");
    assert_eq!(kept(&fixture), ["outside".to_owned()]);
}

#[gpui::test]
fn deciding_later_changes_nothing(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    input(cx, "z");
    fs::write(fixture.root.join("a.md"), "outside").unwrap();
    press(cx, "secondary-s");
    click_on(cx, "conflict-cancel");

    assert_eq!(disk(&fixture, "a.md"), "zone");
    assert_eq!(text(cx, &workspace).as_deref(), Some("zone"));
    assert_eq!(tabs(cx, &workspace), [("a".into(), false)]);
    assert_eq!(status(cx, &workspace).as_deref(), Some("a.md changed on disk; that version is in the file recovery"));
    assert_eq!(workspace.read_with(cx, |workspace, _| workspace.conflict_for_test()), None);
}

#[gpui::test]
fn a_file_that_changed_again_is_not_replaced(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    input(cx, "z");
    fs::write(fixture.root.join("a.md"), "outside").unwrap();
    press(cx, "secondary-s");
    fs::write(fixture.root.join("a.md"), "another").unwrap();
    click_on(cx, "conflict-use-disk");

    assert_eq!(disk(&fixture, "a.md"), "another");
    let message = status(cx, &workspace).unwrap();
    assert!(message.contains("changed on disk again"), "{message}");
    assert!(message.contains("nothing was written"), "{message}");
    assert_eq!(workspace.read_with(cx, |workspace, _| workspace.conflict_for_test()), None);
}

#[gpui::test]
fn a_merge_that_cannot_keep_the_file_version_is_refused(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one\ntwo\n")]);
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    fs::write(fixture.dir.path().join("copies"), "not a folder").unwrap();
    input(cx, "X");
    fs::write(fixture.root.join("a.md"), "one\nTWO\n").unwrap();
    press(cx, "secondary-s");

    assert_eq!(disk(&fixture, "a.md"), "one\nTWO\n");
    assert_eq!(text(cx, &workspace).as_deref(), Some("Xone\ntwo\n"));
    assert_eq!(tabs(cx, &workspace), [("a".into(), true)]);
    let message = status(cx, &workspace).unwrap();
    assert!(message.starts_with("cannot save a.md: cannot keep the version on disk in file recovery:"), "{message}");
    assert_eq!(workspace.read_with(cx, |workspace, _| workspace.conflict_for_test()), None);
}

#[test]
fn external_trailing_newline_is_preserved_alongside_local_content() {
    assert_eq!(merged(merge("one", "two", "one\n")), "two\n");
    assert_eq!(merged(merge("one\n", "two\n", "one")), "two");
}

#[gpui::test]
fn a_conflict_choice_cannot_erase_typing_since_the_prompt_opened(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    input(cx, "z");
    fs::write(fixture.root.join("a.md"), "outside").unwrap();
    press(cx, "secondary-s");
    input(cx, "y");
    click_on(cx, "conflict-use-disk");
    assert_eq!(text(cx, &workspace).as_deref(), Some("zyone"));
    assert_eq!(disk(&fixture, "a.md"), "zone");
    assert_eq!(tabs(cx, &workspace), [("a".into(), true)]);
}
