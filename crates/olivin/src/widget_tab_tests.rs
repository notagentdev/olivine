//! Headless tests of the tab of a widget: the versions, the list of errors and the menu, by mouse.

use std::fs;

use gpui::{TestAppContext, VisualTestContext, px, size};
use olivin_vault::VaultEvent;
use olivin_widgets::{Message, Op, Post};
use serde_json::{Value, json};

use super::super::TabKind;
use super::super::widgets::OLDER;
use super::*;
use crate::root::Launch;
use crate::ui_tests::{Fixture, advance, apply, bounds, click, opening, path, repaint, start, workspace};

const TRIP: &str = "Widgets/Trip.widget";
const STATE: &str = "Widgets/Trip.widget.json";
const V1: &str = "<!doctype html><p>One</p>";
const V2: &str = "<!doctype html><p>Two</p>";

fn open<'a>(cx: &'a mut TestAppContext, fixture: &Fixture) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let launch = Launch { open: vec![TRIP.into()], ..opening(fixture) };
    let (root, cx) = start(cx, fixture, launch);
    cx.simulate_resize(size(px(1200.), px(800.)));
    repaint(cx);
    (workspace(cx, &root), cx)
}

fn tab_frame(cx: &VisualTestContext, ws: &Entity<Workspace>) -> Entity<WidgetFrame> {
    cx.read(|app| {
        let ws = ws.read(app);
        match &ws.tabs.get(ws.active.unwrap()).unwrap().kind {
            TabKind::Widget(tab) => tab.frame.clone(),
            _ => panic!("the active tab is no widget"),
        }
    })
}

fn posts(cx: &VisualTestContext, frame: &Entity<WidgetFrame>) -> Vec<Post> {
    cx.read(|app| frame.read(app).posts().to_vec())
}

fn last_open(cx: &VisualTestContext, frame: &Entity<WidgetFrame>) -> Option<String> {
    posts(cx, frame).into_iter().rev().find_map(|post| match post {
        Post::Open { html } => Some(html),
        _ => None,
    })
}

fn last_settled(cx: &VisualTestContext, frame: &Entity<WidgetFrame>) -> Option<(u64, Option<String>)> {
    posts(cx, frame).into_iter().rev().find_map(|post| match post {
        Post::Settled { id, error } => Some((id, error)),
        _ => None,
    })
}

fn receive(cx: &mut VisualTestContext, frame: &Entity<WidgetFrame>, message: Message) {
    frame.update(cx, |frame, cx| frame.receive(message, cx));
    repaint(cx);
}

fn set(cx: &mut VisualTestContext, frame: &Entity<WidgetFrame>, id: u64, key: &str, to: Value) {
    receive(cx, frame, Message::Change { id, ops: vec![Op::Set { set: vec![key.to_owned()], to }] });
}

fn version(cx: &VisualTestContext, ws: &Entity<Workspace>, frame: &Entity<WidgetFrame>) -> (usize, Option<usize>) {
    let id = frame.entity_id();
    cx.read(|app| {
        let (_, doc) = ws.read(app).widgets.doc_of(id).unwrap();
        (doc.versions.len(), doc.version_of(id))
    })
}

fn overlay(cx: &VisualTestContext, ws: &Entity<Workspace>) -> Option<Overlay> {
    cx.read(|app| ws.read(app).widgets.open.map(|(_, overlay)| overlay))
}

fn on_disk(fixture: &Fixture, rel: &str) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(fixture.root.join(rel)).ok()?).ok()
}

#[gpui::test]
fn the_bar_steps_through_versions_refuses_changes_to_an_older_one_and_restores_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[(TRIP, V1)]);
    let (ws, cx) = open(cx, &fixture);
    let frame = tab_frame(cx, &ws);
    fs::write(fixture.root.join(TRIP), V2).unwrap();
    apply(cx, &ws, vec![VaultEvent::Changed(path(TRIP))]);
    assert_eq!(version(cx, &ws, &frame), (2, None));
    assert_eq!(last_open(cx, &frame).as_deref(), Some(V2));

    click(cx, "widget-older");
    repaint(cx);
    assert_eq!(version(cx, &ws, &frame), (2, Some(0)));
    assert_eq!(last_open(cx, &frame).as_deref(), Some(V1));
    set(cx, &frame, 1, "n", json!(1));
    assert_eq!(last_settled(cx, &frame), Some((1, Some(OLDER.to_owned()))));

    click(cx, "widget-newest");
    repaint(cx);
    assert_eq!(version(cx, &ws, &frame), (2, None));
    assert_eq!(last_open(cx, &frame).as_deref(), Some(V2));

    click(cx, "widget-older");
    repaint(cx);
    click(cx, "widget-restore");
    repaint(cx);
    assert_eq!(fs::read_to_string(fixture.root.join(TRIP)).unwrap(), V1);
    assert_eq!(version(cx, &ws, &frame), (3, None));
    assert_eq!(last_open(cx, &frame).as_deref(), Some(V1));
    set(cx, &frame, 2, "n", json!(1));
    assert_eq!(last_settled(cx, &frame), Some((2, None)));
}

#[gpui::test]
fn the_error_list_and_the_menu_work_by_mouse_and_cover_the_widget(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[(TRIP, V1)]);
    let (ws, cx) = open(cx, &fixture);
    let frame = tab_frame(cx, &ws);
    let shown = |cx: &VisualTestContext| cx.read(|app| frame.read(app).shown());
    assert!(shown(cx));
    receive(cx, &frame, Message::Error { text: "a is not defined".into() });
    receive(cx, &frame, Message::Error { text: "b is not defined, ".repeat(40) });

    click(cx, "widget-errors");
    repaint(cx);
    assert!(bounds(cx, "widget-error-1").size.height > px(120.), "an error is shown whole");
    assert_eq!(overlay(cx, &ws), Some(Overlay::Errors));
    assert!(!shown(cx), "the list lies over the native view");
    click(cx, "widget-backdrop");
    repaint(cx);
    assert_eq!(overlay(cx, &ws), None);
    assert!(shown(cx));

    set(cx, &frame, 1, "n", json!(1));
    advance(cx, 500);
    assert_eq!(on_disk(&fixture, STATE), Some(json!({"default": {"n": 1}})));
    click(cx, "widget-menu");
    repaint(cx);
    assert_eq!(overlay(cx, &ws), Some(Overlay::Menu { clear: false }));
    assert!(!shown(cx));
    click(cx, "widget-menu-clear");
    repaint(cx);
    assert_eq!(overlay(cx, &ws), Some(Overlay::Menu { clear: true }));
    assert_eq!(on_disk(&fixture, STATE), Some(json!({"default": {"n": 1}})), "the first click clears nothing");
    click(cx, "widget-menu-clear");
    repaint(cx);
    assert_eq!(overlay(cx, &ws), None);
    assert_eq!(on_disk(&fixture, STATE), Some(json!({"default": {}})));

    click(cx, "widget-menu");
    repaint(cx);
    click(cx, "widget-menu-delete");
    repaint(cx);
    assert!(!fixture.root.join(TRIP).exists());
    assert!(!fixture.root.join(STATE).exists());
    assert_eq!(overlay(cx, &ws), None);
}
