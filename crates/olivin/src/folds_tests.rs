//! Headless tests of the folds of a note that are kept with the vault.

use std::fs;

use gpui::{Entity, TestAppContext, VisualTestContext};
use serde_json::{Value, json};

use crate::root::Launch;
use crate::sidebar::SidebarEvent;
use crate::ui_tests::{Fixture, advance, disk, opening, path, repaint, start, workspace};
use crate::workspace::Workspace;

const NOTE: &str = "# One\nbody\n## Two\nmore\n";
const FILE: &str = ".olivin/folds.json";

fn launch(fixture: &Fixture) -> Launch {
    Launch { open: vec!["a.md".into()], ..opening(fixture) }
}

/// What the file holds, `None` when it is not there or not JSON.
fn kept(fixture: &Fixture) -> Option<Value> {
    serde_json::from_slice(&fs::read(fixture.root.join(FILE)).ok()?).ok()
}

fn notes(fixture: &Fixture) -> Value {
    kept(fixture).map(|json| json["notes"].clone()).unwrap_or_default()
}

fn folded(cx: &VisualTestContext, workspace: &Entity<Workspace>) -> Vec<usize> {
    cx.read(|app| workspace.read(app).note_for_test().map(|editor| editor.read(app).folds()).unwrap_or_default())
}

fn fold_line(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("secondary-p");
    repaint(cx);
    cx.simulate_input("Toggle fold on the current line");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
}

fn reopen(cx: &mut VisualTestContext, workspace: &Entity<Workspace>) {
    cx.simulate_keystrokes("secondary-w");
    repaint(cx);
    cx.update(|window, app| workspace.update(app, |workspace, cx| workspace.open_path(&path("a.md"), window, cx)));
    repaint(cx);
}

fn tell(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, event: SidebarEvent) {
    let sidebar = cx.read(|app| workspace.read(app).sidebar_for_test().clone());
    sidebar.update(cx, |_, cx| cx.emit(event));
    advance(cx, 1200);
}

#[gpui::test]
fn a_fold_is_written_after_a_second_and_comes_back(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", NOTE)]);
    let (root, cx) = start(cx, &fixture, launch(&fixture));
    let workspace = workspace(cx, &root);
    fold_line(cx);
    assert_eq!(folded(cx, &workspace), [0]);
    advance(cx, 500);
    assert!(kept(&fixture).is_none());
    advance(cx, 700);
    assert_eq!(notes(&fixture), json!({"a.md": [{"at": 0, "line": "# One"}]}));
    reopen(cx, &workspace);
    assert_eq!(folded(cx, &workspace), [0]);
    fold_line(cx);
    assert!(folded(cx, &workspace).is_empty());
    advance(cx, 1200);
    assert_eq!(notes(&fixture), json!({}));
    assert_eq!(disk(&fixture, "a.md"), NOTE);
}

#[gpui::test]
fn a_moved_line_is_found_by_its_text_when_it_is_the_only_one(cx: &mut TestAppContext) {
    let entry = json!({"notes": {"a.md": [{"at": 12, "line": "## Two"}]}}).to_string();
    let fixture = Fixture::new(&[("a.md", "intro\n# One\nbody\n## Two\nmore\n"), (FILE, &entry)]);
    let (root, cx) = start(cx, &fixture, launch(&fixture));
    assert_eq!(folded(cx, &workspace(cx, &root)), [17]);

    let twice = "intro\n## Two\nx\n## Two\ny\n";
    let fixture = Fixture::new(&[("a.md", twice), (FILE, &entry)]);
    let (root, cx) = start(cx, &fixture, launch(&fixture));
    assert!(folded(cx, &workspace(cx, &root)).is_empty());
}

#[gpui::test]
fn entries_follow_a_rename_a_move_and_a_delete(cx: &mut TestAppContext) {
    let kept_file = json!({"notes": {
        "a.md": [{"at": 0, "line": "# One"}],
        "dir/b.md": [{"at": 0, "line": "# One"}],
        "other/c.md": [{"at": 0, "line": "# One"}],
    }})
    .to_string();
    let fixture = Fixture::new(&[
        ("a.md", NOTE),
        ("dir/b.md", NOTE),
        ("other/c.md", NOTE),
        ("empty/x.md", ""),
        (FILE, &kept_file),
    ]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    tell(cx, &workspace, SidebarEvent::Rename { from: path("a.md"), name: "z".into() });
    assert!(notes(&fixture).get("z.md").is_some() && notes(&fixture).get("a.md").is_none());
    tell(cx, &workspace, SidebarEvent::Move { from: path("dir"), into: Some(path("empty")) });
    assert!(notes(&fixture).get("empty/dir/b.md").is_some() && notes(&fixture).get("dir/b.md").is_none());
    tell(cx, &workspace, SidebarEvent::Delete(path("other")));
    assert!(notes(&fixture).get("other/c.md").is_none());
    tell(cx, &workspace, SidebarEvent::Delete(path("z.md")));
    assert_eq!(notes(&fixture), json!({"empty/dir/b.md": [{"at": 0, "line": "# One"}]}));
}

#[gpui::test]
fn keys_the_app_does_not_know_are_kept(cx: &mut TestAppContext) {
    let before = json!({"version": 2, "notes": {
        "a.md": [{"at": 11, "line": "## Two", "color": "red"}],
        "z.md": [{"at": 0, "line": "# Z"}],
    }})
    .to_string();
    let fixture = Fixture::new(&[("a.md", NOTE), (FILE, &before)]);
    let (root, cx) = start(cx, &fixture, launch(&fixture));
    let workspace = workspace(cx, &root);
    assert_eq!(folded(cx, &workspace), [11]);
    fold_line(cx);
    advance(cx, 1200);
    let json = kept(&fixture).unwrap();
    assert_eq!(json["version"], 2);
    assert_eq!(json["notes"]["z.md"], json!([{"at": 0, "line": "# Z"}]));
    assert_eq!(
        json["notes"]["a.md"],
        json!([{"at": 0, "line": "# One"}, {"at": 11, "line": "## Two", "color": "red"}])
    );
}

#[gpui::test]
fn a_file_that_is_no_json_means_no_folds_and_stays_until_the_user_folds(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", NOTE), (FILE, "not json")]);
    let (root, cx) = start(cx, &fixture, launch(&fixture));
    let workspace = workspace(cx, &root);
    assert!(folded(cx, &workspace).is_empty());
    advance(cx, 2000);
    assert_eq!(disk(&fixture, FILE), "not json");
    fold_line(cx);
    advance(cx, 1200);
    assert_eq!(notes(&fixture), json!({"a.md": [{"at": 0, "line": "# One"}]}));
}

#[gpui::test]
fn leaving_the_vault_within_the_second_writes_the_file(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", NOTE)]);
    let (root, cx) = start(cx, &fixture, launch(&fixture));
    let workspace = workspace(cx, &root);
    fold_line(cx);
    assert!(kept(&fixture).is_none());
    workspace.update(cx, |workspace, cx| workspace.save_all(cx));
    assert_eq!(notes(&fixture), json!({"a.md": [{"at": 0, "line": "# One"}]}));
}
