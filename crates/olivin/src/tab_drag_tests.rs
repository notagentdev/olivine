//! Headless tests of a tab dragged out of its strip to another group: a real window with a simulated
//! pointer on a vault in a temporary folder.

use std::fs;

use gpui::{Bounds, Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px, size};

use crate::root::Launch;
use crate::ui_tests::{
    Fixture, active_path, advance, bounds, click, disk, opening, repaint, row_of, selector, start, tabs, text,
    workspace,
};
use crate::workspace::Workspace;

const READING: &str = r#"{"editor_mode": "reading"}"#;
const LAST: &str = ".olivin/workspace.json";

fn open<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    files: &[&str],
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let launch = Launch { open: files.iter().map(|name| format!("{name}.md")).collect(), ..opening(fixture) };
    let (root, cx) = start(cx, fixture, launch);
    cx.simulate_resize(size(px(1260.), px(800.)));
    repaint(cx);
    (workspace(cx, &root), cx)
}

fn groups(cx: &TestAppContext, ws: &Entity<Workspace>, focused: usize, expected: &[&[&str]]) {
    let (at, tabs) = ws.read_with(cx, |ws, _| ws.groups_for_test());
    assert_eq!(tabs, expected);
    assert_eq!(at, focused);
}

fn keys(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

fn command(cx: &mut VisualTestContext, title: &str) {
    keys(cx, "secondary-p");
    cx.simulate_input(title);
    repaint(cx);
    keys(cx, "enter");
}

/// A point at `(fx, fy)` of the rectangle, both 0 to 1.
fn at(area: Bounds<Pixels>, fx: f32, fy: f32) -> Point<Pixels> {
    point(area.origin.x + area.size.width * fx, area.origin.y + area.size.height * fy)
}

/// The press inside the tab called `from`, dragged to `to` and let go: a drag with a frame between
/// the steps, as a real pointer has.
fn drag_tab(cx: &mut VisualTestContext, from: &str, to: Point<Pixels>) {
    press(cx, from);
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::default());
    repaint(cx);
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    repaint(cx);
}

fn press(cx: &mut VisualTestContext, from: &str) {
    let start = bounds(cx, from).center();
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    repaint(cx);
}

/// Two groups beside each other, `[["b","c"], ["a"]]`, the note `a` shown on the right.
fn beside<'a>(cx: &'a mut TestAppContext, fixture: &Fixture) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let (ws, cx) = open(cx, fixture, &["a", "b", "c"]);
    click(cx, "tab-0-label");
    repaint(cx);
    command(cx, "Move tab to the group on the right");
    groups(cx, &ws, 1, &[&["b", "c"], &["a"]]);
    (ws, cx)
}

#[gpui::test]
fn a_tab_dropped_between_the_tabs_of_another_group_takes_that_place(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three"), ("d.md", "four")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b", "c"]);
    click(cx, "tab-1-label");
    repaint(cx);
    command(cx, "Move tab to the group on the right");
    groups(cx, &ws, 1, &[&["a", "c"], &["b"]]);
    click(cx, &row_of(cx, &ws, "d.md"));
    repaint(cx);
    groups(cx, &ws, 1, &[&["a", "c"], &["b", "d"]]);

    // Between `b` and `d` in the right group.
    let between = bounds(cx, "group-1-tab-1-label").center();
    drag_tab(cx, "group-0-tab-0-label", between);

    groups(cx, &ws, 1, &[&["c"], &["b", "a", "d"]]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"), "the dropped tab is active");
}

#[gpui::test]
fn a_tab_dropped_after_the_last_tab_of_another_group_goes_last(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three"), ("d.md", "four")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b", "c"]);
    click(cx, "tab-1-label");
    repaint(cx);
    command(cx, "Move tab to the group on the right");
    click(cx, &row_of(cx, &ws, "d.md"));
    repaint(cx);

    let strip = bounds(cx, "group-1-strip");
    let after = point(strip.origin.x + strip.size.width - px(4.), strip.origin.y + px(16.));
    drag_tab(cx, "group-0-tab-0-label", after);

    groups(cx, &ws, 1, &[&["c"], &["b", "d", "a"]]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"), "the dropped tab is active");
}

