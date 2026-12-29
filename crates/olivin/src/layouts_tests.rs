//! Headless tests of the last layout and the layout manager.

use std::fs;

use gpui::{Entity, TestAppContext, VisualTestContext, point, px, size};
use olivin_vault::VaultEvent;
use serde_json::{Value, json};

use crate::root::Launch;
use crate::sidebar::SidebarEvent;
use crate::ui_tests::{
    Fixture, active_path, advance, bounds, click, disk, drag, links_shown, opening, path, repaint, right_click, row_of,
    start, status, text, titles, workspace,
};
use crate::workspace::Workspace;

const LAST: &str = ".olivin/workspace.json";
const NAMED: &str = ".olivin/workspaces.json";

fn launch(fixture: &Fixture, open: &[&str]) -> Launch {
    Launch { open: open.iter().map(|name| (*name).into()).collect(), ..opening(fixture) }
}

fn open<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    files: &[&str],
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let (root, cx) = start(cx, fixture, launch(fixture, files));
    cx.simulate_resize(size(px(1500.), px(800.)));
    repaint(cx);
    (workspace(cx, &root), cx)
}

fn keys(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

fn input(cx: &mut VisualTestContext, name: &str) {
    cx.simulate_input(name);
    repaint(cx);
}

fn command(cx: &mut VisualTestContext, title: &str) {
    keys(cx, "secondary-p");
    input(cx, title);
    keys(cx, "enter");
}

fn kept(fixture: &Fixture, file: &str) -> Value {
    serde_json::from_str(&disk(fixture, file)).unwrap()
}

fn current(cx: &TestAppContext, ws: &Entity<Workspace>) -> Value {
    ws.read_with(cx, |ws, _| ws.layout_for_test())
}

fn layout(tabs: &[&str]) -> Value {
    json!({
        "groups": [{"share": 1., "column": 0, "height": 1., "tabs": tabs, "active": tabs.len().checked_sub(1)}],
        "focused": 0, "sidebar_width": 260., "links_width": 240., "links_shown": true, "right_tab": "links"
    })
}

fn views(cx: &TestAppContext, ws: &Entity<Workspace>) -> Vec<String> {
    ws.read_with(cx, |ws, _| ws.view_titles_for_test())
}

#[gpui::test]
fn docked_note_round_trips_in_last_and_named_layouts(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, view) = open(cx, &fixture, &["a.md", "b.md"]);
    command(view, "Dock this note beside the document");
    let saved = current(view, &ws);
    assert_eq!(saved["docked_note"], json!({"group": 0, "tab": 1}));
    command(view, "Manage layouts");
    input(view, "Docked");
    keys(view, "enter escape");
    command(view, "Close vault");
    assert_eq!(kept(&fixture, LAST), saved);
    assert_eq!(kept(&fixture, NAMED)["layouts"]["Docked"], saved);

    let (ws, view) = open(cx, &fixture, &[]);
    assert_eq!(ws.read_with(view, |ws, _| ws.dock_note_for_test()).as_deref(), Some("b"));
    assert_eq!(active_path(view, &ws).as_deref(), Some("a.md"));
    click(view, "dock-note-centre");
    repaint(view);
    assert_eq!(active_path(view, &ws).as_deref(), Some("b.md"));
    command(view, "Manage layouts");
    keys(view, "enter");
    assert_eq!(ws.read_with(view, |ws, _| ws.dock_note_for_test()).as_deref(), Some("b"));
}

#[gpui::test]
fn restored_lone_docked_note_has_a_temporary_centre_tab(cx: &mut TestAppContext) {
    let mut saved = layout(&["a.md"]);
    saved["docked_note"] = json!({"group": 0, "tab": 0});
    let fixture = Fixture::new(&[("a.md", "one"), (LAST, &saved.to_string())]);
    let (ws, view) = open(cx, &fixture, &[]);
    assert_eq!(ws.read_with(view, |ws, _| ws.dock_note_for_test()).as_deref(), Some("a"));
    assert_eq!(active_path(view, &ws), None);
    click(view, "dock-note-centre");
    repaint(view);
    assert_eq!(active_path(view, &ws).as_deref(), Some("a.md"));
    assert_eq!(titles(view, &ws), ["a"]);
}

