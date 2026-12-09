//! Headless tests of the tags tab.

use gpui::{Entity, TestAppContext};
use olivin_index::TagCount;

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
    assert_eq!(cx.read(|app| search.read(app).query_for_test(app)), "tag:#a/b");
    assert_eq!(cx.read(|app| search.read(app).count_for_test(app)).as_deref(), Some("2 notes"));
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
