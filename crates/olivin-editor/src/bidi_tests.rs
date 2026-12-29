//! Where the carets of a line of two scripts stand, and the side a line stands
//! on when its script is read from the right.

use gpui::{TestAppContext, TextAlign, point, px};
use unicode_segmentation::UnicodeSegmentation;

use crate::{
    bidi::{Carets, Direction, Edge, levels},
    ui_tests::{focus, open, paint},
};

/// The carets of one row of `end` bytes, built from its glyphs as they were
/// drawn from left to right: `(the byte it comes from, its left, its right, and
/// whether it is read from the right)`.
fn carets(end: usize, glyphs: &[(usize, f32, f32, bool)]) -> Carets {
    let edges = glyphs
        .iter()
        .map(|&(offset, left, right, right_to_left)| Edge { offset, left: px(left), right: px(right), right_to_left })
        .collect();
    Carets::of(vec![(0, end, edges)])
}

#[test]
fn the_direction_of_a_line_is_that_of_its_first_strong_character() {
    for text in ["", "123", " 42 ", "   ", "hello", "a1 b2", "١٢٣", "١٢٣ abc", "... 42"] {
        assert_eq!(Direction::of(text), Direction::LeftToRight, "{text:?} is read left to right");
    }
    for text in ["שלום", "שלום hello", "مرحبا", "123 שלום", "\u{64B}שלום"] {
        assert_eq!(Direction::of(text), Direction::RightToLeft, "{text:?} is read right to left");
    }
    assert_eq!(Direction::of("hello שלום"), Direction::LeftToRight);
}

#[test]
fn the_level_of_every_byte_says_the_side_it_is_drawn_from() {
    assert_eq!(levels("abc"), vec![false; 3]);
    // Arabic-Indic digits are numbers, not a script read from the right.
    assert_eq!(levels("١٢٣ abc"), vec![false; 10]);
    // In "שלום, ١٢٣." the letters, the comma and the space between them and the
    // numbers are read from the right, the three digits keep their own order,
    // and the full stop stays on the side of the line.
    let hebrew_and_numbers =
        [true, true, true, true, true, true, true, true, true, true, false, false, false, false, false, false, true];
    assert_eq!(levels("שלום, ١٢٣."), hebrew_and_numbers);
}

#[test]
fn a_number_inside_a_line_read_to_the_left_keeps_its_carets_on_its_left() {
    // "שלום ١٢٣": the text system draws the three digits first, in the order
    // they are written, then the letters of the word the other way round.
    let carets = carets(
        15,
        &[
            (9, 0., 10., false),
            (11, 10., 20., false),
            (13, 20., 30., false),
            (8, 30., 40., true),
            (6, 40., 50., true),
            (4, 50., 60., true),
            (2, 60., 70., true),
            (0, 70., 80., true),
        ],
    );
    assert!(!carets.is_left_to_right());
    // Every digit starts from its left edge, in the order it is read.
    assert_eq!(carets.x(9), Some(px(0.)));
    assert_eq!(carets.x(11), Some(px(10.)));
    assert_eq!(carets.x(13), Some(px(20.)));
    // The letters are drawn from the right, so their carets stand at their
    // right edge.
    assert_eq!(carets.x(8), Some(px(40.)));
    assert_eq!(carets.x(6), Some(px(50.)));
    assert_eq!(carets.x(4), Some(px(60.)));
    assert_eq!(carets.x(2), Some(px(70.)));
    assert_eq!(carets.x(0), Some(px(80.)));
    // The end of the line stands after the last digit read, at its right edge.
    assert_eq!(carets.x(15), Some(px(30.)));
    // The three digits stand next to each other: one rectangle covers them all.
    assert_eq!(carets.rects(0, 9, 15), vec![(px(0.), px(30.))]);
}

#[test]
fn a_line_read_to_the_right_keeps_the_columns_of_the_text_system() {
    let carets = carets(6, &[(0, 0., 10., false), (2, 10., 20., false), (4, 20., 30., false)]);
    assert!(carets.is_left_to_right());
    assert_eq!(carets.x(0), Some(px(0.)));
    assert_eq!(carets.x(2), Some(px(10.)));
    assert_eq!(carets.x(4), Some(px(20.)));
    // The caret after the last letter closes the row at its right edge.
    assert_eq!(carets.x(6), Some(px(30.)));
    assert_eq!(carets.index(0, px(9.)), 2);
    assert_eq!(carets.index(0, px(31.)), 6);
}

