//! The controls of the graph, tested through the workspace: the search field,
//! the sliders of the display and of the forces, the button that restores the
//! first values, the file the vault keeps them in, and the menu of a node.
//! Contract: `docs/contracts.md`.

use gpui::{
    Entity, Modifiers, MouseButton, ScrollDelta, ScrollWheelEvent, TestAppContext, TouchPhase, VisualTestContext,
    point, px, size,
};
use olivin_graph_view::{GraphDisplay, GraphForces, GraphView, GraphViewEvent, NodeGroup};

use crate::root::Launch;
use crate::ui_tests::{Fixture, advance, bounds, click, disk, double_click, opening, repaint, start, workspace};
use crate::workspace::Workspace;

/// A vault whose notes mention `alpha`, link each other, carry a tag, and one
/// of which links to a note that is not there.
fn vault() -> Fixture {
    Fixture::new(&[
        ("alpha.md", "alpha see [[beta]] #idea"),
        ("beta.md", "beta also alpha"),
        ("gamma.md", "gamma alone"),
        ("delta.md", "delta see [[gone]]"),
    ])
}

/// A window on the vault, tall enough for the whole box, with the box open.
fn open<'a>(cx: &'a mut TestAppContext, fixture: &Fixture) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let (root, cx) = start(cx, fixture, Launch { graph: true, ..opening(fixture) });
    cx.simulate_resize(size(px(1260.), px(1400.)));
    repaint(cx);
    click(cx, "graph-controls");
    repaint(cx);
    (workspace(cx, &root), cx)
}

/// The keys of the seven sliders, in the order of the box.
const SLIDERS: [&str; 7] = [
    "graph-text-fade",
    "graph-node-size",
    "graph-link-thickness",
    "graph-center-force",
    "graph-repel-force",
    "graph-link-force",
    "graph-link-distance",
];

