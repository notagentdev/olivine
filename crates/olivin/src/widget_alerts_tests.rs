//! The alerts of widgets in a real window on a vault in a temporary folder, and the times of the list.

use std::fs;

use chrono::{FixedOffset, TimeZone};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px, size};
use olivin_vault::Trash;
use olivin_web_view::WidgetFrame;
use olivin_widgets::{Message, Post};
use serde_json::Value;

use super::super::TabKind;
use super::super::notifications::Kind;
use super::*;
use crate::root::{Launch, Root};
use crate::ui_tests::{Fixture, active_path, bounds, click, opening, path, repaint, start, status, workspace};

const BITCOIN: &str = "Widgets/Bitcoin.widget";
const HTML: &str = "<!doctype html><p>Bitcoin</p>";

fn files() -> Vec<(&'static str, &'static str)> {
    vec![
        (BITCOIN, HTML),
        ("Note.md", "# Note\n"),
        ("Plan.md", "# Plan\n\n![[Bitcoin.widget#week]]\n"),
        ("Other/a.md", ""),
    ]
}

fn open<'a>(cx: &'a mut TestAppContext, fixture: &Fixture, at: &str) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let launch = Launch { open: vec![at.into()], ..opening(fixture) };
    let (root, cx) = start(cx, fixture, launch);
    cx.simulate_resize(size(px(1200.), px(800.)));
    repaint(cx);
    let ws = workspace(cx, &root);
    (ws, cx)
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

fn alert(text: &str, key: Option<&str>) -> Alert {
    Alert { title: None, text: text.to_owned(), key: key.map(str::to_owned) }
}

/// `widget_alert` straight, as the frame calls it.
fn tell(cx: &mut VisualTestContext, ws: &Entity<Workspace>, widget: &str, state: &str, alert: Alert) {
    cx.update(|_, app| ws.update(app, |ws, cx| ws.widget_alert(&path(widget), state, &alert, cx))).unwrap();
    repaint(cx);
}

fn entries(cx: &VisualTestContext, ws: &Entity<Workspace>) -> Vec<Entry> {
    cx.read(|app| {
        let ws = ws.read(app);
        ws.alerts.entries(ws.session.vault().root()).to_vec()
    })
}

fn texts(cx: &VisualTestContext, ws: &Entity<Workspace>) -> Vec<String> {
    entries(cx, ws).into_iter().map(|entry| entry.text).collect()
}

fn unseen(cx: &VisualTestContext, ws: &Entity<Workspace>) -> usize {
    entries(cx, ws).iter().filter(|entry| !entry.seen).count()
}

fn is_open(cx: &VisualTestContext, ws: &Entity<Workspace>) -> bool {
    cx.read(|app| ws.read(app).alerts.covers_content())
}

/// Whether `key` was drawn in some frame: gpui keeps the bounds of earlier frames, so only a first showing counts.
fn shown(cx: &mut VisualTestContext, key: &'static str) -> bool {
    cx.debug_bounds(key).is_some()
}

fn file(fixture: &Fixture) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(fixture.dir.path().join("widget-alerts.json")).ok()?).ok()
}

fn file_widgets(fixture: &Fixture) -> Vec<String> {
    let Some(Value::Array(entries)) = file(fixture) else { return Vec::new() };
    entries.iter().map(|entry| entry["widget"].as_str().unwrap().to_owned()).collect()
}

