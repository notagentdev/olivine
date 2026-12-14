//! Headless tests of the vault-wide Properties view.

use gpui::{Entity, TestAppContext, VisualTestContext};
use olivin_ui::IconName;
use olivin_vault::VaultEvent;

use crate::properties::PropertiesPanel;
use crate::root::Launch;
use crate::ui_tests::{Fixture, advance, bounds, click, disk, opening, path, repaint, selector, start, workspace};

fn open_all(cx: &mut VisualTestContext) {
    click(cx, "right-tab-properties");
    repaint(cx);
    click(cx, "properties-all");
    repaint(cx);
}

fn rows(cx: &TestAppContext, panel: &Entity<PropertiesPanel>) -> Vec<(String, u32, IconName)> {
    cx.read(|app| {
        panel.read(app).all.rows_for_test().into_iter().map(|(key, n, icon)| (key.to_owned(), n, icon)).collect()
    })
}

#[gpui::test]
fn property_menu_dismisses_outside_an_empty_list(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("empty.md", "plain")]);
    let launch = Launch { open: vec!["empty.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    let panel = cx.read(|app| ws.read(app).properties_for_test().clone());
    open_all(cx);
    bounds(cx, "properties-all-none");
    click(cx, "properties-sort");
    repaint(cx);
    assert!(cx.read(|app| panel.read(app).all.menu_open()));
    click(cx, "files-toggle");
    repaint(cx);
    assert!(!cx.read(|app| panel.read(app).all.menu_open()));
    assert!(rows(cx, &panel).is_empty());
}

#[gpui::test]
fn shows_counts_and_kinds_and_sorts_by_either_menu_choice(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("a.md", "---\nstatus: done\npriority: 2\ncheck: true\nweight: 1.5\n---\n"),
        ("b.md", "---\nStatus: draft\npriority: urgent\ndue date: 2026-03-04\n---\n"),
        ("c.md", "---\ntags: [idea]\ntime: 2026-03-04T17:00\nyaml: {nested: 2}\n---\n"),
    ]);
    let launch = Launch { open: vec!["a.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    let panel = cx.read(|app| workspace.read(app).properties_for_test().clone());
    open_all(cx);
    assert_eq!(
        rows(cx, &panel),
        [
            ("check", 1, IconName::Checklist),
            ("due date", 1, IconName::Calendar),
            ("priority", 2, IconName::Question),
            ("status", 2, IconName::CaseSensitive),
            ("tags", 1, IconName::ListUnordered),
            ("time", 1, IconName::Calendar),
            ("weight", 1, IconName::ListOrdered),
            ("yaml", 1, IconName::Code),
        ]
        .map(|(key, n, icon)| (key.to_owned(), n, icon))
    );
    let top = |cx: &mut VisualTestContext, key| bounds(cx, &format!("properties-all-row-{key}")).top();
    assert!(top(cx, "check") < top(cx, "status"));
    assert!(top(cx, "status") < top(cx, "yaml"));
    assert_eq!(cx.read(|app| panel.read(app).all.reads), 1);
    click(cx, "properties-sort");
    repaint(cx);
    bounds(cx, "properties-sort-check-name");
    click(cx, "properties-sort-count");
    repaint(cx);
    assert!(top(cx, "priority") < top(cx, "status"));
    assert!(top(cx, "status") < top(cx, "check"));
    click(cx, "properties-sort");
    repaint(cx);
    bounds(cx, "properties-sort-check-count");
    click(cx, "properties-sort-name");
    repaint(cx);
    assert!(top(cx, "check") < top(cx, "status"));
    assert_eq!(cx.read(|app| panel.read(app).all.reads), 1);
    click(cx, "properties-file");
    repaint(cx);
    bounds(cx, "prop-value-status");
    bounds(cx, "properties-add");
    assert!(!cx.read(|app| panel.read(app).all.shown));
}

#[gpui::test]
fn a_row_searches_for_its_key_and_quotes_spaces(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("a.md", "---\nstatus: done\n---\n"),
        ("b.md", "---\nstatus: draft\ndue date: 2026-03-04\n---\n"),
        ("c.md", "[status] and [\"due date\"] are only words here"),
    ]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    open_all(cx);
    click(cx, "properties-all-row-status");
    repaint(cx);
    let search = cx.read(|app| workspace.read(app).search_for_test().cloned()).expect("search panel opens");
    assert_eq!(cx.read(|app| search.read(app).query().to_owned()), "[status]");
    assert_eq!(cx.read(|app| search.read(app).count_for_test()).as_deref(), Some("2 notes"));
    click(cx, "properties-all-row-due date");
    repaint(cx);
    assert_eq!(cx.read(|app| search.read(app).query().to_owned()), r#"["due date"]"#);
    assert_eq!(cx.read(|app| search.read(app).count_for_test()).as_deref(), Some("1 note"));
    click(cx, "search-row-0");
    assert_eq!(cx.read(|app| workspace.read(app).active_path_for_test()).as_deref(), Some("b.md"));
}

#[gpui::test]
fn tracks_autosaves_and_deletions(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "plain note"), ("b.md", "---\nobsolete: 3\n---\n")]);
    let launch = Launch { open: vec!["a.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    let panel = cx.read(|app| workspace.read(app).properties_for_test().clone());
    open_all(cx);
    assert_eq!(rows(cx, &panel), [("obsolete".into(), 1, IconName::ListOrdered)]);
    click(cx, "document");
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("---\nfresh: true\n---\nplain note");
    advance(cx, 1200);
    assert!(disk(&fixture, "a.md").contains("fresh: true"));
    assert_eq!(
        rows(cx, &panel),
        [("fresh".into(), 1, IconName::Checklist), ("obsolete".into(), 1, IconName::ListOrdered),]
    );
    std::fs::remove_file(fixture.root.join("b.md")).expect("delete note");
    workspace.update(cx, |workspace, cx| workspace.apply_events_for_test(vec![VaultEvent::Removed(path("b.md"))], cx));
    repaint(cx);
    assert_eq!(rows(cx, &panel), [("fresh".into(), 1, IconName::Checklist)]);
}

#[gpui::test]
fn an_unchanged_frame_only_draws_the_visible_rows_and_does_not_read_the_index(cx: &mut TestAppContext) {
    let mut text = String::from("---\n");
    for i in 0..2000 {
        text.push_str(&format!("key-{i:04}: true\n"));
    }
    text.push_str("---\n");
    let fixture = Fixture::new(&[("a.md", &text)]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    let panel = cx.read(|app| workspace.read(app).properties_for_test().clone());
    open_all(cx);
    assert_eq!(rows(cx, &panel).len(), 2000);
    assert_eq!(cx.read(|app| panel.read(app).all.reads), 1);
    let drawn = cx.read(|app| panel.read(app).all.drawn.clone());
    let first = bounds(cx, "properties-all-row-key-0000");
    assert!(cx.debug_bounds(selector("properties-all-row-key-1999")).is_none());
    let list_height = bounds(cx, "properties-all-list").size.height;
    let max_drawn = (list_height / first.size.height) as usize + 3;
    for _ in 0..20 {
        drawn.set(0);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert!((1..=max_drawn).contains(&drawn.get()), "drew {} rows", drawn.get());
    }
    assert_eq!(cx.read(|app| panel.read(app).all.reads), 1);
}
