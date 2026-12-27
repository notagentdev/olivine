//! Headless tests on the board of this wave: selecting with a box and with the
//! keys, the camera on the middle button and on space, the copy an alt press
//! makes, one-axis moves, the eight handles, snapping to the grid and to other
//! cards, a read-only board, and every arrange.
//!
//! The pure arrange rules are checked without a window; everything the pointer
//! does is checked on a real one, through the events a user would send.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Entity, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton, Pixels, Point, TestAppContext,
    VisualTestContext, point, px,
};
use olivin_canvas::MIN_NODE_SIZE;

use crate::select::Handle;
use crate::{arrange, interact};

use super::ui_tests::*;
use super::*;

/// A rectangle in world units, from where it starts and how big it is.
fn r(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Vec2::new(x, y), Vec2::new(width, height))
}

#[test]
fn proportional_top_resize_centres_width_and_keeps_bottom_fixed() {
    let start = r(0., 0., 200., 100.);
    assert_eq!(select::resize(start, Handle::Top, Vec2::new(0., -50.), true), r(-50., -50., 300., 150.));
    assert_eq!(select::resize(start, Handle::TopLeft, Vec2::new(-100., 0.), true), r(-100., -50., 300., 150.));
    let tiny = select::resize(start, Handle::TopLeft, Vec2::new(300., 300.), false);
    assert_eq!(tiny.max, start.max);
    assert_eq!(tiny.size(), Vec2::new(MIN_NODE_SIZE, MIN_NODE_SIZE));
}

#[test]
fn only_visible_cards_attract_the_top_resize_handle() {
    let snap = snap::Snap {
        targets: &[r(500., 11., 50., 50.), r(100., 10., 50., 50.)],
        view: r(0., 0., 300., 300.),
        zoom: 1.,
        grid: false,
        objects: true,
    };
    let (rect, guides) = snap.sizing(r(0., 11., 70., 70.), Handle::Top);
    assert_eq!(rect, r(0., 10., 70., 71.));
    assert_eq!(guides.len(), 1);
}

#[test]
fn shift_toggles_only_the_pressed_card() {
    let mut ids = vec!["one".to_owned()];
    assert!(select::card_press(&mut ids, "two", true));
    assert_eq!(ids, ["one", "two"]);
    assert!(select::card_press(&mut ids, "one", true));
    assert_eq!(ids, ["two"]);
}

#[gpui::test]
fn hovering_a_handle_shows_its_resize_axis(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    click(&view, cx, at(camera(), Vec2::new(50., 50.)));
    for (x, y, cursor) in [
        (0., 0., CursorStyle::ResizeUpLeftDownRight),
        (100., 0., CursorStyle::ResizeUpRightDownLeft),
        (0., 25., CursorStyle::ResizeLeftRight),
        (25., 0., CursorStyle::ResizeUpDown),
        (25., 25., CursorStyle::Arrow),
    ] {
        cx.simulate_mouse_move(at(camera(), Vec2::new(x, y)), None, Modifiers::none());
        assert_eq!(view.read_with(cx, |v, _| v.cursor), cursor);
    }
}

/// Nothing snaps, and nothing is locked.
fn plain() -> BoardSettings {
    BoardSettings { snap_to_grid: false, snap_to_objects: false, read_only: false }
}

fn set(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext, settings: BoardSettings) {
    view.update(cx, |view, cx| view.set_settings(settings, cx));
}

/// The key that turns a drag into a drag of the board.
fn space() -> Keystroke {
    Keystroke { modifiers: Modifiers::none(), key: "space".to_owned(), key_char: Some(" ".to_owned()) }
}

fn hold_space(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext) {
    cx.simulate_event(KeyDownEvent { keystroke: space(), is_held: true });
    paint(view, cx);
}

fn release_space(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext) {
    cx.simulate_event(KeyUpEvent { keystroke: space() });
    paint(view, cx);
}

/// Presses at `from`, moves to `to` holding `held`, and releases there.
fn drag_held(
    view: &Entity<WhiteboardView>,
    cx: &mut VisualTestContext,
    from: Point<Pixels>,
    to: Point<Pixels>,
    held: Modifiers,
) {
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(to, Some(MouseButton::Left), held);
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    paint(view, cx);
}

/// The same, with alt down from the press: the drag moves copies.
fn alt_drag(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::alt());
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::alt());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    paint(view, cx);
}

fn box_of(view: &Entity<WhiteboardView>, cx: &TestAppContext) -> Option<Rect> {
    view.read_with(cx, |view, _| view.drag.as_ref().and_then(interact::Drag::box_))
}

fn guides_of(view: &Entity<WhiteboardView>, cx: &TestAppContext) -> usize {
    view.read_with(cx, |view, _| view.drag.as_ref().map_or(0, |drag| drag.guides().len()))
}

#[gpui::test]
fn a_box_selects_the_cards_it_touches(cx: &mut TestAppContext) {
    let (doc, one, two) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let events = events(&view, cx);
    let steps_before = steps(&view, cx);

    // From empty board to the left edge of the first card: a touch counts.
    let from = at(camera(), Vec2::new(-50.0, -50.0));
    let to = at(camera(), Vec2::new(0.0, 50.0));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
    paint(&view, cx);
    assert_eq!(
        box_of(&view, cx),
        Some(Rect::new(Vec2::new(-50.0, -50.0), Vec2::new(0.0, 50.0))),
        "the box follows the pointer"
    );
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    paint(&view, cx);
    assert_eq!(selected(&view, cx), vec![one.clone()], "the card the box touched is selected");
    assert_eq!(box_of(&view, cx), None, "the box is gone with the release");

    // Shift adds what a second box touches, and keeps the first card.
    let from = at(camera(), Vec2::new(150.0, -50.0));
    let to = at(camera(), Vec2::new(350.0, 150.0));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::shift());
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::shift());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::shift());
    paint(&view, cx);
    assert_eq!(selected(&view, cx), vec![one, two], "shift keeps the selection and adds to it");

    // A click on the board clears it.
    click(&view, cx, at(camera(), Vec2::new(450.0, 300.0)));
    assert!(selected(&view, cx).is_empty(), "a click on nothing selects nothing");
    assert!(events.borrow().is_empty(), "selecting changes no document");
    assert_eq!(steps(&view, cx), steps_before, "nor does it take an undo step");
}