#[gpui::test]
fn restored_dock_uses_the_selected_duplicate_tab(cx: &mut TestAppContext) {
    let mut saved = layout(&["a.md", "a.md"]);
    saved["groups"][0]["active"] = json!(0);
    saved["groups"][0]["repeated_notes"] = json!(true);
    saved["docked_note"] = json!({"group": 0, "tab": 1});
    let fixture = Fixture::new(&[("a.md", "one"), (LAST, &saved.to_string())]);
    let (ws, view) = open(cx, &fixture, &[]);
    let (views, dock) = ws.read_with(view, |ws, _| (ws.note_views_for_test(), ws.dock_note_view_for_test()));
    assert_eq!(views.len(), 2);
    assert_eq!(dock.as_ref(), views.get(1));
    assert_ne!(dock.as_ref(), views.first());
}

#[gpui::test]
fn missing_and_malformed_docked_notes_leave_other_tabs_available(cx: &mut TestAppContext) {
    for dock in [json!({"group": 0, "tab": 1}), json!({"group": "bad", "tab": 0})] {
        let mut saved = layout(&["a.md", "missing.md"]);
        saved["docked_note"] = dock;
        let fixture = Fixture::new(&[("a.md", "one"), (LAST, &saved.to_string())]);
        let (ws, view) = open(cx, &fixture, &[]);
        assert_eq!(ws.read_with(view, |ws, _| ws.dock_note_for_test()), None);
        assert_eq!(active_path(view, &ws).as_deref(), Some("a.md"));
    }
}

#[gpui::test]
fn saved_tabs_build_only_as_they_are_shown(cx: &mut TestAppContext) {
    let mut saved = layout(&["a.md", "b.md", "c.md"]);
    saved["groups"][0]["active"] = json!(1);
    saved["groups"][0]["pinned"] = json!(1);
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three"), (LAST, &saved.to_string())]);
    let (ws, view) = open(cx, &fixture, &[]);
    assert_eq!(titles(view, &ws), ["a", "b", "c"]);
    assert_eq!(views(view, &ws), ["b"]);
    assert_eq!(current(view, &ws), saved);
    ws.update(view, |ws, cx| ws.save_all(cx));
    assert_eq!(ws.read_with(view, |ws, _| ws.note_writes_for_test()), 0);

    click(view, "tab-0-label");
    assert_eq!(text(view, &ws).as_deref(), Some("one"));
    assert_eq!(views(view, &ws), ["a", "b"]);
    saved["groups"][0]["active"] = json!(0);
    assert_eq!(current(view, &ws), saved);
    click(view, "tab-1-label");
    keys(view, "secondary-alt-right");
    assert_eq!(text(view, &ws).as_deref(), Some("three"));
    assert_eq!(views(view, &ws), ["a", "b", "c"]);
}

#[gpui::test]
fn parked_tabs_follow_renames_and_read_fresh_text_when_shown(cx: &mut TestAppContext) {
    let saved = layout(&["a.md", "b.md", "c.md"]);
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three"), (LAST, &saved.to_string())]);
    let (ws, view) = open(cx, &fixture, &[]);
    right_click(view, &row_of(view, &ws, "a.md"));
    click(view, "menu-item-9");
    input(view, "renamed");
    keys(view, "enter");
    assert_eq!(titles(view, &ws), ["renamed", "b", "c"]);
    fs::write(fixture.root.join("b.md"), "fresh").unwrap();
    ws.update(view, |ws, cx| ws.apply_events_for_test(vec![VaultEvent::Changed(path("b.md"))], cx));
    assert_eq!(views(view, &ws), ["c"]);

    click(view, "tab-0-label");
    assert_eq!(active_path(view, &ws).as_deref(), Some("renamed.md"));
    assert_eq!(text(view, &ws).as_deref(), Some("one"));
    keys(view, "secondary-alt-right");
    assert_eq!(text(view, &ws).as_deref(), Some("fresh"));
}

