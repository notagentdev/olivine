//! The column of line notes through a real headless window: its room, a click and the pointer over it.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyView, Entity, Modifiers, MouseMoveEvent, Pixels, Point, TestAppContext, VisualTestContext, point, px, size,
};

use super::{LineNote, WIDTH};
use crate::{Editor, EditorEvent, init};

fn open(cx: &mut TestAppContext) -> (Entity<Editor>, &mut VisualTestContext) {
    cx.update(init);
    let (view, cx) = cx.add_window_view(|_, cx| Editor::new("one\ntwo\nthree\nfour".to_owned(), cx));
    cx.simulate_resize(size(px(900.), px(600.)));
    paint(&view, cx);
    (view, cx)
}

fn paint(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.), px(0.)), size(px(900.), px(600.)), |_, _| AnyView::from(view.clone()));
    // Without it the next frame of the window registers the listeners again and a click arrives twice.
    cx.update(|window, _| window.refresh());
}

fn note(lines: std::ops::Range<usize>, label: &str) -> LineNote {
    LineNote { lines, label: label.into(), detail: format!("{label}\nsubject"), fresh: 0.5 }
}

/// A point in the column beside line `line`.
fn beside(view: &Entity<Editor>, cx: &mut VisualTestContext, line: usize) -> Point<Pixels> {
    view.read_with(cx, |editor, _| {
        let origin = editor.text_origin(editor.column.get());
        let layout = editor.layout.borrow();
        let start = super::line_start(editor.text(), line);
        let y = origin.y + layout.caret(start).y + layout.line_height_at(start) / 2.;
        let right = editor.column.get().left() - layout.gutter_width();
        point(right - px(WIDTH / 2.), y)
    })
}

#[gpui::test]
fn the_column_takes_room_only_with_notes(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let left = view.read_with(cx, |editor, _| editor.column.get().left());
    view.update(cx, |editor, cx| editor.set_line_notes(vec![note(0..2, "Ann"), note(2..4, "Bob")], cx));
    paint(&view, cx);
    let moved = view.read_with(cx, |editor, _| editor.column.get().left());
    assert!(moved > left, "the text gives room to the column: {left:?} → {moved:?}");
    view.update(cx, |editor, cx| editor.set_line_notes(Vec::new(), cx));
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |editor, _| editor.column.get().left()), left);
}

#[gpui::test]
fn a_click_on_a_note_names_its_first_line(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    view.update(cx, |editor, cx| editor.set_line_notes(vec![note(0..2, "Ann"), note(2..4, "Bob")], cx));
    paint(&view, cx);
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    cx.update(|_, app| {
        app.subscribe(&view, move |_, event, _| {
            if let EditorEvent::LineNoteClicked(line) = event {
                sink.borrow_mut().push(*line);
            }
        })
        .detach();
    });
    let cursor = view.read_with(cx, |editor, _| editor.cursor());
    let at = beside(&view, cx, 3);
    cx.simulate_click(at, Modifiers::none());
    paint(&view, cx);
    assert_eq!(*log.borrow(), vec![2]);
    assert_eq!(view.read_with(cx, |editor, _| editor.cursor()), cursor, "the caret stays");
    let at = beside(&view, cx, 1);
    cx.simulate_click(at, Modifiers::none());
    assert_eq!(*log.borrow(), vec![2, 0]);
}

#[gpui::test]
fn the_pointer_over_a_note_shows_its_detail(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    view.update(cx, |editor, cx| editor.set_line_notes(vec![note(0..1, "Ann"), note(1..4, "Bob")], cx));
    paint(&view, cx);
    let at = beside(&view, cx, 2);
    cx.simulate_event(MouseMoveEvent { position: at, pressed_button: None, modifiers: Modifiers::none() });
    paint(&view, cx);
    assert_eq!(
        view.read_with(cx, |editor, _| editor.hovered_line_note().map(str::to_owned)),
        Some("Bob\nsubject".into())
    );
    let text = view.read_with(cx, |editor, _| editor.text_origin(editor.column.get()));
    cx.simulate_event(MouseMoveEvent {
        position: text + point(px(20.), px(5.)),
        pressed_button: None,
        modifiers: Modifiers::none(),
    });
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |editor, _| editor.hovered_line_note().map(str::to_owned)), None);
}

#[test]
fn line_starts() {
    assert_eq!(super::line_start("a\nbc\nd", 0), 0);
    assert_eq!(super::line_start("a\nbc\nd", 2), 5);
    assert_eq!(super::line_start("a\nbc\nd", 9), 6);
}
