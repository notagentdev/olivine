//! Dock and ribbon drag interactions, driven through the window's pointer and keyboard.

use gpui::{Bounds, Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px, size};
use serde_json::{Value, json};

use crate::root::Launch;
use crate::ui_tests::{Fixture, advance, bounds, click, disk, drag, opening, repaint, selector, start, workspace};
use crate::workspace::Workspace;

const LAST: &str = ".olivin/workspace.json";
const OUTLINE: &str = "right-tab-outline";
const TAGS: &str = "right-tab-tags";
const LINKS: &str = "right-tab-links";
const FILES: &str = "files-toggle";

fn open<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    open_note: bool,
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let open = if open_note { vec!["a.md".into()] } else { Vec::new() };
    let (root, view) = start(cx, fixture, Launch { open, ..opening(fixture) });
    view.simulate_resize(size(px(1500.), px(800.)));
    repaint(view);
    (workspace(view, &root), view)
}

fn layout(cx: &TestAppContext, ws: &Entity<Workspace>) -> Value {
    ws.read_with(cx, |ws, _| ws.layout_for_test())
}

fn at(bounds: Bounds<Pixels>, x: f32, y: f32) -> Point<Pixels> {
    point(bounds.origin.x + bounds.size.width * x, bounds.origin.y + bounds.size.height * y)
}

fn drop_panel(cx: &mut VisualTestContext, id: &str, target: Point<Pixels>) {
    let source = bounds(cx, id).center();
    drag(cx, source, target);
    repaint(cx);
}

fn before(cx: &mut VisualTestContext, id: &str, destination: &str) {
    let target = at(bounds(cx, destination), 0.25, 0.5);
    drop_panel(cx, id, target);
}

fn keys(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

fn command(cx: &mut VisualTestContext, name: &str) {
    keys(cx, "secondary-p");
    cx.simulate_input(name);
    repaint(cx);
    keys(cx, "enter");
}

#[gpui::test]
fn a_panel_reorders_and_moves_to_the_other_strip_where_it_can_be_selected(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "# A\n\n#topic")]);
    let (ws, view) = open(cx, &fixture, true);

    before(view, OUTLINE, LINKS);
    assert!(bounds(view, OUTLINE).left() < bounds(view, LINKS).left());
    assert_eq!(layout(view, &ws)["docks"]["right"][0]["panels"][0], "outline");

    before(view, TAGS, FILES);
    let docks = layout(view, &ws)["docks"].clone();
    assert_eq!(docks["left"][0]["panels"], json!(["tags", "files", "search", "bookmarks"]));
    assert_eq!(docks["right"][0]["panels"], json!(["outline", "links", "properties", "footnotes", "git"]));
    assert!(bounds(view, TAGS).left() < bounds(view, FILES).left());
    click(view, FILES);
    repaint(view);
    click(view, TAGS);
    repaint(view);
    assert_eq!(layout(view, &ws)["docks"]["left"][0]["shown"], "tags");
    bounds(view, "tags-row-0");
    click(view, TAGS);
    repaint(view);
    assert_eq!(layout(view, &ws)["docks"]["left_shown"], false);
    click(view, TAGS);
    repaint(view);
    assert_eq!(layout(view, &ws)["docks"]["left_shown"], true);
}

#[gpui::test]
fn splitting_resizing_and_removing_a_dock_group(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "# A")]);
    let (ws, view) = open(cx, &fixture, true);
    let bottom = at(bounds(view, "dock-left-body-0"), 0.5, 0.9);
    drop_panel(view, TAGS, bottom);
    assert_eq!(layout(view, &ws)["docks"]["left"][1]["panels"], json!(["tags"]));
    assert!(bounds(view, TAGS).top() > bounds(view, FILES).bottom());

    let splitter = bounds(view, "dock-left-splitter-1").center();
    drag(view, splitter, point(splitter.x, splitter.y + px(60.)));
    repaint(view);
    assert!(layout(view, &ws)["docks"]["left"][0]["height"].as_f64().unwrap() > 0.5);

    before(view, TAGS, LINKS);
    assert_eq!(layout(view, &ws)["docks"]["left"].as_array().unwrap().len(), 1);
}

#[gpui::test]
fn opening_an_empty_dock_restores_its_default_panels_without_duplicates(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "# A")]);
    let (ws, view) = open(cx, &fixture, true);
    let start = layout(view, &ws);
    let ribbon = bounds(view, "ribbon-graph").center();
    drop_panel(view, FILES, ribbon);
    assert_eq!(layout(view, &ws), start, "a drop outside the zones does nothing");

    for id in [FILES, "search-toggle", "bookmarks-toggle"] {
        let middle = bounds(view, "dock-right-body-0").center();
        drop_panel(view, id, middle);
    }
    let empty = layout(view, &ws);
    assert_eq!(empty["docks"]["left"], json!([]));
    assert_eq!(empty["docks"]["left_shown"], false);
    assert_eq!(empty["docks"]["right"][0]["panels"].as_array().unwrap().len(), 9);

    click(view, "left-dock-toggle");
    repaint(view);
    click(view, LINKS);
    repaint(view);
    assert_eq!(layout(view, &ws), start);
}

