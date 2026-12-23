//! Headless tests of the tags tab.

use crate::ui_tests::{disk, path, status, text};
use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};
use olivin_index::TagCount;
use olivin_vault::{Snapshots, Vault, VaultConfig};

use crate::root::Launch;
use crate::settings::{self, RightTab};
use crate::ui_tests::{Fixture, advance, bounds, click, opening, repaint, start, workspace};
use crate::workspace::Workspace;

fn rows(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<(String, usize, u32)> {
    let panel = cx.read(|app| workspace.read(app).tags_for_test().clone());
    cx.read(|app| panel.read(app).rows_for_test())
}

#[gpui::test]
fn tree_folds_and_searches_nested_tags(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "#a #a/b #a/b/c"), ("b.md", "#a/b"), ("c.md", "#B #z")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let id = workspace(cx, &root);
    click(cx, "right-tab-tags");
    repaint(cx);
    let expected =
        vec![("#a".into(), 0, 2), ("b".into(), 1, 2), ("c".into(), 2, 1), ("#B".into(), 0, 1), ("#z".into(), 0, 1)];
    assert_eq!(rows(cx, &id), expected);
    click(cx, "tags-fold-0");
    repaint(cx);
    assert_eq!(rows(cx, &id).len(), 3);
    let panel = cx.read(|app| id.read(app).tags_for_test().clone());
    panel.update(cx, |panel, cx| {
        panel.set_tags(
            vec![
                TagCount { tag: "a".into(), notes: 2 },
                TagCount { tag: "a/b".into(), notes: 2 },
                TagCount { tag: "a/b/c".into(), notes: 1 },
                TagCount { tag: "B".into(), notes: 1 },
                TagCount { tag: "z".into(), notes: 1 },
            ],
            cx,
        )
    });
    repaint(cx);
    assert_eq!(rows(cx, &id).len(), 3);
    click(cx, "tags-fold-0");
    repaint(cx);
    assert_eq!(rows(cx, &id), expected);
    click(cx, "tags-row-1");
    repaint(cx);
    let search = cx.read(|app| id.read(app).search_for_test().cloned()).expect("search panel");
    assert_eq!(cx.read(|app| search.read(app).query().to_owned()), "tag:#a/b");
    assert_eq!(cx.read(|app| search.read(app).count_for_test()).as_deref(), Some("2 notes"));
}

#[gpui::test]
fn tab_is_saved_and_empty_vault_has_no_tags(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "hello")]);
    let file = fixture.dir.path().join("settings.json");
    {
        let (root, cx) = start(cx, &fixture, opening(&fixture));
        let id = workspace(cx, &root);
        id.update(cx, |workspace, cx| workspace.set_settings_file(file.clone(), cx));
        click(cx, "right-tab-tags");
        repaint(cx);
        assert_eq!(cx.read(|app| id.read(app).right_tab_for_test()), RightTab::Tags);
        bounds(cx, "no-tags");
        assert_eq!(settings::load_from(&file).right_tab, RightTab::Tags);
        assert!(std::fs::read_to_string(&file).expect("settings").contains("\"right_tab\": \"tags\""));
    }
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let id = workspace(cx, &root);
    id.update(cx, |workspace, cx| workspace.set_settings_file(file, cx));
    repaint(cx);
    assert_eq!(cx.read(|app| id.read(app).right_tab_for_test()), RightTab::Tags);
    bounds(cx, "no-tags");
}