fn graph_of(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Entity<GraphView> {
    cx.read(|app| workspace.read(app).graph_for_test().cloned()).expect("a graph tab")
}

fn display(cx: &TestAppContext, workspace: &Entity<Workspace>) -> GraphDisplay {
    let graph = graph_of(cx, workspace);
    cx.read(|app| graph.read(app).display())
}

fn forces(cx: &TestAppContext, workspace: &Entity<Workspace>) -> GraphForces {
    let graph = graph_of(cx, workspace);
    cx.read(|app| graph.read(app).forces())
}

fn ids(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<String> {
    cx.read(|app| workspace.read(app).graph_ids_for_test())
}

fn edges(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<(String, String)> {
    cx.read(|app| workspace.read(app).graph_edges_for_test())
}

/// How many times the graph view was given a graph: each one is a rebuild.
fn sets(cx: &TestAppContext, workspace: &Entity<Workspace>) -> usize {
    cx.read(|app| workspace.read(app).graph_sets_for_test())
}

/// How many times the settings of the graph were written to the vault.
fn writes(cx: &TestAppContext, workspace: &Entity<Workspace>) -> usize {
    cx.read(|app| workspace.read(app).graph_writes_for_test())
}

fn groups(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<NodeGroup> {
    let graph = graph_of(cx, workspace);
    cx.read(|app| graph.read(app).groups().to_vec())
}

fn depth(cx: &TestAppContext, workspace: &Entity<Workspace>) -> u32 {
    cx.read(|app| workspace.read(app).graph_bar_for_test().read(app).depth_for_test())
}

fn menu_rows(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<&'static str> {
    cx.read(|app| workspace.read(app).graph_menu_rows_for_test())
}

/// Presses the track of `knob` where `along` of it lies: 0 is its left end, 1
/// its right one.
fn press(cx: &mut VisualTestContext, knob: &str, along: f32) {
    let track = bounds(cx, &format!("{knob}-track"));
    let at = point(track.origin.x + px(f32::from(track.size.width) * along), track.center().y);
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
    repaint(cx);
}

/// Presses the track of `knob` at `from` and drags to each of `to`, then lets go.
fn drag_track(cx: &mut VisualTestContext, knob: &str, from: f32, to: &[f32]) {
    let track = bounds(cx, &format!("{knob}-track"));
    let x = |along: f32| track.origin.x + px(f32::from(track.size.width) * along);
    let y = track.center().y;
    cx.simulate_mouse_down(point(x(from), y), MouseButton::Left, Modifiers::default());
    repaint(cx);
    for along in to {
        cx.simulate_mouse_move(point(x(*along), y), Some(MouseButton::Left), Modifiers::default());
        repaint(cx);
    }
    let last = to.last().copied().unwrap_or(from);
    cx.simulate_mouse_up(point(x(last), y), MouseButton::Left, Modifiers::default());
    repaint(cx);
}

/// A wheel over `key`, `down` pixels of it. Over a track it must not move the value.
fn wheel(cx: &mut VisualTestContext, key: &str, down: f32) {
    let at = bounds(cx, key).center();
    cx.simulate_event(ScrollWheelEvent {
        position: at,
        delta: ScrollDelta::Pixels(point(px(0.), px(-down))),
        modifiers: Modifiers::default(),
        touch_phase: TouchPhase::Moved,
    });
    repaint(cx);
}

/// Opens the menu of the node `id`, as a right click on it in the graph does.
fn open_menu(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, id: &str) {
    let graph = graph_of(cx, workspace);
    cx.update(|_, app| {
        graph.update(app, |_, cx| {
            cx.emit(GraphViewEvent::NodeMenu { id: id.to_owned(), position: point(px(300.), px(300.)) });
        });
    });
    repaint(cx);
}

fn is_tenth(value: f32) -> bool {
    ((value * 10.0).round() - value * 10.0).abs() < 0.001
}

#[gpui::test]
fn a_press_sets_a_value_in_tenths(cx: &mut TestAppContext) {
    let fixture = vault();
    let (ws, cx) = open(cx, &fixture);
    assert_eq!(display(cx, &ws).node_size, 1.0, "the first value");

    press(cx, "graph-node-size", 0.5);
    let value = display(cx, &ws).node_size;
    assert!(is_tenth(value), "{value} is a whole number of tenths");
    assert!((value - 2.55).abs() <= 0.06, "{value} is the middle of 0.1..=5.0");

    press(cx, "graph-link-distance", 0.5);
    assert_eq!(forces(cx, &ws).distance, 2.0, "the middle of 0.0..=4.0");
}

#[gpui::test]
fn a_drag_stops_at_both_ends_of_its_range(cx: &mut TestAppContext) {
    let fixture = vault();
    let (ws, cx) = open(cx, &fixture);

    // Dragged past its left end, and further, a track stays at its smallest value.
    drag_track(cx, "graph-node-size", 0.5, &[-0.35, -0.4]);
    assert_eq!(display(cx, &ws).node_size, 0.1);

    // Past its right end it stays at its largest.
    drag_track(cx, "graph-node-size", 0.1, &[1.04, 1.07]);
    assert_eq!(display(cx, &ws).node_size, 5.0);
}

#[gpui::test]
fn a_double_click_gives_a_field_its_first_value(cx: &mut TestAppContext) {
    let fixture = vault();
    let (ws, cx) = open(cx, &fixture);

    drag_track(cx, "graph-node-size", 0.5, &[-0.35]);
    drag_track(cx, "graph-center-force", 0.5, &[1.04]);
    drag_track(cx, "graph-text-fade", 0.5, &[1.04]);
    assert_eq!((display(cx, &ws).node_size, forces(cx, &ws).center), (0.1, 4.0));

    double_click(cx, "graph-node-size-track");
    repaint(cx);
    double_click(cx, "graph-center-force-track");
    repaint(cx);
    double_click(cx, "graph-text-fade-track");
    repaint(cx);
    assert_eq!(display(cx, &ws).node_size, 1.0);
    assert_eq!(forces(cx, &ws).center, 1.0);
    assert_eq!(display(cx, &ws).text_fade, 0.0, "the first value of the text fade is zero");
}

#[gpui::test]
fn a_wheel_over_a_track_changes_nothing(cx: &mut TestAppContext) {
    let fixture = vault();
    let (ws, cx) = open(cx, &fixture);
    press(cx, "graph-node-size", 0.5);
    let before = display(cx, &ws).node_size;

    wheel(cx, "graph-node-size-track", 120.);
    wheel(cx, "graph-node-size-track", -120.);
    assert_eq!(display(cx, &ws).node_size, before, "the wheel does not move a slider");
}

#[gpui::test]
fn the_display_and_the_forces_of_the_open_graph_follow_the_box(cx: &mut TestAppContext) {
    let fixture = vault();
    let (ws, cx) = open(cx, &fixture);

    click(cx, "graph-arrows");
    for knob in SLIDERS {
        drag_track(cx, knob, 0.5, &[1.04]);
    }
    let shown = GraphDisplay { arrows: true, text_fade: 3.0, node_size: 5.0, link_thickness: 5.0 };
    let pressed = GraphForces { center: 4.0, repel: 4.0, link: 4.0, distance: 4.0 };
    assert_eq!(display(cx, &ws), shown, "the open graph took every value while the thumbs moved");
    assert_eq!(forces(cx, &ws), pressed);

    // The tab opened after those changes starts with them.
    cx.simulate_keystrokes("secondary-w");
    repaint(cx);
    click(cx, "Graph");
    repaint(cx);
    assert_eq!(display(cx, &ws), shown);
    assert_eq!(forces(cx, &ws), pressed);
}

#[gpui::test]
fn a_search_term_keeps_the_notes_it_matches_and_the_links_between_them(cx: &mut TestAppContext) {
    let fixture = vault();
    let (ws, cx) = open(cx, &fixture);
    let all = ids(cx, &ws);
    assert!(all.iter().any(|id| id == "gamma.md"), "{all:?}");

    click(cx, "graph-search");
    cx.simulate_input("alpha");
    advance(cx, 250);
    assert_eq!(ids(cx, &ws), ["alpha.md", "beta.md"], "only the notes that say alpha, and their link");
    let joined = edges(cx, &ws);
    assert!(
        joined
            .iter()
            .any(|(from, to)| { (from == "alpha.md" && to == "beta.md") || (from == "beta.md" && to == "alpha.md") }),
        "{joined:?}"
    );

    // A tag of a shown note is shown with the switch that brings tags in.
    click(cx, "graph-tags");
    assert!(ids(cx, &ws).iter().any(|id| id == "#idea"), "the tag of a matched note");
    click(cx, "graph-tags");
    assert!(!ids(cx, &ws).iter().any(|id| id == "#idea"), "and gone with it");

    // An empty field brings every note back.
    click(cx, "graph-search");
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_keystrokes("backspace");
    advance(cx, 250);
    let all = ids(cx, &ws);
    for note in ["alpha.md", "beta.md", "gamma.md", "delta.md"] {
        assert!(all.iter().any(|id| id == note), "{note} is back in {all:?}");
    }
}

#[gpui::test]
fn two_keys_within_the_delay_build_the_graph_once(cx: &mut TestAppContext) {
    let fixture = vault();
    let (ws, cx) = open(cx, &fixture);
    click(cx, "graph-search");
    let before = sets(cx, &ws);

    cx.simulate_input("gam");
    cx.simulate_input("ma");
    let typed = sets(cx, &ws);
    assert_eq!(typed, before, "nothing is built while the keys are typed");

    advance(cx, 250);
    assert_eq!(sets(cx, &ws), before + 1, "the last key decides");
    assert_eq!(ids(cx, &ws), ["gamma.md"]);
}

#[gpui::test]
fn restoring_the_defaults_keeps_the_groups_the_mode_and_the_depth(cx: &mut TestAppContext) {
    let fixture = vault();
    let (ws, cx) = open(cx, &fixture);

    click(cx, "graph-tags");
    click(cx, "graph-arrows");
    drag_track(cx, "graph-node-size", 0.5, &[1.04]);
    drag_track(cx, "graph-center-force", 0.5, &[1.04]);
    click(cx, "graph-search");
    cx.simulate_input("gamma");
    advance(cx, 250);
    assert_eq!(ids(cx, &ws), ["gamma.md"]);

    // A group, the other mode and a depth are not settings the button resets.
    click(cx, "graph-note");
    click(cx, "graph-depth-2");
    click(cx, "graph-new-group");
    repaint(cx);
    assert_eq!(groups(cx, &ws).len(), 1);

    click(cx, "graph-controls-restore");
    repaint(cx);
    assert_eq!(display(cx, &ws), GraphDisplay::default());
    assert_eq!(forces(cx, &ws), GraphForces::default());
    assert_eq!(depth(cx, &ws), 2, "the depth stays");
    assert_eq!(groups(cx, &ws).len(), 1, "and so do the groups");
    assert_eq!(cx.read(|app| ws.read(app).graph_mode_for_test()), crate::graph_bar::GraphMode::Note, "and the mode");

    // The file of the vault says the same, and the term it kept is gone.
    advance(cx, 1100);
    let json: serde_json::Value = serde_json::from_str(&disk(&fixture, ".olivin/graph.json")).expect("a JSON file");
    assert_eq!(json["filters"]["tags"], false);
    assert_eq!(json["filters"]["search"], "");
    assert_eq!(json["display"]["arrows"], false);
    assert_eq!(json["display"]["node_size"].as_f64(), Some(1.0));
    assert_eq!(json["forces"]["center"].as_f64(), Some(1.0));
    assert_eq!(json["groups"][0]["query"], "");

    // Without the term, the whole vault is drawn again.
    click(cx, "graph-vault");
    let all = ids(cx, &ws);
    assert!(all.iter().any(|id| id == "delta.md"), "{all:?}");
}

#[gpui::test]
fn the_settings_of_the_graph_are_kept_in_the_file_of_the_vault(cx: &mut TestAppContext) {
    let fixture = vault();
    let (_, cx) = open(cx, &fixture);

    click(cx, "graph-tags");
    click(cx, "graph-arrows");
    drag_track(cx, "graph-node-size", 0.5, &[1.04]);
    drag_track(cx, "graph-center-force", 0.5, &[1.04]);
    click(cx, "graph-search");
    cx.simulate_input("alpha");
    click(cx, "graph-new-group");
    repaint(cx);
    advance(cx, 1100);

    let saved = disk(&fixture, ".olivin/graph.json");
    let json: serde_json::Value = serde_json::from_str(&saved).expect("a JSON file");
    assert_eq!(json["filters"]["tags"], true);
    assert_eq!(json["filters"]["unresolved"], true);
    assert_eq!(json["filters"]["orphans"], true);
    assert_eq!(json["filters"]["attachments"], false);
    assert_eq!(json["filters"]["search"], "alpha");
    assert_eq!(json["display"]["arrows"], true);
    assert_eq!(json["display"]["text_fade"].as_f64(), Some(0.0));
    assert_eq!(json["display"]["node_size"].as_f64(), Some(5.0));
    assert_eq!(json["display"]["link_thickness"].as_f64(), Some(1.0));
    assert_eq!(json["forces"]["center"].as_f64(), Some(4.0));
    assert_eq!(json["forces"]["repel"].as_f64(), Some(1.0));
    assert_eq!(json["forces"]["link"].as_f64(), Some(1.0));
    assert_eq!(json["forces"]["distance"].as_f64(), Some(1.0));
    assert_eq!(json["groups"].as_array().map(Vec::len), Some(1));

    // A window opened again on the same vault starts with those values.
    let (second, cx) = start(&mut cx.cx, &fixture, opening(&fixture));
    let again = workspace(cx, &second);
    click(cx, "Graph");
    repaint(cx);
    assert_eq!(display(cx, &again).node_size, 5.0);
    assert!(display(cx, &again).arrows);
    assert_eq!(forces(cx, &again).center, 4.0);
}

#[gpui::test]
fn a_key_the_app_does_not_know_is_kept_in_the_file(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), (".olivin/graph.json", r#"{"notes": 7, "display": {"spread": 2}}"#)]);
    let (ws, cx) = open(cx, &fixture);
    drag_track(cx, "graph-node-size", 0.5, &[1.04]);
    advance(cx, 1100);
    assert_eq!(display(cx, &ws).node_size, 5.0);

    let json: serde_json::Value = serde_json::from_str(&disk(&fixture, ".olivin/graph.json")).expect("a JSON file");
    assert_eq!(json["notes"], 7, "a key of a newer version is not thrown away");
    assert_eq!(json["display"]["spread"], 2, "nor one inside a block it writes");
    assert_eq!(json["display"]["node_size"].as_f64(), Some(5.0));
}

#[gpui::test]
fn a_file_with_only_groups_reads_the_first_values(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("alpha.md", "alpha"),
        (".olivin/graph.json", r#"{"groups": [{"query": "alpha", "color": "pink"}]}"#),
    ]);
    let (ws, cx) = open(cx, &fixture);
    assert_eq!(display(cx, &ws), GraphDisplay::default());
    assert_eq!(forces(cx, &ws), GraphForces::default());
    assert_eq!(groups(cx, &ws).len(), 1, "the group of the file is still there");
    assert_eq!(groups(cx, &ws)[0].ids, ["alpha.md"]);
}

#[gpui::test]
fn a_value_that_is_not_a_number_is_the_first_one(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("a.md", "one"),
        (".olivin/graph.json", r#"{"display": {"node_size": "big"}, "forces": {"center": true}}"#),
    ]);
    let (ws, cx) = open(cx, &fixture);
    assert_eq!(display(cx, &ws).node_size, 1.0);
    assert_eq!(forces(cx, &ws).center, 1.0);
}

#[gpui::test]
fn a_broken_file_means_the_first_values(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), (".olivin/graph.json", "{ not json")]);
    let (ws, cx) = open(cx, &fixture);
    assert_eq!(display(cx, &ws), GraphDisplay::default());
    assert_eq!(forces(cx, &ws), GraphForces::default());
    assert!(groups(cx, &ws).is_empty());
    assert_eq!(ids(cx, &ws), ["a.md"]);
}

