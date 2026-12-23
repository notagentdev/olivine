//! Headless tests for the workspace chrome, with a real window and settings file.
//!
//! gpui never clears its debug bounds (`docs/gpui.md`, rule 16), so an element that is gone
//! is proven by the state of the workspace and by the room the layout gives its neighbours,
//! never by a missing bound.

use std::fs;

use gpui::{
    Entity, Modifiers, ScrollDelta, ScrollWheelEvent, TestAppContext, TouchPhase, VisualTestContext, point, px, size,
};

use olivin_editor::Mode;
use serde_json::{Value, json};

use super::{RIBBON_WIDTH, VIEW_HEADER_HEIGHT};
use crate::root::Launch;
use crate::settings::RIBBON_BUTTONS;
use crate::ui_tests::{
    Fixture, active_path, bounds, click, editor_modes, opening, panel_widths, repaint, right_click, row_of, start,
    titles, workspace,
};
use crate::workspace::Workspace;

/// A window on a vault with these files and notes open, its settings the file `json` writes.
fn open<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    files: &[&str],
    json: &str,
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let launch = Launch { open: files.iter().map(|name| (*name).into()).collect(), ..opening(fixture) };
    let file = fixture.dir.path().join("settings.json");
    fs::write(&file, json).expect("the settings file");
    let (root, cx) = start(cx, fixture, launch);
    cx.simulate_resize(size(px(1260.), px(800.)));
    let workspace = workspace(cx, &root);
    workspace.update(cx, |workspace, cx| workspace.set_settings_file(file, cx));
    repaint(cx);
    (workspace, cx)
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

/// Runs a command of the command palette by its title.
fn command(cx: &mut VisualTestContext, title: &str) {
    press(cx, "secondary-p");
    cx.simulate_input(title);
    repaint(cx);
    press(cx, "enter");
}

fn open_settings(cx: &mut VisualTestContext) {
    press(cx, "secondary-,");
}

/// Scrolls the row of `key` into the settings body, where a click reaches it.
fn reveal(cx: &mut VisualTestContext, page: &str, key: &str) {
    click(cx, &format!("settings-section-{page}"));
    repaint(cx);
    let row = format!("settings-row-{}", key.trim_start_matches("settings-"));
    for _ in 0..10 {
        let body = bounds(cx, "settings-body");
        let center = bounds(cx, &row).center();
        if body.contains(&center) {
            return;
        }
        let dy = if center.y < body.origin.y { 400. } else { -400. };
        cx.simulate_event(ScrollWheelEvent {
            position: body.center(),
            delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
        });
        repaint(cx);
    }
}

/// Clicks the switch `key` on `page`, with the settings open.
fn flip(cx: &mut VisualTestContext, page: &str, key: &str) {
    reveal(cx, page, key);
    click(cx, key);
    repaint(cx);
}

fn header_shown(cx: &TestAppContext, workspace: &Entity<Workspace>) -> bool {
    cx.read(|app| workspace.read(app).tab_header_shown())
}

fn ribbon_shown(cx: &TestAppContext, workspace: &Entity<Workspace>) -> bool {
    cx.read(|app| workspace.read(app).ribbon_shown())
}

#[gpui::test]
fn the_tab_header_switch_hides_the_header_of_every_group_and_gives_its_place_to_the_content(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, cx) = open(cx, &fixture, &["a.md", "b.md"], "{}");
    let header = bounds(cx, "document").top();

    open_settings(cx);
    flip(cx, "interface", "settings-tab-header");
    assert!(!header_shown(cx, &ws));
    assert_eq!(
        bounds(cx, "document").top(),
        header - px(VIEW_HEADER_HEIGHT),
        "the document takes the place of the header"
    );

    flip(cx, "interface", "settings-tab-header");
    assert!(header_shown(cx, &ws));
    assert_eq!(bounds(cx, "document").top(), header, "the header takes its place back");

    press(cx, "escape");
    command(cx, "Split right");
    let first = bounds(cx, "group-0-document").top();
    let second = bounds(cx, "group-1-document").top();

    open_settings(cx);
    flip(cx, "interface", "settings-tab-header");
    assert!(!header_shown(cx, &ws));
    assert_eq!(
        bounds(cx, "group-0-document").top(),
        first - px(VIEW_HEADER_HEIGHT),
        "the first group takes the place of the header"
    );
    assert_eq!(bounds(cx, "group-1-document").top(), second - px(VIEW_HEADER_HEIGHT), "so does the second group");
}