#[test]
fn the_time_of_a_row_follows_two_moments() {
    let zone = FixedOffset::east_opt(3600).unwrap();
    let now = zone.with_ymd_and_hms(2026, 12, 26, 15, 30, 0).unwrap();
    let at = |d, h, m, s| zone.with_ymd_and_hms(2026, 12, d, h, m, s).unwrap();
    assert_eq!(when(&at(26, 15, 29, 30), &now), "now");
    assert_eq!(when(&at(26, 15, 31, 0), &now), "now", "a time ahead of the clock");
    assert_eq!(when(&at(26, 15, 25, 0), &now), "5 min");
    assert_eq!(when(&at(26, 14, 31, 0), &now), "59 min");
    assert_eq!(when(&at(26, 14, 20, 0), &now), "14:20");
    assert_eq!(when(&at(26, 0, 5, 0), &now), "00:05");
    assert_eq!(when(&at(24, 9, 0, 0), &now), "Dec 24");
    assert_eq!(when(&at(1, 9, 0, 0), &now), "Dec 1");
    assert_eq!(badge(1), "1");
    assert_eq!(badge(9), "9");
    assert_eq!(badge(10), "10");
    assert_eq!(badge(1234), "1234", "the whole number, as many as there are");
}

#[gpui::test]
fn an_alert_of_the_page_shows_its_number_and_the_list_by_mouse(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&files());
    let (ws, cx) = open(cx, &fixture, BITCOIN);
    assert!(!shown(cx, "alerts-count"));
    let frame = tab_frame(cx, &ws);
    let receive = |cx: &mut VisualTestContext, id: u64, alert: Alert| {
        frame.update(cx, |frame, cx| frame.receive(Message::Alert { id, alert }, cx));
        repaint(cx);
    };
    receive(cx, 1, alert("Above $60,000", None));
    receive(cx, 2, alert(" ", None));
    let settled: Vec<Post> = cx.read(|app| frame.read(app).posts().to_vec());
    assert!(settled.contains(&Post::Settled { id: 1, error: None }));
    assert!(settled.contains(&Post::Settled { id: 2, error: Some(NO_TEXT.to_owned()) }));
    assert_eq!(status(cx, &ws).as_deref(), Some("Bitcoin: Above $60,000"));
    assert_eq!(texts(cx, &ws), ["Above $60,000"]);
    assert!(shown(cx, "alerts-count"));

    // The same alert again while it is not seen: its time only, not told again.
    cx.update(|_, app| ws.update(app, |ws, _| ws.status = None));
    let first = entries(cx, &ws)[0].at;
    std::thread::sleep(std::time::Duration::from_millis(5));
    receive(cx, 3, alert("Above $60,000", None));
    assert_eq!(status(cx, &ws), None);
    assert_eq!(entries(cx, &ws).len(), 1);
    assert!(entries(cx, &ws)[0].at > first);

    // A key takes the place of the older alert with it.
    receive(cx, 4, alert("Price 1", Some("price")));
    receive(cx, 5, alert("Price 2", Some("price")));
    assert_eq!(texts(cx, &ws), ["Price 2", "Above $60,000"]);
    assert_eq!(status(cx, &ws).as_deref(), Some("Bitcoin: Price 2"));

    cx.dispatch_action(crate::commands::actions::ShowAlerts);
    repaint(cx);
    assert!(is_open(cx, &ws), "the command opens it too");
    cx.simulate_keystrokes("escape");
    ws.update(cx, |ws, cx| ws.change_alerts(|entries| entries.iter_mut().for_each(|entry| entry.seen = false), cx));

    // The widget with another state has its own alerts, also with the same key.
    ws.update(cx, |ws, cx| {
        let path = VaultPath::new(BITCOIN).unwrap();
        ws.widget_alert(&path, "euro", &alert("Price €", Some("price")), cx).unwrap();
        assert_eq!(ws.alerts.entries(ws.session.vault().root()).len(), 3);
        ws.change_alerts(|entries| entries.retain(|entry| entry.state != "euro"), cx);
    });

    click(cx, "alerts-toggle");
    repaint(cx);
    assert!(is_open(cx, &ws));
    assert!(shown(cx, "alerts-row-0") && shown(cx, "alerts-row-1"));
    assert_eq!(unseen(cx, &ws), 0, "opening the list counts as seen");
    assert!(file(&fixture).unwrap().as_array().unwrap().iter().all(|entry| entry["seen"] == true));
    let fresh = cx.read(|app| ws.read(app).alerts.open.as_ref().map(|open| open.fresh.len()));
    assert_eq!(fresh, Some(2), "the rows that were new keep their mark");

    // A click on the bell closes it.
    click(cx, "alerts-toggle");
    repaint(cx);
    assert!(!is_open(cx, &ws));

    // Seen, the same alert is told again.
    receive(cx, 6, alert("Price 2", Some("price")));
    assert_eq!(status(cx, &ws).as_deref(), Some("Bitcoin: Price 2"));
    assert_eq!(unseen(cx, &ws), 1);
}

