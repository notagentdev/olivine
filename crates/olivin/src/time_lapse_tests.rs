//! The time-lapse of the graph through the workspace: the command, the bar at the foot of the
//! graph, and the keys. Contract: `docs/contracts.md`, "Stage 26", "Graph".

use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px, size};
use olivin_graph_view::{GraphView, TimeLapse};

use super::{Animate, created_times, next_speed, speed_label};
use crate::root::Launch;
use crate::ui_tests::{Fixture, bounds, click, opening, path, repaint, start, workspace};
use crate::workspace::Workspace;

/// `a` links to `b`, `b` to `c`; `d` stands alone.
fn vault() -> Fixture {
    Fixture::new(&[("a.md", "[[b]]"), ("b.md", "[[c]]"), ("c.md", "end"), ("d.md", "alone")])
}

fn at(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(seconds)
}

/// `a` made first, `d` last, a hundred seconds apart.
fn times() -> HashMap<String, SystemTime> {
    HashMap::from([
        ("a.md".to_owned(), at(1_000)),
        ("b.md".to_owned(), at(1_100)),
        ("c.md".to_owned(), at(1_200)),
        ("d.md".to_owned(), at(1_300)),
    ])
}

fn graph_of(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Entity<GraphView> {
    cx.read(|app| workspace.read(app).graph_for_test().cloned()).expect("a graph tab")
}

fn state(cx: &TestAppContext, view: &Entity<GraphView>) -> Option<TimeLapse> {
    cx.read(|app| view.read(app).time_lapse())
}

fn running(cx: &TestAppContext, view: &Entity<GraphView>) -> TimeLapse {
    state(cx, view).expect("a time-lapse is shown")
}

/// One frame, a tenth of a second on: the test window draws none by itself, and no frame is
/// asked for by the view, so the test asks.
fn frame(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(100));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

/// A window on the vault with its graph tab open and a time-lapse of `times()` that is paused.
fn lapse<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
) -> (Entity<Workspace>, Entity<GraphView>, &'a mut VisualTestContext) {
    let (root, cx) = start(cx, fixture, Launch { graph: true, ..opening(fixture) });
    cx.simulate_resize(size(px(1260.), px(900.)));
    repaint(cx);
    let ws = workspace(cx, &root);
    let view = graph_of(cx, &ws);
    cx.update(|window, app| {
        ws.update(app, |ws, cx| ws.show_time_lapse(&view, times(), window, cx));
        view.update(app, |view, cx| view.set_time_lapse_playing(false, cx));
    });
    repaint(cx);
    (ws, view, cx)
}

#[gpui::test]
fn the_bar_shows_while_a_time_lapse_runs_and_its_parts_are_there(cx: &mut TestAppContext) {
    let fixture = vault();
    let (_, view, cx) = lapse(cx, &fixture);
    for key in ["time-lapse-bar", "time-lapse-play", "time-lapse-track", "time-lapse-date", "time-lapse-speed"] {
        bounds(cx, key);
    }
    let track = bounds(cx, "time-lapse-track");
    let bar = bounds(cx, "time-lapse-bar");
    assert!(track.size.width > px(100.), "the slider has room: {:?}", track.size);
    assert!(bar.origin.y > px(500.), "the bar is at the foot of the graph: {:?}", bar.origin);
    let now = running(cx, &view);
    assert_eq!((now.start, now.end, now.fraction, now.playing), (at(1_000), at(1_300), 0.0, false));
}

#[gpui::test]
fn the_bar_stays_clear_of_the_status_box(cx: &mut TestAppContext) {
    let fixture = vault();
    let (_, _, cx) = lapse(cx, &fixture);
    for width in [1260., 900., 600.] {
        cx.simulate_resize(size(px(width), px(900.)));
        repaint(cx);
        let (bar, status) = (bounds(cx, "time-lapse-bar"), bounds(cx, "status"));
        assert!(!bar.intersects(&status), "window {width}: bar {bar:?}, status {status:?}");
    }
}

#[gpui::test]
fn the_date_stays_on_one_line(cx: &mut TestAppContext) {
    let fixture = vault();
    let (_, view, cx) = lapse(cx, &fixture);
    let line = bounds(cx, "time-lapse-date").size.height;
    // A day of a year for each step: digits of every width.
    let day = |n: u64| at(1_767_600_000 + n * 86_400 * 3 + n * 4_000);
    let days = HashMap::from([("a.md".to_owned(), day(0)), ("d.md".to_owned(), day(100))]);
    cx.update(|_, app| view.update(app, |view, cx| view.set_time_lapse(Some(days), cx)));
    for step in 0..=100 {
        cx.update(|_, app| view.update(app, |view, cx| view.set_time_lapse_position(step as f32 / 100., cx)));
        repaint(cx);
        let date = bounds(cx, "time-lapse-date");
        assert!(date.size.height < px(24.), "step {step}: {:?}, first {line:?}", date.size);
    }
}