#[gpui::test]
fn a_web_tab_keeps_its_header_while_the_note_header_is_off(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx) = open(cx, &fixture, &["a.md"], r#"{"tab_header": false}"#);
    assert!(!header_shown(cx, &ws));

    command(cx, "Web viewer: Open");
    assert!(cx.debug_bounds("web-header").is_some(), "the address field keeps its header");
    assert!(cx.debug_bounds("web-address").is_some());
}

#[gpui::test]
fn the_keys_of_the_workspace_work_with_no_note_in_focus(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx) = open(cx, &fixture, &[], r#"{"tab_header": false}"#);
    // A press where the header was, on the empty tab's document, takes the keys of the chrome.
    let place = bounds(cx, "document").origin + point(px(40.), px(10.));
    cx.simulate_click(place, Modifiers::default());
    repaint(cx);

    press(cx, "secondary-n");
    assert_eq!(titles(cx, &ws).len(), 1, "the key of a new note still works");

    // A split has no header either, and the keys still reach the workspace.
    command(cx, "Split right");
    let tabs = titles(cx, &ws).len();
    let place = bounds(cx, "group-0-document").origin + point(px(40.), px(10.));
    cx.simulate_click(place, Modifiers::default());
    repaint(cx);
    press(cx, "secondary-n");
    assert_eq!(titles(cx, &ws).len(), tabs + 1, "the key works in a split group too");
}

#[gpui::test]
fn the_ribbon_switch_removes_the_ribbon_and_the_room_it_takes(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx) = open(cx, &fixture, &["a.md"], "{}");
    let wide = bounds(cx, "document").size.width;
    let (sidebar, _) = panel_widths(cx, &ws);
    assert!(ribbon_shown(cx, &ws));
    assert_eq!(bounds(cx, "splitter-left").left(), px(sidebar as f32) + px(RIBBON_WIDTH));

    open_settings(cx);
    flip(cx, "interface", "settings-ribbon");
    assert!(!ribbon_shown(cx, &ws));
    assert_eq!(bounds(cx, "document").size.width - wide, px(RIBBON_WIDTH), "the group takes the room");
    assert_eq!(bounds(cx, "splitter-left").left(), px(sidebar as f32), "the sidebar starts at the edge");

    flip(cx, "interface", "settings-ribbon");
    assert!(ribbon_shown(cx, &ws));
    assert_eq!(bounds(cx, "document").size.width, wide, "the ribbon takes its room back");
    assert_eq!(bounds(cx, "splitter-left").left(), px(sidebar as f32) + px(RIBBON_WIDTH));
}

#[gpui::test]
fn both_switches_hold_when_the_app_starts_from_the_file(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx) = open(cx, &fixture, &["a.md"], r#"{"tab_header": false, "ribbon": false}"#);
    assert!(!header_shown(cx, &ws), "the file hides the header at the start");
    assert!(!ribbon_shown(cx, &ws), "the file hides the ribbon at the start");
    let (top, wide) = (bounds(cx, "document").top(), bounds(cx, "document").size.width);
    let (sidebar, _) = panel_widths(cx, &ws);
    assert_eq!(bounds(cx, "splitter-left").left(), px(sidebar as f32));

    open_settings(cx);
    flip(cx, "interface", "settings-tab-header");
    assert!(header_shown(cx, &ws));
    assert_eq!(bounds(cx, "document").top(), top + px(VIEW_HEADER_HEIGHT), "the switch draws the header at once");

    flip(cx, "interface", "settings-ribbon");
    assert!(ribbon_shown(cx, &ws));
    assert_eq!(wide - bounds(cx, "document").size.width, px(RIBBON_WIDTH), "the switch draws the ribbon at once");
    assert_eq!(bounds(cx, "splitter-left").left(), px(sidebar as f32) + px(RIBBON_WIDTH));
}

