//! Headless tests of the two switches of the window's chrome, the tab header and the
//! ribbon: a real window on a vault in a temporary folder whose settings file starts with
//! them either way.
//!
//! gpui never clears its debug bounds (`docs/gpui.md`, rule 16), so an element that is gone
//! is proven by the state of the workspace and by the room the layout gives its neighbours,
//! never by a missing bound.

use std::fs;

use gpui::{
    Entity, Modifiers, ScrollDelta, ScrollWheelEvent, TestAppContext, TouchPhase, VisualTestContext, point, px, size,
};

use super::{RIBBON_WIDTH, VIEW_HEADER_HEIGHT};
use crate::root::Launch;
use crate::ui_tests::{Fixture, bounds, click, opening, panel_widths, repaint, start, titles, workspace};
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