#[gpui::test]
fn the_zone_that_would_take_the_tab_is_marked_and_a_chip_follows_the_pointer(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (_ws, cx) = beside(cx, &fixture);
    let document = bounds(cx, "group-1-document");
    let middle = document.center();

    press(cx, "group-0-tab-0-label");
    cx.simulate_mouse_move(middle, Some(MouseButton::Left), Modifiers::default());
    repaint(cx);

    assert_eq!(bounds(cx, "tab-drag-zone"), document, "the middle zone is the whole document");
    let chip = bounds(cx, "tab-drag-chip");
    let beside = point(middle.x + px(12.), middle.y + px(12.));
    assert!(
        (f32::from(chip.origin.x) - f32::from(beside.x)).abs() <= 1.
            && (f32::from(chip.origin.y) - f32::from(beside.y)).abs() <= 1.,
        "the chip is right of and below the pointer: {:?} for {beside:?}",
        chip.origin
    );

    cx.simulate_mouse_up(middle, MouseButton::Left, Modifiers::default());
    repaint(cx);
}

#[gpui::test]
fn a_tab_dropped_on_the_middle_of_another_document_goes_last_there(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, cx) = beside(cx, &fixture);
    let document = bounds(cx, "group-1-document");

    drag_tab(cx, "group-0-tab-0-label", document.center());

    groups(cx, &ws, 1, &[&["c"], &["a", "b"]]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"), "the dropped tab is active");
}

#[gpui::test]
fn the_right_quarter_of_a_document_makes_a_column_beside_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, cx) = beside(cx, &fixture);
    let document = bounds(cx, "group-1-document");

    drag_tab(cx, "group-0-tab-0-label", at(document, 0.9, 0.5));

    groups(cx, &ws, 2, &[&["c"], &["a"], &["b"]]);
}

#[gpui::test]
fn the_left_quarter_of_a_document_makes_a_column_in_front_of_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, cx) = beside(cx, &fixture);
    let document = bounds(cx, "group-1-document");

    drag_tab(cx, "group-0-tab-0-label", at(document, 0.1, 0.5));

    groups(cx, &ws, 1, &[&["c"], &["b"], &["a"]]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));
}

#[gpui::test]
fn the_bottom_quarter_of_a_document_makes_a_half_height_group_below_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, cx) = beside(cx, &fixture);
    let document = bounds(cx, "group-1-document");

    drag_tab(cx, "group-0-tab-0-label", at(document, 0.5, 0.9));

    groups(cx, &ws, 2, &[&["c"], &["a"], &["b"]]);
    let whole = f32::from(bounds(cx, "group-0-pane").size.height);
    let upper = bounds(cx, "group-1-pane");
    let lower = bounds(cx, "group-2-pane");
    assert!(lower.origin.y > upper.origin.y, "the new group is below");
    let half = f32::from(upper.size.height);
    // Half the column, less the splitter that lies between the two groups.
    assert!((whole / 2. - half).abs() <= 6., "the new group takes half its column: {half} of {whole}");
}

#[gpui::test]
fn the_top_quarter_of_a_document_makes_a_group_above_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, cx) = beside(cx, &fixture);
    let document = bounds(cx, "group-1-document");

    drag_tab(cx, "group-0-tab-0-label", at(document, 0.5, 0.1));

    groups(cx, &ws, 1, &[&["c"], &["b"], &["a"]]);
    assert!(bounds(cx, "group-1-pane").origin.y < bounds(cx, "group-2-pane").origin.y);
}

#[gpui::test]
fn in_a_corner_the_nearer_edge_wins_across(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, cx) = beside(cx, &fixture);
    let document = bounds(cx, "group-1-document");

    // A fifth from the right, a little above the middle: the right edge is nearer.
    drag_tab(cx, "group-0-tab-0-label", at(document, 0.8, 0.45));

    groups(cx, &ws, 2, &[&["c"], &["a"], &["b"]]);
}

#[gpui::test]
fn in_a_corner_the_nearer_edge_wins_down(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, cx) = beside(cx, &fixture);
    let document = bounds(cx, "group-1-document");

    // An eighth from the top, a little right of the middle: the top edge is nearer.
    drag_tab(cx, "group-0-tab-0-label", at(document, 0.6, 0.12));

    groups(cx, &ws, 1, &[&["c"], &["b"], &["a"]]);
}

