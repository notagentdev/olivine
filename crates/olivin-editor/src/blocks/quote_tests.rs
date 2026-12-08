//! What a quote answers to the keys in a headless window.

use gpui::{AnyView, Entity, Modifiers, Pixels, TestAppContext, VisualTestContext, point, px, size};

use crate::Editor;

/// The editor fills the window, so window coordinates are view coordinates.
const WIDTH: f32 = 800.0;
const HEIGHT: f32 = 600.0;

/// A view of `source` in its own window, drawn once.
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

/// Puts the caret at `offset`, with nothing selected.
fn move_caret(view: &Entity<Editor>, cx: &mut TestAppContext, offset: usize) {
    view.update(cx, |view, _| view.buffer.move_to(offset, false));
}

fn press(view: &Entity<Editor>, cx: &mut VisualTestContext, keys: &str) {
    paint(view, cx);
    cx.simulate_keystrokes(keys);
    paint(view, cx);
}

/// The text drawn for the paragraph at `index`: `None` when it draws none.
fn drawn(view: &Entity<Editor>, cx: &mut TestAppContext, index: usize) -> Option<String> {
    view.read_with(cx, |view, _| view.layout.borrow().paragraph_text(index).map(str::to_owned))
}

/// Clicks `x` pixels from the left of the column and `y` pixels down the
/// paragraph at `index`.
fn click_at(view: &Entity<Editor>, cx: &mut VisualTestContext, index: usize, x: Pixels, y: Pixels) {
    let (left, column_top, above) = view.read_with(cx, |view, _| {
        let column = view.column.get();
        let heights = view.layout.borrow().paragraph_heights();
        let above = heights.into_iter().take(index).fold(px(0.), |top, height| top + height);
        (column.left(), column.top(), above)
    });
    cx.simulate_click(point(left + x, column_top + px(crate::PADDING) + above + y), Modifiers::none());
}

#[gpui::test]
fn enter_starts_the_next_line_of_the_quote_with_its_marker(cx: &mut TestAppContext) {
    let (view, cx) = open("> quoted", cx);
    focus(&view, cx);
    move_caret(&view, cx, 8);
    press(&view, cx, "enter");
    assert_eq!(text(&view, cx), "> quoted\n> ");
    assert_eq!(caret(&view, cx), 11, "the caret waits for the text of the next line");
}

#[gpui::test]
fn enter_keeps_every_level_of_a_nested_quote(cx: &mut TestAppContext) {
    let (view, cx) = open("> > deep", cx);
    focus(&view, cx);
    move_caret(&view, cx, 8);
    press(&view, cx, "enter");
    assert_eq!(text(&view, cx), "> > deep\n> > ");
}

#[gpui::test]
fn enter_in_a_line_of_nothing_but_markers_takes_them_away(cx: &mut TestAppContext) {
    let (view, cx) = open("> a\n> ", cx);
    focus(&view, cx);
    move_caret(&view, cx, 6);
    press(&view, cx, "enter");
    assert_eq!(text(&view, cx), "> a\n");
}

#[gpui::test]
fn enter_outside_a_quote_is_the_editors_own(cx: &mut TestAppContext) {
    let (view, cx) = open("plain", cx);
    focus(&view, cx);
    move_caret(&view, cx, 5);
    press(&view, cx, "enter");
    assert_eq!(text(&view, cx), "plain\n");
}

#[gpui::test]
fn a_task_in_a_quote_ticks_from_its_box(cx: &mut TestAppContext) {
    let (view, cx) = open("> - [ ] one\n\nafter", cx);
    focus(&view, cx);
    view.update(cx, |view, cx| view.move_to_end(cx));
    paint(&view, cx);
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("one"), "the box stands in place of the characters");

    click_at(&view, cx, 0, px(24.), px(8.));
    paint(&view, cx);
    assert_eq!(text(&view, cx), "> - [x] one\n\nafter");

    // One click, one undo step.
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), "> - [ ] one\n\nafter");
}
