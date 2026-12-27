//! The time-lapse of the graph view: which nodes and links are there at a time, the clock,
//! the keys and the speed of a frame.

use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::*;

fn at(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(seconds)
}

/// `a` (100), `b` (200) and `c` (300) in a row; `d` is a tag linked to `b` and `c`, without a time.
fn row() -> (GraphData, HashMap<String, SystemTime>) {
    let graph = GraphData {
        nodes: vec![
            graph_node("a.md", NodeKind::Note, 1),
            graph_node("b.md", NodeKind::Note, 3),
            graph_node("c.md", NodeKind::Note, 2),
            graph_node("#tag", NodeKind::Tag, 2),
        ],
        edges: vec![edge(0, 1), edge(1, 2), edge(1, 3), edge(2, 3)],
    };
    let times =
        HashMap::from([("a.md".to_owned(), at(100)), ("b.md".to_owned(), at(200)), ("c.md".to_owned(), at(300))]);
    (graph, times)
}

fn state(view: &Entity<GraphView>, cx: &mut TestAppContext) -> TimeLapse {
    view.read_with(cx, |view, _| view.time_lapse()).unwrap_or_else(|| panic!("no time-lapse is shown"))
}

/// The ids of the nodes that are there.
fn there(view: &Entity<GraphView>, cx: &mut TestAppContext) -> Vec<String> {
    view.read_with(cx, |view, _| {
        let Some(lapse) = &view.lapse else { return view.scene.ids.clone() };
        (0..view.scene.len())
            .filter(|&node| lapse.frame.is_there(node))
            .filter_map(|n| view.scene.ids.get(n).cloned())
            .collect()
    })
}

fn start(view: &Entity<GraphView>, times: HashMap<String, SystemTime>, cx: &mut TestAppContext) {
    view.update(cx, |view, cx| view.set_time_lapse(Some(times), cx));
}

fn seek(view: &Entity<GraphView>, fraction: f32, cx: &mut TestAppContext) {
    view.update(cx, |view, cx| view.set_time_lapse_position(fraction, cx));
}

/// Lets `seconds` of the test clock pass, in frames of a tenth of a second.
fn run(view: &Entity<GraphView>, seconds: u32, cx: &mut VisualTestContext) {
    for _ in 0..seconds * 10 {
        cx.executor().advance_clock(Duration::from_millis(100));
        paint(view, cx);
    }
}

#[gpui::test]
fn nodes_and_links_are_there_by_their_time(cx: &mut TestAppContext) {
    let (graph, times) = row();
    let (view, cx) = open(graph, cx);
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |view, _| view.time_lapse()), None, "no time-lapse before one is asked for");
    assert_eq!(there(&view, cx).len(), 4, "the whole graph is shown");

    start(&view, times, cx);
    let begin = state(&view, cx);
    assert_eq!((begin.start, begin.end, begin.now), (at(100), at(300), at(100)));
    assert_eq!((begin.fraction, begin.playing), (0.0, false), "it starts at its first time, paused");
    assert_eq!(there(&view, cx), ["a.md"], "at the start only the first node is there");
    assert_eq!((begin.nodes, begin.links, begin.total_nodes, begin.total_links), (1, 0, 4, 4));

    seek(&view, 0.5, cx);
    assert_eq!(state(&view, cx).now, at(200));
    assert_eq!(
        there(&view, cx),
        ["a.md", "b.md", "#tag"],
        "in the middle the notes made so far, and the tag with its first note"
    );
    let middle = state(&view, cx);
    assert_eq!((middle.nodes, middle.links), (3, 2), "the links with both ends there: a-b and b-tag");

    seek(&view, 1.0, cx);
    assert_eq!(there(&view, cx).len(), 4);
    let end = state(&view, cx);
    assert_eq!((end.nodes, end.links, end.fraction), (4, 4, 1.0), "at the end the whole graph is there");

    paint(&view, cx);
    assert_eq!(view.read_with(cx, |view, _| view.meter.borrow().nodes), 4, "and the frame draws it");
}

#[gpui::test]
fn a_link_comes_in_only_when_both_of_its_ends_are_there(cx: &mut TestAppContext) {
    let graph = GraphData {
        nodes: vec![
            graph_node("old.md", NodeKind::Note, 1),
            graph_node("new.md", NodeKind::Note, 1),
            graph_node("mid.md", NodeKind::Note, 0),
        ],
        edges: vec![edge(0, 1)],
    };
    let times =
        HashMap::from([("old.md".to_owned(), at(0)), ("mid.md".to_owned(), at(500)), ("new.md".to_owned(), at(1000))]);
    let (view, cx) = open(graph, cx);
    start(&view, times, cx);
    seek(&view, 0.9, cx);
    assert_eq!(there(&view, cx), ["old.md", "mid.md"]);
    assert_eq!(state(&view, cx).links, 0, "one end is not there: no link");
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |view, _| view.meter.borrow().edges), 0, "and none is drawn");
    seek(&view, 1.0, cx);
    assert_eq!(state(&view, cx).links, 1, "both ends are there: the link is");
}