#[gpui::test]
fn reverse_shift_marquee_keeps_each_card_once_for_shift_click(cx: &mut TestAppContext) {
    let (view, cx) = open(pair(), cx);
    place(&view, cx, camera());
    let a = at(camera(), Vec2::new(50., 50.));
    click(&view, cx, a);
    let from = at(camera(), Vec2::new(420., 140.));
    let to = at(camera(), Vec2::new(-20., -20.));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::shift());
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::shift());
    paint(&view, cx);
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::shift());
    paint(&view, cx);
    assert_eq!(selected(&view, cx), ["a", "b"]);
    shift_click(&view, cx, a);
    assert_eq!(selected(&view, cx), ["b"]);
    drag(&view, cx, from, at(camera(), Vec2::new(401., -20.)));
    assert!(selected(&view, cx).is_empty(), "the box misses b by one unit");
}

#[gpui::test]
fn space_turns_a_card_drag_into_a_board_drag(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let events = events(&view, cx);
    // The focus, and the board under the press that follows.
    click(&view, cx, at(camera(), Vec2::new(450.0, 300.0)));
    hold_space(&view, cx);

    let before = camera_of(&view, cx);
    let from = at(camera(), Vec2::new(50.0, 50.0));
    let to = at(camera(), Vec2::new(120.0, 90.0));
    drag(&view, cx, from, to);
    release_space(&view, cx);

    let after = camera_of(&view, cx);
    assert_eq!(rect_of(&view, cx, &one).min, Vec2::ZERO, "the card under the pointer did not move");
    assert!(
        close(after.view_to_world(to_vec2(to), viewport()), Vec2::new(50.0, 50.0)),
        "the world point under the pointer stays put"
    );
    assert_ne!(after.center, before.center, "the camera moved instead");
    assert!(events.borrow().is_empty(), "moving the camera changes no document");
    assert_eq!(steps(&view, cx), (false, false));
}

#[gpui::test]
fn the_wheel_zooms_while_space_is_held(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    click(&view, cx, at(camera(), Vec2::new(450.0, 300.0)));

    let at = at(camera(), Vec2::new(400.0, 200.0));
    let world = camera_of(&view, cx).view_to_world(to_vec2(at), viewport());
    hold_space(&view, cx);
    let before = camera_of(&view, cx);
    scroll(&view, cx, at, 100.0, Modifiers::none());
    let zoomed = camera_of(&view, cx);
    assert!(zoomed.zoom > before.zoom, "space and the wheel zoom instead of panning");
    assert!(close(zoomed.view_to_world(to_vec2(at), viewport()), world), "the world point under the pointer stays put");
    release_space(&view, cx);

    // With the key up, the same wheel moves the board again.
    let before = camera_of(&view, cx);
    scroll(&view, cx, at, 100.0, Modifiers::none());
    let panned = camera_of(&view, cx);
    assert_eq!(panned.zoom, before.zoom, "a plain scroll does not zoom");
    assert_eq!(panned.center, before.center + Vec2::new(0.0, 100.0 / before.zoom), "it moves the board");
}

#[gpui::test]
fn alt_dragging_a_card_copies_it(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc.clone(), cx);
    place(&view, cx, camera());
    set(&view, cx, plain());
    let events = events(&view, cx);

    alt_drag(&view, cx, at(camera(), Vec2::new(50.0, 50.0)), at(camera(), Vec2::new(80.0, 70.0)));

    let after = board_of(&view, cx);
    assert_eq!(after.nodes.len(), 3, "the card and its copy, beside the other card");
    assert_eq!(rect_of(&view, cx, &one), r(0.0, 0.0, 100.0, 100.0), "the original stays where it was");
    let copied = selected(&view, cx);
    assert_eq!(copied.len(), 1, "the copy is what is selected now");
    assert_ne!(copied.first(), Some(&one), "and it is a node of its own");
    let copy = copied.first().cloned().unwrap_or_default();
    assert_eq!(rect_of(&view, cx, &copy), r(30.0, 20.0, 100.0, 100.0), "the copy is what the pointer moved");
    assert_eq!(events.borrow().clone(), vec!["changed".to_owned()]);

    keys(&view, cx, "secondary-z");
    assert_eq!(board_of(&view, cx), doc, "the copy belongs to the undo step of its drag");
}