#[test]
fn a_line_read_to_the_left_puts_its_carets_where_reading_starts() {
    // Letters of a script read from the right, drawn left to right in the order
    // they are read: the first byte of the line is the glyph furthest right.
    let carets = carets(6, &[(4, 0., 10., true), (2, 10., 20., true), (0, 20., 30., true)]);
    assert!(!carets.is_left_to_right());
    assert_eq!(carets.x(0), Some(px(30.)));
    assert_eq!(carets.x(2), Some(px(20.)));
    assert_eq!(carets.x(4), Some(px(10.)));
    // The end of the text stands at the left edge of the letter read last.
    assert_eq!(carets.x(6), Some(px(0.)));
    assert_eq!(carets.index(0, px(21.)), 2);
}

#[test]
fn a_selection_inside_a_line_read_to_the_left_is_one_rectangle() {
    let carets = carets(6, &[(4, 0., 10., true), (2, 10., 20., true), (0, 20., 30., true)]);
    // The letter in the middle of the line is the second one read.
    assert_eq!(carets.rects(0, 2, 4), vec![(px(10.), px(20.))]);
    assert_eq!(carets.rects(0, 0, 6), vec![(px(0.), px(30.))]);
    assert_eq!(carets.rects(0, 4, 6), vec![(px(0.), px(10.))]);
}

#[test]
fn a_step_across_a_line_read_to_the_left_goes_the_way_the_eye_reads() {
    let carets = carets(6, &[(4, 0., 10., true), (2, 10., 20., true), (0, 20., 30., true)]);
    assert_eq!(carets.neighbour(0, 0, false), Some(2));
    assert_eq!(carets.neighbour(0, 2, false), Some(4));
    assert_eq!(carets.neighbour(0, 4, false), Some(6));
    assert_eq!(carets.neighbour(0, 6, false), None);
    assert_eq!(carets.neighbour(0, 6, true), Some(4));
    assert_eq!(carets.neighbour(0, 0, true), None);
}

#[test]
fn a_selection_across_a_change_of_direction_is_one_rectangle_per_run() {
    // "ab", then two letters read from the right: they are drawn as "ab", then
    // the two letters the other way round, so the bytes run 0, 1, 4, 2.
    let carets = carets(6, &[(0, 0., 10., false), (1, 10., 20., false), (4, 20., 30., true), (2, 30., 40., true)]);
    assert!(!carets.is_left_to_right());
    assert_eq!(carets.x(2), Some(px(40.)));
    assert_eq!(carets.x(4), Some(px(30.)));
    // The end of the text stands at the left edge of the letter read last.
    assert_eq!(carets.x(6), Some(px(20.)));
    // The two letters read from the right stand next to each other.
    assert_eq!(carets.rects(0, 2, 6), vec![(px(20.), px(40.))]);
    // A selection that crosses the change of direction has one run on each side.
    assert_eq!(carets.rects(0, 1, 4), vec![(px(10.), px(20.)), (px(30.), px(40.))]);
}

#[gpui::test]
fn a_paragraph_of_a_script_read_to_the_right_stands_at_the_right(cx: &mut TestAppContext) {
    let (view, cx) = open("שלום עולם", cx);
    let (align, x) =
        view.read_with(cx, |view, _| (view.layout.borrow().paragraph_align(0), view.layout.borrow().caret(0).x));
    assert_eq!(align, Some(TextAlign::Right));
    let (view, cx) = open("hello world", cx);
    let (side, left) =
        view.read_with(cx, |view, _| (view.layout.borrow().paragraph_align(0), view.layout.borrow().caret(0).x));
    assert_eq!(side, Some(TextAlign::Left));
    assert!(x > left + px(300.), "the Hebrew line starts at {x:?}, the Latin one at {left:?}");
}