#[gpui::test]
fn play_pause_and_the_speed_move_the_time(cx: &mut TestAppContext) {
    let (graph, times) = row();
    let (view, cx) = open(graph, cx);
    settle(&view, cx);
    paint(&view, cx);
    paint(&view, cx);
    start(&view, times, cx);
    paint(&view, cx);
    run(&view, 3, cx);
    assert_eq!(state(&view, cx).fraction, 0.0, "paused: the clock does not move it");

    view.update(cx, |view, cx| view.set_time_lapse_playing(true, cx));
    assert!(animating(&view, cx), "playing asks for the next frame");
    run(&view, 3, cx);
    let played = state(&view, cx);
    assert!(played.playing);
    assert!((played.fraction - 0.1).abs() < 0.01, "3 of 30 seconds at speed 1.0: {}", played.fraction);

    view.update(cx, |view, cx| view.set_time_lapse_playing(false, cx));
    let paused = state(&view, cx).fraction;
    run(&view, 3, cx);
    assert_eq!(state(&view, cx).fraction, paused, "paused again: it stays");
    assert!(!animating(&view, cx), "and asks for no frame");

    view.update(cx, |view, cx| {
        view.set_time_lapse_speed(2.0, cx);
        view.set_time_lapse_playing(true, cx);
    });
    run(&view, 3, cx);
    let faster = state(&view, cx).fraction - paused;
    assert!((faster - 0.2).abs() < 0.01, "twice as fast: {faster}");

    view.update(cx, |view, cx| view.set_time_lapse_speed(-1.0, cx));
    assert_eq!(state(&view, cx).speed, 1.0, "a speed that is not above zero is 1.0");
    view.update(cx, |view, cx| view.set_time_lapse_speed(8.0, cx));
    run(&view, 10, cx);
    let end = state(&view, cx);
    assert_eq!((end.fraction, end.playing), (1.0, false), "at its end it pauses by itself");
    assert_eq!(there(&view, cx).len(), 4);

    view.update(cx, |view, cx| view.set_time_lapse_playing(true, cx));
    let again = state(&view, cx);
    assert_eq!((again.fraction, again.playing, again.nodes), (0.0, true, 1), "playing from the end starts again");
}

#[gpui::test]
fn the_slider_position_is_taken_while_playing_and_clamped(cx: &mut TestAppContext) {
    let (graph, times) = row();
    let (view, cx) = open(graph, cx);
    paint(&view, cx);
    start(&view, times, cx);
    view.update(cx, |view, cx| view.set_time_lapse_playing(true, cx));
    seek(&view, 0.5, cx);
    run(&view, 3, cx);
    let fraction = state(&view, cx).fraction;
    assert!((fraction - 0.6).abs() < 0.01, "it goes on from where it was put: {fraction}");
    seek(&view, 7.0, cx);
    assert_eq!(state(&view, cx).fraction, 1.0, "beyond the end is the end");
    seek(&view, -3.0, cx);
    assert_eq!(state(&view, cx).fraction, 0.0, "before the start is the start");
    seek(&view, f32::NAN, cx);
    assert_eq!(state(&view, cx).fraction, 0.0, "and so is a value that is no number");
}

#[gpui::test]
fn escape_ends_the_time_lapse_and_the_whole_graph_is_back(cx: &mut TestAppContext) {
    let (graph, times) = row();
    let (view, cx) = open(graph, cx);
    paint(&view, cx);
    start(&view, times, cx);
    view.update(cx, |view, cx| view.set_time_lapse_playing(true, cx));
    paint(&view, cx);
    let empty = background(&view, cx);
    cx.simulate_click(empty, Modifiers::none());
    paint(&view, cx);

    cx.simulate_keystrokes("escape");
    assert_eq!(view.read_with(cx, |view, _| view.time_lapse()), None, "escape ends it");
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |view, _| view.meter.borrow().nodes), 4, "every node is drawn again");
    assert_eq!(view.read_with(cx, |view, _| view.meter.borrow().edges), 4, "and every link");
    assert!(!animating(&view, cx) || !view.read_with(cx, |view, _| view.lapse.is_some()), "nothing plays any more");

    cx.simulate_keystrokes("escape");
    assert_eq!(view.read_with(cx, |view, _| view.time_lapse()), None, "a second escape changes nothing");
}

#[gpui::test]
fn a_node_that_is_not_there_yet_cannot_be_hit(cx: &mut TestAppContext) {
    let (graph, times) = row();
    let (view, cx) = open(graph, cx);
    settle(&view, cx);
    paint(&view, cx);
    let late = node_at(&view, cx, 2);
    assert_eq!(view.read_with(cx, |view, _| view.hit(to_vec2(late), viewport())), Some(2));
    start(&view, times, cx);
    paint(&view, cx);
    assert_ne!(view.read_with(cx, |view, _| view.hit(to_vec2(late), viewport())), Some(2), "c.md is not made yet");
    seek(&view, 1.0, cx);
    assert_eq!(view.read_with(cx, |view, _| view.hit(to_vec2(late), viewport())), Some(2), "and it is, later");
}