#[gpui::test]
fn play_and_pause_start_and_stop_the_clock(cx: &mut TestAppContext) {
    let fixture = vault();
    let (_, view, cx) = lapse(cx, &fixture);
    click(cx, "time-lapse-play");
    repaint(cx);
    assert!(running(cx, &view).playing, "play plays");
    for _ in 0..10 {
        frame(cx);
    }
    let played = running(cx, &view).fraction;
    assert!(played > 0.0, "the time moved with the clock: {played}");
    bounds(cx, "time-lapse-pause");

    click(cx, "time-lapse-pause");
    repaint(cx);
    assert!(!running(cx, &view).playing, "pause pauses");
    let paused = running(cx, &view).fraction;
    for _ in 0..10 {
        frame(cx);
    }
    assert_eq!(running(cx, &view).fraction, paused, "and it stays where it is");

    click(cx, "time-lapse-play");
    repaint(cx);
    for _ in 0..10 {
        frame(cx);
    }
    assert!(running(cx, &view).fraction > paused, "play goes on from there");
}

#[gpui::test]
fn the_slider_sets_the_time_by_a_press_and_a_drag(cx: &mut TestAppContext) {
    let fixture = vault();
    let (_, view, cx) = lapse(cx, &fixture);
    let track = bounds(cx, "time-lapse-track");
    let width = f32::from(track.size.width);
    let at_along = |along: f32| point(track.origin.x + px(width * along), track.center().y);

    cx.simulate_mouse_down(at_along(0.7), MouseButton::Left, Modifiers::default());
    repaint(cx);
    let pressed = running(cx, &view);
    assert!((pressed.fraction - 0.7).abs() < 0.01, "a press sets the time: {}", pressed.fraction);
    assert_eq!((pressed.nodes, pressed.links), (3, 2), "a, b and c are made by then, with their two links");

    cx.simulate_mouse_move(at_along(1.0), Some(MouseButton::Left), Modifiers::default());
    repaint(cx);
    assert_eq!(running(cx, &view).fraction, 1.0, "a drag moves it");
    assert_eq!(running(cx, &view).nodes, 4);
    cx.simulate_mouse_move(at_along(0.2), Some(MouseButton::Left), Modifiers::default());
    repaint(cx);
    assert!((running(cx, &view).fraction - 0.2).abs() < 0.01);
    cx.simulate_mouse_up(at_along(0.2), MouseButton::Left, Modifiers::default());

    // A move after the button went up does not scrub.
    cx.simulate_mouse_move(at_along(0.9), None, Modifiers::default());
    repaint(cx);
    assert!((running(cx, &view).fraction - 0.2).abs() < 0.01, "the slider is let go");
    // A drag out to either side of the track holds at its ends.
    cx.simulate_mouse_down(at_along(0.4), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        point(track.origin.x - px(50.), track.center().y),
        Some(MouseButton::Left),
        Modifiers::default(),
    );
    repaint(cx);
    assert_eq!(running(cx, &view).fraction, 0.0);
    cx.simulate_mouse_move(
        point(track.right() + px(50.), track.center().y),
        Some(MouseButton::Left),
        Modifiers::default(),
    );
    repaint(cx);
    assert_eq!(running(cx, &view).fraction, 1.0);
    cx.simulate_mouse_up(at_along(1.0), MouseButton::Left, Modifiers::default());
}

#[gpui::test]
fn the_speed_button_goes_through_the_speeds(cx: &mut TestAppContext) {
    let fixture = vault();
    let (_, view, cx) = lapse(cx, &fixture);
    let mut seen = vec![running(cx, &view).speed];
    for _ in 0..olivin_graph_view::TIME_LAPSE_SPEEDS.len() {
        click(cx, "time-lapse-speed");
        repaint(cx);
        seen.push(running(cx, &view).speed);
    }
    assert_eq!(seen, [1.0, 2.0, 4.0, 8.0, 0.5, 1.0], "each press is the next speed, round again");

    click(cx, "time-lapse-speed");
    click(cx, "time-lapse-play");
    repaint(cx);
    let start = running(cx, &view).fraction;
    for _ in 0..10 {
        frame(cx);
    }
    let moved = running(cx, &view).fraction - start;
    assert!((moved - 0.067).abs() < 0.01, "2 of 30 seconds at speed 2.0 is a fifteenth: {moved}");
}

