use crate::{Editor, EditorOptions, Mode, init};
use gpui::{AnyView, Entity, Pixels, Point, TestAppContext, VisualTestContext, point, px, size};

fn open<'a>(source: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
    cx.update(init);
    let (view, cx) = cx.add_window_view(|_, cx| Editor::new(source.to_owned(), cx));
    cx.simulate_resize(size(px(800.), px(600.)));
    paint(&view, cx);
    (view, cx)
}

fn paint(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.), px(0.)), size(px(800.), px(600.)), |_, _| AnyView::from(view.clone()));
    cx.update(|window, _| window.refresh());
}

fn focus(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    let handle = view.read_with(cx, |view, _| view.focus_handle.clone());
    cx.update(|window, _| window.focus(&handle));
    paint(view, cx);
}

fn text(view: &Entity<Editor>, cx: &mut TestAppContext) -> String {
    view.read_with(cx, |view, _| view.text().to_owned())
}

fn cursor(view: &Entity<Editor>, cx: &mut TestAppContext) -> usize {
    view.read_with(cx, |view, _| view.buffer.cursor())
}

/// What the host offers: a suffix at the caret, as an answer to a keystroke would.
fn offer(view: &Entity<Editor>, at: usize, suffix: &str, cx: &mut TestAppContext) {
    view.update(cx, |view, cx| view.set_completion(at, suffix.to_owned(), cx));
}

fn shown(view: &Entity<Editor>, cx: &mut TestAppContext) -> Option<(usize, String)> {
    view.read_with(cx, |view, _| view.completion().map(|completion| (completion.at, completion.text.to_string())))
}

/// Where the caret for `offset` is drawn, which is where its completion is drawn.
fn caret_point(view: &Entity<Editor>, cx: &mut TestAppContext, offset: usize) -> Point<Pixels> {
    view.read_with(cx, |view, _| {
        let origin = view.text_origin(view.column.get());
        let caret = view.layout.borrow().caret(offset);
        point(origin.x + caret.x, origin.y + caret.y)
    })
}

fn go_to(view: &Entity<Editor>, offset: usize, cx: &mut TestAppContext) {
    view.update(cx, |view, cx| view.move_to(offset, cx));
}

#[gpui::test]
fn a_completion_is_drawn_muted_at_the_caret_and_changes_nothing(cx: &mut TestAppContext) {
    let (view, cx) = open("He", cx);
    focus(&view, cx);
    go_to(&view, 2, cx);
    offer(&view, 2, "llo", cx);
    paint(&view, cx);

    assert_eq!(shown(&view, cx), Some((2, "llo".to_owned())));
    assert_eq!(text(&view, cx), "He");
    let drawn = view.read_with(cx, |view, _| view.drawn_completions.borrow().clone());
    assert_eq!(drawn.len(), 1);
    assert_eq!(drawn.first(), Some(&caret_point(&view, cx, 2)));

    // A suggestion the user never takes leaves no trace in the history.
    cx.simulate_keystrokes("secondary-z");
    assert_eq!(text(&view, cx), "He");
}

#[gpui::test]
fn tab_takes_the_completion_as_one_undo_step(cx: &mut TestAppContext) {
    let (view, cx) = open("He", cx);
    focus(&view, cx);
    go_to(&view, 2, cx);
    offer(&view, 2, "llo", cx);
    paint(&view, cx);

    cx.simulate_keystrokes("tab");
    assert_eq!(text(&view, cx), "Hello");
    assert_eq!(cursor(&view, cx), 5);
    assert_eq!(shown(&view, cx), None);
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |view, _| view.drawn_completions.borrow().len()), 0);

    cx.simulate_keystrokes("secondary-z");
    assert_eq!(text(&view, cx), "He");
}

#[gpui::test]
fn escape_gives_the_completion_up_and_tab_indents_again(cx: &mut TestAppContext) {
    let (view, cx) = open("", cx);
    view.update(cx, |view, cx| {
        view.set_options(EditorOptions { indent_with_tabs: false, ..view.options() }, cx);
    });
    focus(&view, cx);
    offer(&view, 0, "word", cx);
    assert_eq!(shown(&view, cx), Some((0, "word".to_owned())));

    cx.simulate_keystrokes("escape");
    assert_eq!(shown(&view, cx), None);
    assert_eq!(text(&view, cx), "");

    // Escape leaves the key to the editor, which indents as it always did.
    cx.simulate_keystrokes("tab");
    assert_eq!(text(&view, cx), "    ");
}

#[gpui::test]
fn a_completion_for_another_caret_or_a_selection_is_not_shown(cx: &mut TestAppContext) {
    let (view, cx) = open("He", cx);
    focus(&view, cx);
    go_to(&view, 2, cx);

    // An answer that took so long the caret moved on is stale.
    offer(&view, 0, "llo", cx);
    assert_eq!(shown(&view, cx), None);
    // An answer of nothing is nothing.
    offer(&view, 2, "", cx);
    offer(&view, 2, "  \n", cx);
    assert_eq!(shown(&view, cx), None);

    // A suffix would have to replace a selection to make sense.
    view.update(cx, |view, cx| view.select_all(cx));
    let at = cursor(&view, cx);
    offer(&view, at, "llo", cx);
    assert_eq!(shown(&view, cx), None);
}

#[gpui::test]
fn a_move_drops_the_completion(cx: &mut TestAppContext) {
    let (view, cx) = open("He", cx);
    focus(&view, cx);
    offer(&view, 0, "llo", cx);
    assert_eq!(shown(&view, cx), Some((0, "llo".to_owned())));

    go_to(&view, 1, cx);
    assert_eq!(shown(&view, cx), None);
}

#[gpui::test]
fn an_edit_drops_the_completion(cx: &mut TestAppContext) {
    let (view, cx) = open("He", cx);
    focus(&view, cx);
    offer(&view, 0, "llo", cx);
    assert_eq!(shown(&view, cx), Some((0, "llo".to_owned())));

    cx.simulate_input("x");
    assert_eq!(shown(&view, cx), None);
    assert_eq!(text(&view, cx), "xHe");
}

#[gpui::test]
fn a_note_in_the_reading_mode_shows_no_completion(cx: &mut TestAppContext) {
    let (view, cx) = open("He", cx);
    focus(&view, cx);
    offer(&view, 0, "llo", cx);
    assert_eq!(shown(&view, cx), Some((0, "llo".to_owned())));

    view.update(cx, |view, cx| view.set_mode(Mode::Reading, cx));
    assert_eq!(shown(&view, cx), None);
    offer(&view, 0, "llo", cx);
    assert_eq!(shown(&view, cx), None);
}

#[gpui::test]
fn tab_indents_when_there_is_no_completion(cx: &mut TestAppContext) {
    let (view, cx) = open("", cx);
    view.update(cx, |view, cx| {
        view.set_options(EditorOptions { indent_with_tabs: false, ..view.options() }, cx);
    });
    focus(&view, cx);
    assert_eq!(shown(&view, cx), None);

    cx.simulate_keystrokes("tab");
    assert_eq!(text(&view, cx), "    ");
}

#[gpui::test]
fn a_withdrawn_completion_is_no_longer_taken(cx: &mut TestAppContext) {
    let (view, cx) = open("He", cx);
    focus(&view, cx);
    go_to(&view, 2, cx);
    offer(&view, 2, "llo", cx);
    view.update(cx, |view, cx| view.clear_completion(cx));
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |view, _| view.drawn_completions.borrow().len()), 0);

    cx.simulate_keystrokes("tab");
    assert_eq!(text(&view, cx), "He\t");
}