#[gpui::test]
fn a_new_graph_during_the_time_lapse_is_cut_by_the_same_time(cx: &mut TestAppContext) {
    let (graph, times) = row();
    let (view, cx) = open(graph, cx);
    paint(&view, cx);
    start(&view, times, cx);
    seek(&view, 0.5, cx);
    let smaller = GraphData {
        nodes: vec![graph_node("b.md", NodeKind::Note, 1), graph_node("c.md", NodeKind::Note, 1)],
        edges: vec![edge(0, 1)],
    };
    view.update(cx, |view, cx| view.set_graph(smaller, cx));
    let now = state(&view, cx);
    assert_eq!(
        (now.start, now.end, now.total_nodes),
        (at(200), at(300), 2),
        "the span is the one of the nodes now shown"
    );
    assert_eq!(there(&view, cx), ["b.md"], "b.md is there at its own time, c.md is not");
    paint(&view, cx);
}

#[gpui::test]
fn a_time_lapse_of_nodes_with_one_time_shows_them_all(cx: &mut TestAppContext) {
    let (graph, _) = row();
    let (view, cx) = open(graph, cx);
    paint(&view, cx);
    let same: HashMap<String, SystemTime> =
        ["a.md", "b.md", "c.md"].iter().map(|id| ((*id).to_owned(), at(50))).collect();
    start(&view, same, cx);
    assert_eq!(there(&view, cx).len(), 4, "with no time between them they are all there");
    view.update(cx, |view, cx| view.set_time_lapse_playing(true, cx));
    run(&view, 1, cx);
    assert!(!state(&view, cx).playing, "and there is nothing to play");
    view.update(cx, |view, cx| view.set_time_lapse(None, cx));
    view.update(cx, |view, cx| view.set_time_lapse(Some(HashMap::new()), cx));
    assert_eq!(there(&view, cx).len(), 4, "no times at all: all are there");
}

#[gpui::test]
fn a_frame_of_ten_thousand_nodes_stays_within_the_budget(cx: &mut TestAppContext) {
    let graph = stress_graph(10_000);
    let times: HashMap<String, SystemTime> =
        graph.nodes.iter().enumerate().map(|(index, node)| (node.id.clone(), at(index as u64 * 60))).collect();
    let (view, cx) = open(graph, cx);
    settle(&view, cx);
    fit(&view, cx);
    let frames = 20;
    let mean = |cx: &mut VisualTestContext| {
        let started = Instant::now();
        for _ in 0..frames {
            view.update(&mut *cx, |view, _| view.camera_moving = true);
            paint(&view, cx);
        }
        millis(started.elapsed()) / f64::from(frames)
    };
    let whole = mean(cx);

    start(&view, times, cx);
    seek(&view, 0.5, cx);
    view.update(cx, |view, cx| view.set_time_lapse_playing(true, cx));
    let started = Instant::now();
    for _ in 0..frames {
        view.update(&mut *cx, |view, cx| {
            view.camera_moving = true;
            view.advance_time_lapse(Duration::from_millis(16), cx);
        });
        paint(&view, cx);
    }
    let lapse = millis(started.elapsed()) / f64::from(frames);
    let shown = state(&view, cx);
    assert!(shown.nodes > 4_000 && shown.nodes < 10_000, "about half of the nodes are there: {}", shown.nodes);
    assert!(lapse <= whole + 4.0, "a frame of the time-lapse costs {lapse:.2} ms, the whole graph {whole:.2} ms");
    assert!(lapse < 16.6, "and stays within one display refresh: {lapse:.2} ms");
    let drawn = view.read_with(cx, |view, _| view.meter.borrow().edges);
    assert!(
        drawn as usize <= plain::edge_budget(viewport()) + 1_000,
        "the moving frame keeps its budget of links: {drawn}"
    );
}

#[gpui::test]
fn a_node_grows_to_its_size_after_it_comes_in(cx: &mut TestAppContext) {
    let (graph, times) = row();
    let (view, cx) = open(graph, cx);
    paint(&view, cx);
    start(&view, times, cx);
    let scale = |view: &Entity<GraphView>, cx: &mut TestAppContext| {
        view.read_with(cx, |view, _| view.lapse.as_ref().map(|lapse| lapse.frame.scale(0)))
    };
    let first = scale(&view, cx).unwrap_or_default();
    assert!(first > 0.0 && first < 1.0, "it comes in small: {first}");
    seek(&view, 1.0, cx);
    assert_eq!(scale(&view, cx), Some(1.0), "and is full size later");
}
