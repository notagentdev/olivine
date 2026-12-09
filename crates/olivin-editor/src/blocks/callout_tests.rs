//! What a callout draws in a headless window: the box of its kind, the colour of
//! its title, the type of a callout that has none of its own, and the words it
//! says about each kind.

use gpui::{AnyView, Entity, Modifiers, Pixels, TestAppContext, VisualTestContext, point, px, size};

use super::*;
use crate::{Editor, PADDING};

/// The editor fills the window, so window coordinates are view coordinates.
const WIDTH: f32 = 800.0;
const HEIGHT: f32 = 600.0;

/// A view of `text` in its own window, drawn once.
fn open<'a>(source: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
    cx.update(crate::init);
    let (view, cx) = cx.add_window_view(|_, cx| Editor::new(source.to_owned(), cx));
    cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
    paint(&view, cx);
    (view, cx)
}

/// Draws one frame.
fn paint(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.0), px(0.0)), size(px(WIDTH), px(HEIGHT)), |_, _| AnyView::from(view.clone()));
}

/// Focuses the editor and draws, which registers its input handler.
fn focus(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    let handle = view.read_with(cx, |view, _| view.focus_handle.clone());
    cx.update(|window, _| window.focus(&handle));
    paint(view, cx);
}

fn heights(view: &Entity<Editor>, cx: &mut TestAppContext) -> Vec<Pixels> {
    view.read_with(cx, |view, _| view.layout.borrow().paragraph_heights())
}

/// The top of the paragraph at `index`, in document pixels.
fn top(view: &Entity<Editor>, cx: &mut TestAppContext, index: usize) -> Pixels {
    heights(view, cx).into_iter().take(index).fold(px(0.), |top, height| top + height)
}

fn caret(view: &Entity<Editor>, cx: &mut TestAppContext) -> usize {
    view.read_with(cx, |view, _| view.buffer.cursor())
}

/// Clicks `x` pixels from the left of the column and `y` pixels from the top of
/// the paragraph at `index`.
fn click_at(view: &Entity<Editor>, cx: &mut VisualTestContext, index: usize, x: Pixels, y: Pixels) {
    let (left, column_top) = view.read_with(cx, |view, _| {
        let column = view.column.get();
        (column.left(), column.top())
    });
    let at = point(left + x, column_top + px(PADDING) + top(view, cx, index) + y);
    cx.simulate_click(at, Modifiers::none());
}

/// Clicks the chevron at the right end of the title line of the callout at
/// `index`, which folds and unfolds its body.
fn click_chevron(view: &Entity<Editor>, cx: &mut VisualTestContext, index: usize) {
    let width = view.read_with(cx, |view, _| view.column.get().size.width);
    click_at(view, cx, index, width - PAD - ICON_SIZE / 2., px(8.));
}

/// Moves the caret to the end of the note, off the callout.
fn caret_away(view: &Entity<Editor>, cx: &mut TestAppContext) {
    view.update(cx, |view, cx| view.move_to_end(cx));
}

/// The text drawn for the paragraph at `index`: `None` when it draws none.
fn drawn(view: &Entity<Editor>, cx: &mut TestAppContext, index: usize) -> Option<String> {
    view.read_with(cx, |view, _| view.layout.borrow().paragraph_text(index).map(str::to_owned))
}

fn inset(view: &Entity<Editor>, cx: &mut TestAppContext, index: usize) -> Pixels {
    view.read_with(cx, |view, _| view.layout.borrow().inset(index))
}

fn right(view: &Entity<Editor>, cx: &mut TestAppContext, index: usize) -> Pixels {
    view.read_with(cx, |view, _| view.layout.borrow().right(index))
}

fn bars(view: &Entity<Editor>, cx: &mut TestAppContext, index: usize) -> usize {
    view.read_with(cx, |view, _| view.layout.borrow().bars(index))
}