#[gpui::test]
fn alt_dragging_copies_the_edges_between_the_copied_cards(cx: &mut TestAppContext) {
    let (mut doc, one, two) = board();
    doc.add_edge(&one, &two);
    let (view, cx) = open(doc.clone(), cx);
    place(&view, cx, camera());
    set(&view, cx, plain());

    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    shift_click(&view, cx, at(camera(), Vec2::new(250.0, 50.0)));
    assert_eq!(selected(&view, cx), vec![one.clone(), two.clone()]);
    alt_drag(&view, cx, at(camera(), Vec2::new(50.0, 50.0)), at(camera(), Vec2::new(50.0, 150.0)));

    let after = board_of(&view, cx);
    assert_eq!(after.nodes.len(), 4, "two cards and two copies");
    assert_eq!(after.edges.len(), 2, "the edge between the copies was copied with them");
    let copied = selected(&view, cx);
    assert_eq!(copied.len(), 2, "both copies are selected");
    let kept = [one.clone(), two.clone()];
    for id in &copied {
        assert!(!kept.contains(id), "a copy has an id of its own");
        assert_eq!(rect_of(&view, cx, id).min.y, 100.0, "the copies moved, the originals did not");
    }
    for (index, id) in copied.iter().enumerate() {
        assert_eq!(rect_of(&view, cx, id).min.x, 200.0 * index as f32, "the copies keep their places");
    }
    for edge in &after.edges {
        let from = copied.contains(&edge.from_node);
        let to = copied.contains(&edge.to_node);
        assert_eq!(from, to, "no edge joins an original to a copy");
    }

    keys(&view, cx, "secondary-z");
    let undone = board_of(&view, cx);
    assert_eq!(undone.nodes.len(), 2, "the copies are gone");
    assert_eq!(undone.edges.len(), 1, "and so is the edge between them");
    assert_eq!(selected(&view, cx).len(), 0, "and nothing is left selected");
}

#[gpui::test]
fn shift_holds_a_move_to_one_axis(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    set(&view, cx, plain());

    // Further right than down: the card goes right only.
    drag_held(&view, cx, at(camera(), Vec2::new(50.0, 50.0)), at(camera(), Vec2::new(80.0, 54.0)), Modifiers::shift());
    assert_eq!(rect_of(&view, cx, &one).min, Vec2::new(30.0, 0.0));

    // Then further down than right: it goes down only, from where it stands.
    drag_held(&view, cx, at(camera(), Vec2::new(80.0, 54.0)), at(camera(), Vec2::new(83.0, 94.0)), Modifiers::shift());
    assert_eq!(rect_of(&view, cx, &one).min, Vec2::new(30.0, 40.0));
}

/// A board with one 100 by 100 card at the origin.
fn one_card() -> CanvasDoc {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(card("one", r(0.0, 0.0, 100.0, 100.0), "one"));
    doc
}

#[gpui::test]
fn every_handle_sizes_from_its_own_corner_or_edge(cx: &mut TestAppContext) {
    let doc = one_card();
    let (view, cx) = open(doc.clone(), cx);
    place(&view, cx, camera());
    set(&view, cx, plain());

    let cases = [
        (Handle::TopLeft, (0.0, 0.0), r(20.0, 10.0, 80.0, 90.0)),
        (Handle::Top, (20.0, 0.0), r(0.0, 10.0, 100.0, 90.0)),
        (Handle::TopRight, (100.0, 0.0), r(0.0, 10.0, 120.0, 90.0)),
        (Handle::Right, (100.0, 20.0), r(0.0, 0.0, 120.0, 100.0)),
        (Handle::BottomRight, (100.0, 100.0), r(0.0, 0.0, 120.0, 110.0)),
        (Handle::Bottom, (20.0, 100.0), r(0.0, 0.0, 100.0, 110.0)),
        (Handle::BottomLeft, (0.0, 100.0), r(20.0, 0.0, 80.0, 110.0)),
        (Handle::Left, (0.0, 20.0), r(20.0, 0.0, 80.0, 100.0)),
    ];
    for (handle, (x, y), want) in cases {
        view.update(cx, |view, cx| view.set_doc(doc.clone(), cx));
        place(&view, cx, camera());
        click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
        drag(&view, cx, at(camera(), Vec2::new(x, y)), at(camera(), Vec2::new(x + 20.0, y + 10.0)));
        assert_eq!(rect_of(&view, cx, "one"), want, "the {handle:?} handle moves its own edges only");
    }
}

#[gpui::test]
fn a_handle_stops_at_the_smallest_size_and_shift_keeps_the_ratio(cx: &mut TestAppContext) {
    let doc = one_card();
    let (view, cx) = open(doc.clone(), cx);
    place(&view, cx, camera());
    set(&view, cx, plain());
    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));

    // Past the opposite corner, the card stops at the smallest size it may have.
    drag(&view, cx, at(camera(), Vec2::new(100.0, 100.0)), at(camera(), Vec2::new(-100.0, -100.0)));
    let smallest = rect_of(&view, cx, "one");
    assert_eq!(smallest.min, Vec2::ZERO, "the opposite corner stays where it was");
    assert_eq!(smallest.size(), Vec2::new(MIN_NODE_SIZE, MIN_NODE_SIZE));

    // A corner with shift: the size keeps the ratio of the start.
    view.update(cx, |view, cx| view.set_doc(doc.clone(), cx));
    place(&view, cx, camera());
    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    drag_held(
        &view,
        cx,
        at(camera(), Vec2::new(100.0, 100.0)),
        at(camera(), Vec2::new(200.0, 100.0)),
        Modifiers::shift(),
    );
    assert_eq!(rect_of(&view, cx, "one"), r(0.0, 0.0, 200.0, 200.0), "the square stays a square");

    // An edge with shift: the whole card grows, centred on the axis it does not move.
    view.update(cx, |view, cx| view.set_doc(doc.clone(), cx));
    place(&view, cx, camera());
    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    drag_held(
        &view,
        cx,
        at(camera(), Vec2::new(100.0, 20.0)),
        at(camera(), Vec2::new(150.0, 20.0)),
        Modifiers::shift(),
    );
    assert_eq!(rect_of(&view, cx, "one"), r(0.0, -25.0, 150.0, 150.0), "a wider square, still on its middle");
}

