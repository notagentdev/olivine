//! What a list draws and answers in a headless window: the box of a task, what
//! a click on it does, and the keys of an item.

use gpui::{AnyView, Entity, Modifiers, Pixels, Point, TestAppContext, VisualTestContext, point, px, size};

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

fn text(view: &Entity<Editor>, cx: &mut TestAppContext) -> String {
    view.read_with(cx, |view, _| view.text().to_owned())
}

fn caret(view: &Entity<Editor>, cx: &mut TestAppContext) -> usize {
    view.read_with(cx, |view, _| view.buffer.cursor())
}

fn heights(view: &Entity<Editor>, cx: &mut TestAppContext) -> Vec<Pixels> {
    view.read_with(cx, |view, _| view.layout.borrow().paragraph_heights())
}

/// The top of the paragraph at `index`, in document pixels.
fn top(view: &Entity<Editor>, cx: &mut TestAppContext, index: usize) -> Pixels {
    heights(view, cx).into_iter().take(index).fold(px(0.), |top, height| top + height)
}

/// The text drawn for the paragraph at `index`: `None` when it draws none.
fn drawn(view: &Entity<Editor>, cx: &mut TestAppContext, index: usize) -> Option<String> {
    view.read_with(cx, |view, _| view.layout.borrow().paragraph_text(index).map(str::to_owned))
}

/// Clicks `x` pixels from the left of the column and `y` pixels from the top of
/// the paragraph at `index`, both inside the text.
fn click_at(view: &Entity<Editor>, cx: &mut VisualTestContext, index: usize, x: Pixels, y: Pixels) {
    let (left, column_top) = view.read_with(cx, |view, _| {
        let column = view.column.get();
        (column.left(), column.top())
    });
    let at = point(left + x, column_top + px(PADDING) + top(view, cx, index) + y);
    cx.simulate_click(at, Modifiers::none());
}

/// The middle of the box of a task at the first level: a box goes where a
/// bullet goes, in the margin before the text.
fn box_middle() -> Pixels {
    px(4.) + BOX / 2.
}

/// The point of the glyph at `offset`, in window pixels.
fn point_at(view: &Entity<Editor>, cx: &mut TestAppContext, offset: usize) -> Point<Pixels> {
    view.read_with(cx, |view, _| {
        let column = view.column.get();
        let caret = view.layout.borrow().caret(offset);
        point(
            column.left() - view.scroll_x.get() + caret.x + px(2.0),
            column.top() + px(PADDING) - view.scroll.get() + caret.y + px(3.0),
        )
    })
}

/// Clicks on the glyph at `offset` with `modifiers`.
fn click_offset(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize, modifiers: Modifiers) {
    let at = point_at(view, cx, offset);
    cx.simulate_click(at, modifiers);
}

fn press(view: &Entity<Editor>, cx: &mut VisualTestContext, keys: &str) {
    paint(view, cx);
    cx.simulate_keystrokes(keys);
    paint(view, cx);
}

#[gpui::test]
fn a_task_draws_its_text_after_its_box(cx: &mut TestAppContext) {
    let (view, cx) = open("- [ ] open\n\n- [x] done", cx);
    focus(&view, cx);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("open"), "the source of the box is hidden");
    assert_eq!(drawn(&view, cx, 2).as_deref(), Some("done"));
}

#[gpui::test]
fn a_click_on_a_box_ticks_its_task_in_one_undo_step(cx: &mut TestAppContext) {
    let (view, cx) = open("- [ ] open\n\nx", cx);
    focus(&view, cx);
    click_at(&view, cx, 0, box_middle(), px(8.));
    assert_eq!(text(&view, cx), "- [x] open\n\nx");
    assert_eq!(caret(&view, cx), 5, "the caret stays after the box");

    // The whole toggle is one undo step.
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), "- [ ] open\n\nx");
}

#[gpui::test]
fn a_click_on_a_done_box_opens_it_again(cx: &mut TestAppContext) {
    let (view, cx) = open("- [x] done", cx);
    focus(&view, cx);
    click_at(&view, cx, 0, box_middle(), px(8.));
    assert_eq!(text(&view, cx), "- [ ] done");
}

#[gpui::test]
fn a_click_beside_a_box_leaves_the_task_alone(cx: &mut TestAppContext) {
    let (view, cx) = open("- [ ] open", cx);
    focus(&view, cx);
    // The text of the item starts after the box and its gap.
    click_at(&view, cx, 0, INDENT + px(10.), px(8.));
    assert_eq!(text(&view, cx), "- [ ] open");
    assert!(caret(&view, cx) > 0, "the click moved the caret instead: {}", caret(&view, cx));
}