fn saved(fixture: &Fixture) -> Value {
    serde_json::from_slice(&fs::read(fixture.dir.path().join("settings.json")).unwrap()).unwrap()
}

fn status_mode(cx: &TestAppContext, ws: &Entity<Workspace>) -> Option<&'static str> {
    cx.read(|app| ws.read(app).status_mode())
}

fn status_vim_mode(cx: &TestAppContext, ws: &Entity<Workspace>) -> Option<&'static str> {
    cx.read(|app| ws.read(app).status_vim_mode(app))
}

#[gpui::test]
fn the_status_mode_switch_exposes_the_mode_button_on_notes_only(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx) = open(cx, &fixture, &["a.md"], "{}");
    assert_eq!(status_mode(cx, &ws), None);

    open_settings(cx);
    flip(cx, "editor", "settings-mode-in-status");
    assert_eq!(saved(&fixture)["mode_in_status"], true);
    press(cx, "escape");
    assert_eq!(status_mode(cx, &ws), Some("Live Preview"));
    for (mode, title) in
        [(Mode::Source, "Source mode"), (Mode::Reading, "Reading view"), (Mode::LivePreview, "Live Preview")]
    {
        click(cx, "status-mode");
        repaint(cx);
        assert_eq!(editor_modes(cx, &ws), [mode]);
        assert_eq!(status_mode(cx, &ws), Some(title));
    }

    click(cx, "ribbon-graph");
    repaint(cx);
    assert_eq!(status_mode(cx, &ws), None);
}

#[gpui::test]
fn the_status_bar_says_the_vim_mode_of_the_active_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one\ntwo")]);
    let (ws, cx) = open(cx, &fixture, &["a.md"], "{}");
    assert_eq!(status_vim_mode(cx, &ws), None);

    open_settings(cx);
    flip(cx, "editor", "settings-vim-keys");
    assert_eq!(saved(&fixture)["vim_keys"], true);
    press(cx, "escape");
    assert_eq!(status_vim_mode(cx, &ws), Some("NORMAL"));
    bounds(cx, "status-vim-mode");
    for (keys, mode) in [
        ("i", "INSERT"),
        ("escape", "NORMAL"),
        ("v", "VISUAL"),
        ("escape", "NORMAL"),
        ("V", "V-LINE"),
        ("escape", "NORMAL"),
    ] {
        press(cx, keys);
        assert_eq!(status_vim_mode(cx, &ws), Some(mode), "{keys}");
    }

    click(cx, "ribbon-graph");
    repaint(cx);
    assert_eq!(status_vim_mode(cx, &ws), None);
}

fn open_in_new_tab(cx: &mut VisualTestContext, ws: &Entity<Workspace>, name: &str) {
    right_click(cx, &row_of(cx, ws, name));
    let menu = cx.read(|app| ws.read(app).sidebar_for_test().read(app).menu_for_test());
    assert_eq!(menu.first().copied(), Some("Open in new tab"));
    click(cx, "menu-item-0");
    repaint(cx);
}

#[gpui::test]
fn only_the_new_tab_menu_opens_new_files_in_the_background(cx: &mut TestAppContext) {
    let fixture =
        Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three"), ("d.md", "four"), ("e.md", "five")]);
    let (ws, cx) = open(cx, &fixture, &["a.md"], "{}");
    open_settings(cx);
    flip(cx, "editor", "settings-focus-new-tabs");
    assert_eq!(saved(&fixture)["focus_new_tabs"], false);
    press(cx, "escape");

    let focus = cx.update(|window, app| window.focused(app));
    assert!(focus.is_some());
    open_in_new_tab(cx, &ws, "b.md");
    assert_eq!(titles(cx, &ws), ["a", "b"]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
    assert_eq!(cx.update(|window, app| window.focused(app)), focus);

    open_in_new_tab(cx, &ws, "b.md");
    assert_eq!(titles(cx, &ws), ["a", "b"], "the existing tab is reused");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));
    click(cx, &row_of(cx, &ws, "c.md"));
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("c.md"));

    open_settings(cx);
    flip(cx, "editor", "settings-focus-new-tabs");
    assert_eq!(saved(&fixture)["focus_new_tabs"], true);
    press(cx, "escape");
    open_in_new_tab(cx, &ws, "d.md");
    assert_eq!(titles(cx, &ws), ["a", "b", "c", "d"]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("d.md"));
    click(cx, &row_of(cx, &ws, "e.md"));
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("e.md"));
}