/// A card at a place no grid would choose, so a snapped move shows.
fn off_grid() -> CanvasDoc {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(card("one", r(3.0, 7.0, 100.0, 100.0), "one"));
    doc
}

#[gpui::test]
fn a_moved_card_snaps_to_the_grid(cx: &mut TestAppContext) {
    let (view, cx) = open(off_grid(), cx);
    place(&view, cx, camera());
    assert_eq!(view.read_with(cx, |view, _| view.settings()), BoardSettings::default());

    // A click picks the card up without moving it to the grid.
    click(&view, cx, at(camera(), Vec2::new(53.0, 57.0)));
    assert_eq!(rect_of(&view, cx, "one"), r(3.0, 7.0, 100.0, 100.0), "a click on a card moves nothing");

    drag(&view, cx, at(camera(), Vec2::new(53.0, 57.0)), at(camera(), Vec2::new(63.0, 67.0)));
    let moved = rect_of(&view, cx, "one");
    assert_eq!(moved.min, Vec2::new(20.0, 20.0), "both edges take the nearest multiple of the grid");
    assert_eq!(moved.size(), Vec2::new(100.0, 100.0), "the size it was dragged by changes");
}

#[gpui::test]
fn snapping_follows_the_settings_and_goes_off_while_space_is_held(cx: &mut TestAppContext) {
    let doc = off_grid();
    let (view, cx) = open(doc.clone(), cx);
    place(&view, cx, camera());

    // The grid off: the card goes exactly where the pointer went.
    set(&view, cx, BoardSettings { snap_to_grid: false, ..BoardSettings::default() });
    drag(&view, cx, at(camera(), Vec2::new(53.0, 57.0)), at(camera(), Vec2::new(63.0, 67.0)));
    assert_eq!(rect_of(&view, cx, "one").min, Vec2::new(13.0, 17.0));

    // The grid on and space held: no snap either.
    view.update(cx, |view, cx| view.set_doc(doc.clone(), cx));
    place(&view, cx, camera());
    set(&view, cx, BoardSettings::default());
    let from = at(camera(), Vec2::new(53.0, 57.0));
    let to = at(camera(), Vec2::new(63.0, 67.0));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    hold_space(&view, cx);
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    paint(&view, cx);
    release_space(&view, cx);
    assert_eq!(rect_of(&view, cx, "one").min, Vec2::new(13.0, 17.0), "space turns snapping off while it is held");

    // The edges a handle moves snap too, and stop snapping with space held.
    view.update(cx, |view, cx| view.set_doc(doc.clone(), cx));
    place(&view, cx, camera());
    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    drag(&view, cx, at(camera(), Vec2::new(103.0, 107.0)), at(camera(), Vec2::new(116.0, 124.0)));
    let sized = rect_of(&view, cx, "one");
    assert_eq!(sized.max, Vec2::new(120.0, 120.0), "the edges the handle moves land on the grid");
    assert_eq!(sized.min, Vec2::new(3.0, 7.0), "the edges it does not move stay");

    view.update(cx, |view, cx| view.set_doc(doc.clone(), cx));
    place(&view, cx, camera());
    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    let from = at(camera(), Vec2::new(103.0, 107.0));
    let to = at(camera(), Vec2::new(116.0, 124.0));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    hold_space(&view, cx);
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    paint(&view, cx);
    release_space(&view, cx);
    assert_eq!(rect_of(&view, cx, "one").max, Vec2::new(116.0, 124.0), "space turns it off for a size too");
}

/// Two 100 by 100 cards, one at the origin and one at (300, 0).
fn pair() -> CanvasDoc {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(card("a", r(0.0, 0.0, 100.0, 100.0), "a"));
    doc.nodes.push(card("b", r(300.0, 0.0, 100.0, 100.0), "b"));
    doc
}

/// Snapping to other cards only, so a grid cannot hide the rule.
fn objects() -> BoardSettings {
    BoardSettings { snap_to_grid: false, snap_to_objects: true, read_only: false }
}

#[gpui::test]
fn a_moved_card_snaps_to_the_edges_and_middles_of_other_cards(cx: &mut TestAppContext) {
    let doc = pair();
    let (view, cx) = open(doc.clone(), cx);
    place(&view, cx, camera());
    set(&view, cx, objects());

    // Three units from the edge of the other card: the cards meet.
    drag(&view, cx, at(camera(), Vec2::new(350.0, 50.0)), at(camera(), Vec2::new(153.0, 50.0)));
    assert_eq!(rect_of(&view, cx, "b").min, Vec2::new(100.0, 0.0), "the left edge lands on the right edge");

    // And on the left edge of it, a little further left.
    view.update(cx, |view, cx| view.set_doc(doc.clone(), cx));
    place(&view, cx, camera());
    drag(&view, cx, at(camera(), Vec2::new(350.0, 50.0)), at(camera(), Vec2::new(47.0, 50.0)));
    assert_eq!(rect_of(&view, cx, "b").min, Vec2::new(0.0, 0.0), "the left edges meet");

    // Bottom on top, upward.
    view.update(cx, |view, cx| view.set_doc(doc.clone(), cx));
    place(&view, cx, camera());
    drag(&view, cx, at(camera(), Vec2::new(350.0, 50.0)), at(camera(), Vec2::new(350.0, -53.0)));
    let high = rect_of(&view, cx, "b");
    assert_eq!(high.max.y, 0.0, "the bottom edge lands on the top edge");
    assert_eq!(high.min.x, 300.0, "the axes snap on their own");

    // Middles meet: a narrower card, its middle over the middle of the other.
    let mut middles = CanvasDoc::default();
    middles.nodes.push(card("a", r(0.0, 0.0, 100.0, 100.0), "a"));
    middles.nodes.push(card("b", r(300.0, 0.0, 60.0, 60.0), "b"));
    view.update(cx, |view, cx| view.set_doc(middles, cx));
    place(&view, cx, camera());
    drag(&view, cx, at(camera(), Vec2::new(330.0, 30.0)), at(camera(), Vec2::new(55.0, 30.0)));
    assert_eq!(rect_of(&view, cx, "b").min.x, 20.0, "the middles line up, five units short of it");
}