#[gpui::test]
fn the_only_tab_of_a_group_leaves_the_group_gone_and_no_empty_one(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    click(cx, "tab-0-label");
    repaint(cx);
    command(cx, "Move tab to the group on the right");
    groups(cx, &ws, 1, &[&["b"], &["a"]]);

    let strip = bounds(cx, "group-1-strip");
    drag_tab(cx, "group-0-tab-0-label", strip.center());

    groups(cx, &ws, 0, &[&["a", "b"]]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));
}

#[gpui::test]
fn a_tab_dropped_on_its_own_group_changes_nothing(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, cx) = beside(cx, &fixture);
    let document = bounds(cx, "group-1-document");

    // The only tab of its group, onto every zone of that group: nothing at all.
    for (fx, fy) in [(0.5, 0.5), (0.05, 0.5), (0.95, 0.5), (0.5, 0.05), (0.5, 0.95)] {
        drag_tab(cx, "group-1-tab-0-label", at(document, fx, fy));
        groups(cx, &ws, 1, &[&["b", "c"], &["a"]]);
    }

    // A tab of a group with more than one, onto the middle of its own document: nothing either.
    let middle = bounds(cx, "group-0-document").center();
    drag_tab(cx, "group-0-tab-0-label", middle);
    groups(cx, &ws, 0, &[&["b", "c"], &["a"]]);
}

#[gpui::test]
fn a_moved_tab_keeps_its_text_its_caret_and_its_undo(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "first"), ("b.md", "two")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    click(cx, "tab-0-label");
    repaint(cx);
    command(cx, "Move tab to the group on the right");
    groups(cx, &ws, 1, &[&["b"], &["a"]]);
    cx.simulate_input("!");
    repaint(cx);
    let note = cx.read(|app| ws.read(app).note_for_test().cloned()).expect("a note tab");
    note.update(cx, |note, cx| note.move_to(0, cx));

    let into = bounds(cx, "group-0-tab-0-label").center();
    drag_tab(cx, "group-1-tab-0-label", into);

    groups(cx, &ws, 0, &[&["a", "b"]]);
    assert_eq!(text(cx, &ws).as_deref(), Some("!first"), "the note comes along");
    assert_eq!(tabs(cx, &ws), [("a".to_string(), true), ("b".to_string(), false)], "still unsaved");
    assert_eq!(disk(&fixture, "a.md"), "first", "nothing is written");
    cx.simulate_input("A");
    repaint(cx);
    assert_eq!(text(cx, &ws).as_deref(), Some("A!first"), "typing goes on at the caret");
    keys(cx, "secondary-z");
    assert_eq!(text(cx, &ws).as_deref(), Some("!first"), "undo takes back the last change");
    keys(cx, "secondary-z");
    assert_eq!(text(cx, &ws).as_deref(), Some("first"), "and the one before the drag");
}

#[gpui::test]
fn released_over_the_sidebar_nothing_moves(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, cx) = beside(cx, &fixture);
    let sidebar = bounds(cx, "row-0").center();

    drag_tab(cx, "group-1-tab-0-label", sidebar);

    groups(cx, &ws, 1, &[&["b", "c"], &["a"]]);
    assert_eq!(tabs(cx, &ws).len(), 3, "no tab was dropped to open");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
}

#[gpui::test]
fn escape_gives_the_drag_up(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, cx) = beside(cx, &fixture);
    let strip = bounds(cx, "group-0-strip").center();

    press(cx, "group-1-tab-0-label");
    cx.simulate_mouse_move(strip, Some(MouseButton::Left), Modifiers::default());
    repaint(cx);
    keys(cx, "escape");
    cx.simulate_mouse_up(strip, MouseButton::Left, Modifiers::default());
    repaint(cx);

    groups(cx, &ws, 1, &[&["b", "c"], &["a"]]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
}