#[gpui::test]
fn the_list_keeps_every_alert(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&files());
    let (ws, cx) = open(cx, &fixture, "Note.md");
    for n in 0..150 {
        tell(cx, &ws, BITCOIN, DEFAULT_STATE, alert(&format!("a{n}"), None));
    }
    let kept = texts(cx, &ws);
    assert_eq!(kept.len(), 150);
    assert_eq!(kept.first().map(String::as_str), Some("a149"));
    assert_eq!(kept.last().map(String::as_str), Some("a0"));
    assert_eq!(file_widgets(&fixture).len(), 150);
    click(cx, "alerts-toggle");
    assert!(shown(cx, "alerts-row-0"));
}

#[gpui::test]
fn a_new_alert_also_reaches_the_system_once_without_its_text(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&files());
    let (ws, cx) = open(cx, &fixture, "Note.md");
    let recorder = cx.update(|_, app| ws.update(app, |ws, _| ws.record_notifications_for_test(true, true, true, true)));
    tell(cx, &ws, BITCOIN, DEFAULT_STATE, alert("Bitcoin is 64,000", None));
    let notes = recorder.shown();
    assert_eq!(notes.len(), 1, "one new alert, one notification");
    assert_eq!(notes[0].title, "Olivine");
    assert_eq!(notes[0].kind, Kind::Alert);
    assert_eq!(notes[0].body, "A widget has something to tell you", "never the text of the alert");
    assert!(!notes[0].body.contains("64,000"), "no private text leaves the app");
}

#[gpui::test]
fn a_long_alert_is_shown_whole(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&files());
    let (ws, cx) = open(cx, &fixture, "Note.md");
    tell(cx, &ws, BITCOIN, DEFAULT_STATE, alert(&"many words ".repeat(60), None));
    click(cx, "alerts-toggle");
    repaint(cx);
    assert!(bounds(cx, "alerts-row-0").size.height > px(200.), "more than three lines");
}

#[gpui::test]
fn the_cross_clear_all_escape_and_a_click_outside(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&files());
    let (ws, cx) = open(cx, &fixture, "Note.md");
    tell(cx, &ws, BITCOIN, DEFAULT_STATE, alert("old", None));
    tell(cx, &ws, BITCOIN, DEFAULT_STATE, alert("new", None));
    click(cx, "alerts-toggle");
    repaint(cx);
    click(cx, "alerts-remove-0");
    repaint(cx);
    assert_eq!(texts(cx, &ws), ["old"]);
    assert!(is_open(cx, &ws), "the cross leaves the list open");
    click(cx, "alerts-clear");
    repaint(cx);
    assert!(texts(cx, &ws).is_empty());
    assert_eq!(file(&fixture), Some(Value::Array(Vec::new())));
    assert!(shown(cx, "alerts-empty"));

    cx.simulate_keystrokes("escape");
    repaint(cx);
    assert!(!is_open(cx, &ws));

    click(cx, "alerts-toggle");
    repaint(cx);
    assert!(is_open(cx, &ws));
    cx.simulate_click(point(px(600.), px(500.)), Modifiers::default());
    repaint(cx);
    assert!(!is_open(cx, &ws));
}