#[gpui::test]
fn a_slider_moved_for_two_seconds_writes_the_file_at_most_three_times(cx: &mut TestAppContext) {
    let fixture = vault();
    let (ws, cx) = open(cx, &fixture);
    let track = bounds(cx, "graph-node-size-track");
    let y = track.center().y;
    let x = |along: f32| track.origin.x + px(f32::from(track.size.width) * along);

    cx.simulate_mouse_down(point(x(0.1), y), MouseButton::Left, Modifiers::default());
    repaint(cx);
    let mut moved = 0;
    for step in 0..40 {
        let along = 0.1 + (step as f32) * 0.02;
        cx.simulate_mouse_move(point(x(along), y), Some(MouseButton::Left), Modifiers::default());
        advance(cx, 50);
        moved += 1;
    }
    cx.simulate_mouse_up(point(x(0.9), y), MouseButton::Left, Modifiers::default());
    advance(cx, 1200);
    assert_eq!(moved, 40, "the slider moved for two seconds");
    assert_eq!(display(cx, &ws).node_size, 4.4, "and ended where it was let go");
    let written = writes(cx, &ws);
    assert!(written >= 1, "the last value was written");
    assert!(written <= 3, "but not once per move: {written} writes");
}

#[gpui::test]
fn the_menu_of_a_note_file_offers_the_rows_of_a_file(cx: &mut TestAppContext) {
    let fixture = vault();
    let (ws, cx) = open(cx, &fixture);

    open_menu(cx, &ws, "beta.md");
    assert_eq!(menu_rows(cx, &ws), ["Open", "Open to the right", "Reveal in file tree", "Copy path"]);

    // The path of the note goes to the clipboard, and the menu closes.
    click(cx, "graph-menu-item-3");
    let clipboard = cx.update(|_, app| app.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(clipboard.as_deref(), Some("beta.md"));
    assert!(menu_rows(cx, &ws).is_empty(), "the menu closed");

    // Open shows the note.
    open_menu(cx, &ws, "beta.md");
    click(cx, "graph-menu-item-0");
    assert_eq!(cx.read(|app| ws.read(app).active_path_for_test()).as_deref(), Some("beta.md"));

    // Open to the right puts it in a group of its own.
    open_menu(cx, &ws, "beta.md");
    click(cx, "graph-menu-item-1");
    let (_, tabs) = ws.read_with(cx, |ws, _| ws.groups_for_test());
    assert_eq!(tabs.len(), 2, "a second group: {tabs:?}");
    assert_eq!(tabs.last().map(Vec::as_slice), Some(&["beta".to_string()][..]));

    // Reveal brings the file tree back, in front of the search panel.
    cx.simulate_keystrokes("secondary-shift-f");
    repaint(cx);
    assert!(cx.read(|app| ws.read(app).search_for_test().is_some()));
    open_menu(cx, &ws, "beta.md");
    click(cx, "graph-menu-item-2");
    assert!(cx.read(|app| ws.read(app).search_for_test().is_none()), "the file tree is back");
    let rows = crate::ui_tests::rows(cx, &ws);
    assert!(rows.iter().any(|row| row == "beta.md"), "{rows:?}");
}

#[gpui::test]
fn the_menu_of_a_tag_searches_for_it(cx: &mut TestAppContext) {
    let fixture = vault();
    let (ws, cx) = open(cx, &fixture);

    open_menu(cx, &ws, "#idea");
    assert_eq!(menu_rows(cx, &ws), ["Search for this tag"]);
    click(cx, "graph-menu-item-0");
    assert_eq!(cx.read(|app| ws.read(app).search_query_for_test(app)), "tag:#idea");
}

#[gpui::test]
fn the_menu_of_a_missing_note_creates_it(cx: &mut TestAppContext) {
    let fixture = vault();
    let (ws, cx) = open(cx, &fixture);

    open_menu(cx, &ws, "?gone");
    assert_eq!(menu_rows(cx, &ws), ["Create note"]);
    click(cx, "graph-menu-item-0");
    assert!(fixture.root.join("gone.md").is_file(), "the note was written");
}

#[gpui::test]
fn the_box_scrolls_in_a_low_window(cx: &mut TestAppContext) {
    let fixture = vault();
    let (root, cx) = start(cx, &fixture, Launch { graph: true, ..opening(&fixture) });
    let ws = workspace(cx, &root);
    cx.simulate_resize(size(px(1260.), px(420.)));
    repaint(cx);
    click(cx, "graph-controls");
    repaint(cx);

    // The box stops short of the bottom of the window.
    let box_ = bounds(cx, "graph-controls-box");
    let height = f32::from(box_.size.height);
    assert!(height <= 420. - 92. - 32., "the box {height} is inside the graph, clear of the status box");

    // The last slider is out of sight until the box is scrolled to its end.
    wheel(cx, "graph-controls-content", 400.);
    let last = bounds(cx, "graph-link-distance-track");
    assert!(box_.contains(&last.center()), "the last row was scrolled into the box");
    press(cx, "graph-link-distance", 0.5);
    assert_eq!(forces(cx, &ws).distance, 2.0, "and it takes a press");
}

#[gpui::test]
fn a_slow_expression_filters_the_graph_to_its_end(cx: &mut TestAppContext) {
    let slow = format!("{}b\n", "a".repeat(1990));
    let names: Vec<String> = (0..60).map(|i| format!("n{i:02}.md")).collect();
    let mut notes: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), slow.as_str())).collect();
    notes.push(("z.md", "harbor"));
    let fixture = Fixture::new(&notes);
    let (ws, cx) = open(cx, &fixture);
    click(cx, "graph-search");
    cx.simulate_input(r"/((a+)\2?)+$|harbor/");
    advance(cx, 250);
    repaint(cx);
    assert_eq!(ids(cx, &ws), ["z.md"]);
}

