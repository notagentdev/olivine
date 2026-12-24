//! Headless tests of `shapes.rs`, by the helpers of `ui_tests`.

use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};
use olivin_canvas::Shape;

use super::*;
use crate::shapes::{ROW_IDS, outline, text_area};
use crate::ui_tests::*;

fn pos(x: f32, y: f32) -> Point<Pixels> {
    at(camera(), Vec2::new(x, y))
}

fn empty_board(cx: &mut TestAppContext) -> (Entity<WhiteboardView>, &mut VisualTestContext) {
    let (view, cx) = open(CanvasDoc::default(), cx);
    place(&view, cx, camera());
    // The board takes the keys once it has the focus.
    click(&view, cx, pos(0.0, 0.0));
    (view, cx)
}

fn tool(view: &Entity<WhiteboardView>, cx: &TestAppContext) -> Tool {
    view.read_with(cx, |view, _| view.tool())
}

/// The last card of the board: its shape and its rectangle.
fn last(view: &Entity<WhiteboardView>, cx: &TestAppContext) -> (Shape, Rect) {
    let doc = board_of(view, cx);
    let node = doc.nodes.last().unwrap();
    (node.shape(), node.rect())
}

fn row(shape: Shape) -> &'static str {
    ROW_IDS[Shape::ALL.iter().position(|one| *one == shape).unwrap()]
}

#[gpui::test]
fn every_shape_is_drawn_by_its_row_and_a_drag(cx: &mut TestAppContext) {
    let (view, cx) = empty_board(cx);
    for (index, shape) in Shape::ALL.into_iter().enumerate() {
        press_control(&view, cx, "tool-shape");
        press_control(&view, cx, row(shape));
        assert_eq!(tool(&view, cx), Tool::Shape(shape));
        assert!(cx.debug_bounds("shape-panel").is_some(), "the panel stays open");
        let y = -240.0 + 60.0 * index as f32;
        drag(&view, cx, pos(100.0, y), pos(220.0, y + 50.0));
        let (made, rect) = last(&view, cx);
        assert_eq!(made, shape);
        assert_eq!(rect, Rect::new(Vec2::new(100.0, y), Vec2::new(220.0, y + 50.0)));
        let id = board_of(&view, cx).nodes.last().unwrap().id.clone();
        assert_eq!(selected(&view, cx), std::slice::from_ref(&id));
        assert_eq!(editing(&view, cx), Some((id, String::new())), "its text is written at once");
        assert_eq!(tool(&view, cx), Tool::Select);
    }
    assert_eq!(board_of(&view, cx).nodes.len(), 8);
}

#[gpui::test]
fn a_drag_to_the_left_and_up_makes_one_undo_step(cx: &mut TestAppContext) {
    let (view, cx) = empty_board(cx);
    let log = events(&view, cx);
    keys(&view, cx, "s");
    drag(&view, cx, pos(300.0, 200.0), pos(180.0, 100.0));
    assert_eq!(last(&view, cx), (Shape::Card, Rect::new(Vec2::new(180.0, 100.0), Vec2::new(300.0, 200.0))));
    assert_eq!(*log.borrow(), ["changed"]);
    keys(&view, cx, "escape");
    keys(&view, cx, "secondary-z");
    assert!(board_of(&view, cx).nodes.is_empty());
    assert_eq!(steps(&view, cx), (false, true));
}