/// The faces of the paragraph at `index`.
fn faces(view: &Entity<Editor>, cx: &mut TestAppContext, index: usize) -> Vec<(Range<usize>, Face)> {
    view.read_with(cx, |view, _| view.layout.borrow().faces(index).to_vec())
}

/// The boxes the callout drew, by the start of the line they belong to.
fn boxes(view: &Entity<Editor>, cx: &mut TestAppContext) -> Vec<(usize, Callout, bool, bool)> {
    view.read_with(cx, |view, _| {
        view.state
            .borrow()
            .callout
            .boxes
            .iter()
            .flat_map(|(start, boxes)| boxes.iter().map(|boxed| (*start, boxed.callout, boxed.top, boxed.bottom)))
            .collect()
    })
}

#[gpui::test]
fn the_title_of_a_callout_is_drawn_in_the_colour_of_its_type(cx: &mut TestAppContext) {
    let (view, cx) = open("> [!tip] A title\n> body\n\nafter", cx);
    caret_away(&view, cx);
    paint(&view, cx);

    // The line of the title is the type and the title, without its markup.
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("A title"));
    // Its colour is the cyan of a tip, bold, over the whole title.
    let faces = faces(&view, cx, 0);
    let tip = faces.iter().any(|(_, face)| face.tone == Tone::Hue(Hue::Cyan) && face.bold);
    assert!(tip, "the title of a tip is cyan and bold: {faces:?}");
    // The box stands where a quote bar would be, and it leaves 12 inside: the
    // title keeps room for its icon as well, the body does not.
    assert_eq!(inset(&view, cx, 0), PAD + ICON_SIZE + GAP);
    assert_eq!(inset(&view, cx, 1), PAD);
    assert_eq!(bars(&view, cx, 0), 0, "a callout draws no bar");
    assert_eq!(bars(&view, cx, 1), 0);
}

#[gpui::test]
fn every_line_of_a_callout_paints_a_box_of_its_own(cx: &mut TestAppContext) {
    let (view, cx) = open("> [!note] A title\n> one\n> two\n\nafter", cx);
    caret_away(&view, cx);
    paint(&view, cx);

    let mut boxes = boxes(&view, cx);
    boxes.sort_by_key(|(start, ..)| *start);
    let starts: Vec<usize> = boxes.iter().map(|(start, ..)| *start).collect();
    // Three lines of two characters each follow the 17 of the title:
    // `> [!note] A title\n> one\n> two\n`.
    assert_eq!(starts, vec![0, 18, 24], "the title and the two lines of the note: {boxes:?}");
    // One box, round at the top of the first line and at the bottom of the last.
    let flags: Vec<(bool, bool)> = boxes.iter().map(|(_, _, top, bottom)| (*top, *bottom)).collect();
    assert_eq!(flags, vec![(true, false), (false, false), (false, true)], "{flags:?}");
    assert!(boxes.iter().all(|(_, callout, ..)| callout.kind == CalloutKind::Note));
}

#[gpui::test]
fn a_callout_with_no_title_draws_its_type(cx: &mut TestAppContext) {
    let (view, cx) = open("> [!warning]\n> body\n\nafter", cx);
    caret_away(&view, cx);
    paint(&view, cx);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("Warning"));
    let faces = faces(&view, cx, 0);
    assert!(faces.iter().any(|(_, face)| face.tone == Tone::Hue(Hue::Orange)), "{faces:?}");
}

#[gpui::test]
fn the_type_of_a_callout_shows_while_the_caret_is_on_its_line(cx: &mut TestAppContext) {
    let (view, cx) = open("> [!tip] A title\n> body\n\nafter", cx);
    view.update(cx, |view, cx| view.move_to(2, cx));
    paint(&view, cx);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("> [!tip] A title"), "the source shows");
}