#[gpui::test]
fn both_shown_tabs_are_built_and_parked_tabs_can_move_pin_and_close(cx: &mut TestAppContext) {
    let mut saved = layout(&[]);
    saved["groups"] = json!([
        {"share": 0.5, "column": 0, "height": 1., "tabs": ["a.md", "b.md", "c.md"], "active": 2},
        {"share": 0.5, "column": 1, "height": 1., "tabs": ["d.md"], "active": 0}
    ]);
    let fixture = Fixture::new(&[
        ("a.md", "one"),
        ("b.md", "two"),
        ("c.md", "three"),
        ("d.md", "four"),
        (LAST, &saved.to_string()),
    ]);
    let (ws, view) = open(cx, &fixture, &[]);
    assert_eq!(views(view, &ws), ["c", "d"]);
    assert_eq!(current(view, &ws), saved);
    right_click(view, "group-0-tab-0-label");
    click(view, "tab-menu-item-4"); // Pin a.
    assert_eq!(current(view, &ws)["groups"][0]["pinned"], 1);
    assert_eq!(views(view, &ws), ["c", "d"]);
    right_click(view, "group-0-tab-0-label");
    click(view, "tab-menu-item-2"); // Move a right.
    assert_eq!(current(view, &ws)["groups"][1]["tabs"], json!(["a.md", "d.md"]));
    assert_eq!(current(view, &ws)["groups"][1]["pinned"], 1);
    assert_eq!(views(view, &ws), ["c", "d"]);
    right_click(view, "group-0-tab-0-label");
    click(view, "tab-menu-item-6"); // Close b.
    assert_eq!(current(view, &ws)["groups"][0]["tabs"], json!(["c.md"]));
    assert_eq!(views(view, &ws), ["c", "d"]);

    right_click(view, "group-1-tab-1-label");
    click(view, "tab-menu-item-6"); // Closing the shown d builds a.
    assert_eq!(views(view, &ws), ["c", "a"]);
    assert_eq!(text(view, &ws).as_deref(), Some("one"));
}

#[gpui::test]
fn a_saved_tab_that_disappears_before_activation_closes_with_an_error(cx: &mut TestAppContext) {
    let saved = layout(&["a.md", "b.md"]);
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), (LAST, &saved.to_string())]);
    let (ws, view) = open(cx, &fixture, &[]);
    fs::remove_file(fixture.root.join("a.md")).unwrap();
    click(view, "tab-0-label");
    assert_eq!(titles(view, &ws), ["b"]);
    assert!(status(view, &ws).is_some_and(|message| message.starts_with("a.md:")));
}

#[gpui::test]
fn lazy_copies_take_the_open_text_and_share_edits(cx: &mut TestAppContext) {
    for first in [0, 1] {
        let mut saved = layout(&[]);
        saved["groups"] = json!([
            {"share": 0.5, "column": 0, "height": 1., "tabs": ["a.md", "b.md"], "active": first},
            {"share": 0.5, "column": 1, "height": 1., "tabs": ["a.md", "c.md"], "active": 1}
        ]);
        let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three"), (LAST, &saved.to_string())]);
        let (ws, view) = open(cx, &fixture, &[]);
        assert_eq!(views(view, &ws), [if first == 0 { "a" } else { "b" }, "c"]);
        click(view, "group-0-tab-0-label");
        keys(view, "home");
        input(view, "x");
        click(view, "group-1-tab-0-label");
        assert_eq!(text(view, &ws).as_deref(), Some("xone"));
        keys(view, "home");
        input(view, "y");
        click(view, "group-0-tab-0-label");
        assert_eq!(text(view, &ws).as_deref(), Some("yxone"));
        keys(view, "secondary-s");
        assert_eq!(disk(&fixture, "a.md"), "yxone");
        assert_eq!(ws.read_with(view, |ws, _| ws.note_writes_for_test()), 1);
    }
}