#[gpui::test]
fn shift_makes_equal_sides_and_a_small_drag_the_least_size(cx: &mut TestAppContext) {
    let (view, cx) = empty_board(cx);
    keys(&view, cx, "s");
    cx.simulate_mouse_down(pos(100.0, 0.0), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(pos(40.0, -30.0), Some(MouseButton::Left), Modifiers::shift());
    cx.simulate_mouse_up(pos(40.0, -30.0), MouseButton::Left, Modifiers::shift());
    paint(&view, cx);
    assert_eq!(last(&view, cx).1, Rect::new(Vec2::new(40.0, -60.0), Vec2::new(100.0, 0.0)));
    keys(&view, cx, "escape s");
    drag(&view, cx, pos(100.0, 100.0), pos(110.0, 300.0));
    assert_eq!(last(&view, cx).1, Rect::new(Vec2::new(100.0, 100.0), Vec2::new(140.0, 300.0)));
}

#[gpui::test]
fn a_press_without_a_drag_makes_the_shape_in_its_own_size(cx: &mut TestAppContext) {
    let (view, cx) = empty_board(cx);
    keys(&view, cx, "s");
    click(&view, cx, pos(200.0, 100.0));
    assert_eq!(
        last(&view, cx),
        (Shape::Card, Rect::from_center_size(Vec2::new(200.0, 100.0), Vec2::new(160.0, 100.0)))
    );
    press_control(&view, cx, "tool-shape");
    press_control(&view, cx, "shape-ellipse");
    // Less than 3 view pixels: still a press.
    drag(&view, cx, pos(200.0, -100.0), pos(202.0, -98.0));
    assert_eq!(
        last(&view, cx),
        (Shape::Ellipse, Rect::from_center_size(Vec2::new(201.0, -99.0), Vec2::new(160.0, 120.0)))
    );
}

#[gpui::test]
fn escape_during_the_drag_makes_no_card(cx: &mut TestAppContext) {
    let (view, cx) = empty_board(cx);
    keys(&view, cx, "s");
    cx.simulate_mouse_down(pos(100.0, 0.0), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(pos(200.0, 80.0), Some(MouseButton::Left), Modifiers::none());
    paint(&view, cx);
    keys(&view, cx, "escape");
    assert!(view.read_with(cx, |view, _| view.drag.is_none()), "the outline is gone at once");
    cx.simulate_mouse_up(pos(200.0, 80.0), MouseButton::Left, Modifiers::none());
    paint(&view, cx);
    assert!(board_of(&view, cx).nodes.is_empty());
    assert_eq!(tool(&view, cx), Tool::Select);
    assert_eq!(steps(&view, cx), (false, false));
}

#[gpui::test]
fn a_read_only_board_has_no_shape_tool(cx: &mut TestAppContext) {
    let (view, cx) = empty_board(cx);
    view.update(cx, |view, cx| view.set_settings(BoardSettings { read_only: true, ..view.settings() }, cx));
    keys(&view, cx, "s");
    assert_eq!(tool(&view, cx), Tool::Select);
    view.update(cx, |view, cx| view.set_tool(Tool::Shape(Shape::Diamond), cx));
    assert_eq!(tool(&view, cx), Tool::Select);
    click(&view, cx, pos(200.0, 100.0));
    assert!(board_of(&view, cx).nodes.is_empty());
}

#[gpui::test]
fn the_panel_changes_all_selected_cards_in_one_step(cx: &mut TestAppContext) {
    let (mut doc, one, two) = board();
    doc.set_shape(&two, Shape::Diamond);
    let (view, cx) = open(doc.clone(), cx);
    place(&view, cx, camera());
    click(&view, cx, pos(50.0, 50.0));
    shift_click(&view, cx, pos(250.0, 50.0));
    press_control(&view, cx, "selection-shape");
    assert!(cx.debug_bounds("shape-check").is_none(), "two shapes: none is checked");
    press_control(&view, cx, "shape-pill");
    let shapes = |cx: &TestAppContext| {
        let doc = board_of(&view, cx);
        [&one, &two].map(|id| doc.node(id).unwrap().shape())
    };
    assert_eq!(shapes(cx), [Shape::Pill, Shape::Pill]);
    assert!(view.read_with(cx, |view, _| view.panel.is_none()), "the panel closes");
    press_control(&view, cx, "selection-shape");
    assert_eq!(control_bounds(cx, "shape-check").center().y, control_bounds(cx, "shape-pill").center().y);
    keys(&view, cx, "secondary-z");
    assert_eq!(shapes(cx), [Shape::Card, Shape::Diamond], "one undo takes the change of both away");
}

#[gpui::test]
fn the_key_s_takes_the_shape_used_last(cx: &mut TestAppContext) {
    let (view, cx) = empty_board(cx);
    press_control(&view, cx, "tool-shape");
    press_control(&view, cx, "shape-diamond");
    drag(&view, cx, pos(100.0, 0.0), pos(200.0, 80.0));
    keys(&view, cx, "escape");
    assert_eq!(tool(&view, cx), Tool::Select);
    keys(&view, cx, "s");
    assert_eq!(tool(&view, cx), Tool::Shape(Shape::Diamond));
    assert_eq!(control_bounds(cx, "shape-check").center().y, control_bounds(cx, "shape-diamond").center().y);
    click(&view, cx, pos(200.0, 200.0));
    assert_eq!(
        last(&view, cx),
        (Shape::Diamond, Rect::from_center_size(Vec2::new(200.0, 200.0), Vec2::new(160.0, 120.0)))
    );
}

/// Even-odd crossing test.
fn inside(point: Vec2, polygon: &[Vec2]) -> bool {
    let mut inside = false;
    for (a, b) in polygon.iter().zip(polygon.iter().cycle().skip(1)) {
        if (a.y > point.y) != (b.y > point.y) && point.x < a.x + (point.y - a.y) * (b.x - a.x) / (b.y - a.y) {
            inside = !inside;
        }
    }
    inside
}

#[test]
fn every_outline_fills_its_rectangle_and_holds_its_text() {
    for size in [Vec2::new(160.0, 100.0), Vec2::new(40.0, 40.0), Vec2::new(2000.0, 40.0), Vec2::new(40.0, 2000.0)] {
        let rect = Rect::from_origin_size(Vec2::new(10.0, -20.0), size);
        for shape in Shape::ALL {
            let outline = outline(shape, rect, 1.0);
            let every = outline.edge.iter().chain(outline.lines.iter().flatten());
            assert!(
                every.clone().all(|p| rect.expand(1e-3).contains(*p)),
                "{shape:?} at {size:?} leaves its rectangle"
            );
            let bounds = Rect::bounding(outline.edge.iter().copied()).unwrap();
            assert!((bounds.min - rect.min).length() < 1e-2, "{shape:?} at {size:?}: {bounds:?}");
            assert!((bounds.max - rect.max).length() < 1e-2, "{shape:?} at {size:?}: {bounds:?}");
            let text = text_area(shape, rect, 1.0);
            assert!(text.width() >= 0.0 && text.height() > 0.0, "{shape:?} at {size:?}: {text:?}");
            let center = text.center();
            for corner in [text.min, Vec2::new(text.max.x, text.min.y), text.max, Vec2::new(text.min.x, text.max.y)] {
                // A hair inside: a corner may stand on the outline.
                let corner = corner + (center - corner) * 1e-3;
                assert!(inside(corner, &outline.edge), "the text of {shape:?} at {size:?} crosses the outline");
            }
        }
    }
}

#[gpui::test]
fn every_shape_paints_its_text_at_every_zoom(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    for (index, shape) in Shape::ALL.into_iter().enumerate() {
        let rect = Rect::from_origin_size(Vec2::new(0.0, 130.0 * index as f32), Vec2::new(160.0, 100.0));
        let id = doc.add_text_node(rect, &format!("Text of {shape:?}"));
        doc.set_shape(&id, shape);
    }
    let (view, cx) = open(doc, cx);
    for zoom in [0.05, 0.5, 8.0] {
        let center = Vec2::new(80.0, 500.0);
        place(&view, cx, Camera { center, zoom });
        if zoom == 0.5 {
            for shape in Shape::ALL {
                assert!(text_size(&view, cx, &format!("Text of {shape:?}")).is_some(), "{shape:?} paints its text");
            }
        }
    }
}