#[gpui::test]
fn a_slow_expression_finds_every_note_of_a_group(cx: &mut TestAppContext) {
    let slow = format!("{}b\n", "a".repeat(1990));
    let names: Vec<String> = (0..60).map(|i| format!("n{i:02}.md")).collect();
    let mut notes: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), slow.as_str())).collect();
    notes.push(("z.md", "harbor"));
    let fixture = Fixture::new(&notes);
    let (ws, cx) = open(cx, &fixture);
    click(cx, "graph-new-group");
    click(cx, "graph-group-0-term");
    cx.simulate_input(r"/((a+)\2?)+$|harbor/");
    repaint(cx);
    assert_eq!(groups(cx, &ws).first().map(|group| group.ids.clone()), Some(vec!["z.md".to_owned()]));
}

// ------------------------------------------------- the switches of a local graph

/// `c` in the middle: `a` and `x` lead to it (`x` through `a`), it leads to `b` and on to `y`,
/// and `a` links to `b`, which is on no way from `c` and none to it.
fn directions_vault() -> Fixture {
    Fixture::new(&[("a.md", "[[c]] [[b]]"), ("b.md", "[[y]]"), ("c.md", "[[b]]"), ("x.md", "[[a]]"), ("y.md", "end")])
}

/// The graph of the note `c`, two links deep, with the box open and every switch off.
fn open_local<'a>(cx: &'a mut TestAppContext, fixture: &Fixture) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let launch = Launch { open: vec!["c.md".to_string()], graph: true, ..opening(fixture) };
    let (root, cx) = start(cx, fixture, launch);
    cx.simulate_resize(size(px(1260.), px(1400.)));
    repaint(cx);
    click(cx, "graph-controls");
    let selector = crate::ui_tests::selector("graph-incoming");
    assert!(cx.debug_bounds(selector).is_none(), "the switches belong to a graph of one note");
    click(cx, "graph-note");
    click(cx, "graph-depth-2");
    (workspace(cx, &root), cx)
}