#[gpui::test]
fn a_row_opens_the_widget_the_note_of_its_state_or_tells_it_is_gone(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&files());
    let (ws, cx) = open(cx, &fixture, "Note.md");
    let open_row = |cx: &mut VisualTestContext| {
        click(cx, "alerts-toggle");
        repaint(cx);
        click(cx, "alerts-row-0");
        repaint(cx);
    };
    tell(cx, &ws, BITCOIN, DEFAULT_STATE, alert("tab", None));
    open_row(cx);
    assert!(!is_open(cx, &ws));
    assert_eq!(active_path(cx, &ws).as_deref(), Some(BITCOIN));

    tell(cx, &ws, BITCOIN, "week", alert("note", None));
    open_row(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Plan.md"));

    tell(cx, &ws, BITCOIN, "month", alert("no note", None));
    open_row(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some(BITCOIN), "no note shows this state");

    tell(cx, &ws, "Widgets/Gone.widget", DEFAULT_STATE, alert("gone", None));
    open_row(cx);
    assert!(!is_open(cx, &ws));
    assert!(status(cx, &ws).unwrap_or_default().contains("no longer there"));
}

#[gpui::test]
fn the_alerts_are_kept_outside_the_vault_and_move_and_go_with_the_widget(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&files());
    {
        let (ws, window) = open(cx, &fixture, "Note.md");
        tell(window, &ws, BITCOIN, DEFAULT_STATE, alert("kept", None));
        tell(window, &ws, "Other/x.widget", DEFAULT_STATE, alert("other", None));
        window.update(Root::close_window);
    }
    let (ws, cx) = open(cx, &fixture, "Note.md");
    assert_eq!(texts(cx, &ws), ["other", "kept"]);
    assert!(shown(cx, "alerts-count"), "not seen before, not seen after");

    let relocate = |cx: &mut VisualTestContext, from: &str, to: &str| {
        cx.update(|_, app| ws.update(app, |ws, cx| ws.relocate_result(&path(from), &path(to), "move", cx))).unwrap();
        repaint(cx);
    };
    relocate(cx, BITCOIN, "Widgets/Coin.widget");
    assert_eq!(file_widgets(&fixture), ["Other/x.widget", "Widgets/Coin.widget"]);
    relocate(cx, "Widgets", "Apps");
    assert_eq!(file_widgets(&fixture), ["Other/x.widget", "Apps/Coin.widget"]);
    cx.update(|window, app| ws.update(app, |ws, cx| ws.delete_with_result(&path("Apps"), Trash::Vault, window, cx)))
        .unwrap();
    repaint(cx);
    assert_eq!(file_widgets(&fixture), ["Other/x.widget"]);
    assert_eq!(texts(cx, &ws), ["other"]);
}

#[gpui::test]
fn a_file_that_cannot_be_read_is_empty_and_is_written_over_with_a_notice(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&files());
    fs::write(fixture.dir.path().join("widget-alerts.json"), "[not json").unwrap();
    let (ws, cx) = open(cx, &fixture, "Note.md");
    assert!(texts(cx, &ws).is_empty());
    assert!(!shown(cx, "alerts-count"));
    tell(cx, &ws, BITCOIN, DEFAULT_STATE, alert("first", None));
    assert_eq!(file_widgets(&fixture), [BITCOIN]);
    let status = status(cx, &ws).unwrap_or_default();
    assert!(status.contains("could not be read"), "{status}");
}

#[gpui::test]
fn covers_content_follows_the_list(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&files());
    let (ws, cx) = open(cx, &fixture, BITCOIN);
    let covered = |cx: &VisualTestContext| cx.read(|app| ws.read(app).content_covered(app));
    assert!(!covered(cx));
    click(cx, "alerts-toggle");
    repaint(cx);
    assert!(is_open(cx, &ws) && covered(cx));
    cx.simulate_keystrokes("escape");
    repaint(cx);
    assert!(!is_open(cx, &ws) && !covered(cx));
}