fn resize(cx: &mut VisualTestContext, splitter: &str, dx: f32) {
    let from = bounds(cx, splitter).center();
    drag(cx, from, point(from.x + px(dx), from.y));
}

#[gpui::test]
fn a_split_and_its_panels_come_back_and_quiet_frames_do_no_work(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, view) = open(cx, &fixture, &["a.md", "b.md", "c.md"]);
    command(view, "Split right");
    click(view, "group-0-tab-0-label");
    click(view, "group-1-tab-0-label");
    resize(view, "group-splitter-0", 40.);
    resize(view, "splitter-left", 20.);
    resize(view, "splitter-right", -30.);
    click(view, "right-tab-outline");
    click(view, "links-toggle");
    assert!(!links_shown(view, &ws));
    advance(view, 999);
    assert!(!fixture.root.join(LAST).exists());
    advance(view, 1);
    let expected = current(view, &ws);
    let groups = &expected["groups"];
    assert_eq!(groups[0]["tabs"], json!(["a.md", "b.md", "c.md"]));
    assert_eq!(groups[1]["tabs"], json!(["c.md"]));
    assert_eq!(groups[0]["active"], 0);
    assert_eq!(groups[1]["active"], 0);
    assert!(groups[0]["share"].as_f64().unwrap() > 0.5);
    assert!(groups[1]["share"].as_f64().unwrap() < 0.5);
    assert_eq!(expected["focused"], 1);
    assert_eq!(expected["sidebar_width"], 280.);
    assert_eq!(expected["links_width"], 270.);
    assert_eq!(expected["links_shown"], false);
    assert_eq!(expected["right_tab"], "outline");
    assert_eq!(kept(&fixture, LAST), expected);
    assert_eq!(ws.read_with(view, |ws, _| ws.layout_counts_for_test()), (1, 1));
    for _ in 0..20 {
        view.update(|window, _| window.refresh());
        repaint(view);
    }
    advance(view, 1200);
    assert_eq!(ws.read_with(view, |ws, _| ws.layout_counts_for_test()), (1, 1));

    let (ws, view) = open(cx, &fixture, &[]);
    assert_eq!(current(view, &ws), expected);
    assert_eq!(active_path(view, &ws).as_deref(), Some("c.md"));
    assert!(!links_shown(view, &ws));
}

#[gpui::test]
fn a_split_down_round_trips_in_last_and_named_layouts(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, view) = open(cx, &fixture, &["a.md", "b.md", "c.md"]);
    command(view, "Split down");
    command(view, "Focus the group above");
    command(view, "Split right");
    resize(view, "group-splitter-0", 40.);
    let from = bounds(view, "group-row-splitter-0").center();
    drag(view, from, point(from.x, from.y + px(100.)));
    let expected = current(view, &ws);
    let groups = expected["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 3);
    let expected_tabs = [&["a.md", "b.md", "c.md"][..], &["c.md"], &["c.md"]];
    for (group, (column, tabs)) in groups.iter().zip([0, 0, 1].into_iter().zip(expected_tabs)) {
        assert_eq!(group["tabs"], json!(tabs));
        assert_eq!(group["column"], column);
    }
    assert_eq!(groups[0]["share"], groups[1]["share"]);
    assert!(groups[0]["share"].as_f64().unwrap() > 0.5);
    assert!(groups[0]["height"].as_f64().unwrap() > 0.5);
    assert!(groups[1]["height"].as_f64().unwrap() < 0.5);
    assert_eq!(groups[2]["height"], 1.);
    let upper = bounds(view, "group-0-pane");
    let lower = bounds(view, "group-1-pane");
    let right = bounds(view, "group-2-pane");
    command(view, "Manage layouts");
    input(view, "Stacked");
    keys(view, "enter escape");
    command(view, "Close vault");
    assert_eq!(kept(&fixture, LAST), expected);
    assert_eq!(kept(&fixture, NAMED)["layouts"]["Stacked"], expected);

    let (ws, view) = open(cx, &fixture, &[]);
    assert_eq!(current(view, &ws), expected);
    assert_eq!(bounds(view, "group-0-pane"), upper);
    assert_eq!(bounds(view, "group-1-pane"), lower);
    assert_eq!(bounds(view, "group-2-pane"), right);
    let (ws, view) = open(cx, &fixture, &["b.md"]);
    assert_eq!(current(view, &ws), layout(&["b.md"]));
    command(view, "Manage layouts");
    keys(view, "enter");
    assert_eq!(current(view, &ws), expected);
    assert_eq!(bounds(view, "group-1-pane"), lower);
}

