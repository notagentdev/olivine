//! Headless tests of the widgets in the app: a real window on a vault in a temporary folder.

use std::fs;

use gpui::{TestAppContext, VisualTestContext, px, size};
use olivin_vault::VaultEvent;
use olivin_widgets::Post;
use serde_json::{Value, json};

use super::*;
use crate::root::{Launch, Root};
use crate::ui_tests::{Fixture, advance, apply, opening, path, repaint, start, workspace};

const TRIP: &str = "Widgets/Trip.widget";
const STATE: &str = "Widgets/Trip.widget.json";
const HTML: &str = "<!doctype html><p>Trip</p>";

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

fn frame(cx: &mut VisualTestContext, ws: &Entity<Workspace>, state: &str) -> Entity<WidgetFrame> {
    let frame = cx.update(|window, app| ws.update(app, |ws, cx| ws.widget_frame(&path(TRIP), state, window, cx)));
    repaint(cx);
    frame
}

fn posts(cx: &VisualTestContext, frame: &Entity<WidgetFrame>) -> Vec<Post> {
    cx.read(|app| frame.read(app).posts().to_vec())
}

fn last_state(cx: &VisualTestContext, frame: &Entity<WidgetFrame>) -> Option<Value> {
    posts(cx, frame).into_iter().rev().find_map(|post| match post {
        Post::State { value } => Some(value),
        _ => None,
    })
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
    let ops = vec![Op::Set { set: vec![key.to_owned()], to }];
    receive(cx, frame, Message::Change { id, ops });
}

fn on_disk(fixture: &Fixture, rel: &str) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(fixture.root.join(rel)).ok()?).ok()
}

fn writes(cx: &VisualTestContext, ws: &Entity<Workspace>) -> usize {
    cx.read(|app| ws.read(app).widgets.writes)
}

fn versions(cx: &VisualTestContext, ws: &Entity<Workspace>, at: &str) -> usize {
    cx.read(|app| ws.read(app).widget_doc(&path(at)).map_or(0, |doc| doc.versions.len()))
}

#[gpui::test]
fn two_frames_with_one_state_share_it_and_a_third_keeps_its_own(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[(TRIP, HTML)]);
    let (ws, cx) = open(cx, &fixture);
    let tab = tab_frame(cx, &ws);
    let twin = frame(cx, &ws, olivin_widgets::DEFAULT_STATE);
    let lisbon = frame(cx, &ws, "Lisbon");
    assert_eq!(last_open(cx, &twin).as_deref(), Some(HTML));
    assert_eq!(last_state(cx, &lisbon), Some(json!({})));

    set(cx, &tab, 1, "n", json!(1));
    assert_eq!(last_settled(cx, &tab), Some((1, None)));
    assert_eq!(last_state(cx, &twin), Some(json!({"n": 1})));
    assert_eq!(last_state(cx, &lisbon), Some(json!({})));
    set(cx, &lisbon, 7, "city", json!("Lisbon"));
    assert_eq!(last_state(cx, &tab), Some(json!({"n": 1})));
    assert_eq!(on_disk(&fixture, STATE), None);

    advance(cx, 500);
    assert_eq!(on_disk(&fixture, STATE), Some(json!({"default": {"n": 1}, "Lisbon": {"city": "Lisbon"}})));
    assert_eq!(writes(cx, &ws), 1);
    // The write comes back from the watcher: no change from outside.
    let before = posts(cx, &twin).len();
    apply(cx, &ws, vec![VaultEvent::Changed(path(STATE))]);
    assert_eq!(posts(cx, &twin).len(), before);
}

#[gpui::test]
fn many_changes_are_one_write_after_500_ms(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[(TRIP, HTML)]);
    let (ws, cx) = open(cx, &fixture);
    let tab = tab_frame(cx, &ws);
    for (id, value) in [1, 2, 3].into_iter().enumerate() {
        set(cx, &tab, id as u64, "n", json!(value));
    }
    advance(cx, 400);
    assert_eq!(on_disk(&fixture, STATE), None);
    advance(cx, 150);
    assert_eq!(on_disk(&fixture, STATE), Some(json!({"default": {"n": 3}})));
    assert_eq!(writes(cx, &ws), 1);
}