#[gpui::test]
fn source_mode_draws_the_source_of_a_callout(cx: &mut TestAppContext) {
    let (view, cx) = open("> [!tip] A title\n> body\n\nafter", cx);
    caret_away(&view, cx);
    view.update(cx, |view, cx| view.set_mode(crate::Mode::Source, cx));
    paint(&view, cx);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("> [!tip] A title"));
    assert_eq!(inset(&view, cx, 0), px(0.), "the source stands where it is written");
}

#[gpui::test]
fn a_quote_is_still_a_quote(cx: &mut TestAppContext) {
    let (view, cx) = open("> quoted\n\nafter", cx);
    caret_away(&view, cx);
    paint(&view, cx);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("quoted"));
    assert_eq!(bars(&view, cx, 0), 1, "a quote keeps its bar");
    assert_eq!(inset(&view, cx, 0), quote::INDENT);
    assert!(boxes(&view, cx).is_empty(), "a quote draws no box");
}

#[gpui::test]
fn a_folded_callout_takes_no_height_for_its_body(cx: &mut TestAppContext) {
    let (view, cx) = open("> [!note]- A title\n> one\n> two\n\nafter", cx);
    caret_away(&view, cx);
    paint(&view, cx);

    let heights = heights(&view, cx);
    assert_eq!(heights.get(1), Some(&px(0.)), "a folded body takes no height: {heights:?}");
    assert_eq!(heights.get(2), Some(&px(0.)));
    assert_eq!(drawn(&view, cx, 1), None, "nothing of a folded body is drawn");
    assert!(heights.first().is_some_and(|height| *height > px(0.)), "the title keeps its height");
}

#[gpui::test]
fn a_plus_after_the_type_starts_a_callout_open(cx: &mut TestAppContext) {
    let (view, cx) = open("> [!note]+ A title\n> one\n\nafter", cx);
    caret_away(&view, cx);
    paint(&view, cx);
    let heights = heights(&view, cx);
    assert!(heights.get(1).is_some_and(|height| *height > px(0.)), "a callout with no fold marker stays open");
}

#[gpui::test]
fn a_click_on_the_title_folds_the_body_and_another_unfolds_it(cx: &mut TestAppContext) {
    let (view, cx) = open("> [!note]- A title\n> one\n\nafter", cx);
    caret_away(&view, cx);
    paint(&view, cx);
    assert_eq!(heights(&view, cx).get(1), Some(&px(0.)), "the callout starts folded");

    focus(&view, cx);
    click_chevron(&view, cx, 0);
    paint(&view, cx);
    let open_again = heights(&view, cx);
    assert!(open_again.get(1).is_some_and(|height| *height > px(0.)), "a click unfolds it: {open_again:?}");

    click_chevron(&view, cx, 0);
    paint(&view, cx);
    assert_eq!(heights(&view, cx).get(1), Some(&px(0.)), "a second click folds it again");
}

#[gpui::test]
fn a_callout_that_carries_no_fold_marker_does_not_fold(cx: &mut TestAppContext) {
    let (view, cx) = open("> [!note] A title\n> one\n\nafter", cx);
    caret_away(&view, cx);
    focus(&view, cx);
    click_chevron(&view, cx, 0);
    paint(&view, cx);
    let heights = heights(&view, cx);
    assert!(heights.get(1).is_some_and(|height| *height > px(0.)), "there is nothing to fold: {heights:?}");
}

#[gpui::test]
fn the_caret_steps_over_a_folded_body(cx: &mut TestAppContext) {
    let (view, cx) = open("> [!note]- A title\n> one\n\nafter", cx);
    caret_away(&view, cx);
    // The end of the title line, and the start of the body just past it.
    let title_end = 18;
    view.update(cx, |view, cx| view.move_to(title_end + 1, cx));
    assert_eq!(caret(&view, cx), title_end, "the caret stops at the end of the title");
}