#[gpui::test]
fn a_secondary_click_on_a_footnote_reference_goes_to_its_definition(cx: &mut TestAppContext) {
    let (view, cx) = open("note[^1] here\n\n[^1]: the note", cx);
    focus(&view, cx);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("note[1] here"), "the reference is drawn as its label");
    click_offset(&view, cx, 5, Modifiers::secondary_key());
    assert_eq!(caret(&view, cx), 21, "the caret sits at the start of the text of the definition");
}

#[gpui::test]
fn a_secondary_click_away_from_a_reference_does_not_jump(cx: &mut TestAppContext) {
    let (view, cx) = open("note[^1] here\n\n[^1]: the note", cx);
    focus(&view, cx);
    click_offset(&view, cx, 10, Modifiers::secondary_key());
    assert_ne!(caret(&view, cx), 21, "a plain word is not a reference");
    assert_eq!(text(&view, cx), "note[^1] here\n\n[^1]: the note");
}

#[gpui::test]
fn source_mode_ticks_a_task_from_its_characters(cx: &mut TestAppContext) {
    let (view, cx) = open("- [ ] open", cx);
    view.update(cx, |view, cx| view.set_mode(crate::Mode::Source, cx));
    focus(&view, cx);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("- [ ] open"));
    // In source mode the box is not drawn, so a click there is the editor's.
    click_at(&view, cx, 0, box_middle(), px(8.));
    assert_eq!(text(&view, cx), "- [ ] open");
}

/// Puts the caret at `offset`, with nothing selected.
fn move_caret(view: &Entity<Editor>, cx: &mut TestAppContext, offset: usize) {
    view.update(cx, |view, _| view.buffer.move_to(offset, false));
}

#[gpui::test]
fn enter_starts_the_next_item_with_the_same_marker(cx: &mut TestAppContext) {
    let (view, cx) = open("- a", cx);
    focus(&view, cx);
    move_caret(&view, cx, 3);
    press(&view, cx, "enter");
    assert_eq!(text(&view, cx), "- a\n- ");
    assert_eq!(caret(&view, cx), 6, "the caret waits for the text of the new item");
}

#[gpui::test]
fn enter_numbers_the_next_item_one_higher(cx: &mut TestAppContext) {
    let (view, cx) = open("1. one", cx);
    focus(&view, cx);
    move_caret(&view, cx, 6);
    press(&view, cx, "enter");
    assert_eq!(text(&view, cx), "1. one\n2. ");
}

#[gpui::test]
fn enter_in_a_task_starts_an_empty_task_box(cx: &mut TestAppContext) {
    let (view, cx) = open("- [x] done", cx);
    focus(&view, cx);
    move_caret(&view, cx, 10);
    press(&view, cx, "enter");
    assert_eq!(text(&view, cx), "- [x] done\n- [ ] ");
}

#[gpui::test]
fn enter_in_an_empty_item_takes_its_marker_away(cx: &mut TestAppContext) {
    let (view, cx) = open("- a\n- ", cx);
    focus(&view, cx);
    move_caret(&view, cx, 6);
    press(&view, cx, "enter");
    assert_eq!(text(&view, cx), "- a\n");
    assert_eq!(caret(&view, cx), 4);
}

#[gpui::test]
fn shift_enter_breaks_the_line_without_a_new_item(cx: &mut TestAppContext) {
    let (view, cx) = open("- ab", cx);
    focus(&view, cx);
    move_caret(&view, cx, 3);
    press(&view, cx, "shift-enter");
    assert_eq!(text(&view, cx), "- a\nb");
}

#[gpui::test]
fn tab_indents_an_item_one_level_below_the_one_above(cx: &mut TestAppContext) {
    let (view, cx) = open("- a\n- b", cx);
    focus(&view, cx);
    move_caret(&view, cx, 5);
    press(&view, cx, "tab");
    assert_eq!(text(&view, cx), "- a\n  - b");

    // One key, one undo step.
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), "- a\n- b");
}

#[gpui::test]
fn tab_goes_no_deeper_than_one_level_below_the_item_above(cx: &mut TestAppContext) {
    let (view, cx) = open("- a\n  - b\n  - c", cx);
    focus(&view, cx);
    move_caret(&view, cx, 17);
    press(&view, cx, "tab");
    assert_eq!(text(&view, cx), "- a\n  - b\n    - c");
    // It is already one below the item above: nothing deeper.
    press(&view, cx, "tab");
    assert_eq!(text(&view, cx), "- a\n  - b\n    - c");
}