#[gpui::test]
fn old_groups_still_form_columns_and_keep_their_extra_keys(cx: &mut TestAppContext) {
    let mut before = layout(&[]);
    before["groups"] = json!([
        {"share": 0.5, "tabs": ["a.md"], "active": 0, "color": "blue"},
        {"share": 0.5, "tabs": ["b.md"], "active": 0}
    ]);
    before["focused"] = json!(1);
    let named = json!({"layouts": {"Old": before}});
    let fixture =
        Fixture::new(&[("a.md", "one"), ("b.md", "two"), (LAST, &before.to_string()), (NAMED, &named.to_string())]);
    let (ws, view) = open(cx, &fixture, &[]);
    assert_eq!(active_path(view, &ws).as_deref(), Some("b.md"));
    let first = bounds(view, "group-0-pane");
    let second = bounds(view, "group-1-pane");
    assert_eq!(first.top(), second.top());
    assert_eq!(first.size.height, second.size.height);
    assert!(second.left() > first.right());
    click(view, "links-toggle");
    advance(view, 1200);
    let written = kept(&fixture, LAST);
    assert_eq!(written["groups"][0]["color"], "blue");
    for index in 0..2 {
        assert_eq!(written["groups"][index]["column"], index);
        assert_eq!(written["groups"][index]["height"], 1.);
    }
    keys(view, "secondary-w");
    command(view, "Manage layouts");
    keys(view, "enter");
    assert_eq!(bounds(view, "group-0-pane"), first);
    assert_eq!(bounds(view, "group-1-pane"), second);
    assert_eq!(active_path(view, &ws).as_deref(), Some("b.md"));
    assert_eq!(kept(&fixture, NAMED), named);
}

#[gpui::test]
fn explicit_paths_override_the_last_layout_and_missing_groups_are_left_out(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (_, view) = open(cx, &fixture, &["a.md", "b.md"]);
    command(view, "Split right");
    advance(view, 1200);
    let (ws, view) = open(cx, &fixture, &["c.md"]);
    assert_eq!(current(view, &ws), layout(&["c.md"]));

    fs::remove_file(fixture.root.join("b.md")).unwrap();
    let (ws, view) = open(cx, &fixture, &[]);
    assert_eq!(current(view, &ws), layout(&["a.md"]));
    assert_eq!(active_path(view, &ws).as_deref(), Some("a.md"));
    fs::remove_file(fixture.root.join("a.md")).unwrap();
    let (ws, view) = open(cx, &fixture, &[]);
    assert_eq!(current(view, &ws), layout(&[]));
}

#[gpui::test]
fn leaving_flushes_the_layout_and_the_graph_comes_back_as_a_graph(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (_, view) = open(cx, &fixture, &["a.md"]);
    keys(view, "secondary-g");
    assert!(!fixture.root.join(LAST).exists());
    command(view, "Close vault");
    assert_eq!(kept(&fixture, LAST), layout(&["a.md", "graph"]));
    let (ws, view) = open(cx, &fixture, &[]);
    assert_eq!(current(view, &ws), layout(&["a.md", "graph"]));
    assert!(ws.read_with(view, |ws, _| ws.graph_for_test().is_some()));
}