#[gpui::test]
fn the_caret_in_the_body_unfolds_the_callout(cx: &mut TestAppContext) {
    let (view, cx) = open("> [!note]- A title\n> one\n\nafter", cx);
    caret_away(&view, cx);
    paint(&view, cx);
    assert_eq!(heights(&view, cx).get(1), Some(&px(0.)), "folded to begin with");

    // A selection that reaches into the body unfolds it, since the caret may not
    // stand in a folded body.
    view.update(cx, |view, cx| view.select_all(cx));
    paint(&view, cx);
    let heights = heights(&view, cx);
    assert!(heights.get(1).is_some_and(|height| *height > px(0.)), "the body unfolded: {heights:?}");
}

#[gpui::test]
fn a_fold_survives_a_line_typed_above_it(cx: &mut TestAppContext) {
    let (view, cx) = open("before\n\n> [!note]- A title\n> body\n", cx);
    caret_away(&view, cx);
    paint(&view, cx);
    assert_eq!(heights(&view, cx).get(3), Some(&px(0.)), "folded to begin with");

    // A character typed at the top of the note moves every offset below it.
    focus(&view, cx);
    view.update(cx, |view, cx| view.move_to(0, cx));
    press(&view, cx, "x");
    assert_eq!(view.read_with(cx, |view, _| view.text().to_owned()), "xbefore\n\n> [!note]- A title\n> body\n");
    let heights = heights(&view, cx);
    assert_eq!(heights.get(3), Some(&px(0.)), "the body is still folded: {heights:?}");
}

#[gpui::test]
fn a_fold_survives_a_line_deleted_above_it(cx: &mut TestAppContext) {
    let (view, cx) = open("one\n\n> [!note]- A title\n> body\n", cx);
    caret_away(&view, cx);
    paint(&view, cx);
    assert_eq!(heights(&view, cx).get(3), Some(&px(0.)), "folded to begin with");

    // A backspace at the start of the title takes the blank line above it away.
    focus(&view, cx);
    view.update(cx, |view, cx| view.move_to(5, cx));
    press(&view, cx, "backspace");
    assert_eq!(view.read_with(cx, |view, _| view.text().to_owned()), "one\n> [!note]- A title\n> body\n");
    let heights = heights(&view, cx);
    assert_eq!(heights.get(2), Some(&px(0.)), "the body is still folded: {heights:?}");
}

#[gpui::test]
fn a_click_on_the_title_puts_the_caret_there_and_folds_nothing(cx: &mut TestAppContext) {
    let (view, cx) = open("> [!note]- A title\n> one\n\nafter", cx);
    caret_away(&view, cx);
    focus(&view, cx);
    paint(&view, cx);
    assert_eq!(heights(&view, cx).get(1), Some(&px(0.)), "folded to begin with");

    // A click on the words of the title, not on the chevron at the right end.
    click_at(&view, cx, 0, px(60.), px(8.));
    paint(&view, cx);
    assert_eq!(heights(&view, cx).get(1), Some(&px(0.)), "the body stays folded");
    let pressed = caret(&view, cx);
    assert!(pressed > 5 && pressed <= 18, "the caret stands in the title, at {pressed}");
}

#[gpui::test]
fn a_fold_of_a_callout_that_reads_like_another_is_its_own(cx: &mut TestAppContext) {
    let (view, cx) = open("> [!note]- A title\n> one\n\n> [!note]- A title\n> two\n", cx);
    caret_away(&view, cx);
    paint(&view, cx);

    // Both start folded, and a click on the chevron of the second opens only it.
    focus(&view, cx);
    click_chevron(&view, cx, 3);
    paint(&view, cx);
    let heights = heights(&view, cx);
    assert_eq!(heights.get(1), Some(&px(0.)), "the first callout is still folded: {heights:?}");
    assert!(heights.get(4).is_some_and(|height| *height > px(0.)), "the second callout opened: {heights:?}");
}