#[gpui::test]
fn a_line_of_numbers_stands_at_the_left_of_the_note(cx: &mut TestAppContext) {
    // Arabic-Indic digits are numbers, not a script read from the right.
    let (view, cx) = open("١٢٣ 456", cx);
    view.read_with(cx, |view, _| assert_eq!(view.layout.borrow().paragraph_align(0), Some(TextAlign::Left)));
}

#[gpui::test]
fn a_paragraph_written_in_a_script_read_to_the_right_keeps_the_side_the_note_gives_it(cx: &mut TestAppContext) {
    let (view, cx) = open("<div align=\"center\">שלום</div>\n\nend", cx);
    view.read_with(cx, |view, _| {
        let layout = view.layout.borrow();
        assert_eq!(layout.paragraph_align(0), Some(TextAlign::Center));
        assert_eq!(layout.paragraph_text(0), Some("שלום"));
    });
}

#[gpui::test]
fn a_click_on_a_line_read_to_the_right_lands_between_its_bytes(cx: &mut TestAppContext) {
    // The line stands at the right, so the point of a caret is the point of the
    // glyph at it once the side it stands on is taken off.
    let (view, cx) = open("שלום", cx);
    let text = view.read_with(cx, |view, _| view.text().to_owned());
    view.read_with(cx, |view, _| {
        let layout = view.layout.borrow();
        for offset in (0..=text.len()).filter(|offset| text.is_char_boundary(*offset)) {
            let point = layout.caret(offset) + point(px(0.), px(2.));
            assert_eq!(layout.index_for_point(point), offset, "{offset} of {text:?}");
        }
    });
}

#[gpui::test]
fn typing_at_the_end_of_a_line_read_to_the_right_keeps_its_bytes(cx: &mut TestAppContext) {
    let (view, cx) = open("שלום", cx);
    focus(&view, cx);
    cx.simulate_keystrokes("end");
    cx.simulate_input("x");
    paint(&view, cx);
    let text = view.read_with(cx, |view, _| view.text().to_owned());
    assert_eq!(text, "שלוםx");
    view.read_with(cx, |view, _| {
        assert_eq!(view.layout.borrow().paragraph_align(0), Some(TextAlign::Right));
    });
}

#[gpui::test]
fn wrapped_mixed_direction_movement_stays_on_grapheme_boundaries(cx: &mut TestAppContext) {
    let source = "abc שלום, 123! a\u{301} ".repeat(16);
    let boundaries: Vec<usize> = source.grapheme_indices(true).map(|(at, _)| at).chain([source.len()]).collect();
    let (view, cx) = open(&source, cx);
    focus(&view, cx);
    let (first, last) = view.read_with(cx, |view, _| {
        let layout = view.layout.borrow();
        (layout.caret(0), layout.caret(source.len()))
    });
    assert!(last.y > first.y, "the paragraph must wrap");
    let mut visited = Vec::new();
    for start in [0, source.len() - "abc שלום, 123! a\u{301} ".len()] {
        view.update(cx, |view, cx| view.move_to(start, cx));
        paint(&view, cx);
        for key in ["right", "left", "right", "left"] {
            for _ in 0..30 {
                cx.simulate_keystrokes(key);
                paint(&view, cx);
                let at = view.read_with(cx, |view, _| view.buffer.cursor());
                assert!(boundaries.contains(&at), "{key} landed inside a grapheme at {at}");
                visited.push(at);
            }
        }
    }
    assert!(visited.iter().any(|at| *at >= "abc שלום, 123!".len()));
    assert_eq!(view.read_with(cx, |view, _| view.text().to_owned()), source);
}

#[gpui::test]
fn a_line_of_two_scripts_steps_one_byte_at_a_time_where_it_is_drawn_in_order(cx: &mut TestAppContext) {
    // The text system of the tests draws every glyph where it was written, so
    // the arrows keep the steps of the bytes and the bytes stay where they are.
    let (view, cx) = open("abc שלום def", cx);
    focus(&view, cx);
    let mut seen = Vec::new();
    for _ in 0..4 {
        cx.simulate_keystrokes("right");
        seen.push(view.read_with(cx, |view, _| view.buffer.cursor()));
    }
    assert_eq!(seen, [1, 2, 3, 4]);
    let text = view.read_with(cx, |view, _| view.text().to_owned());
    assert_eq!(text, "abc שלום def");
}