#[gpui::test]
fn rename_and_move_follow_paths_in_both_files(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("folder/b.md", "two"), ("into/c.md", "three")]);
    let (ws, view) = open(cx, &fixture, &["a.md", "folder/b.md"]);
    command(view, "Manage layouts");
    input(view, "Example");
    keys(view, "enter");
    keys(view, "escape");
    advance(view, 1200);
    let sidebar = ws.read_with(view, |ws, _| ws.sidebar_for_test().clone());
    sidebar.update(view, |_, cx| cx.emit(SidebarEvent::Rename { from: path("a.md"), name: "renamed".into() }));
    advance(view, 1200);
    let renamed = layout(&["renamed.md", "folder/b.md"]);
    assert_eq!(kept(&fixture, LAST), renamed);
    assert_eq!(kept(&fixture, NAMED), json!({"layouts": {"Example": renamed}}));
    sidebar.update(view, |_, cx| cx.emit(SidebarEvent::Move { from: path("folder"), into: Some(path("into")) }));
    advance(view, 1200);
    let moved = layout(&["renamed.md", "into/folder/b.md"]);
    assert_eq!(kept(&fixture, LAST), moved);
    assert_eq!(kept(&fixture, NAMED), json!({"layouts": {"Example": moved}}));
}

#[gpui::test]
fn the_manager_saves_loads_overwrites_and_deletes_and_loading_saves_edits(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, view) = open(cx, &fixture, &["a.md"]);
    command(view, "Manage layouts");
    bounds(view, "layouts-row-0"); // Empty state.
    input(view, "Example");
    keys(view, "enter");
    assert_eq!(kept(&fixture, NAMED), json!({"layouts": {"Example": layout(&["a.md"])}}));
    bounds(view, "layout-delete-Example");
    keys(view, "escape");

    click(view, &row_of(view, &ws, "b.md"));
    keys(view, "secondary-a");
    input(view, "an unsaved edit");
    assert_eq!(disk(&fixture, "b.md"), "two");
    command(view, "Manage layouts");
    keys(view, "enter");
    assert_eq!(disk(&fixture, "b.md"), "an unsaved edit");
    assert_eq!(current(view, &ws), layout(&["a.md"]));

    click(view, &row_of(view, &ws, "b.md"));
    command(view, "Manage layouts");
    keys(view, "secondary-enter");
    assert_eq!(kept(&fixture, NAMED), json!({"layouts": {"Example": layout(&["a.md", "b.md"])}}));
    click(view, "layout-delete-Example");
    repaint(view);
    assert_eq!(kept(&fixture, NAMED), json!({"layouts": {}}));
    assert_eq!(ws.read_with(view, |ws, cx| ws.layout_names_for_test(cx)), Some(vec![]));
    assert_eq!(titles(view, &ws), ["a", "b"]);
}

#[gpui::test]
fn the_manager_lists_names_in_order_and_supports_arrow_and_mouse_selection(cx: &mut TestAppContext) {
    let named = json!({"layouts": {"Zebra": layout(&["b.md"]), "Alpha": layout(&["a.md"])}});
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), (NAMED, &named.to_string())]);
    let (ws, view) = open(cx, &fixture, &[]);
    command(view, "Manage layouts");
    assert!(bounds(view, "layout-delete-Alpha").top() < bounds(view, "layout-delete-Zebra").top());
    keys(view, "down");
    keys(view, "enter");
    assert_eq!(current(view, &ws), layout(&["b.md"]));
    command(view, "Manage layouts");
    click(view, "layouts-row-0");
    repaint(view);
    assert_eq!(current(view, &ws), layout(&["a.md"]));
}