#[gpui::test]
fn a_task_in_a_callout_ticks_from_its_box(cx: &mut TestAppContext) {
    let (view, cx) = open("> [!todo] Tasks\n> - [ ] one\n", cx);
    caret_away(&view, cx);
    paint(&view, cx);
    // The box stands in the margin, where the characters it hides were written.
    assert_eq!(drawn(&view, cx, 1).as_deref(), Some("one"));

    focus(&view, cx);
    click_at(&view, cx, 1, px(24.), px(8.));
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |view, _| view.text().to_owned()), "> [!todo] Tasks\n> - [x] one\n");
    assert!(faces(&view, cx, 1).iter().any(|(_, face)| face.struck), "a done task is struck through");

    // One click, one undo step.
    press(&view, cx, "secondary-z");
    assert_eq!(view.read_with(cx, |view, _| view.text().to_owned()), "> [!todo] Tasks\n> - [ ] one\n");
}

#[test]
fn every_kind_of_callout_has_a_name_and_a_place_in_the_palette() {
    let kinds = [
        CalloutKind::Note,
        CalloutKind::Abstract,
        CalloutKind::Info,
        CalloutKind::Todo,
        CalloutKind::Tip,
        CalloutKind::Success,
        CalloutKind::Question,
        CalloutKind::Warning,
        CalloutKind::Failure,
        CalloutKind::Danger,
        CalloutKind::Bug,
        CalloutKind::Example,
        CalloutKind::Quote,
    ];
    for kind in kinds {
        let name = name(kind);
        assert!(name.starts_with(char::is_uppercase), "{name:?} is capitalised");
        assert!(!icon(kind).path().is_empty());
    }
    assert_eq!(tone(CalloutKind::Quote), Tone::Muted, "a quote callout is the muted colour");
    assert!(hue(CalloutKind::Quote).is_none());
    assert_eq!(hue(CalloutKind::Tip), Some(Hue::Cyan));
    assert_eq!(hue(CalloutKind::Danger), Some(Hue::Red));
    assert_eq!(hue(CalloutKind::Example), Some(Hue::Purple));
    assert_eq!(hue(CalloutKind::Note), Some(Hue::Blue));
}

fn press(view: &Entity<Editor>, cx: &mut VisualTestContext, keys: &str) {
    paint(view, cx);
    cx.simulate_keystrokes(keys);
    paint(view, cx);
}

#[gpui::test]
fn enter_starts_the_next_line_of_the_callout_with_its_marker(cx: &mut TestAppContext) {
    let (view, cx) = open("> [!tip] A title", cx);
    focus(&view, cx);
    view.update(cx, |view, _| view.buffer.move_to(17, false));
    press(&view, cx, "enter");
    assert_eq!(view.read_with(cx, |view, _| view.text().to_owned()), "> [!tip] A title\n> ");
}

#[gpui::test]
fn enter_in_a_line_of_nothing_but_markers_takes_them_away(cx: &mut TestAppContext) {
    let (view, cx) = open("> [!note]\n> ", cx);
    focus(&view, cx);
    view.update(cx, |view, _| view.buffer.move_to(13, false));
    press(&view, cx, "enter");
    assert_eq!(view.read_with(cx, |view, _| view.text().to_owned()), "> [!note]\n");
}

#[gpui::test]
fn the_text_of_a_callout_keeps_twelve_free_at_the_right_of_its_box(cx: &mut TestAppContext) {
    // The same words, once in a callout and once as a plain line of the note.
    let words = "a word ".repeat(40);
    let source = format!("> [!note]\n> {words}\n\n{words}\n");
    let (view, cx) = open(&source, cx);
    caret_away(&view, cx);
    paint(&view, cx);

    assert_eq!(right(&view, cx, 1), PAD, "the body of a callout keeps 12 free at the right");
    assert_eq!(right(&view, cx, 3), px(0.), "a line outside a callout keeps the full width");
    // The callout's words have less room, so they never take fewer lines.
    let heights = heights(&view, cx);
    let (callout, plain) = (heights.get(1).copied(), heights.get(3).copied());
    assert!(callout >= plain, "the callout wraps no later than the plain line: {callout:?} {plain:?}");
}