#[gpui::test]
fn a_panel_can_split_the_centre_and_return_to_a_dock(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "# A")]);
    let (ws, view) = open(cx, &fixture, true);
    let right = at(bounds(view, "document"), 0.9, 0.5);
    drop_panel(view, OUTLINE, right);

    assert_eq!(layout(view, &ws)["groups"][1]["column"], 1);
    assert_eq!(layout(view, &ws)["groups"][1]["tabs"], json!([{"panel": "outline"}]));
    before(view, "group-1-tab-0-label", LINKS);
    assert_eq!(layout(view, &ws)["groups"].as_array().unwrap().len(), 1);
    assert_eq!(layout(view, &ws)["docks"]["right"][0]["panels"][0], "outline");
}

#[gpui::test]
fn a_panel_drag_marks_the_place_and_zone_until_escape(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "# A")]);
    let (ws, view) = open(cx, &fixture, true);
    let before = layout(view, &ws);
    let start = bounds(view, OUTLINE).center();
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    let strip = at(bounds(view, FILES), 0.25, 0.5);
    view.simulate_mouse_move(strip, Some(MouseButton::Left), Modifiers::none());
    repaint(view);
    assert_eq!(bounds(view, "panel-drag-place").size.width, px(2.));

    let body = bounds(view, "dock-left-body-0");
    let destination = at(body, 0.5, 0.5);
    view.simulate_mouse_move(destination, Some(MouseButton::Left), Modifiers::none());
    repaint(view);
    assert_eq!(bounds(view, "panel-drag-zone"), body);
    let chip = bounds(view, "panel-drag-chip");
    assert_eq!(chip.origin, point(destination.x + px(12.), destination.y + px(12.)));
    keys(view, "escape");
    view.simulate_mouse_up(destination, MouseButton::Left, Modifiers::none());
    repaint(view);
    assert_eq!(layout(view, &ws), before);
}

#[gpui::test]
fn the_docks_and_centre_panels_survive_restart_and_named_layouts(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "# A")]);
    let (ws, view) = open(cx, &fixture, true);
    let bottom = at(bounds(view, "dock-left-body-0"), 0.5, 0.9);
    drop_panel(view, TAGS, bottom);
    let right = at(bounds(view, "document"), 0.9, 0.5);
    drop_panel(view, OUTLINE, right);
    let moved = layout(view, &ws);
    command(view, "Manage layouts");
    view.simulate_input("Panels");
    repaint(view);
    keys(view, "enter escape");
    advance(view, 1200);
    assert_eq!(serde_json::from_str::<Value>(&disk(&fixture, LAST)).unwrap(), moved);

    let (ws, view) = open(cx, &fixture, false);
    assert_eq!(layout(view, &ws), moved);
    command(view, "Reset panel layout");
    let reset = layout(view, &ws);
    assert!(reset.get("docks").is_none());
    assert_eq!(reset["right_tab"], "links");
    assert_eq!(reset["groups"].as_array().unwrap().len(), 1);
    assert_eq!(reset["sidebar_width"], moved["sidebar_width"]);
    assert_eq!(reset["links_width"], moved["links_width"]);
    command(view, "Manage layouts");
    keys(view, "enter");
    assert_eq!(layout(view, &ws), moved);
}

#[gpui::test]
fn search_is_ready_when_moved_to_a_dock_or_centre_and_restored(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "# A")]);
    let (_, view) = open(cx, &fixture, true);
    let right = bounds(view, "dock-right-body-0").center();
    drop_panel(view, "search-toggle", right);
    assert!(bounds(view, "search-field").left() >= bounds(view, "dock-right-body-0").left());
    advance(view, 1200);

    let (ws, view) = open(cx, &fixture, false);
    assert!(bounds(view, "search-field").left() >= bounds(view, "dock-right-body-0").left());
    let centre = at(bounds(view, "document"), 0.9, 0.5);
    drop_panel(view, "search-toggle", centre);
    bounds(view, "search-field");
    view.simulate_input("needle");
    assert_eq!(ws.read_with(view, |ws, cx| ws.search_query_for_test(cx)), "needle");
    advance(view, 1200);

    let (_, view) = open(cx, &fixture, false);
    bounds(view, "search-field");
}

#[gpui::test]
fn a_legacy_layout_selects_the_saved_panel_in_the_default_dock(cx: &mut TestAppContext) {
    let old = json!({
        "groups": [{"share": 1., "tabs": ["a.md"], "active": 0}], "focused": 0,
        "sidebar_width": 260., "links_width": 240., "links_shown": true, "right_tab": "outline"
    });
    let fixture = Fixture::new(&[("a.md", "# A"), (LAST, &old.to_string())]);
    let (ws, view) = open(cx, &fixture, false);
    let saved = layout(view, &ws);
    assert_eq!(saved["right_tab"], "outline");
    assert!(saved.get("docks").is_none());
    assert!(bounds(view, OUTLINE).left() > bounds(view, LINKS).left());
}