#[gpui::test]
fn a_failed_document_save_prevents_loading_a_named_layout(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let named = json!({"layouts": {"Example": layout(&["a.md"])}});
    fs::create_dir(fixture.root.join(".olivin")).unwrap();
    fs::write(fixture.root.join(NAMED), named.to_string()).unwrap();
    let (ws, view) = open(cx, &fixture, &["b.md"]);
    keys(view, "secondary-a");
    input(view, "cannot be saved yet");
    let b = fixture.root.join("b.md");
    fs::remove_file(&b).unwrap();
    fs::create_dir(&b).unwrap();
    command(view, "Manage layouts");
    click(view, "layouts-row-0");
    repaint(view);
    assert!(status(view, &ws).is_some_and(|message| message.starts_with("cannot save b.md:")));
    assert_eq!(current(view, &ws), layout(&["b.md"]));
    assert_eq!(text(view, &ws).as_deref(), Some("cannot be saved yet"));
}

#[gpui::test]
fn extra_keys_survive_writes_in_both_files(cx: &mut TestAppContext) {
    let mut before = layout(&["a.md"]);
    before["future"] = json!(17);
    before["groups"][0]["color"] = json!("blue");
    let named = json!({"layouts": {"Example": before}, "version": 2});
    let fixture = Fixture::new(&[("a.md", "one"), (LAST, &before.to_string()), (NAMED, &named.to_string())]);
    let (_, view) = open(cx, &fixture, &[]);
    click(view, "links-toggle");
    advance(view, 1200);
    before["links_shown"] = json!(false);
    assert_eq!(kept(&fixture, LAST), before);
    command(view, "Manage layouts");
    keys(view, "secondary-enter");
    assert_eq!(kept(&fixture, NAMED), json!({"layouts": {"Example": before}, "version": 2}));
}

#[gpui::test]
fn unreadable_named_layouts_are_kept_and_listed(cx: &mut TestAppContext) {
    let good = layout(&["a.md"]);
    let mut newer = good.clone();
    newer["right_tab"] = json!("calendar");
    let named = json!({"layouts": {"Good": good, "Newer": newer}});
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), (NAMED, &named.to_string())]);
    let (ws, view) = open(cx, &fixture, &["a.md", "b.md"]);
    command(view, "Split right");
    let third = current(view, &ws);
    command(view, "Manage layouts");
    input(view, "Third");
    keys(view, "enter");
    assert_eq!(kept(&fixture, NAMED), json!({"layouts": {"Good": good, "Newer": newer, "Third": third}}));
    keys(view, "secondary-a backspace");
    assert_eq!(
        ws.read_with(view, |ws, cx| ws.layout_names_for_test(cx)),
        Some(vec!["Good".into(), "Newer".into(), "Third".into()])
    );
    input(view, "Newer");
    keys(view, "enter");
    assert_eq!(current(view, &ws), third);
    assert_eq!(status(view, &ws).as_deref(), Some("cannot read layout \"Newer\""));
    assert_eq!(ws.read_with(view, |ws, cx| ws.layout_names_for_test(cx)), Some(vec!["Newer".into()]));
    keys(view, "secondary-a");
    input(view, "Good");
    keys(view, "enter");
    assert_eq!(current(view, &ws), good);
}

#[gpui::test]
fn broken_files_stay_until_their_layout_changes(cx: &mut TestAppContext) {
    const BACKUP: &str = ".olivin/workspaces.broken.json";
    let fixture = Fixture::new(&[("a.md", "one"), (LAST, "not JSON"), (NAMED, "[]"), (BACKUP, "older backup")]);
    let (ws, view) = open(cx, &fixture, &[]);
    assert!(titles(view, &ws).is_empty());
    advance(view, 2000);
    assert_eq!(disk(&fixture, LAST), "not JSON");
    assert_eq!(disk(&fixture, NAMED), "[]");
    click(view, &row_of(view, &ws, "a.md"));
    advance(view, 1200);
    assert_eq!(kept(&fixture, LAST), layout(&["a.md"]));
    assert_eq!(disk(&fixture, NAMED), "[]");
    assert_eq!(disk(&fixture, BACKUP), "older backup");
    assert!(!fixture.root.join(".olivin/workspace.broken.json").exists());
    command(view, "Manage layouts");
    input(view, "Example");
    keys(view, "enter");
    assert_eq!(kept(&fixture, NAMED), json!({"layouts": {"Example": layout(&["a.md"])}}));
    assert_eq!(disk(&fixture, BACKUP), "[]");
    keys(view, "secondary-enter");
    assert_eq!(disk(&fixture, BACKUP), "[]");
}

