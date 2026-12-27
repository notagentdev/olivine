use gpui::{Entity, Modifiers, ScrollDelta, ScrollWheelEvent, TestAppContext, TouchPhase, VisualTestContext};

use super::*;
use crate::layout::{HEADING_SCALE, MAX_TEXT_WIDTH};

const WIDTH: f32 = 1600.;
const HEIGHT: f32 = 600.;

fn paint(cx: &mut VisualTestContext) {
    cx.update(|_, _| {});
    cx.run_until_parked();
}

fn sizes(view: &Entity<Editor>, cx: &mut TestAppContext) -> (Pixels, Pixels, Pixels) {
    view.read_with(cx, |editor, _| {
        let layout = editor.layout.borrow();
        (
            layout.shaped_font_size(0).expect("the heading was shaped"),
            layout.shaped_font_size(1).expect("the body was shaped"),
            editor.column.get().size.width,
        )
    })
}

#[gpui::test]
fn note_scale_changes_shapes_and_column_width_once(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, cx| Editor::new("# Heading\nBody".into(), cx));
    cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
    paint(cx);
    assert_eq!(view.read_with(cx, |editor, _| editor.scale()), 1.);
    let heading = FONT_TEXT * HEADING_SCALE[0];
    assert_eq!(sizes(&view, cx), (heading, FONT_TEXT, px(MAX_TEXT_WIDTH)));

    timing::take();
    view.update(cx, |editor, cx| editor.set_scale(2., cx));
    paint(cx);
    assert_eq!(sizes(&view, cx), (heading * 2., FONT_TEXT * 2., px(MAX_TEXT_WIDTH * 2.)));
    assert_eq!(timing::count("shape"), 2);

    timing::take();
    view.update(cx, |editor, cx| editor.set_scale(2., cx));
    paint(cx);
    assert_eq!(timing::count("shape"), 0);
}

#[gpui::test]
fn any_scale_is_taken_and_one_line_fields_ignore_it(cx: &mut TestAppContext) {
    let (note, cx) = cx.add_window_view(|_, cx| Editor::new("note".into(), cx));
    note.update(cx, |editor, cx| {
        for (requested, expected) in
            [(0.1, 0.1), (10., 10.), (f32::NAN, 10.), (0., 10.), (-1., 10.), (f32::INFINITY, 10.)]
        {
            editor.set_scale(requested, cx);
            assert_eq!(editor.scale(), expected);
        }
    });

    let (field, cx) = cx.add_window_view(|_, cx| Editor::single_line("field".into(), "", cx));
    cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
    paint(cx);
    let measure = |cx: &mut TestAppContext| {
        field.read_with(cx, |editor, _| (editor.layout.borrow().shaped_font_size(0), editor.column.get().size.width))
    };
    let before = measure(cx);
    assert!(before.0.is_some());
    field.update(cx, |editor, cx| {
        editor.set_scale(2., cx);
        assert_eq!(editor.scale(), 1.);
    });
    paint(cx);
    assert_eq!(measure(cx), before);
}

#[gpui::test]
fn vertical_centering_shifts_hit_tests_and_still_allows_scrolling(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, cx| Editor::new("one\ntwo".into(), cx));
    cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
    paint(cx);
    let origin = |cx: &mut TestAppContext| view.read_with(cx, |editor, _| editor.text_origin(editor.column.get()));
    assert_eq!(origin(cx).y, px(PADDING));

    view.update(cx, |editor, cx| {
        editor.set_center_vertically(true, cx);
        editor.move_to_end(cx);
    });
    paint(cx);
    let at = origin(cx);
    let height = view.read_with(cx, |editor, _| editor.layout.borrow().height());
    assert_eq!(at.y, (px(HEIGHT) - height) / 2.);
    cx.simulate_click(at + point(px(0.), px(1.)), Modifiers::default());
    assert_eq!(view.read_with(cx, |editor, _| editor.cursor()), 0);

    view.update(cx, |editor, cx| editor.set_text("a line\n".repeat(60), cx));
    paint(cx);
    assert_eq!(origin(cx).y, px(PADDING));
    cx.simulate_event(ScrollWheelEvent {
        position: point(px(WIDTH / 2.), px(HEIGHT / 2.)),
        delta: ScrollDelta::Pixels(point(px(0.), px(-100.))),
        modifiers: Modifiers::default(),
        touch_phase: TouchPhase::Moved,
    });
    paint(cx);
    assert_eq!(view.read_with(cx, |editor, _| editor.scroll_top()), 100.);
    assert_eq!(origin(cx).y, px(PADDING - 100.));
}