#[gpui::test]
fn a_change_on_disk_while_ops_wait_is_kept(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[(TRIP, HTML), (STATE, r#"{"default": {"a": 0}}"#)]);
    let (ws, cx) = open(cx, &fixture);
    let tab = tab_frame(cx, &ws);
    assert_eq!(last_state(cx, &tab), Some(json!({"a": 0})));

    // The watcher reports the change before the write.
    set(cx, &tab, 1, "n", json!(1));
    fs::write(fixture.root.join(STATE), r#"{"default": {"m": 2}}"#).unwrap();
    apply(cx, &ws, vec![VaultEvent::Changed(path(STATE))]);
    assert_eq!(last_state(cx, &tab), Some(json!({"m": 2, "n": 1})));
    advance(cx, 500);
    assert_eq!(on_disk(&fixture, STATE), Some(json!({"default": {"m": 2, "n": 1}})));

    // The change on disk is found only when the state is written.
    set(cx, &tab, 2, "k", json!(3));
    fs::write(fixture.root.join(STATE), r#"{"default": {"m": 5}, "Lisbon": {}}"#).unwrap();
    advance(cx, 500);
    assert_eq!(on_disk(&fixture, STATE), Some(json!({"default": {"m": 5, "k": 3}, "Lisbon": {}})));
}

#[gpui::test]
fn a_broken_state_file_is_never_written_over(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[(TRIP, HTML), (STATE, "[1, 2")]);
    let (ws, cx) = open(cx, &fixture);
    let tab = tab_frame(cx, &ws);
    let shown = last_open(cx, &tab).unwrap();
    assert!(shown.contains("not a JSON object") && shown.contains("Trip.widget.json"), "{shown}");

    set(cx, &tab, 1, "n", json!(1));
    assert!(last_settled(cx, &tab).unwrap().1.unwrap().contains("not a JSON object"));
    cx.update(|_, app| ws.update(app, |ws, cx| ws.save_all(cx)));
    advance(cx, 500);
    assert_eq!(fs::read_to_string(fixture.root.join(STATE)).unwrap(), "[1, 2");

    fs::write(fixture.root.join(STATE), r#"{"default": {"m": 1}}"#).unwrap();
    apply(cx, &ws, vec![VaultEvent::Changed(path(STATE))]);
    assert_eq!(last_open(cx, &tab).as_deref(), Some(HTML));
    assert_eq!(last_state(cx, &tab), Some(json!({"m": 1})));
}

#[gpui::test]
fn a_widget_of_more_than_2_megabytes_runs(cx: &mut TestAppContext) {
    let html = format!("{HTML}<!-- {} -->", "x".repeat(3 * 1024 * 1024));
    let fixture = Fixture::new(&[(TRIP, &html)]);
    let (ws, cx) = open(cx, &fixture);
    let tab = tab_frame(cx, &ws);
    assert!(last_open(cx, &tab) == Some(html), "the page is the file");
}

#[gpui::test]
fn every_different_error_of_a_widget_is_kept(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[(TRIP, HTML)]);
    let (ws, cx) = open(cx, &fixture);
    let tab = tab_frame(cx, &ws);
    for n in 0..50 {
        receive(cx, &tab, Message::Error { text: format!("error {n}") });
    }
    assert_eq!(cx.read(|app| ws.read(app).widget_errors(&path(TRIP)).len()), 50);
}

#[gpui::test]
fn the_file_changed_by_an_agent_runs_again_and_keeps_the_state(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[(TRIP, HTML)]);
    let (ws, cx) = open(cx, &fixture);
    let tab = tab_frame(cx, &ws);
    assert_eq!(versions(cx, &ws, TRIP), 1);
    receive(cx, &tab, Message::Error { text: "x is not defined".into() });
    receive(cx, &tab, Message::Error { text: "x is not defined".into() });
    assert_eq!(cx.read(|app| ws.read(app).widget_errors(&path(TRIP))), ["x is not defined"]);
    set(cx, &tab, 1, "n", json!(1));
    advance(cx, 500);

    let new = "<!doctype html><p>Trip 2</p>";
    fs::write(fixture.root.join(TRIP), new).unwrap();
    apply(cx, &ws, vec![VaultEvent::Changed(path(TRIP))]);
    assert_eq!(last_open(cx, &tab).as_deref(), Some(new));
    assert!(cx.read(|app| ws.read(app).widget_errors(&path(TRIP))).is_empty());
    assert_eq!(cx.read(|app| ws.read(app).widget_doc(&path(TRIP)).unwrap().value("default")), json!({"n": 1}));
    assert_eq!(on_disk(&fixture, STATE), Some(json!({"default": {"n": 1}})));
    assert_eq!(versions(cx, &ws, TRIP), 2);
    // The same text again is no new version.
    apply(cx, &ws, vec![VaultEvent::Changed(path(TRIP))]);
    assert_eq!(versions(cx, &ws, TRIP), 2);

    receive(cx, &tab, Message::Send { id: 4, value: json!({"a": 1}) });
    let ready = cx.read(|app| ws.read(app).agents_ready());
    let refused = (!ready).then(|| "No agent is on".to_owned());
    assert_eq!(last_settled(cx, &tab), Some((4, refused)));
}

#[gpui::test]
fn the_look_follows_the_theme(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[(TRIP, HTML)]);
    let (ws, cx) = open(cx, &fixture);
    let tab = tab_frame(cx, &ws);
    let looks = |cx: &VisualTestContext| -> Vec<Look> {
        posts(cx, &tab)
            .into_iter()
            .filter_map(|post| match post {
                Post::Look { look } => Some(look),
                _ => None,
            })
            .collect()
    };
    let first = looks(cx);
    assert_eq!(first.len(), 1);
    let dark = first.first().unwrap().dark;
    assert!(first.first().unwrap().background.starts_with("hsla("));
    let mode = if dark { olivin_ui::ThemeMode::Light } else { olivin_ui::ThemeMode::Dark };
    cx.update(|_, app| olivin_ui::set_theme_mode(mode, app));
    repaint(cx);
    let after = looks(cx);
    assert_eq!(after.len(), 2);
    assert_eq!(after.last().unwrap().dark, !dark);
}

#[gpui::test]
fn rename_move_delete_and_a_folder_take_the_state_and_versions_along(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[(TRIP, HTML), (STATE, r#"{"default": {"n": 1}}"#), ("Other/a.md", "")]);
    let (ws, cx) = open(cx, &fixture);
    let tab = tab_frame(cx, &ws);
    let store = Snapshots::open(fixture.dir.path().join("widget-versions"));
    assert_eq!(store.of(&path(TRIP)).unwrap().len(), 1);
    let relocate = |cx: &mut VisualTestContext, from: &str, to: &str| {
        cx.update(|_, app| ws.update(app, |ws, cx| ws.relocate_result(&path(from), &path(to), "move", cx))).unwrap();
        repaint(cx);
    };

    relocate(cx, TRIP, "Widgets/Tour.widget");
    assert!(!fixture.root.join(STATE).exists());
    assert_eq!(on_disk(&fixture, "Widgets/Tour.widget.json"), Some(json!({"default": {"n": 1}})));
    assert!(store.of(&path(TRIP)).unwrap().is_empty());
    assert_eq!(store.of(&path("Widgets/Tour.widget")).unwrap().len(), 1);
    // The tab follows: its changes go to the new state file.
    set(cx, &tab, 1, "n", json!(2));
    advance(cx, 500);
    assert_eq!(on_disk(&fixture, "Widgets/Tour.widget.json"), Some(json!({"default": {"n": 2}})));

    relocate(cx, "Widgets/Tour.widget", "Other/Tour.widget");
    assert!(fixture.root.join("Other/Tour.widget.json").exists());
    relocate(cx, "Other", "Moved");
    assert_eq!(on_disk(&fixture, "Moved/Tour.widget.json"), Some(json!({"default": {"n": 2}})));
    assert_eq!(store.of(&path("Moved/Tour.widget")).unwrap().len(), 1);
    assert_eq!(versions(cx, &ws, "Moved/Tour.widget"), 1);

    cx.update(|window, app| {
        ws.update(app, |ws, cx| ws.delete_with_result(&path("Moved/Tour.widget"), Trash::Vault, window, cx))
    })
    .unwrap();
    repaint(cx);
    assert!(!fixture.root.join("Moved/Tour.widget").exists());
    assert!(!fixture.root.join("Moved/Tour.widget.json").exists());
    assert!(fixture.root.join(".trash/Tour.widget.json").exists());
    // The versions stay.
    assert_eq!(store.of(&path("Moved/Tour.widget")).unwrap().len(), 1);
}

#[gpui::test]
fn a_state_file_in_the_way_refuses_the_move(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        (TRIP, HTML),
        (STATE, r#"{"default": {"n": 1}}"#),
        ("Widgets/Tour.widget.json", r#"{"default": {"other": 1}}"#),
    ]);
    let (ws, cx) = open(cx, &fixture);
    let result = cx.update(|_, app| {
        ws.update(app, |ws, cx| ws.relocate_result(&path(TRIP), &path("Widgets/Tour.widget"), "rename", cx))
    });
    assert!(result.unwrap_err().contains("in the way"));
    assert!(fixture.root.join(TRIP).exists());
    assert!(!fixture.root.join("Widgets/Tour.widget").exists());
    assert_eq!(on_disk(&fixture, STATE), Some(json!({"default": {"n": 1}})));
    assert_eq!(on_disk(&fixture, "Widgets/Tour.widget.json"), Some(json!({"default": {"other": 1}})));
}

#[gpui::test]
fn the_last_frame_writes_and_reopening_the_vault_shows_the_state(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[(TRIP, HTML)]);
    {
        let (ws, window) = open(cx, &fixture);
        let tab = tab_frame(window, &ws);
        let lisbon = frame(window, &ws, "Lisbon");
        set(window, &lisbon, 1, "city", json!("Lisbon"));
        drop(lisbon);
        repaint(window);
        assert_eq!(on_disk(&fixture, STATE), None, "another frame is still there");
        set(window, &tab, 2, "n", json!(1));
        window.update(Root::close_window);
    }
    assert_eq!(on_disk(&fixture, STATE), Some(json!({"default": {"n": 1}, "Lisbon": {"city": "Lisbon"}})));
    let (ws, cx) = open(cx, &fixture);
    let tab = tab_frame(cx, &ws);
    assert_eq!(last_state(cx, &tab), Some(json!({"n": 1})));
}

#[gpui::test]
fn a_last_frame_that_goes_writes_its_state(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[(TRIP, HTML), ("a.md", "")]);
    let (ws, cx) = open(cx, &fixture);
    let lisbon = frame(cx, &ws, "Lisbon");
    set(cx, &lisbon, 1, "city", json!("Lisbon"));
    cx.simulate_keystrokes("secondary-w");
    repaint(cx);
    assert!(cx.read(|app| ws.read(app).widget_doc(&path(TRIP)).is_some()));
    drop(lisbon);
    repaint(cx);
    assert_eq!(on_disk(&fixture, STATE), Some(json!({"Lisbon": {"city": "Lisbon"}})));
    assert!(cx.read(|app| ws.read(app).widget_doc(&path(TRIP)).is_none()));
}