#[gpui::test]
fn a_task_view_in_front_does_not_lose_the_layout(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, view) = open(cx, &fixture, &["a.md", "b.md"]);
    command(view, "Tasks: Open agenda");
    assert_eq!(titles(view, &ws), ["a", "b", "Agenda"]);
    let saved = current(view, &ws);
    assert_eq!(saved["groups"][0]["tabs"].as_array().map(Vec::len), Some(2));
    assert!(saved["groups"][0]["active"].as_u64().is_none_or(|active| active < 2), "{saved}");
}

#[gpui::test]
fn a_layout_with_an_active_tab_that_was_not_saved_still_loads(cx: &mut TestAppContext) {
    let mut saved = layout(&["a.md", "b.md"]);
    saved["groups"][0]["active"] = json!(2);
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), (LAST, &saved.to_string())]);
    let (ws, view) = open(cx, &fixture, &[]);
    assert_eq!(titles(view, &ws), ["a", "b"]);
    assert_eq!(active_path(view, &ws).as_deref(), Some("b.md"));
}

#[gpui::test]
fn a_stacked_group_comes_back_and_an_old_layout_without_the_field_keeps_the_bar(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, view) = open(cx, &fixture, &["a.md", "b.md"]);
    command(view, "Toggle stacked tabs");
    assert_eq!(ws.read_with(view, |ws, _| ws.side_by_side_for_test()), vec![true]);
    advance(view, 1200);
    assert_eq!(kept(&fixture, LAST)["groups"][0]["side_by_side"], json!(true));
    assert!(bounds(view, "group-0-stack-strip-1").size.width > px(0.));
    command(view, "Close vault");
    let (ws, view) = open(cx, &fixture, &[]);
    assert_eq!(ws.read_with(view, |ws, _| ws.side_by_side_for_test()), vec![true]);
    assert_eq!(active_path(view, &ws).as_deref(), Some("b.md"));
    assert!(bounds(view, "group-0-stack-strip-1").size.width > px(0.));

    // A layout written before stacked tabs existed shows the bar, and a toggle writes the field.
    let before = layout(&["a.md"]);
    let fixture = Fixture::new(&[("a.md", "one"), (LAST, &before.to_string())]);
    let (ws, view) = open(cx, &fixture, &[]);
    assert_eq!(ws.read_with(view, |ws, _| ws.side_by_side_for_test()), vec![false]);
    command(view, "Toggle stacked tabs");
    advance(view, 1200);
    assert_eq!(kept(&fixture, LAST)["groups"][0]["side_by_side"], json!(true));
    command(view, "Toggle stacked tabs");
    advance(view, 1200);
    let written = kept(&fixture, LAST);
    assert!(written["groups"][0].get("side_by_side").is_none());
    assert_eq!(current(view, &ws), layout(&["a.md"]));
}

#[gpui::test]
fn explicit_files_keep_the_saved_docks_and_replace_only_document_tabs(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (_, view) = open(cx, &fixture, &["a.md"]);
    resize(view, "splitter-left", 40.);
    resize(view, "splitter-right", -70.);
    click(view, "right-tab-outline");
    click(view, "links-toggle");
    advance(view, 1200);
    let (ws, view) = open(cx, &fixture, &["b.md"]);
    let restored = current(view, &ws);
    assert_eq!(restored["groups"], layout(&["b.md"])["groups"]);
    assert_eq!(restored["sidebar_width"], 300.);
    assert_eq!(restored["links_width"], 310.);
    assert_eq!(restored["right_tab"], "outline");
    assert_eq!(restored["links_shown"], false);
}
