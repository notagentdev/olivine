use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};

use super::*;
use crate::ui_tests::*;

fn drawing_board(cx: &mut TestAppContext) -> (Entity<WhiteboardView>, &mut VisualTestContext) {
    let (view, cx) = open(CanvasDoc::default(), cx);
    view.update(cx, |view, cx| view.set_drawing_folder("Ink".to_owned(), cx));
    place(&view, cx, camera());
    click(&view, cx, pos(0., 0.));
    (view, cx)
}

fn pos(x: f32, y: f32) -> Point<Pixels> {
    at(camera(), Vec2::new(x, y))
}

#[gpui::test]
fn drawing_tools_need_a_folder_and_ignore_unrelated_keys(cx: &mut TestAppContext) {
    let (view, cx) = open(CanvasDoc::default(), cx);
    view.update(cx, |v, cx| v.set_tool(Tool::Pen, cx));
    assert_eq!(view.read_with(cx, |v, _| v.tool()), Tool::Select);
    view.update(cx, |v, cx| v.set_drawing_folder("Ink".to_owned(), cx));
    place(&view, cx, camera());
    click(&view, cx, pos(0., 0.));
    keys(&view, cx, "p x");
    assert_eq!(view.read_with(cx, |v, _| v.tool()), Tool::Pen);
}

