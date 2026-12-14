use gpui::{AnyView, Entity, Modifiers, TestAppContext, VisualTestContext};

use super::*;
use crate::{
    Editor,
    ui_tests::{bench_note, focus, move_caret, open, paint},
};

fn numbers(view: &Entity<Editor>, cx: &mut VisualTestContext, enabled: bool) {
    view.update(cx, |editor, cx| editor.set_options(EditorOptions { line_numbers: enabled, ..editor.options() }, cx));
    paint(view, cx);
}

fn labels(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<(usize, Hsla)> {
    view.read_with(cx, |editor, _| {
        editor
            .layout
            .borrow()
            .number_rows(editor.buffer.cursor(), px(0.), px(600.))
            .map(|(number, _, _, colour)| (number, colour))
            .collect()
    })
}

#[gpui::test]
fn gutter_reserves_exactly_the_number_of_digits(cx: &mut TestAppContext) {
    let (view, cx) = open("text", cx);
    numbers(&view, cx, true);
    let one = view.read_with(cx, |editor, _| editor.layout.borrow().gutter_width()) - GAP;
    assert!(one > px(0.));
    for (count, digits) in [(9, 1.), (99, 2.), (1000, 4.)] {
        let source = vec!["text"; count].join("\n");
        view.update(cx, |editor, cx| editor.set_text(source, cx));
        paint(&view, cx);
        let width = view.read_with(cx, |editor, _| editor.layout.borrow().gutter_width());
        assert!((f32::from(width - (one * digits + GAP))).abs() < 0.1, "{count}: {width:?}");
    }
}

#[gpui::test]
fn wrapping_does_not_repeat_a_number_or_accept_a_click_in_the_gutter(cx: &mut TestAppContext) {
    let (view, cx) = open(&"word ".repeat(12), cx);
    numbers(&view, cx, true);
    move_caret(&view, cx, 20);
    for width in (160..=520).step_by(10).map(|width| width as f32) {
        cx.simulate_resize(size(px(width), px(600.)));
        cx.draw(point(px(0.), px(0.)), size(px(width), px(600.)), |_, _| AnyView::from(view.clone()));
        if view.read_with(cx, |editor, _| {
            let layout = editor.layout.borrow();
            layout.paragraphs.first().is_some_and(|p| (p.height / p.line_height - 3.).abs() < 0.01)
        }) {
            assert_eq!(labels(&view, cx).len(), 1);
            let at = view.read_with(cx, |editor, _| {
                let left = editor.column.get().left();
                point(left - GAP, px(40.))
            });
            cx.update(|window, _| window.refresh());
            cx.simulate_click(at, Modifiers::none());
            assert_eq!(view.read_with(cx, |editor, _| editor.buffer.cursor()), 20);
            return;
        }
    }
    panic!("the line did not wrap to three rows");
}

#[gpui::test]
fn folds_keep_source_numbers_and_only_editing_modes_number_lines(cx: &mut TestAppContext) {
    let source = "one\ntwo\n# fold\nfour\nfive\nsix\n# seven";
    let (view, cx) = open(source, cx);
    numbers(&view, cx, true);
    view.update(cx, |editor, cx| editor.set_folds(&[source.find("# fold").unwrap()], cx));
    move_caret(&view, cx, source.find("# seven").unwrap());
    paint(&view, cx);
    let (muted, faint) = cx.read(|app| {
        let colours = olivin_ui::theme(app);
        (colours.text_muted, colours.text_faint)
    });
    let expected = [(1, faint), (2, faint), (3, faint), (7, muted)];
    assert_eq!(labels(&view, cx), expected);
    view.update(cx, |editor, cx| editor.set_mode(Mode::Reading, cx));
    paint(&view, cx);
    assert!(labels(&view, cx).is_empty());
    view.update(cx, |editor, cx| editor.set_mode(Mode::Source, cx));
    paint(&view, cx);
    assert_eq!(labels(&view, cx), expected);
}

#[gpui::test]
fn a_drawn_table_has_one_number_even_with_the_caret_in_a_later_cell(cx: &mut TestAppContext) {
    let source = "one\n\n| A | B |\n| --- | --- |\n| c | d |\n| e | f |\n\nlast";
    let (view, cx) = open(source, cx);
    numbers(&view, cx, true);
    move_caret(&view, cx, source.find("f |").unwrap());
    paint(&view, cx);
    let labels = labels(&view, cx);
    assert_eq!(labels.iter().map(|(number, _)| *number).collect::<Vec<_>>(), [1, 2, 3, 7, 8]);
    assert_eq!(labels[2].1, cx.read(|app| olivin_ui::theme(app).text_muted));
}

#[gpui::test]
fn nested_items_have_guides_only_in_formatted_modes(cx: &mut TestAppContext) {
    let (view, cx) = open("- parent\n  - child\n    - third\n  - last child\n- sibling", cx);
    let rects = |cx: &mut VisualTestContext| {
        cx.update(|window, app| {
            let editor = view.read(app);
            editor
                .layout
                .borrow()
                .guide_rects(editor.text(), px(0.), px(600.), window.text_system())
                .collect::<Vec<_>>()
        })
    };
    move_caret(&view, cx, 3);
    paint(&view, cx);
    let drawn = rects(cx);
    assert_eq!(drawn.len(), 2);
    cx.update(|window, app| {
        let editor = view.read(app);
        let layout = editor.layout.borrow();
        let bottom = drawn[1].bottom();
        let visible = layout.guide_rects(editor.text(), bottom, px(600.), window.text_system());
        assert_eq!(visible.collect::<Vec<_>>(), [drawn[0]]);
    });
    view.read_with(cx, |editor, _| {
        let layout = editor.layout.borrow();
        let paragraphs = &layout.paragraphs;
        for (rect, parent, child, x) in [(drawn[0], 0, 3, 6.), (drawn[1], 1, 2, 30.)] {
            let (parent, child) = (&paragraphs[parent], &paragraphs[child]);
            assert_eq!(rect.left(), px(x));
            assert_eq!(rect.size.width, px(1.));
            assert_eq!(rect.top(), parent.top + (parent.line_height + px(list::DOT)) / 2.);
            assert_eq!(rect.bottom(), child.top + child.height);
        }
    });
    for (mode, count) in [(Mode::Source, 0), (Mode::Reading, 2), (Mode::LivePreview, 2)] {
        view.update(cx, |editor, cx| editor.set_mode(mode, cx));
        paint(&view, cx);
        assert_eq!(rects(cx).len(), count);
    }
    view.update(cx, |editor, cx| {
        editor.set_options(EditorOptions { indentation_guides: false, ..editor.options() }, cx)
    });
    paint(&view, cx);
    assert!(rects(cx).is_empty());
    view.update(cx, |editor, cx| {
        editor.set_options(EditorOptions::default(), cx);
        editor.set_text("- one\n- two\n- three".into(), cx);
    });
    paint(&view, cx);
    assert!(rects(cx).is_empty());
}

#[gpui::test]
#[ignore = "a benchmark, not a test"]
fn typing_with_line_numbers_on(cx: &mut TestAppContext) {
    use std::time::{Duration, Instant};

    let note = bench_note();
    let (view, cx) = open(&note, cx);
    numbers(&view, cx, true);
    focus(&view, cx);
    move_caret(&view, cx, note.len() / 2);
    paint(&view, cx);
    for _ in 0..3 {
        cx.simulate_input("x");
        paint(&view, cx);
    }
    let mut times = [Duration::ZERO; 15];
    for time in &mut times {
        let start = Instant::now();
        cx.simulate_input("x");
        paint(&view, cx);
        *time = start.elapsed();
    }
    times.sort();
    let typed = times[7];
    println!(
        "editor with line numbers: one character typed into {} bytes took {typed:?} (median of {})",
        note.len(),
        times.len()
    );
    assert!(typed < Duration::from_millis(2));
}