#[gpui::test]
fn resizing_snaps_only_the_dragged_edge_inside_the_limit(cx: &mut TestAppContext) {
    let (view, cx) = open(pair(), cx);
    set(&view, cx, objects());
    for (x, expected) in [(107., 100.), (57., 50.), (58., 58.), (108., 108.)] {
        view.update(cx, |v, cx| v.set_doc(pair(), cx));
        place(&view, cx, camera());
        click(&view, cx, at(camera(), Vec2::new(350., 50.)));
        drag(&view, cx, at(camera(), Vec2::new(300., 20.)), at(camera(), Vec2::new(x, 35.)));
        assert_eq!(rect_of(&view, cx, "b"), r(expected, 0., 400. - expected, 100.), "at {x}");
    }
}

#[gpui::test]
fn the_guides_show_while_a_card_is_snapped(cx: &mut TestAppContext) {
    let (view, cx) = open(pair(), cx);
    place(&view, cx, camera());
    set(&view, cx, objects());

    let from = at(camera(), Vec2::new(350.0, 50.0));
    let to = at(camera(), Vec2::new(153.0, 50.0));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
    paint(&view, cx);
    assert!(guides_of(&view, cx) > 0, "the lines a snap follows are drawn while it holds");
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    paint(&view, cx);
    assert_eq!(guides_of(&view, cx), 0, "and go with the release");
}

#[gpui::test]
fn snapping_measures_in_view_pixels(cx: &mut TestAppContext) {
    let doc = pair();
    let (view, cx) = open(doc.clone(), cx);
    set(&view, cx, objects());

    // At zoom 0.5, ten world units are five view pixels: near enough.
    let half = Camera { zoom: 0.5, ..camera() };
    place(&view, cx, half);
    drag(&view, cx, at(half, Vec2::new(350.0, 50.0)), at(half, Vec2::new(160.0, 50.0)));
    assert_eq!(rect_of(&view, cx, "b").min.x, 100.0, "ten world units away is five view pixels here");

    // At zoom 2, five world units are ten view pixels: too far.
    let close = Camera { zoom: 2.0, ..camera() };
    view.update(cx, |view, cx| view.set_doc(doc.clone(), cx));
    place(&view, cx, close);
    drag(&view, cx, at(close, Vec2::new(320.0, 50.0)), at(close, Vec2::new(125.0, 50.0)));
    assert_eq!(rect_of(&view, cx, "b").min.x, 105.0, "ten view pixels is more than a snap reaches");

    // Three world units are six pixels there: near enough again.
    view.update(cx, |view, cx| view.set_doc(doc.clone(), cx));
    place(&view, cx, close);
    drag(&view, cx, at(close, Vec2::new(320.0, 50.0)), at(close, Vec2::new(123.0, 50.0)));
    assert_eq!(rect_of(&view, cx, "b").min.x, 100.0);
}

#[gpui::test]
fn a_card_out_of_view_is_no_target(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(card("a", r(0.0, 0.0, 100.0, 100.0), "a"));
    doc.nodes.push(card("far", r(560.0, 0.0, 100.0, 100.0), "far"));
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    set(&view, cx, objects());

    // Past the right edge of the view, five units away is not an offer.
    drag(&view, cx, at(camera(), Vec2::new(50.0, 50.0)), at(camera(), Vec2::new(505.0, 50.0)));
    assert_eq!(rect_of(&view, cx, "a").min.x, 455.0, "nothing off screen pulls the card");

    // The same card on screen does.
    let mut near = CanvasDoc::default();
    near.nodes.push(card("a", r(0.0, 0.0, 100.0, 100.0), "a"));
    near.nodes.push(card("far", r(450.0, 0.0, 100.0, 100.0), "far"));
    view.update(cx, |view, cx| view.set_doc(near, cx));
    place(&view, cx, camera());
    drag(&view, cx, at(camera(), Vec2::new(50.0, 50.0)), at(camera(), Vec2::new(405.0, 50.0)));
    assert_eq!(rect_of(&view, cx, "a").max.x, 450.0);
}

#[gpui::test]
fn an_object_snap_beats_the_grid(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(card("a", r(0.0, 0.0, 100.0, 100.0), "a"));
    doc.nodes.push(card("b", r(207.0, 0.0, 100.0, 100.0), "b"));
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    // Both snaps on, the way the default settings have them.
    drag(&view, cx, at(camera(), Vec2::new(50.0, 50.0)), at(camera(), Vec2::new(154.0, 50.0)));
    assert_eq!(
        rect_of(&view, cx, "a").min,
        Vec2::new(107.0, 0.0),
        "the edge of the other card wins over the grid, on its own axis"
    );
}