#[gpui::test]
fn a_moved_git_panel_stays_in_place_but_is_not_drawn_when_off(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "# A"), (".olivin/config.json", r#"{"git":{"on":true}}"#)]);
    let (ws, view) = open(cx, &fixture, true);
    before(view, "right-tab-git", FILES);
    assert_eq!(layout(view, &ws)["docks"]["left"][0]["panels"][0], "git");
    keys(view, "secondary-,");
    click(view, "settings-section-git");
    repaint(view);
    click(view, "settings-git-on");
    repaint(view);
    click(view, "settings-close");
    repaint(view);
    advance(view, 1200);

    let (ws, view) = open(cx, &fixture, false);
    assert_eq!(layout(view, &ws)["docks"]["left"][0]["panels"][0], "git");
    assert!(view.debug_bounds(selector("right-tab-git")).is_none());
    bounds(view, FILES);
}

fn set_git_from_settings(view: &mut VisualTestContext) {
    keys(view, "secondary-,");
    click(view, "settings-section-git");
    repaint(view);
    click(view, "settings-git-on");
    repaint(view);
    click(view, "settings-close");
    repaint(view);
}

#[gpui::test]
fn a_disabled_git_dock_row_leaves_no_gap(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "# A"), (".olivin/config.json", r#"{"git":{"on":true}}"#)]);
    let (ws, view) = open(cx, &fixture, true);
    let original = bounds(view, "dock-right-body-0");
    drop_panel(view, "right-tab-git", at(original, 0.5, 0.1));
    let docks = layout(view, &ws)["docks"]["right"].clone();
    assert_eq!(docks[0]["panels"], json!(["git"]));
    assert!(bounds(view, "dock-right-body-1").size.height < original.size.height);

    set_git_from_settings(view);
    assert_eq!(bounds(view, "dock-right-body-1"), original);
    assert_eq!(layout(view, &ws)["docks"]["right"], docks);

    set_git_from_settings(view);
    assert!(bounds(view, "dock-right-body-1").size.height < original.size.height);
}

#[gpui::test]
fn a_disabled_git_tab_is_deselected_and_skipped_in_both_directions(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "# A"), ("b.md", "# B"), (".olivin/config.json", r#"{"git":{"on":true}}"#)]);
    let (root, view) = start(cx, &fixture, Launch { open: vec!["a.md".into(), "b.md".into()], ..opening(&fixture) });
    view.simulate_resize(size(px(1500.), px(800.)));
    repaint(view);
    let ws = workspace(view, &root);
    before(view, "right-tab-git", "tab-1-label");
    let tabs = layout(view, &ws)["groups"][0]["tabs"].clone();
    assert_eq!(tabs, json!(["a.md", {"panel": "git"}, "b.md"]));
    assert_eq!(layout(view, &ws)["groups"][0]["active"], 1);

    set_git_from_settings(view);
    assert_eq!(layout(view, &ws)["groups"][0]["active"], 0);
    keys(view, "secondary-alt-right");
    assert_eq!(layout(view, &ws)["groups"][0]["active"], 2);
    keys(view, "secondary-alt-left");
    assert_eq!(layout(view, &ws)["groups"][0]["active"], 0);
    assert_eq!(layout(view, &ws)["groups"][0]["tabs"], tabs);
    advance(view, 1200);

    let (ws, view) = open(cx, &fixture, false);
    assert_eq!(layout(view, &ws)["groups"][0]["tabs"], tabs);
    set_git_from_settings(view);
    keys(view, "secondary-alt-right");
    assert_eq!(layout(view, &ws)["groups"][0]["active"], 1);
}

#[gpui::test]
fn dragging_a_ribbon_button_changes_its_saved_order(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "# A")]);
    let file = fixture.dir.path().join("settings.json");
    let (ws, view) = open(cx, &fixture, true);
    ws.update(view, |ws, cx| ws.set_settings_file(file.clone(), cx));
    repaint(view);
    let start = bounds(view, "ribbon-graph").center();
    let above = at(bounds(view, "ribbon-switcher"), 0.5, 0.25);
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(above, Some(MouseButton::Left), Modifiers::none());
    repaint(view);
    assert_eq!(bounds(view, "ribbon-drag-place").size.height, px(2.));
    view.simulate_mouse_up(above, MouseButton::Left, Modifiers::none());
    repaint(view);
    assert!(bounds(view, "ribbon-graph").top() < bounds(view, "ribbon-switcher").top());
    let saved: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(saved["ribbon_order"][0], "graph");

    let (ws, view) = open(cx, &fixture, false);
    ws.update(view, |ws, cx| ws.set_settings_file(file, cx));
    repaint(view);
    assert!(bounds(view, "ribbon-graph").top() < bounds(view, "ribbon-switcher").top());
}