#[gpui::test]
fn shift_tab_takes_a_level_away(cx: &mut TestAppContext) {
    let (view, cx) = open("- a\n  - b", cx);
    focus(&view, cx);
    move_caret(&view, cx, 8);
    press(&view, cx, "shift-tab");
    assert_eq!(text(&view, cx), "- a\n- b");
    // A top level item is already out: the key does nothing.
    press(&view, cx, "shift-tab");
    assert_eq!(text(&view, cx), "- a\n- b");
}

#[gpui::test]
fn tab_indents_every_item_the_selection_touches_in_one_undo_step(cx: &mut TestAppContext) {
    let (view, cx) = open("- a\n- b\n- c", cx);
    focus(&view, cx);
    view.update(cx, |view, _| view.buffer.select(4..11));
    press(&view, cx, "tab");
    assert_eq!(text(&view, cx), "- a\n  - b\n  - c");

    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), "- a\n- b\n- c");
}

#[gpui::test]
fn enter_feeds_a_list_item_inside_a_quote_with_its_markers(cx: &mut TestAppContext) {
    let (view, cx) = open("> - a", cx);
    focus(&view, cx);
    move_caret(&view, cx, 5);
    press(&view, cx, "enter");
    assert_eq!(text(&view, cx), "> - a\n> - ");
}

#[gpui::test]
fn the_caret_stays_behind_the_marker_when_a_new_item_is_indented(cx: &mut TestAppContext) {
    let (view, cx) = open("- a", cx);
    focus(&view, cx);
    move_caret(&view, cx, 3);
    press(&view, cx, "enter");
    press(&view, cx, "tab");
    press(&view, cx, "b");
    assert_eq!(text(&view, cx), "- a\n  - b");
}

#[gpui::test]
fn the_caret_never_stands_in_front_of_a_drawn_box(cx: &mut TestAppContext) {
    let (view, cx) = open("a\n- [ ] open", cx);
    focus(&view, cx);
    move_caret(&view, cx, 10);
    press(&view, cx, "home");
    assert_eq!(caret(&view, cx), 8, "the text begins after the box");
    press(&view, cx, "left");
    assert_eq!(caret(&view, cx), 1, "one step back is the line above");
    press(&view, cx, "right");
    assert_eq!(caret(&view, cx), 8);
    cx.simulate_input("x");
    assert_eq!(text(&view, cx), "a\n- [ ] xopen");
}

#[gpui::test]
fn a_box_on_the_first_line_stops_the_caret_and_source_mode_does_not(cx: &mut TestAppContext) {
    let (view, cx) = open("- [ ] open", cx);
    focus(&view, cx);
    move_caret(&view, cx, 7);
    press(&view, cx, "left left left");
    assert_eq!(caret(&view, cx), 6);
    view.update(cx, |view, cx| view.set_mode(crate::Mode::Source, cx));
    press(&view, cx, "left");
    assert_eq!(caret(&view, cx), 5);
}

#[gpui::test]
fn enter_in_front_of_a_marker_puts_an_empty_line_above(cx: &mut TestAppContext) {
    for (source, at, want, caret_at) in
        [("- a", 0, "\n- a", 1), ("> a", 0, "\n> a", 1), ("> - a", 2, "> \n> - a", 5), ("- a", 2, "- \n- a", 5)]
    {
        let (view, cx) = open(source, cx);
        focus(&view, cx);
        move_caret(&view, cx, at);
        press(&view, cx, "enter");
        assert_eq!(text(&view, cx), want);
        assert_eq!(caret(&view, cx), caret_at, "{source}");
    }
}

#[gpui::test]
fn a_box_ticks_again_after_an_undo(cx: &mut TestAppContext) {
    for (source, x) in [("- [ ] one\n\nx", box_middle()), ("> - [ ] one\n\nx", px(24.))] {
        let (view, cx) = open(source, cx);
        focus(&view, cx);
        for _ in 0..2 {
            click_at(&view, cx, 0, x, px(8.));
            paint(&view, cx);
            assert_eq!(text(&view, cx), source.replace("[ ]", "[x]"));
            press(&view, cx, "secondary-z");
            assert_eq!(text(&view, cx), source);
        }
    }
}