#[gpui::test]
fn a_read_only_board_changes_nothing(cx: &mut TestAppContext) {
    let (mut doc, one, _) = board();
    doc.nodes.push(file_card("file", r(300.0, 200.0, 100.0, 100.0), "Notes/Idea.md"));
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    set(&view, cx, plain());

    // One edit first, so undo and redo have something to leave alone.
    drag(&view, cx, at(camera(), Vec2::new(50.0, 50.0)), at(camera(), Vec2::new(90.0, 70.0)));
    let edited = board_of(&view, cx);
    let steps_before = steps(&view, cx);
    assert_eq!(steps_before, (true, false), "the edit is an undo step");
    set(&view, cx, BoardSettings { read_only: true, ..BoardSettings::default() });
    let events = events(&view, cx);

    // Dragging a card, or one of its handles, does nothing.
    drag(&view, cx, at(camera(), Vec2::new(90.0, 70.0)), at(camera(), Vec2::new(190.0, 170.0)));
    assert_eq!(board_of(&view, cx), edited, "a read-only board moves no card");
    click(&view, cx, at(camera(), Vec2::new(90.0, 70.0)));
    assert_eq!(selected(&view, cx), vec![one], "selecting still works");
    drag(&view, cx, at(camera(), Vec2::new(140.0, 120.0)), at(camera(), Vec2::new(200.0, 120.0)));
    assert_eq!(board_of(&view, cx), edited, "nor does it size one");

    // No new card, no editor, no delete, no undo and no arrange.
    double_click(&view, cx, at(camera(), Vec2::new(500.0, 300.0)));
    assert_eq!(board_of(&view, cx), edited, "a double click makes no card");
    assert_eq!(editing(&view, cx), None, "and opens no editor");
    keys(&view, cx, "delete");
    keys(&view, cx, "backspace");
    keys(&view, cx, "secondary-z");
    keys(&view, cx, "secondary-shift-z");
    assert_eq!(board_of(&view, cx), edited, "deleting, undoing and redoing are off");
    assert_eq!(steps(&view, cx), steps_before, "and no undo step was taken or dropped");
    keys(&view, cx, "secondary-a");
    view.update(cx, |view, cx| view.arrange(Arrange::AlignLeft, cx));
    paint(&view, cx);
    assert_eq!(board_of(&view, cx), edited, "arranging is off");
    assert!(events.borrow().is_empty(), "a read-only board reports nothing");

    // The camera still moves, and a file card still opens.
    let before = camera_of(&view, cx);
    let start = point(px(700.0), px(560.0));
    let end = point(px(600.0), px(510.0));
    cx.simulate_mouse_down(start, MouseButton::Middle, Modifiers::none());
    cx.simulate_mouse_move(end, Some(MouseButton::Middle), Modifiers::none());
    cx.simulate_mouse_up(end, MouseButton::Middle, Modifiers::none());
    paint(&view, cx);
    assert!(
        close(camera_of(&view, cx).center, before.center + Vec2::new(100.0, 50.0)),
        "the camera still moves with the middle button"
    );
    double_click(&view, cx, at(camera_of(&view, cx), Vec2::new(350.0, 250.0)));
    assert_eq!(events.borrow().clone(), vec!["open Notes/Idea.md".to_owned()], "a file card still opens");
    assert_eq!(board_of(&view, cx), edited, "and nothing else happened");
}

/// Four cards of different sizes, by id: a, b, c, d.
fn four() -> (CanvasDoc, Vec<String>) {
    let mut doc = CanvasDoc::default();
    let rects = [
        ("a", r(0.0, 0.0, 100.0, 50.0)),
        ("b", r(50.0, 100.0, 200.0, 80.0)),
        ("c", r(300.0, 20.0, 60.0, 120.0)),
        ("d", r(120.0, 300.0, 80.0, 40.0)),
    ];
    let ids: Vec<String> = rects
        .iter()
        .map(|(id, rect)| {
            doc.nodes.push(card(id, *rect, id));
            (*id).to_owned()
        })
        .collect();
    (doc, ids)
}

/// Three cards whose gaps divide evenly, so no rounding hides a rule.
fn three() -> (CanvasDoc, Vec<String>) {
    let mut doc = CanvasDoc::default();
    let rects =
        [("a", r(0.0, 0.0, 100.0, 100.0)), ("b", r(130.0, 130.0, 60.0, 60.0)), ("c", r(300.0, 300.0, 100.0, 100.0))];
    let ids: Vec<String> = rects
        .iter()
        .map(|(id, rect)| {
            doc.nodes.push(card(id, *rect, id));
            (*id).to_owned()
        })
        .collect();
    (doc, ids)
}

/// The four cards after `how`, in the order of the document.
fn aligned(how: Arrange) -> Vec<Rect> {
    let (mut doc, ids) = four();
    assert!(arrange::apply(&mut doc, &ids, how), "{how:?} changed nothing");
    ids.iter().filter_map(|id| doc.node(id)).map(Node::rect).collect()
}

/// The three cards after `how`, in the order of the document.
fn distributed(how: Arrange) -> Vec<Rect> {
    let (mut doc, ids) = three();
    assert!(arrange::apply(&mut doc, &ids, how), "{how:?} changed nothing");
    ids.iter().filter_map(|id| doc.node(id)).map(Node::rect).collect()
}

