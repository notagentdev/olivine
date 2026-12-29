//! `secondary-d`: the next place of the selection becomes one more selection.

use std::ops::Range;

use gpui::{Entity, TestAppContext, VisualTestContext};

use crate::{
    Editor, Mode,
    carets::Caret,
    ui_tests::{focus, open, open_input, paint},
};

fn press(view: &Entity<Editor>, cx: &mut VisualTestContext, keys: &str) {
    paint(view, cx);
    cx.simulate_keystrokes(keys);
    paint(view, cx);
}

fn install(view: &Entity<Editor>, cx: &mut VisualTestContext, ranges: &[(usize, usize)]) {
    view.update(cx, |view, cx| {
        view.buffer.set_carets(ranges.iter().map(|&(anchor, head)| Caret::new(anchor, head)).collect());
        cx.notify();
    });
    cx.update(|window, _| window.refresh());
    paint(view, cx);
}

fn selections(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<Range<usize>> {
    view.read_with(cx, |view, _| view.selections())
}

fn main_selection(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Option<Range<usize>> {
    view.read_with(cx, |view, _| view.buffer.selection())
}

fn text(view: &Entity<Editor>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, _| view.text().to_owned())
}

#[gpui::test]
fn the_first_press_takes_the_word_and_later_ones_the_next_place(cx: &mut TestAppContext) {
    let (view, cx) = open("alpha beta alpha gamma alpha", cx);
    focus(&view, cx);
    press(&view, cx, "secondary-d");
    assert_eq!(selections(&view, cx), [0..5]);
    assert_eq!(main_selection(&view, cx), Some(0..5));
    press(&view, cx, "secondary-d");
    assert_eq!(selections(&view, cx), [0..5, 11..16]);
    assert_eq!(main_selection(&view, cx), Some(11..16));
    press(&view, cx, "secondary-d");
    assert_eq!(selections(&view, cx), [0..5, 11..16, 23..28]);
    assert_eq!(main_selection(&view, cx), Some(23..28));
    // Every place is selected, so a further press adds nothing.
    let version = view.read_with(cx, |view, _| view.buffer.version());
    press(&view, cx, "secondary-d");
    assert_eq!(selections(&view, cx), [0..5, 11..16, 23..28]);
    view.read_with(cx, |view, _| assert_eq!(view.buffer.version(), version));
}

#[gpui::test]
fn the_word_just_before_the_caret_counts_and_no_word_selects_nothing(cx: &mut TestAppContext) {
    let (view, cx) = open("alpha beta", cx);
    focus(&view, cx);
    // The caret after the word still belongs to it.
    install(&view, cx, &[(5, 5)]);
    press(&view, cx, "secondary-d");
    assert_eq!(selections(&view, cx), [0..5]);
    // Between two spaces there is no word, so nothing is selected.
    view.update(cx, |view, cx| view.set_text("alpha  beta".into(), cx));
    focus(&view, cx);
    install(&view, cx, &[(6, 6)]);
    press(&view, cx, "secondary-d");
    assert_eq!(selections(&view, cx), [6..6]);
    assert_eq!(main_selection(&view, cx), None);
}

#[gpui::test]
fn typing_reaches_every_place_as_one_step_of_undo(cx: &mut TestAppContext) {
    let (view, cx) = open("cat dog cat dog", cx);
    focus(&view, cx);
    press(&view, cx, "secondary-d");
    press(&view, cx, "secondary-d");
    assert_eq!(selections(&view, cx), [0..3, 8..11]);
    view.read_with(cx, |view, _| assert_eq!(view.buffer.undo_depth(), 0));
    cx.simulate_input("z");
    assert_eq!(text(&view, cx), "z dog z dog");
    assert_eq!(selections(&view, cx), [1..1, 7..7]);
    view.read_with(cx, |view, _| assert_eq!(view.buffer.undo_depth(), 1));
    paint(&view, cx);
    cx.simulate_keystrokes("secondary-z");
    assert_eq!(text(&view, cx), "cat dog cat dog");
    assert_eq!(selections(&view, cx).len(), 1);
    view.read_with(cx, |view, _| assert_eq!(view.buffer.undo_depth(), 0));
}

#[gpui::test]
fn whole_characters_of_any_script_are_selected_and_replaced(cx: &mut TestAppContext) {
    let (view, cx) = open("héllo wörld héllo", cx);
    focus(&view, cx);
    press(&view, cx, "secondary-d");
    press(&view, cx, "secondary-d");
    assert_eq!(selections(&view, cx), [0..6, 14..20]);
    let source = text(&view, cx);
    for range in selections(&view, cx) {
        assert!(source.is_char_boundary(range.start) && source.is_char_boundary(range.end));
    }
    cx.simulate_input("x");
    assert_eq!(text(&view, cx), "x wörld x");
    paint(&view, cx);
    cx.simulate_keystrokes("secondary-z");
    assert_eq!(text(&view, cx), "héllo wörld héllo");
    // Two-byte letters of a script without case.
    view.update(cx, |view, cx| view.set_text("αβγ αβγ".into(), cx));
    focus(&view, cx);
    paint(&view, cx);
    press(&view, cx, "secondary-d");
    press(&view, cx, "secondary-d");
    assert_eq!(selections(&view, cx), [0..6, 7..13]);
}

#[gpui::test]
fn the_search_wraps_once_and_never_adds_a_place_that_is_selected(cx: &mut TestAppContext) {
    let (view, cx) = open("a b a b a", cx);
    focus(&view, cx);
    install(&view, cx, &[(8, 9)]);
    press(&view, cx, "secondary-d");
    assert_eq!(selections(&view, cx), [0..1, 8..9]);
    assert_eq!(main_selection(&view, cx), Some(0..1));
    // Once wrapped, the search goes forward from the start again.
    press(&view, cx, "secondary-d");
    assert_eq!(selections(&view, cx), [0..1, 4..5, 8..9]);
    assert_eq!(main_selection(&view, cx), Some(4..5));
}

#[gpui::test]
fn partial_grapheme_matches_are_skipped_through_wrap_and_undo(cx: &mut TestAppContext) {
    for (source, first, last, replaced) in
        [("a a\u{301} a", 0..1, 6..7, "x a\u{301} x"), ("👩 👩‍💻 👩", 0..4, 17..21, "x 👩‍💻 x")]
    {
        let (view, cx) = open(source, cx);
        focus(&view, cx);
        install(&view, cx, &[(first.start, first.end)]);
        press(&view, cx, "secondary-d");
        assert_eq!(selections(&view, cx), [first.clone(), last.clone()]);
        assert_eq!(main_selection(&view, cx), Some(last.clone()));
        press(&view, cx, "secondary-d");
        assert_eq!(selections(&view, cx), [first, last.clone()]);
        assert_eq!(main_selection(&view, cx), Some(last));
        cx.simulate_input("x");
        assert_eq!(text(&view, cx), replaced);
        paint(&view, cx);
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(text(&view, cx), source);
        view.read_with(cx, |view, _| assert_eq!(view.buffer.undo_depth(), 0));
    }
}

#[gpui::test]
fn selections_that_are_here_stay_and_a_new_one_joins_them(cx: &mut TestAppContext) {
    let (view, cx) = open("cat dog cat dog cat", cx);
    focus(&view, cx);
    install(&view, cx, &[(8, 11), (0, 3)]);
    press(&view, cx, "secondary-d");
    assert_eq!(selections(&view, cx), [0..3, 8..11, 16..19]);
    assert_eq!(main_selection(&view, cx), Some(16..19));
    assert_eq!(text(&view, cx), "cat dog cat dog cat");
}

#[gpui::test]
fn reading_mode_takes_no_selection(cx: &mut TestAppContext) {
    let (view, cx) = open("alpha beta alpha", cx);
    focus(&view, cx);
    view.update(cx, |view, cx| view.set_mode(Mode::Reading, cx));
    paint(&view, cx);
    press(&view, cx, "secondary-d");
    assert_eq!(selections(&view, cx), [0..0]);
    view.update(cx, |view, cx| view.set_mode(Mode::Source, cx));
    press(&view, cx, "secondary-d");
    assert_eq!(selections(&view, cx), [0..5]);
}

#[gpui::test]
fn a_single_line_field_keeps_the_key_for_itself(cx: &mut TestAppContext) {
    let (field, cx) = open_input("alpha alpha", "", cx);
    focus(&field, cx);
    press(&field, cx, "secondary-d");
    assert_eq!(selections(&field, cx), [0..0]);
    assert_eq!(text(&field, cx), "alpha alpha");
}

#[gpui::test]
fn an_empty_note_and_a_caret_between_marks_do_nothing(cx: &mut TestAppContext) {
    let (view, cx) = open("", cx);
    focus(&view, cx);
    press(&view, cx, "secondary-d");
    assert_eq!(selections(&view, cx), [0..0]);
    view.update(cx, |view, cx| view.set_text("() (( ))".into(), cx));
    focus(&view, cx);
    paint(&view, cx);
    press(&view, cx, "secondary-d");
    assert_eq!(selections(&view, cx), [0..0]);
}