#[test]
fn the_speeds_and_their_names() {
    assert_eq!(next_speed(1.0), 2.0);
    assert_eq!(next_speed(8.0), 0.5, "after the last comes the first");
    assert_eq!(next_speed(3.0), 4.0, "from a speed the bar does not offer, the next one up");
    assert_eq!(speed_label(1.0), "1×");
    assert_eq!(speed_label(0.5), "0.5×");
}

#[gpui::test]
fn escape_ends_the_time_lapse_with_the_graph_focused(cx: &mut TestAppContext) {
    let fixture = vault();
    let (_, view, cx) = lapse(cx, &fixture);
    cx.simulate_keystrokes("escape");
    repaint(cx);
    assert_eq!(state(cx, &view), None, "escape ends it");
    let ends = cx.read(|app| view.read(app).time_lapse().is_none());
    assert!(ends, "and the whole graph is back");
}

#[gpui::test]
fn escape_ends_the_time_lapse_with_the_bar_focused(cx: &mut TestAppContext) {
    let fixture = vault();
    let (_, view, cx) = lapse(cx, &fixture);
    click(cx, "time-lapse-date");
    repaint(cx);
    cx.simulate_keystrokes("escape");
    repaint(cx);
    assert_eq!(state(cx, &view), None, "escape ends it from the bar");
}

#[gpui::test]
fn the_close_button_ends_the_time_lapse(cx: &mut TestAppContext) {
    let fixture = vault();
    let (_, view, cx) = lapse(cx, &fixture);
    click(cx, "time-lapse-close");
    repaint(cx);
    assert_eq!(state(cx, &view), None);
}

#[gpui::test]
fn the_command_opens_the_graph_and_plays_the_creation_times(cx: &mut TestAppContext) {
    let fixture = vault();
    let launch = Launch { open: vec!["a.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    cx.simulate_resize(size(px(1260.), px(900.)));
    repaint(cx);
    let ws = workspace(cx, &root);
    assert!(cx.read(|app| ws.read(app).graph_for_test().is_none()), "no graph is open");

    click(cx, "tab-0-label");
    cx.dispatch_action(Animate);
    cx.run_until_parked();
    repaint(cx);
    let view = graph_of(cx, &ws);
    let shown = running(cx, &view);
    assert!(shown.playing || shown.fraction == 1.0, "it plays: {shown:?}");
    assert_eq!(shown.total_nodes, 4);
    bounds(cx, "time-lapse-bar");
    let (active, tabs) = cx.read(|app| (ws.read(app).active_for_test(), ws.read(app).tabs_for_test()));
    assert_eq!(active.and_then(|index| tabs.get(index)).map(|tab| tab.0.as_str()), Some("Graph"), "the graph is shown");
}

#[gpui::test]
fn the_button_of_the_graph_starts_it(cx: &mut TestAppContext) {
    let fixture = vault();
    let (root, cx) = start(cx, &fixture, Launch { graph: true, ..opening(&fixture) });
    cx.simulate_resize(size(px(1260.), px(900.)));
    repaint(cx);
    let ws = workspace(cx, &root);
    let view = graph_of(cx, &ws);
    assert_eq!(state(cx, &view), None);

    click(cx, "graph-controls");
    click(cx, "graph-controls-animate");
    cx.run_until_parked();
    repaint(cx);
    assert!(state(cx, &view).is_some(), "the wand in the box starts it");
}

#[gpui::test]
fn a_graph_that_changes_while_it_runs_keeps_the_time_lapse(cx: &mut TestAppContext) {
    let fixture = vault();
    let (_, view, cx) = lapse(cx, &fixture);
    assert_eq!(running(cx, &view).total_nodes, 4);
    // Orphans off: `d` has no link, so the graph is built again without it.
    click(cx, "graph-controls");
    click(cx, "graph-orphans");
    repaint(cx);
    let after = running(cx, &view);
    assert_eq!(after.total_nodes, 3, "the new graph is the one that is cut by time");
    assert_eq!((after.start, after.end), (at(1_000), at(1_200)), "and the span is of the notes that are in it");
    bounds(cx, "time-lapse-bar");
}

#[test]
fn the_creation_times_are_those_of_the_files() {
    let fixture = vault();
    let paths: Vec<_> = ["a.md", "b.md", "c.md", "d.md"].iter().map(|name| path(name)).collect();
    let found = created_times(&fixture.root, &paths);
    assert_eq!(found.len(), 4);
    let vault = olivin_vault::Vault::open(&fixture.root).expect("the vault");
    for path in &paths {
        let times = vault.times(path);
        assert_eq!(found.get(path.as_str()).copied(), times.created.or(times.modified), "{path:?}");
    }
    assert!(created_times(&fixture.root.join("missing"), &paths).is_empty(), "no vault, no times");
}
