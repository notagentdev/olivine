use std::time::Instant;

use gpui::{Modifiers, TestAppContext};

use super::*;
use crate::ui_tests::{focus, open, paint, point_at};

fn near(actual: Pixels, expected: Pixels) {
    assert!((actual - expected).abs() < px(0.05), "{actual:?} != {expected:?}");
}

#[gpui::test]
fn tabs_stop_at_multiples_of_the_space_advance(cx: &mut TestAppContext) {
    let source = "body        prose\n\tstart\nii\tmore\n\n```\n\tcode\n        spaces\n```";
    let (view, cx) = open(source, cx);
    for mode in [Mode::LivePreview, Mode::Source, Mode::Reading] {
        view.update(cx, |editor, cx| editor.set_mode(mode, cx));
        for columns in [4, 8] {
            view.update(cx, |editor, cx| editor.set_tab_width(columns, cx));
            paint(&view, cx);
            let x = |cx: &mut TestAppContext, offset| point_at(&view, cx, offset).x;
            let code = source.find("\tcode").unwrap();
            let code_space = source.rfind("        spaces").unwrap();
            near(x(cx, code + 1) - x(cx, code), (x(cx, code_space + 8) - x(cx, code_space)) * f32::from(columns) / 8.);
            let spaces = source.find("        prose").unwrap();
            let stop = (x(cx, spaces + 8) - x(cx, spaces)) * f32::from(columns) / 8.;
            let start = source.find("\tstart").unwrap();
            near(x(cx, start + 1) - x(cx, start), stop);
            let letters = source.find("ii\t").unwrap();
            let before = x(cx, letters + 2) - x(cx, letters);
            let after = x(cx, letters + 3) - x(cx, letters);
            near(after, stop * ((before / stop).floor() + 1.));
        }
    }
}

#[gpui::test]
fn a_tab_has_two_click_boundaries_and_one_selected_byte(cx: &mut TestAppContext) {
    let (view, cx) = open("xy\t", cx);
    focus(&view, cx);
    view.update(cx, |editor, cx| editor.set_tab_width(8, cx));
    paint(&view, cx);
    let a = point_at(&view, cx, 2) - point(px(2.), px(0.));
    let b = point_at(&view, cx, 3) - point(px(2.), px(0.));
    for (fraction, expected) in [(0.25, 2), (0.75, 3)] {
        cx.simulate_click(point(a.x + (b.x - a.x) * fraction, a.y), Modifiers::none());
        assert_eq!(view.read_with(cx, |editor, _| editor.cursor()), expected);
    }
    cx.simulate_keystrokes("shift-left");
    assert_eq!(view.read_with(cx, |editor, _| editor.selection()), 2..3);
    view.read_with(cx, |editor, _| {
        let rects = editor.layout.borrow().selection_rects(editor.selection(), point(px(0.), px(0.)));
        assert_eq!(rects.len(), 1);
        near(rects[0].size.width, b.x - a.x);
    });
}

#[gpui::test]
fn any_tab_width_from_one_is_taken_and_reshapes_once(cx: &mut TestAppContext) {
    let (view, cx) = open("one\ttwo", cx);
    assert_eq!(view.read_with(cx, |editor, _| editor.tab_width()), 4);
    for (requested, width, shapes) in [(0, 1, 1), (200, 200, 1), (200, 200, 0)] {
        timing::take();
        view.update(cx, |editor, cx| editor.set_tab_width(requested, cx));
        paint(&view, cx);
        assert_eq!(view.read_with(cx, |editor, _| editor.tab_width()), width);
        assert_eq!(timing::count("shape"), shapes);
    }
}

#[gpui::test]
#[ignore = "a benchmark, not a test"]
fn typing_at_the_end_of_a_big_note_with_tabs_is_fast(cx: &mut TestAppContext) {
    let note: String = crate::ui_tests::bench_note().lines().map(|line| format!("\t{line}\n")).collect();
    let (view, cx) = open(&note, cx);
    view.update(cx, |editor, cx| {
        editor.set_mode(Mode::Source, cx);
        editor.move_to_end(cx);
    });
    focus(&view, cx);
    paint(&view, cx);
    timing::take();
    let start = Instant::now();
    cx.simulate_input("x");
    paint(&view, cx);
    let elapsed = start.elapsed();
    let stages = timing::take();
    println!(
        "editor: one character typed at the end of {} bytes with tabs took {elapsed:?} ({:?} in layout syntax)",
        note.len(),
        timing::of(&stages, "syntax")
    );
    assert_eq!(view.read_with(cx, |editor, _| editor.text().len()), note.len() + 1);
}