#[gpui::test]
fn a_live_pen_stroke_is_one_edit_and_a_second_stroke_grows_its_card(cx: &mut TestAppContext) {
    let (view, cx) = drawing_board(cx);
    let log = events(&view, cx);
    keys(&view, cx, "p");
    assert_eq!(view.read_with(cx, |v, _| v.tool()), Tool::Pen);
    cx.simulate_mouse_down(pos(0., 0.), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(pos(100., 10.), Some(MouseButton::Left), Modifiers::none());
    paint(&view, cx);
    assert!(board_of(&view, cx).nodes.is_empty());
    assert!(log.borrow().is_empty());
    cx.simulate_mouse_up(pos(100., 10.), MouseButton::Left, Modifiers::none());
    paint(&view, cx);
    let first = board_of(&view, cx);
    let node = &first.nodes[0];
    assert_eq!(node.file, Some(format!("Ink/Drawing {}.svg", node.id)));
    assert_eq!(first.drawings[&node.id].strokes.len(), 1);
    assert!(shaped(&view, cx).is_empty());
    drag(&view, cx, pos(20., 4.), pos(150., 50.));
    let second = board_of(&view, cx);
    assert_eq!(second.nodes.len(), 1);
    assert_eq!(second.drawings[&node.id].strokes.len(), 2);
    assert!(second.nodes[0].width > node.width);
    assert!(selected(&view, cx).is_empty());
    assert_eq!(*log.borrow(), ["changed", "changed"]);
    keys(&view, cx, "secondary-z");
    assert_eq!(board_of(&view, cx), first);
    keys(&view, cx, "secondary-z");
    assert_eq!(steps(&view, cx), (false, true));
    assert!(board_of(&view, cx).nodes.is_empty());
}

#[gpui::test]
fn buttons_and_keys_choose_independent_brushes_and_a_drag_erases_in_one_step(cx: &mut TestAppContext) {
    let (view, cx) = drawing_board(cx);
    press_control(&view, cx, "tool-pen");
    let pen = control_bounds(cx, "tool-pen");
    assert_eq!(pen.size, gpui::size(px(32.), px(32.)));
    assert_eq!(pen.origin.x, px(17.));
    let first_color = control_bounds(cx, "ink-color-0");
    assert_eq!(first_color.origin.y, control_bounds(cx, "tool-select").origin.y);
    assert_eq!(first_color.center().x, pen.right() + px(32.));
    press_control(&view, cx, "ink-color-1");
    press_control(&view, cx, "ink-width-8");
    press_control(&view, cx, "tool-highlighter");
    press_control(&view, cx, "ink-width-32");
    drag(&view, cx, pos(0., 0.), pos(100., 0.));
    keys(&view, cx, "p");
    drag(&view, cx, pos(0., 80.), pos(100., 80.));
    let doc = board_of(&view, cx);
    let highlight = &doc.drawings[&doc.nodes[0].id].strokes[0];
    assert_eq!((highlight.width, highlight.opacity), (32., 0.35));
    let pen = &doc.drawings[&doc.nodes[1].id].strokes[0];
    assert_eq!((pen.width, pen.opacity), (8., 1.));
    assert_ne!(highlight.color, pen.color);
    keys(&view, cx, "e");
    assert_eq!(view.read_with(cx, |v, _| v.tool()), Tool::Eraser);
    let log = events(&view, cx);
    drag(&view, cx, pos(50., -40.), pos(50., 110.));
    assert!(board_of(&view, cx).nodes.is_empty());
    drag(&view, cx, pos(50., -40.), pos(50., 110.));
    assert_eq!(*log.borrow(), ["changed"]);
    keys(&view, cx, "secondary-z escape");
    assert_eq!(board_of(&view, cx), doc);
    assert_eq!(view.read_with(cx, |v, _| v.tool()), Tool::Select);
    keys(&view, cx, "e");
    cx.simulate_mouse_down(pos(0., 0.), MouseButton::Left, Modifiers::none());
    assert_eq!(board_of(&view, cx).nodes.len(), 1);
    keys(&view, cx, "escape");
    cx.simulate_mouse_up(pos(0., 0.), MouseButton::Left, Modifiers::none());
    assert_eq!(board_of(&view, cx), doc);
}

#[gpui::test]
fn drawings_select_copy_and_reopen_in_pen_and_read_only_hides_the_group(cx: &mut TestAppContext) {
    let (view, cx) = drawing_board(cx);
    keys(&view, cx, "h");
    drag(&view, cx, pos(0., 0.), pos(20., 0.));
    press_control(&view, cx, "tool-eraser");
    press_control(&view, cx, "tool-select");
    click(&view, cx, pos(0., 0.));
    assert_eq!(selected(&view, cx).len(), 1);
    assert!(cx.debug_bounds("selection-color").is_none());
    view.update(cx, |v, cx| v.duplicate_selection(cx));
    let doc = board_of(&view, cx);
    assert_eq!(doc.drawings.len(), 2);
    assert_ne!(doc.nodes[0].file, doc.nodes[1].file);
    keys(&view, cx, "secondary-z");
    double_click(&view, cx, pos(0., 0.));
    assert_eq!(view.read_with(cx, |v, _| v.tool()), Tool::Pen);
    click(&view, cx, pos(130., 0.));
    assert_eq!(board_of(&view, cx).nodes.len(), 1);
    keys(&view, cx, "v");
    assert_eq!(view.read_with(cx, |v, _| v.tool()), Tool::Select);
    keys(&view, cx, "p");
    view.update(cx, |v, cx| v.set_settings(BoardSettings { read_only: true, ..v.settings() }, cx));
    keys(&view, cx, "p");
    assert_eq!(view.read_with(cx, |v, _| v.tool()), Tool::Select);
    assert!(view.update(cx, |v, cx| v.tool_bar(&theme(cx).clone(), cx).is_none()));
}

/// Draws through the points with the pen down, then lifts it at the last one.
fn stroke_through(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext, points: &[(f32, f32)], shift: &[bool]) {
    let (x, y) = points[0];
    cx.simulate_mouse_down(pos(x, y), MouseButton::Left, Modifiers::none());
    for (i, &(x, y)) in points.iter().enumerate().skip(1) {
        let modifiers = if shift.get(i).copied().unwrap_or(false) { Modifiers::shift() } else { Modifiers::none() };
        cx.simulate_mouse_move(pos(x, y), Some(MouseButton::Left), modifiers);
    }
    let (x, y) = points[points.len() - 1];
    cx.simulate_mouse_up(pos(x, y), MouseButton::Left, Modifiers::none());
    paint(view, cx);
}

fn strokes(view: &Entity<WhiteboardView>, cx: &TestAppContext) -> Vec<usize> {
    let doc = board_of(view, cx);
    doc.nodes.iter().map(|node| doc.drawings[&node.id].strokes.len()).collect()
}

#[gpui::test]
fn strokes_of_a_sketch_are_one_drawing_until_the_tool_is_chosen_again(cx: &mut TestAppContext) {
    let (view, cx) = drawing_board(cx);
    keys(&view, cx, "p");
    drag(&view, cx, pos(0., 0.), pos(100., 0.));
    drag(&view, cx, pos(0., 50.), pos(100., 50.));
    assert_eq!(strokes(&view, cx), [2]);
    drag(&view, cx, pos(0., 250.), pos(100., 250.));
    assert_eq!(strokes(&view, cx), [2, 1]);
    keys(&view, cx, "v p");
    drag(&view, cx, pos(0., 100.), pos(100., 100.));
    assert_eq!(strokes(&view, cx), [2, 1, 1], "the drawings of the last session are closed");
    drag(&view, cx, pos(50., -30.), pos(50., 30.));
    assert_eq!(strokes(&view, cx), [3, 1, 1], "a stroke that touches one goes into it");
}

#[gpui::test]
fn a_press_without_a_movement_is_a_dot_in_a_drawing_of_the_session_or_nothing(cx: &mut TestAppContext) {
    let (view, cx) = drawing_board(cx);
    let log = events(&view, cx);
    keys(&view, cx, "p");
    click(&view, cx, pos(0., 0.));
    cx.simulate_mouse_down(pos(0., 0.), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(pos(2., 1.), Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(pos(2., 1.), MouseButton::Left, Modifiers::none());
    paint(&view, cx);
    assert!(board_of(&view, cx).nodes.is_empty());
    assert_eq!(steps(&view, cx), (false, false));
    assert!(log.borrow().is_empty());
    drag(&view, cx, pos(0., 0.), pos(100., 0.));
    click(&view, cx, pos(50., 30.));
    assert_eq!(strokes(&view, cx), [2]);
    let doc = board_of(&view, cx);
    let drawing = &doc.drawings[&doc.nodes[0].id];
    let dot = &drawing.strokes[1];
    assert_eq!(dot.points[0], dot.points[1]);
    let svg = drawing.to_svg(doc.nodes[0].rect().size());
    let (x, y) = (dot.points[0].x, dot.points[0].y);
    assert!(svg.contains(&format!(r#"d="M{x:.1} {y:.1} L{x:.1} {y:.1}""#)), "{svg}");
    assert_eq!(*log.borrow(), ["changed", "changed"]);
    keys(&view, cx, "v p");
    click(&view, cx, pos(50., 30.));
    assert_eq!(strokes(&view, cx), [2], "a dot goes only into a drawing of the session");
}

#[gpui::test]
fn a_click_beside_the_ink_reaches_the_card_behind_the_drawing(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    view.update(cx, |view, cx| view.set_drawing_folder("Ink".to_owned(), cx));
    place(&view, cx, camera());
    click(&view, cx, pos(150., 150.));
    keys(&view, cx, "p");
    stroke_through(&view, cx, &[(-20., -20.), (60., -20.), (120., -20.), (120., 50.), (120., 120.)], &[]);
    let drawing = board_of(&view, cx).nodes[2].clone();
    assert!(drawing.rect().contains(Vec2::new(50., 50.)));
    keys(&view, cx, "v");
    click(&view, cx, pos(50., 50.));
    assert_eq!(selected(&view, cx), [one]);
    click(&view, cx, pos(122., 50.));
    assert_eq!(selected(&view, cx), [drawing.id]);
}

#[gpui::test]
fn shift_draws_a_straight_line_in_steps_of_45_degrees(cx: &mut TestAppContext) {
    let (view, cx) = drawing_board(cx);
    keys(&view, cx, "p");
    stroke_through(&view, cx, &[(0., -200.), (50., -170.), (100., -195.)], &[false, false, true]);
    stroke_through(&view, cx, &[(0., 0.), (50., 30.), (100., 100.)], &[false, true, false]);
    stroke_through(&view, cx, &[(0., 220.), (100., 280.)], &[false, true]);
    let doc = board_of(&view, cx);
    // The cards were not sized: a point of the drawing is its card's corner plus the point.
    let line = |i: usize| {
        let node = &doc.nodes[i];
        let drawing = &doc.drawings[&node.id];
        let at = |p: Vec2| node.rect().min + (p - drawing.view.min);
        (drawing.strokes[0].smooth, drawing.strokes[0].points.iter().map(|&p| at(p)).collect::<Vec<_>>())
    };
    let (smooth, points) = line(0);
    assert!(!smooth);
    assert_eq!(points.len(), 2);
    assert!((points[1].y - points[0].y).abs() < 0.01 && (points[1].x - 100.).abs() < 0.2, "{points:?}");
    assert!(line(1).0, "shift let go before the end draws by hand");
    let (_, points) = line(2);
    assert_eq!(points[1] - points[0], Vec2::new(100., 60.), "30 degrees is no step");
}
