//! Headless tests of the import: what its preview shows, and what its answer writes.

use std::fs;
use std::path::PathBuf;

use gpui::{Entity, TestAppContext, VisualTestContext};

use super::ImportPreview;
use crate::ui_tests::{Fixture, click, disk, opening, repaint, start, status, titles, workspace};
use crate::workspace::Workspace;

/// Writes `files` into a folder beside the vault, as a user's downloads would be,
/// and returns their paths.
fn incoming(fixture: &Fixture, files: &[(&str, &str)]) -> Vec<PathBuf> {
    let folder = fixture.dir.path().join("incoming");
    fs::create_dir_all(&folder).expect("the incoming folder");
    files
        .iter()
        .map(|(name, text)| {
            let path = folder.join(name);
            fs::write(&path, text).expect("a file to import");
            path
        })
        .collect()
}

fn preview(cx: &TestAppContext, window: &Entity<Workspace>) -> Option<ImportPreview> {
    cx.read(|app| window.read(app).import_preview_for_test(app))
}

/// A window on the fixture's vault, with the import of `files` previewed.
fn opened<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    files: &[(&str, &str)],
) -> (Entity<Workspace>, Vec<PathBuf>, &'a mut VisualTestContext) {
    let (root, cx) = start(cx, fixture, opening(fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);
    let paths = incoming(fixture, files);
    workspace.update_in(cx, |workspace, window, cx| workspace.import_paths_for_test(paths.clone(), window, cx));
    repaint(cx);
    (workspace, paths, cx)
}

#[gpui::test]
fn the_preview_shows_what_each_file_becomes_and_writes_nothing_before_the_answer(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (workspace, _, cx) = opened(
        cx,
        &fixture,
        &[("Inbox.md", "# Inbox\n"), ("Page.html", "<h1>Page</h1><p>See <a href=\"Inbox.md\">the inbox</a>.</p>")],
    );

    let shown = preview(cx, &workspace).expect("the preview");
    assert_eq!(shown.targets, ["Inbox.md", "Page.md"]);
    assert!(shown.skipped.is_empty());
    assert_eq!(shown.marked, 0);
    assert!(shown.preview.iter().any(|line| line.contains("# Inbox")), "{:?}", shown.preview);
    // Nothing is written before the answer is given.
    assert!(!fixture.root.join("Inbox.md").exists());
    assert!(!fixture.root.join("Page.md").exists());

    click(cx, "import-confirm");
    repaint(cx);

    assert!(preview(cx, &workspace).is_none());
    assert_eq!(disk(&fixture, "Inbox.md"), "# Inbox\n");
    let page = disk(&fixture, "Page.md");
    assert!(page.contains("# Page"), "{page}");
    assert!(page.contains("[[Inbox|the inbox]]"), "{page}");
    assert_eq!(status(cx, &workspace).as_deref(), Some("Imported 2 notes"));
    // The first note of the import is open, so the user sees what arrived.
    assert_eq!(titles(cx, &workspace), ["Inbox"]);
}

#[gpui::test]
fn a_cancelled_preview_writes_nothing(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (workspace, _, cx) = opened(cx, &fixture, &[("Inbox.md", "# Inbox\n")]);

    click(cx, "import-cancel");
    repaint(cx);

    assert!(preview(cx, &workspace).is_none());
    assert!(!fixture.root.join("Inbox.md").exists());
    assert_eq!(status(cx, &workspace), None);
    assert_eq!(titles(cx, &workspace), Vec::<String>::new());
}

#[gpui::test]
fn escape_dismisses_the_preview_and_not_the_workspace(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (workspace, _, cx) = opened(cx, &fixture, &[("Inbox.md", "# Inbox\n")]);

    cx.simulate_keystrokes("escape");
    repaint(cx);

    assert!(preview(cx, &workspace).is_none());
    assert!(!fixture.root.join("Inbox.md").exists());
}

#[gpui::test]
fn the_keys_move_the_preview_and_the_return_key_imports(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (workspace, _, cx) = opened(cx, &fixture, &[("One.md", "# One\n"), ("Two.md", "# Two\n")]);

    cx.simulate_keystrokes("down");
    repaint(cx);
    let shown = preview(cx, &workspace).expect("the preview");
    assert_eq!(shown.marked, 1);
    assert!(shown.preview.iter().any(|line| line.contains("# Two")), "{:?}", shown.preview);

    // The mark stops at the last note instead of wrapping around.
    cx.simulate_keystrokes("down");
    repaint(cx);
    assert_eq!(preview(cx, &workspace).map(|shown| shown.marked), Some(1));

    cx.simulate_keystrokes("up");
    repaint(cx);
    assert_eq!(preview(cx, &workspace).map(|shown| shown.marked), Some(0));
    cx.simulate_keystrokes("up");
    repaint(cx);
    assert_eq!(preview(cx, &workspace).map(|shown| shown.marked), Some(0));

    cx.simulate_keystrokes("enter");
    repaint(cx);

    assert!(preview(cx, &workspace).is_none());
    assert_eq!(disk(&fixture, "One.md"), "# One\n");
    assert_eq!(disk(&fixture, "Two.md"), "# Two\n");
    assert_eq!(status(cx, &workspace).as_deref(), Some("Imported 2 notes"));
}

#[gpui::test]
fn a_row_shows_that_note_in_the_preview(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (workspace, _, cx) = opened(cx, &fixture, &[("One.md", "# One\n"), ("Two.md", "# Two\n")]);

    click(cx, "import-row-1");
    repaint(cx);

    let shown = preview(cx, &workspace).expect("the preview");
    assert_eq!(shown.marked, 1);
    assert!(shown.preview.iter().any(|line| line.contains("# Two")), "{:?}", shown.preview);
    assert!(!shown.preview.iter().any(|line| line.contains("# One")), "{:?}", shown.preview);
}

#[gpui::test]
fn a_name_already_in_the_vault_is_numbered_and_the_old_note_is_kept(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Inbox.md", "old")]);
    let (workspace, _, cx) = opened(cx, &fixture, &[("Inbox.md", "# New\n")]);

    assert_eq!(preview(cx, &workspace).map(|shown| shown.targets), Some(vec!["Inbox.md".to_string()]));
    click(cx, "import-confirm");
    repaint(cx);

    assert_eq!(disk(&fixture, "Inbox.md"), "old");
    assert_eq!(disk(&fixture, "Inbox 1.md"), "# New\n");
    assert_eq!(status(cx, &workspace).as_deref(), Some("Imported 1 note"));
    assert_eq!(titles(cx, &workspace), ["Inbox 1"]);
}

#[gpui::test]
fn a_late_collision_is_numbered_without_overwriting(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (workspace, _, cx) = opened(cx, &fixture, &[("One.md", "first"), ("Two.md", "second")]);
    assert_eq!(preview(cx, &workspace).unwrap().targets, ["One.md", "Two.md"]);
    fs::write(fixture.root.join("Two.md"), "late user content").unwrap();
    click(cx, "import-confirm");
    repaint(cx);
    assert_eq!(disk(&fixture, "One.md"), "first");
    assert_eq!(disk(&fixture, "Two.md"), "late user content");
    assert_eq!(disk(&fixture, "Two 1.md"), "second");
    assert_eq!(status(cx, &workspace).as_deref(), Some("Imported 2 notes"));
}

#[gpui::test]
fn a_file_that_cannot_be_imported_is_listed_and_says_why(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (workspace, _, cx) = opened(cx, &fixture, &[("Scan.pdf", "%PDF-1.7"), ("Inbox.md", "# Inbox\n")]);

    let shown = preview(cx, &workspace).expect("the preview");
    assert_eq!(shown.targets, ["Inbox.md"]);
    assert_eq!(shown.skipped, ["Scan.pdf: not Markdown, plain text or HTML"]);

    click(cx, "import-confirm");
    repaint(cx);

    assert_eq!(disk(&fixture, "Inbox.md"), "# Inbox\n");
    assert_eq!(status(cx, &workspace).as_deref(), Some("Imported 1 note, 1 file was skipped"));
}

#[gpui::test]
fn a_choice_without_one_importable_file_says_why_and_shows_no_preview(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (workspace, _, cx) = opened(cx, &fixture, &[("Scan.pdf", "%PDF-1.7")]);

    assert!(preview(cx, &workspace).is_none());
    assert_eq!(status(cx, &workspace).as_deref(), Some("Scan.pdf: not Markdown, plain text or HTML"));
    assert_eq!(titles(cx, &workspace), Vec::<String>::new());
}