#[gpui::test]
fn no_page_preview_opens_over_a_link_while_a_tab_is_dragged(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("a.md", "[[b|a link long enough to be found by a scan of the pointer]] and more words after it"),
        ("b.md", "the target"),
    ]);
    let settings = fixture.dir.path().join("settings.json");
    fs::write(&settings, READING).expect("the settings file");
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    ws.update(cx, |ws, cx| ws.set_settings_file(settings, cx));
    repaint(cx);
    click(cx, "tab-0-label");
    repaint(cx);
    let document = bounds(cx, "document");

    let link = link_point(cx, &ws, document);
    // Off the link first, so the drag is the only thing that could open a preview.
    cx.simulate_mouse_move(at(document, 0.5, 0.95), None, Modifiers::default());
    advance(cx, 400);
    assert_eq!(ws.read_with(cx, |ws, app| ws.preview_for_test(app)), None, "the pointer left the link");

    press(cx, "tab-1-label");
    cx.simulate_mouse_move(link, Some(MouseButton::Left), Modifiers::default());
    repaint(cx);
    advance(cx, 400);
    assert_eq!(ws.read_with(cx, |ws, app| ws.preview_for_test(app)), None, "a document answers no pointer");
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(link, MouseButton::Left, Modifiers::default());
    repaint(cx);

    // Nothing is dragged any more: the same point is a link again.
    cx.simulate_mouse_move(at(document, 0.5, 0.95), None, Modifiers::default());
    advance(cx, 400);
    cx.simulate_mouse_move(link, None, Modifiers::default());
    advance(cx, 400);
    assert!(ws.read_with(cx, |ws, app| ws.preview_for_test(app)).is_some(), "the link is still a link");
}

/// A point on the first link of a document: along its first line until a preview opens.
fn link_point(cx: &mut VisualTestContext, ws: &Entity<Workspace>, document: Bounds<Pixels>) -> Point<Pixels> {
    for row in 0..26 {
        for column in 0..44 {
            let at = point(
                document.origin.x + px(16. * f32::from(column as u16)),
                document.origin.y + px(12. * f32::from(row as u16)),
            );
            cx.simulate_mouse_move(at, None, Modifiers::default());
            advance(cx, 400);
            if ws.read_with(cx, |ws, app| ws.preview_for_test(app)).is_some() {
                return at;
            }
        }
    }
    panic!("no link on the first line of the document");
}

#[gpui::test]
fn a_graph_tab_drags_to_another_group_as_a_note_does(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, cx) = beside(cx, &fixture);
    keys(cx, "secondary-g");
    groups(cx, &ws, 1, &[&["b", "c"], &["a", "Graph"]]);

    let other = at(bounds(cx, "group-0-document"), 0.5, 0.5);
    drag_tab(cx, "group-1-tab-1-label", other);

    groups(cx, &ws, 0, &[&["b", "c", "Graph"], &["a"]]);
}

#[gpui::test]
fn a_drag_to_the_bottom_quarter_comes_back_from_the_layout_file(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, cx) = beside(cx, &fixture);
    let below = at(bounds(cx, "group-1-document"), 0.5, 0.9);
    drag_tab(cx, "group-0-tab-0-label", below);
    groups(cx, &ws, 2, &[&["c"], &["a"], &["b"]]);

    advance(cx, 999);
    advance(cx, 1);

    let kept: serde_json::Value =
        serde_json::from_str(&disk(&fixture, LAST)).expect("the layout file holds what the window shows");
    let current = ws.read_with(cx, |ws, _| ws.layout_for_test());
    assert_eq!(kept, current);
    let saved = kept["groups"].as_array().expect("groups in the layout file");
    assert_eq!(saved.len(), 3);
    assert_eq!(saved[1]["tabs"], serde_json::json!(["a.md"]));
    assert_eq!(saved[1]["column"], 1, "the note stayed in its column");
    assert_eq!(saved[2]["tabs"], serde_json::json!(["b.md"]));
    assert_eq!(saved[2]["column"], 1, "the new group is in the same column");
    assert_eq!(saved[2]["height"], serde_json::json!(0.5), "half of it");

    let (ws, cx) = open(cx, &fixture, &[]);
    assert_eq!(ws.read_with(cx, |ws, _| ws.layout_for_test()), kept, "the same groups come back");
}

#[gpui::test]
fn a_frame_without_a_drag_does_no_work_of_the_drag(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, cx) = beside(cx, &fixture);
    let work = |cx: &TestAppContext| ws.read_with(cx, |ws, _| ws.drag_work_for_test());
    assert_eq!(work(cx), 0, "no drag yet");
    for _ in 0..20 {
        cx.update(|window, _| window.refresh());
        repaint(cx);
    }
    assert_eq!(work(cx), 0, "quiet frames aim no drag");

    let below = at(bounds(cx, "group-1-document"), 0.5, 0.9);
    drag_tab(cx, "group-0-tab-0-label", below);
    let aimed = work(cx);
    assert!(aimed > 0, "the drag aims where the tab would go");
    for _ in 0..20 {
        cx.update(|window, _| window.refresh());
        repaint(cx);
    }
    assert_eq!(work(cx), aimed, "and a frame after it aims nothing");
}