#[gpui::test]
fn saved_tag_changes_refresh_the_panel(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "hello")]);
    let launch = Launch { open: vec!["a.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let id = workspace(cx, &root);
    click(cx, "right-tab-tags");
    repaint(cx);
    cx.simulate_input("#new ");
    advance(cx, 1200);
    assert_eq!(rows(cx, &id), vec![("#new".into(), 0, 1)]);
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("plain");
    advance(cx, 1200);
    assert!(rows(cx, &id).is_empty());
}

fn menu(cx: &mut VisualTestContext, action: &str) {
    let point = bounds(cx, "tags-row-0").center();
    cx.simulate_mouse_down(point, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(point, MouseButton::Right, Modifiers::none());
    repaint(cx);
    bounds(cx, "tags-rename");
    bounds(cx, "tags-delete");
    click(cx, action);
    repaint(cx);
}

fn command(cx: &mut VisualTestContext, title: &str) {
    cx.simulate_keystrokes("secondary-p");
    repaint(cx);
    cx.simulate_input(title);
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
    bounds(cx, "tag-picker");
}

fn wait_notice(cx: &mut VisualTestContext, ws: &Entity<Workspace>, prefix: &str) -> String {
    for _ in 0..200 {
        if let Some(line) = status(cx, ws).filter(|line| line.starts_with(prefix)) {
            return line;
        }
        advance(cx, 16);
    }
    panic!("expected {prefix}: {:?}", status(cx, ws));
}

#[gpui::test]
fn rename_merges_snapshots_and_is_one_undo(cx: &mut TestAppContext) {
    let notes = [("a.md", "#old and #old/sub"), ("b.md", "---\ntags: [old, new]\n---\n#Old")];
    let fixture = Fixture::new(&notes);
    let mut config = VaultConfig::default();
    config.recovery.on = true;
    config.save(&Vault::open(&fixture.root).unwrap()).unwrap();
    let (root, cx) = start(cx, &fixture, Launch { open: vec!["a.md".into()], ..opening(&fixture) });
    let ws = workspace(cx, &root);
    let folder = fixture.dir.path().join("copies");
    let store = Snapshots::open(&folder);
    ws.update(cx, |ws, cx| ws.set_snapshot_folder(folder, 2_000_000_000, cx));
    click(cx, "right-tab-tags");
    repaint(cx);
    command(cx, "Tags: Rename tag");
    cx.simulate_keystrokes("down up");
    cx.simulate_input("#old");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
    bounds(cx, "tag-rename");
    cx.simulate_input("two tags");
    cx.simulate_keystrokes("enter");
    repaint(cx);
    bounds(cx, "tag-rename");
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("#new");
    repaint(cx);
    click(cx, "tag-confirm-rename");
    assert_eq!(wait_notice(cx, &ws, "Renamed"), "Renamed #old to #new in 2 notes");
    assert_eq!(disk(&fixture, "a.md"), "#new and #new/sub");
    assert_eq!(disk(&fixture, "b.md"), "---\ntags: [new]\n---\n#new");
    assert_eq!(rows(cx, &ws), [("#new".into(), 0, 2), ("sub".into(), 1, 1)]);
    for (name, before) in notes {
        let copies = store.of(&path(name)).unwrap();
        assert_eq!(store.text(&copies[0]).unwrap(), before);
    }
    cx.simulate_keystrokes("secondary-z");
    repaint(cx);
    assert_eq!(text(cx, &ws).as_deref(), Some(notes[0].1));
}

#[gpui::test]
fn menu_cancel_delete_and_refuse_concurrent_changes(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "---\ntags: [a/b, a]\n---\n#a body #a/b")]);
    let mut config = VaultConfig::default();
    config.recovery.on = false;
    config.save(&Vault::open(&fixture.root).unwrap()).unwrap();
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    click(cx, "right-tab-tags");
    repaint(cx);
    let before = rows(cx, &ws);
    menu(cx, "right-tab-tags");
    assert_eq!(rows(cx, &ws), before);
    menu(cx, "tags-rename");
    cx.simulate_keystrokes("escape");
    repaint(cx);
    menu(cx, "tags-delete");
    click(cx, "tag-cancel");
    repaint(cx);
    command(cx, "Tags: Delete tag");
    click(cx, "tag-picker-row-0");
    repaint(cx);
    let (send, receive) = async_channel::bounded(1);
    ws.update(cx, |ws, _| ws.hold_tag_change(receive));
    click(cx, "tag-confirm-delete");
    repaint(cx);
    menu(cx, "tags-rename");
    assert_eq!(status(cx, &ws).as_deref(), Some("A tag change is already in progress"));
    send.try_send(()).unwrap();
    assert_eq!(wait_notice(cx, &ws, "Deleted"), "Deleted #a from 1 notes");
    assert_eq!(disk(&fixture, "a.md"), "---\ntags: []\n---\nbody");
    assert!(rows(cx, &ws).is_empty());
}

#[gpui::test]
fn enter_rename_reports_missing_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "#old"), ("b.md", "#old")]);
    let mut config = VaultConfig::default();
    config.recovery.on = false;
    config.save(&Vault::open(&fixture.root).unwrap()).unwrap();
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    click(cx, "right-tab-tags");
    repaint(cx);
    menu(cx, "tags-rename");
    std::fs::remove_file(fixture.root.join("b.md")).unwrap();
    cx.simulate_input("new");
    cx.simulate_keystrokes("enter");
    assert!(wait_notice(cx, &ws, "Renamed").starts_with("Renamed #old to #new in 1 notes; 1 failed: b.md:"));
    assert_eq!(disk(&fixture, "a.md"), "#new");
}

#[gpui::test]
#[ignore]
fn tags_5000_benchmark(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let id = workspace(cx, &root);
    click(cx, "right-tab-tags");
    let panel = cx.read(|app| id.read(app).tags_for_test().clone());
    let tags = (0..5000).map(|i| TagCount { tag: format!("tag{i:04}"), notes: 1 }).collect();
    let start = std::time::Instant::now();
    panel.update(cx, |panel, cx| panel.set_tags(tags, cx));
    repaint(cx);
    eprintln!("5000 tags and one frame: {:?}", start.elapsed());
}

#[test]
#[ignore]
fn index_tags_10000_notes_benchmark() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let vault = dir.path().join("vault");
    olivin_vault::generate_vault(&vault, 10_000, 7).expect("generate vault");
    let (session, _) = crate::Session::load(vault).expect("open vault");
    let start = std::time::Instant::now();
    let tags = session.index().tags();
    eprintln!("tags() on 10000 notes ({} tags): {:?}", tags.len(), start.elapsed());
}