#[test]
fn aligning_lines_the_cards_up() {
    assert_eq!(
        aligned(Arrange::AlignLeft),
        vec![
            r(0.0, 0.0, 100.0, 50.0),
            r(0.0, 100.0, 200.0, 80.0),
            r(0.0, 20.0, 60.0, 120.0),
            r(0.0, 300.0, 80.0, 40.0)
        ]
    );
    assert_eq!(
        aligned(Arrange::AlignCenter),
        vec![
            r(130.0, 0.0, 100.0, 50.0),
            r(80.0, 100.0, 200.0, 80.0),
            r(150.0, 20.0, 60.0, 120.0),
            r(140.0, 300.0, 80.0, 40.0)
        ]
    );
    assert_eq!(
        aligned(Arrange::AlignRight),
        vec![
            r(260.0, 0.0, 100.0, 50.0),
            r(160.0, 100.0, 200.0, 80.0),
            r(300.0, 20.0, 60.0, 120.0),
            r(280.0, 300.0, 80.0, 40.0)
        ]
    );
    assert_eq!(
        aligned(Arrange::AlignTop),
        vec![
            r(0.0, 0.0, 100.0, 50.0),
            r(50.0, 0.0, 200.0, 80.0),
            r(300.0, 0.0, 60.0, 120.0),
            r(120.0, 0.0, 80.0, 40.0)
        ]
    );
    assert_eq!(
        aligned(Arrange::AlignMiddle),
        vec![
            r(0.0, 145.0, 100.0, 50.0),
            r(50.0, 130.0, 200.0, 80.0),
            r(300.0, 110.0, 60.0, 120.0),
            r(120.0, 150.0, 80.0, 40.0)
        ]
    );
    assert_eq!(
        aligned(Arrange::AlignBottom),
        vec![
            r(0.0, 290.0, 100.0, 50.0),
            r(50.0, 260.0, 200.0, 80.0),
            r(300.0, 220.0, 60.0, 120.0),
            r(120.0, 300.0, 80.0, 40.0)
        ]
    );
}

#[test]
fn a_row_a_column_and_a_grid_lay_the_cards_out() {
    // The order is the order they were in: by left edge, then by top edge.
    assert_eq!(
        aligned(Arrange::Row),
        vec![
            r(0.0, 0.0, 100.0, 50.0),
            r(120.0, 0.0, 200.0, 80.0),
            r(440.0, 0.0, 60.0, 120.0),
            r(340.0, 0.0, 80.0, 40.0)
        ]
    );
    assert_eq!(
        aligned(Arrange::Column),
        vec![
            r(0.0, 0.0, 100.0, 50.0),
            r(0.0, 210.0, 200.0, 80.0),
            r(0.0, 70.0, 60.0, 120.0),
            r(0.0, 310.0, 80.0, 40.0)
        ]
    );
    // Two rows of two: the cell is the widest card by the highest one.
    assert_eq!(
        aligned(Arrange::Grid),
        vec![
            r(0.0, 0.0, 100.0, 50.0),
            r(0.0, 140.0, 200.0, 80.0),
            r(220.0, 0.0, 60.0, 120.0),
            r(220.0, 140.0, 80.0, 40.0)
        ]
    );
}

#[test]
fn justifying_gives_every_card_the_size_of_the_box() {
    assert_eq!(
        aligned(Arrange::JustifyHorizontal),
        vec![
            r(0.0, 0.0, 360.0, 50.0),
            r(0.0, 100.0, 360.0, 80.0),
            r(0.0, 20.0, 360.0, 120.0),
            r(0.0, 300.0, 360.0, 40.0)
        ]
    );
    assert_eq!(
        aligned(Arrange::JustifyVertical),
        vec![
            r(0.0, 0.0, 100.0, 340.0),
            r(50.0, 0.0, 200.0, 340.0),
            r(300.0, 0.0, 60.0, 340.0),
            r(120.0, 0.0, 80.0, 340.0)
        ]
    );
}

#[test]
fn distributing_keeps_the_extremes_and_evens_the_gaps() {
    assert_eq!(
        distributed(Arrange::DistributeHorizontal),
        vec![r(0.0, 0.0, 100.0, 100.0), r(170.0, 130.0, 60.0, 60.0), r(300.0, 300.0, 100.0, 100.0)]
    );
    assert_eq!(
        distributed(Arrange::DistributeVertical),
        vec![r(0.0, 0.0, 100.0, 100.0), r(130.0, 170.0, 60.0, 60.0), r(300.0, 300.0, 100.0, 100.0)]
    );
}

#[test]
fn arranging_needs_enough_cards() {
    let every = [
        Arrange::AlignLeft,
        Arrange::AlignCenter,
        Arrange::AlignRight,
        Arrange::AlignTop,
        Arrange::AlignMiddle,
        Arrange::AlignBottom,
        Arrange::Row,
        Arrange::Column,
        Arrange::Grid,
        Arrange::DistributeHorizontal,
        Arrange::DistributeVertical,
        Arrange::JustifyHorizontal,
        Arrange::JustifyVertical,
    ];
    let (original, ids) = four();
    let mut doc = original.clone();
    let one = vec![ids.first().cloned().unwrap_or_default()];
    for how in every {
        assert!(!arrange::apply(&mut doc, &one, how), "one card is not enough for {how:?}");
    }
    let two = vec![ids.first().cloned().unwrap_or_default(), ids.get(1).cloned().unwrap_or_default()];
    for how in [Arrange::DistributeHorizontal, Arrange::DistributeVertical] {
        assert!(!arrange::apply(&mut doc, &two, how), "distributing needs one in the middle for {how:?}");
    }
    assert_eq!(doc, original, "a board left alone is left alone");

    assert!(arrange::apply(&mut doc, &two, Arrange::AlignTop), "two cards are enough to line up");
}

#[test]
fn a_group_arranges_with_what_it_holds() {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(group("frame", r(0.0, 0.0, 200.0, 200.0), "frame"));
    doc.nodes.push(card("inside", r(10.0, 10.0, 50.0, 50.0), "inside"));
    doc.nodes.push(card("other", r(500.0, 0.0, 100.0, 100.0), "other"));
    let ids = vec!["frame".to_owned(), "other".to_owned()];

    assert!(arrange::apply(&mut doc, &ids, Arrange::AlignRight));
    assert_eq!(rect_of_doc(&doc, "frame"), r(400.0, 0.0, 200.0, 200.0), "the group lines up");
    assert_eq!(rect_of_doc(&doc, "inside"), r(410.0, 10.0, 50.0, 50.0), "the card inside moves with it");
    assert_eq!(rect_of_doc(&doc, "other"), r(500.0, 0.0, 100.0, 100.0), "the card already there stays");
}