#[gpui::test]
fn a_tab_dropped_on_the_strip_of_a_group_below_takes_its_place(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b", "c"]);
    command(cx, "Move tab to the group below");
    groups(cx, &ws, 1, &[&["a", "b"], &["c"]]);

    let strip = bounds(cx, "group-1-strip");
    let before_the_first = point(strip.origin.x + px(4.), strip.origin.y + strip.size.height / 2.);
    drag_tab(cx, "group-0-tab-0-label", before_the_first);

    groups(cx, &ws, 1, &[&["b"], &["a", "c"]]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"), "the dropped tab is active");
}

/// One note in two groups, `[["a", "b"], ["a"]]`, the second view on the right.
fn second_view<'a>(cx: &'a mut TestAppContext, fixture: &Fixture) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let (ws, cx) = open(cx, fixture, &["a", "b"]);
    click(cx, "tab-0-label");
    repaint(cx);
    command(cx, "Split right");
    groups(cx, &ws, 1, &[&["a", "b"], &["a"]]);
    (ws, cx)
}

#[gpui::test]
fn a_second_view_dropped_on_the_middle_of_its_other_group_is_closed(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "first"), ("b.md", "two")]);
    let (ws, cx) = open(cx, &fixture, &["a"]);
    command(cx, "Split right");
    groups(cx, &ws, 1, &[&["a"], &["a"]]);
    cx.simulate_input("!");
    repaint(cx);
    assert_eq!(disk(&fixture, "a.md"), "first", "the change is not saved yet");

    let middle = bounds(cx, "group-1-document").center();
    drag_tab(cx, "group-0-tab-0-label", middle);

    groups(cx, &ws, 0, &[&["a"]]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"), "the tab of the note that was there takes it");
    assert_eq!(text(cx, &ws).as_deref(), Some("!first"), "the note keeps the change");
    assert_eq!(tabs(cx, &ws), [("a".to_string(), true)], "one tab left, still unsaved");
    assert_eq!(disk(&fixture, "a.md"), "first", "and nothing written");
}

#[gpui::test]
fn a_second_view_dropped_on_the_strip_of_its_other_group_is_closed(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "first")]);
    let (ws, cx) = open(cx, &fixture, &["a"]);
    command(cx, "Split right");
    groups(cx, &ws, 1, &[&["a"], &["a"]]);
    cx.simulate_input("!");
    repaint(cx);

    let strip = bounds(cx, "group-1-strip").center();
    drag_tab(cx, "group-0-tab-0-label", strip);

    groups(cx, &ws, 0, &[&["a"]]);
    assert_eq!(text(cx, &ws).as_deref(), Some("!first"), "the note keeps the change");
    assert_eq!(tabs(cx, &ws), [("a".to_string(), true)], "one tab left, still unsaved");
}

#[gpui::test]
fn a_second_view_dropped_on_an_edge_of_its_other_group_makes_a_group_beside_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "first"), ("b.md", "two")]);
    let (ws, cx) = second_view(cx, &fixture);

    let right = at(bounds(cx, "group-1-document"), 0.9, 0.5);
    drag_tab(cx, "group-0-tab-0-label", right);

    groups(cx, &ws, 2, &[&["b"], &["a"], &["a"]]);
    assert_eq!(tabs(cx, &ws).iter().filter(|(name, _)| name == "a").count(), 2, "two tabs of the note");
}

#[gpui::test]
fn a_second_view_dragged_onto_an_edge_of_its_own_group_changes_nothing(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "first"), ("b.md", "two")]);
    let (ws, cx) = second_view(cx, &fixture);
    let document = bounds(cx, "group-1-document");

    // Its group holds that one tab only, so no zone takes it, the middle least of all.
    for (fx, fy) in [(0.5, 0.5), (0.05, 0.5), (0.95, 0.5), (0.5, 0.05), (0.5, 0.95)] {
        drag_tab(cx, "group-1-tab-0-label", at(document, fx, fy));
        groups(cx, &ws, 1, &[&["a", "b"], &["a"]]);
    }
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
}