#[gpui::test]
fn the_base_file_menu_also_respects_background_tabs(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("Report.base", "filters: 'file.ext == \"md\"'\nviews: [{type: table, name: Table, order: [file.name]}]\n"),
        ("Note.md", "Note"),
    ]);
    let (ws, cx) = open(cx, &fixture, &["Report.base"], r#"{"focus_new_tabs":false}"#);
    click(cx, "base-cell-0-0");
    repaint(cx);
    let focus = cx.update(|window, app| window.focused(app));
    right_click(cx, "base-cell-0-0");
    click(cx, "base-file-open-0-true");
    repaint(cx);
    assert_eq!(titles(cx, &ws), ["Report", "Note"]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Report.base"));
    assert_eq!(cx.update(|window, app| window.focused(app)), focus);
}

fn interface_rows(cx: &mut VisualTestContext, ws: &Entity<Workspace>) -> Vec<&'static str> {
    let view = cx.read(|app| ws.read(app).settings_view_for_test().cloned()).unwrap();
    view.update(cx, |view, cx| view.interface_rows_for_test(cx))
}

/// The ribbon button rows end the page Interface, just above the window frame row.
fn ribbon_rows_end_the_interface(cx: &mut VisualTestContext, ws: &Entity<Workspace>, rows: &[&'static str]) -> bool {
    let mut tail = rows.to_vec();
    tail.push("window-frame");
    interface_rows(cx, ws).ends_with(&tail)
}

#[gpui::test]
fn each_ribbon_button_can_be_hidden_while_the_ribbon_is_shown(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx) = open(cx, &fixture, &["a.md"], "{}");
    let first = bounds(cx, "ribbon-switcher").top();
    assert!(first < bounds(cx, "ribbon-graph").top());
    assert!(bounds(cx, "ribbon-web-viewer").top() < bounds(cx, "ribbon-terminal").top());
    let rows = RIBBON_BUTTONS.map(|(_, row, _)| row);
    open_settings(cx);
    assert!(ribbon_rows_end_the_interface(cx, &ws, &rows));
    let mut hidden = Vec::new();
    for (name, row, _) in RIBBON_BUTTONS {
        flip(cx, "interface", &format!("settings-{row}"));
        hidden.push(name);
        assert!(!cx.read(|app| ws.read(app).ribbon_button_shown(name)));
        assert_eq!(saved(&fixture)["ribbon_hidden"], json!(hidden));
        if name == "switcher" {
            assert_eq!(bounds(cx, "ribbon-graph").top(), first);
        }
    }
    flip(cx, "interface", "settings-ribbon");
    assert!(interface_rows(cx, &ws).iter().all(|row| !rows.contains(row)));
    flip(cx, "interface", "settings-ribbon");
    assert!(ribbon_rows_end_the_interface(cx, &ws, &rows));
    assert_eq!(saved(&fixture)["ribbon_hidden"], json!(hidden));
    for (name, row, _) in RIBBON_BUTTONS {
        flip(cx, "interface", &format!("settings-{row}"));
        assert!(cx.read(|app| ws.read(app).ribbon_button_shown(name)));
    }
    assert!(saved(&fixture).get("ribbon_hidden").is_none());
}

#[gpui::test]
fn the_status_mode_background_tabs_and_hidden_buttons_load_from_the_file(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, cx) = open(
        cx,
        &fixture,
        &["a.md"],
        r#"{"mode_in_status":true,"focus_new_tabs":false,"ribbon_hidden":["switcher","graph","whiteboard","web-viewer","terminal","theme"]}"#,
    );
    assert_eq!(status_mode(cx, &ws), Some("Live Preview"));
    bounds(cx, "status-mode");
    for (name, _, _) in RIBBON_BUTTONS {
        assert!(!cx.read(|app| ws.read(app).ribbon_button_shown(name)));
    }
    open_in_new_tab(cx, &ws, "b.md");
    assert_eq!(titles(cx, &ws), ["a", "b"]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
}