fn rect_of_doc(doc: &CanvasDoc, id: &str) -> Rect {
    doc.node(id).map(Node::rect).unwrap_or_default()
}

#[gpui::test]
fn arranging_the_selection_is_one_undo_step(cx: &mut TestAppContext) {
    let (doc, _) = four();
    let (view, cx) = open(doc.clone(), cx);
    place(&view, cx, camera());
    let events = events(&view, cx);

    // The focus first: the keys and the arrange that follow belong to the board.
    click(&view, cx, at(camera(), Vec2::new(500.0, 300.0)));
    keys(&view, cx, "secondary-a");
    assert_eq!(selected(&view, cx).len(), 4, "every card is selected");

    view.update(cx, |view, cx| view.arrange(Arrange::AlignTop, cx));
    paint(&view, cx);
    assert_eq!(rect_of(&view, cx, "a").min.y, 0.0);
    assert_eq!(rect_of(&view, cx, "d").min.y, 0.0, "every card took the top of the box");
    assert_eq!(events.borrow().clone(), vec!["changed".to_owned()], "one arrange reports one change");
    assert_eq!(steps(&view, cx), (true, false), "and is one undo step");

    // Arranging again, the same way, changes nothing and reports nothing.
    view.update(cx, |view, cx| view.arrange(Arrange::AlignTop, cx));
    paint(&view, cx);
    assert_eq!(events.borrow().len(), 1);
    assert_eq!(steps(&view, cx), (true, false));

    keys(&view, cx, "secondary-z");
    assert_eq!(board_of(&view, cx), doc, "one step back is the board before the arrange");
}

#[gpui::test]
fn setting_the_same_settings_asks_for_no_frame(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    let frames = Rc::new(Cell::new(0));
    let count = frames.clone();
    cx.update(|_, app| {
        app.observe(&view, move |_, _| count.set(count.get() + 1)).detach();
    });

    let current = view.read_with(cx, |view, _| view.settings());
    view.update(cx, |view, cx| view.set_settings(current, cx));
    assert_eq!(frames.get(), 0, "the settings it has ask for no frame");

    view.update(cx, |view, cx| view.set_settings(BoardSettings { snap_to_grid: false, ..current }, cx));
    assert_eq!(frames.get(), 1, "settings that changed ask for one");
}

/// A group with one card in it, and a card beside it.
fn grouped() -> CanvasDoc {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(group("frame", r(0.0, 0.0, 200.0, 100.0), "frame"));
    doc.nodes.push(card("inside", r(10.0, 10.0, 50.0, 50.0), "inside"));
    doc.nodes.push(card("other", r(250.0, 10.0, 50.0, 50.0), "other"));
    doc
}

#[test]
fn a_card_arranged_with_its_group_moves_once() {
    let mut doc = grouped();
    let ids = ["frame", "inside", "other"].map(str::to_owned);
    assert!(arrange::apply(&mut doc, &ids, Arrange::AlignRight));
    assert_eq!(rect_of_doc(&doc, "frame"), r(100.0, 0.0, 200.0, 100.0));
    assert_eq!(rect_of_doc(&doc, "inside"), r(110.0, 10.0, 50.0, 50.0));
    assert_eq!(rect_of_doc(&doc, "other"), r(250.0, 10.0, 50.0, 50.0));
    assert!(!arrange::apply(&mut grouped(), &ids[..2], Arrange::AlignRight), "a group and its card are one thing");
}

#[gpui::test]
fn a_dragged_group_does_not_collect_the_cards_it_passes(cx: &mut TestAppContext) {
    let (view, cx) = open(grouped(), cx);
    place(&view, cx, camera());
    set(&view, cx, plain());
    let start = at(camera(), Vec2::new(150.0, 80.0));
    let (over, end) = (at(camera(), Vec2::new(300.0, 80.0)), at(camera(), Vec2::new(150.0, 100.0)));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(over, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    paint(&view, cx);
    assert_eq!(rect_of(&view, cx, "frame"), r(0.0, 20.0, 200.0, 100.0));
    assert_eq!(rect_of(&view, cx, "inside"), r(10.0, 30.0, 50.0, 50.0));
    assert_eq!(rect_of(&view, cx, "other"), r(250.0, 10.0, 50.0, 50.0), "it was only passed");
}

#[gpui::test]
fn alt_dragging_a_group_copies_the_cards_in_it(cx: &mut TestAppContext) {
    let (view, cx) = open(grouped(), cx);
    place(&view, cx, camera());
    set(&view, cx, plain());
    alt_drag(&view, cx, at(camera(), Vec2::new(150.0, 80.0)), at(camera(), Vec2::new(150.0, 100.0)));
    let after = board_of(&view, cx);
    assert_eq!(after.nodes.len(), 5, "the group and its card have copies");
    assert_eq!(rect_of(&view, cx, "frame"), r(0.0, 0.0, 200.0, 100.0));
    assert_eq!(rect_of(&view, cx, "inside"), r(10.0, 10.0, 50.0, 50.0));
    let copies: Vec<Rect> = after
        .nodes
        .iter()
        .filter(|node| !["frame", "inside", "other"].contains(&node.id.as_str()))
        .map(Node::rect)
        .collect();
    assert!(copies.contains(&r(0.0, 20.0, 200.0, 100.0)) && copies.contains(&r(10.0, 30.0, 50.0, 50.0)));
    assert_eq!(selected(&view, cx).len(), 1, "the copy of the group is selected");
}