#[gpui::test]
fn tree_file_drop_on_a_strip_reuses_the_chosen_group(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "A"), ("b.md", "B"), ("c.md", "C")]);
    let (ws, cx) = beside(cx, &fixture);
    let from = row_of(cx, &ws, "b.md");
    let to = bounds(cx, "group-1-tab-0-label").center();
    drag_tab(cx, &from, to);
    groups(cx, &ws, 1, &[&["b", "c"], &["a", "b"]]);
    assert_eq!(text(cx, &ws).as_deref(), Some("B"));
    assert_eq!(disk(&fixture, "b.md"), "B");
}

#[gpui::test]
fn tree_file_drop_in_a_note_inserts_one_undoable_reference(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "Original"), ("b.md", "B")]);
    let (ws, cx) = open(cx, &fixture, &["a"]);
    let from = row_of(cx, &ws, "b.md");
    let to = bounds(cx, "document").center();
    drag_tab(cx, &from, to);
    assert_eq!(text(cx, &ws).as_deref(), Some("Original[[b]]"));
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
    keys(cx, "secondary-z");
    assert_eq!(text(cx, &ws).as_deref(), Some("Original"));
    assert_eq!(disk(&fixture, "b.md"), "B");
}

#[gpui::test]
fn tree_file_drop_targets_the_unfocused_stacked_document_without_touching_a_dirty_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "A"), ("b.md", "B"), ("c.md", "C"), ("d.md", "D")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b", "c"]);
    click(cx, "tab-0-label");
    repaint(cx);
    command(cx, "Move tab to the group below");
    groups(cx, &ws, 1, &[&["b", "c"], &["a"]]);
    click(cx, "group-0-tab-1-label");
    click(cx, "group-1-tab-0-label");
    repaint(cx);
    let source = cx.read(|app| ws.read(app).note_for_test().cloned()).expect("source note");
    source.update(cx, |note, cx| note.move_to(1, cx));
    cx.simulate_input("!");
    repaint(cx);
    assert_eq!(text(cx, &ws).as_deref(), Some("A!"));

    let from = row_of(cx, &ws, "d.md");
    let sidebar = bounds(cx, &row_of(cx, &ws, "b.md")).center();
    drag_tab(cx, &from, sidebar);
    assert_eq!(text(cx, &ws).as_deref(), Some("A!"), "cancelled drag preserves the dirty source");
    groups(cx, &ws, 1, &[&["b", "c"], &["a"]]);

    let target = bounds(cx, "group-0-document").center();
    drag_tab(cx, &from, target);
    groups(cx, &ws, 0, &[&["b", "c"], &["a"]]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("c.md"));
    assert_eq!(text(cx, &ws).as_deref(), Some("C[[d]]"));
    keys(cx, "secondary-z");
    assert_eq!(text(cx, &ws).as_deref(), Some("C"));
    click(cx, "group-1-tab-0-label");
    repaint(cx);
    assert_eq!(text(cx, &ws).as_deref(), Some("A!"));
    assert_eq!(disk(&fixture, "a.md"), "A");
    assert_eq!(disk(&fixture, "d.md"), "D");
}

#[gpui::test]
fn tree_file_drop_on_a_canvas_adds_a_card_without_moving_the_file(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", r#"{"nodes":[],"edges":[]}"#), ("b.md", "B")]);
    let launch = Launch { open: vec!["board.canvas".to_owned()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    repaint(cx);
    let from = row_of(cx, &ws, "b.md");
    let to = bounds(cx, "document").center();
    drag_tab(cx, &from, to);
    let board = ws.read_with(cx, |ws, _| ws.whiteboard_for_test().unwrap().clone());
    board.read_with(cx, |board, _| {
        let nodes = &board.doc().nodes;
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes.first().and_then(|card| card.file.as_deref()), Some("b.md"));
    });
    keys(cx, "secondary-z");
    assert!(board.read_with(cx, |board, _| board.doc().nodes.is_empty()));
    assert_eq!(disk(&fixture, "b.md"), "B");
}

#[gpui::test]
fn a_group_dropped_on_the_right_of_another_takes_its_place(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, cx) = beside(cx, &fixture);
    click(cx, "group-0-tab-0-label");
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));
    let pane = bounds(cx, "group-1-pane");

    drag_tab(cx, "group-0-handle", at(pane, 0.9, 0.5));

    groups(cx, &ws, 1, &[&["a"], &["b", "c"]]);
    let first = bounds(cx, "group-0-pane");
    let second = bounds(cx, "group-1-pane");
    assert!(first.right() <= second.origin.x, "the two groups stand in columns of their own");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));
}