/// The links of the graph as `a-c`, sorted.
fn links(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<String> {
    let mut links: Vec<String> = edges(cx, workspace)
        .into_iter()
        .map(|(a, b)| {
            let (a, b) = (a.trim_end_matches(".md").to_string(), b.trim_end_matches(".md").to_string());
            if a < b { format!("{a}-{b}") } else { format!("{b}-{a}") }
        })
        .collect();
    links.sort();
    links
}

/// Turns the three switches into the state wanted, from the state `have`.
fn switches(cx: &mut VisualTestContext, have: &mut [bool; 3], want: [bool; 3]) {
    for (index, key) in ["graph-incoming", "graph-outgoing", "graph-neighbours"].into_iter().enumerate() {
        if have.get(index) != want.get(index) {
            click(cx, key);
        }
    }
    *have = want;
    repaint(cx);
}

#[gpui::test]
fn each_switch_of_a_local_graph_alone_and_all_together(cx: &mut TestAppContext) {
    let fixture = directions_vault();
    let (ws, cx) = open_local(cx, &fixture);
    let mut have = [true; 3];
    assert_eq!(ids(cx, &ws), ["a.md", "b.md", "c.md", "x.md", "y.md"], "all on is the graph of before");
    assert_eq!(links(cx, &ws), ["a-b", "a-c", "a-x", "b-c", "b-y"]);

    for (want, nodes, wanted) in [
        ([true, false, false], vec!["a.md", "c.md", "x.md"], vec!["a-c", "a-x"]),
        ([false, true, false], vec!["b.md", "c.md", "y.md"], vec!["b-c", "b-y"]),
        ([false, false, true], vec!["c.md"], vec![]),
        ([true, true, false], vec!["a.md", "b.md", "c.md", "x.md", "y.md"], vec!["a-c", "a-x", "b-c", "b-y"]),
        ([true, false, true], vec!["a.md", "b.md", "c.md", "x.md"], vec!["a-b", "a-c", "a-x"]),
        ([false, true, true], vec!["a.md", "b.md", "c.md", "y.md"], vec!["a-b", "b-c", "b-y"]),
        ([false, false, false], vec!["c.md"], vec![]),
        ([true, true, true], vec!["a.md", "b.md", "c.md", "x.md", "y.md"], vec!["a-b", "a-c", "a-x", "b-c", "b-y"]),
    ] {
        switches(cx, &mut have, want);
        assert_eq!(ids(cx, &ws), nodes, "the notes with the switches {want:?}");
        assert_eq!(links(cx, &ws), wanted, "the links with the switches {want:?}");
    }
}

#[gpui::test]
fn the_switches_of_a_local_graph_are_kept_with_the_vault_and_restored(cx: &mut TestAppContext) {
    let fixture = directions_vault();
    let (ws, cx) = open_local(cx, &fixture);
    let mut have = [true; 3];
    switches(cx, &mut have, [true, false, true]);
    advance(cx, 1100);

    let json: serde_json::Value = serde_json::from_str(&disk(&fixture, ".olivin/graph.json")).expect("a JSON file");
    assert_eq!(json["filters"]["incoming"], true);
    assert_eq!(json["filters"]["outgoing"], false);
    assert_eq!(json["filters"]["neighbours"], true);
    let before = ids(cx, &ws);
    assert_eq!(before, ["a.md", "b.md", "c.md", "x.md"]);

    // A window opened again on the vault starts with them.
    let launch = Launch { open: vec!["c.md".to_string()], graph: true, ..opening(&fixture) };
    let (second, cx) = start(&mut cx.cx, &fixture, launch);
    cx.simulate_resize(size(px(1260.), px(1400.)));
    repaint(cx);
    click(cx, "graph-controls");
    click(cx, "graph-note");
    click(cx, "graph-depth-2");
    let again = workspace(cx, &second);
    assert_eq!(ids(cx, &again), before, "the switches were read from the file");

    // "Restore default settings" turns all three on again.
    click(cx, "graph-controls-restore");
    repaint(cx);
    assert_eq!(ids(cx, &again), ["a.md", "b.md", "c.md", "x.md", "y.md"]);
    advance(cx, 1100);
    let json: serde_json::Value = serde_json::from_str(&disk(&fixture, ".olivin/graph.json")).expect("a JSON file");
    assert_eq!(json["filters"]["incoming"], true);
    assert_eq!(json["filters"]["outgoing"], true);
    assert_eq!(json["filters"]["neighbours"], true);
}

#[gpui::test]
fn a_file_without_the_switches_has_them_all_on(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("a.md", "[[c]]"),
        ("c.md", "[[b]]"),
        ("b.md", ""),
        (".olivin/graph.json", r#"{"filters": {"tags": false, "outgoing": "no"}}"#),
    ]);
    let launch = Launch { open: vec!["c.md".to_string()], graph: true, ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    cx.simulate_resize(size(px(1260.), px(1400.)));
    repaint(cx);
    click(cx, "graph-controls");
    click(cx, "graph-note");
    assert_eq!(ids(cx, &workspace(cx, &root)), ["a.md", "b.md", "c.md"], "a value that is no flag is on");
}

#[gpui::test]
fn duplicate_graph_keeps_both_views_in_sync_and_closes_independently(cx: &mut TestAppContext) {
    let fixture = vault();
    let (ws, cx) = open(cx, &fixture);
    let first = graph_of(cx, &ws);
    crate::ui_tests::right_click(cx, "tab-0-label");
    let labels = ws.read_with(cx, |ws, _| ws.tab_menu_labels_for_test());
    let index = labels.iter().position(|label| *label == "Duplicate to the right").unwrap();
    click(cx, &format!("tab-menu-item-{index}"));
    repaint(cx);
    let second = graph_of(cx, &ws);
    assert_ne!(first, second);
    assert_eq!(ws.read_with(cx, |ws, _| ws.groups_for_test().1), [vec!["Graph"], vec!["Graph"]]);
    click(cx, "graph-arrows");
    repaint(cx);
    cx.read(|app| {
        assert!(first.read(app).display().arrows);
        assert!(second.read(app).display().arrows);
    });
    click(cx, "group-0-tab-0-label");
    repaint(cx);
    assert_eq!(graph_of(cx, &ws), first);
    cx.simulate_keystrokes("secondary-w");
    repaint(cx);
    assert_eq!(graph_of(cx, &ws), second);
    assert!(display(cx, &ws).arrows);
}