#[gpui::test]
fn a_group_dropped_on_the_bottom_of_another_joins_its_column(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, cx) = beside(cx, &fixture);
    let pane = bounds(cx, "group-1-pane");

    drag_tab(cx, "group-0-handle", at(pane, 0.5, 0.9));

    groups(cx, &ws, 1, &[&["a"], &["b", "c"]]);
    let upper = bounds(cx, "group-0-pane");
    let lower = bounds(cx, "group-1-pane");
    assert!(upper.origin.y < lower.origin.y, "one stands above the other");
    assert!((f32::from(upper.origin.x) - f32::from(lower.origin.x)).abs() <= 1., "and both start at the same edge");
}

#[gpui::test]
fn a_group_drag_marks_where_it_would_land_and_escape_gives_it_up(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, cx) = beside(cx, &fixture);
    let pane = bounds(cx, "group-1-pane");
    let right = at(pane, 0.9, 0.5);

    press(cx, "group-0-handle");
    cx.simulate_mouse_move(right, Some(MouseButton::Left), Modifiers::default());
    repaint(cx);

    let mark = bounds(cx, "group-drag-zone");
    let right_edge = pane.origin.x + pane.size.width;
    assert!(
        (f32::from(mark.origin.x + mark.size.width) - f32::from(right_edge)).abs() <= 1.,
        "the mark is the right quarter of the group it would join"
    );
    assert!((f32::from(mark.size.width) - f32::from(pane.size.width) * 0.25).abs() <= 1., "a quarter of its width");
    assert!(cx.debug_bounds(selector("group-drag-chip")).is_some(), "a chip follows the pointer");
    assert!(cx.debug_bounds(selector("tab-drag-chip")).is_none(), "a whole group is not a tab");

    keys(cx, "escape");
    cx.simulate_mouse_up(right, MouseButton::Left, Modifiers::default());
    repaint(cx);

    groups(cx, &ws, 0, &[&["b", "c"], &["a"]]);
    assert!(!ws.update(cx, |ws, cx| ws.drag_layer_for_test(cx)), "no mark once the drag is given up");
}

#[gpui::test]
fn a_group_dropped_on_the_middle_of_another_one_stays_where_it_is(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, cx) = beside(cx, &fixture);
    let pane = bounds(cx, "group-1-pane");

    drag_tab(cx, "group-0-handle", pane.center());

    groups(cx, &ws, 0, &[&["b", "c"], &["a"]]);
    assert_eq!(tabs(cx, &ws).len(), 3, "no tab was dropped to open");
}

#[gpui::test]
fn a_group_dragged_beside_another_comes_back_from_the_layout_file(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, cx) = beside(cx, &fixture);
    let pane = bounds(cx, "group-1-pane");
    drag_tab(cx, "group-0-handle", at(pane, 0.9, 0.5));
    groups(cx, &ws, 1, &[&["a"], &["b", "c"]]);

    advance(cx, 999);
    advance(cx, 1);

    let kept: serde_json::Value =
        serde_json::from_str(&disk(&fixture, LAST)).expect("the layout file holds what the window shows");
    let current = ws.read_with(cx, |ws, _| ws.layout_for_test());
    assert_eq!(kept, current);
    let saved = kept["groups"].as_array().expect("groups in the layout file");
    assert_eq!(saved[0]["tabs"], serde_json::json!(["a.md"]), "the moved group comes first");
    assert_eq!(saved[0]["column"], 0);
    assert_eq!(saved[1]["tabs"], serde_json::json!(["b.md", "c.md"]));
    assert_eq!(saved[1]["column"], 1);

    let (ws, cx) = open(cx, &fixture, &[]);
    assert_eq!(ws.read_with(cx, |ws, _| ws.layout_for_test()), kept, "the same groups come back");
}
