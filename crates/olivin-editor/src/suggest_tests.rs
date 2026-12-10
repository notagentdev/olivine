use crate::{Editor, EditorEvent, SuggestKind, SuggestRequest, Suggestion, init};
use gpui::{AnyView, Entity, TestAppContext, VisualTestContext, point, px, size};
use std::{cell::RefCell, rc::Rc};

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
fn items() -> Vec<Suggestion> {
    ["First", "Second", "Third"]
        .into_iter()
        .map(|label| Suggestion { label: label.into(), detail: None, insert: label.into(), whole: None })
        .collect()
}
fn answer(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| {
        let request = view.suggest.current.as_ref().unwrap().0.clone();
        view.set_suggestions(&request, items(), cx);
    });
    paint(view, cx);
}
#[gpui::test]
fn typing_choosing_and_undo(cx: &mut TestAppContext) {
    let (view, cx) = open("", cx);
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    cx.update(|_, app| {
        app.subscribe(&view, move |_, event: &EditorEvent, _| sink.borrow_mut().push(event.clone())).detach()
    });
    focus(&view, cx);
    for input in ["[", "[", "N", "o"] {
        cx.simulate_input(input);
        paint(&view, cx);
    }
    assert_eq!(view.read_with(cx, |v, _| v.text().to_owned()), "[[No]]");
    for query in ["N", "No"] {
        assert_eq!(
            events
                .borrow()
                .iter()
                .filter(|event| **event
                    == EditorEvent::Suggest(Some(SuggestRequest { kind: SuggestKind::Link, query: query.into() })))
                .count(),
            1
        );
    }
    answer(&view, cx);
    cx.simulate_keystrokes("down down up");
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.suggest.selected), 1);
    cx.simulate_keystrokes("enter");
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| (v.text().to_owned(), v.buffer.cursor())), ("[[Second]]".into(), 10));
    cx.simulate_keystrokes("secondary-z");
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.text().to_owned()), "[[No]]");
}

#[gpui::test]
fn host_markup_replaces_the_whole_link_in_one_undo_step(cx: &mut TestAppContext) {
    for (source, input, generated) in [
        ("", "[[No", "[Note](Note.md)"),
        ("", "![[pic", "![picture](picture.png)"),
        ("", "[[Note#He", "[Note](Note.md#Heading)"),
        ("[[Note#^a", "b", "[Note](Note.md#^ab)"),
        ("", "#pro", "#First "),
        ("", "/ta", ""),
    ] {
        let (view, cx) = open(source, cx);
        focus(&view, cx);
        if !source.is_empty() {
            cx.simulate_keystrokes("end");
        }
        for c in input.chars() {
            cx.simulate_input(&c.to_string());
            paint(&view, cx);
        }
        let before = view.read_with(cx, |v, _| (v.text().to_owned(), v.buffer.cursor()));
        view.update(cx, |view, cx| {
            let request = view.suggest.current.as_ref().unwrap().0.clone();
            let mut item = items().remove(0);
            item.whole = Some(generated.to_owned());
            if input.starts_with(['#', '/']) {
                item.whole = Some("not for a tag or command".into());
            }
            view.set_suggestions(&request, vec![item], cx);
        });
        paint(&view, cx);
        cx.simulate_keystrokes("enter");
        paint(&view, cx);
        assert_eq!(
            view.read_with(cx, |v, _| (v.text().to_owned(), v.buffer.cursor())),
            (generated.into(), generated.len())
        );
        cx.simulate_keystrokes("secondary-z");
        paint(&view, cx);
        assert_eq!(view.read_with(cx, |v, _| (v.text().to_owned(), v.buffer.cursor())), before);
    }
}

#[gpui::test]
fn taken_rows_report_request_and_item_after_changed(cx: &mut TestAppContext) {
    for input in ["[[No", "![[pic", "[[Note#He", "[[Note#^ab", "#pro", "/ta"] {
        for method in ["enter", "tab", "click", "escape"] {
            let (view, cx) = open("", cx);
            let events = Rc::new(RefCell::new(Vec::new()));
            let sink = events.clone();
            cx.update(|_, app| {
                app.subscribe(&view, move |_, event: &EditorEvent, _| sink.borrow_mut().push(event.clone())).detach()
            });
            focus(&view, cx);
            for c in input.chars() {
                cx.simulate_input(&c.to_string());
                paint(&view, cx);
            }
            answer(&view, cx);
            let request = view.read_with(cx, |v, _| v.suggest.current.as_ref().unwrap().0.clone());
            events.borrow_mut().clear();
            if method == "click" {
                let bounds = view.read_with(cx, |v, _| v.suggest.popup_bounds.get());
                cx.simulate_click(point(bounds.left() + px(20.), bounds.top() + px(18.)), gpui::Modifiers::none());
            } else {
                cx.simulate_keystrokes(method);
            }
            paint(&view, cx);
            let events = events.borrow();
            let taken: Vec<_> = events.iter().filter(|e| matches!(e, EditorEvent::SuggestionTaken { .. })).collect();
            if method == "escape" || input == "/ta" {
                assert!(taken.is_empty(), "{input} {method}: {events:?}");
                if method != "escape" {
                    assert!(events.contains(&EditorEvent::Command("First".into())));
                }
            } else {
                assert_eq!(taken, vec![&EditorEvent::SuggestionTaken { request, suggestion: items().remove(0) }]);
                let changed = events.iter().position(|e| *e == EditorEvent::Changed).unwrap();
                let taken = events.iter().position(|e| matches!(e, EditorEvent::SuggestionTaken { .. })).unwrap();
                assert!(changed < taken);
            }
        }
    }
}

#[gpui::test]
fn pair_and_backspace(cx: &mut TestAppContext) {
    let (view, cx) = open("", cx);
    focus(&view, cx);
    cx.simulate_input("[");
    paint(&view, cx);
    cx.simulate_input("[");
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| (v.text().to_owned(), v.buffer.cursor())), ("[[]]".into(), 2));
    cx.simulate_keystrokes("backspace");
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.text().to_owned()), "");
}

#[gpui::test]
fn forms_and_command(cx: &mut TestAppContext) {
    for (input, expected) in [
        ("![[pic", "![[First]]"),
        ("[[Note#He", "[[Note#First]]"),
        ("[[Note#^ab", "[[Note#^First]]"),
        ("#pro", "#First "),
        ("/ta", ""),
    ] {
        let (view, cx) = open("", cx);
        let events = Rc::new(RefCell::new(Vec::new()));
        let sink = events.clone();
        cx.update(|_, app| {
            app.subscribe(&view, move |_, event: &EditorEvent, _| sink.borrow_mut().push(event.clone())).detach()
        });
        focus(&view, cx);
        for c in input.chars() {
            cx.simulate_input(&c.to_string());
            paint(&view, cx);
        }
        answer(&view, cx);
        cx.simulate_keystrokes("enter");
        paint(&view, cx);
        assert_eq!(view.read_with(cx, |v, _| v.text().to_owned()), expected, "{input}");
        if input == "/ta" {
            assert!(events.borrow().contains(&EditorEvent::Command("First".into())));
        }
    }
}

#[gpui::test]
fn stale_escape_and_motion(cx: &mut TestAppContext) {
    let (view, cx) = open("", cx);
    focus(&view, cx);
    for c in "[[No".chars() {
        cx.simulate_input(&c.to_string());
        paint(&view, cx);
    }
    let old = view.read_with(cx, |v, _| v.suggest.current.as_ref().unwrap().0.clone());
    answer(&view, cx);
    let caret = view.read_with(cx, |v, _| v.buffer.cursor());
    cx.simulate_keystrokes("down up");
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.buffer.cursor()), caret);
    cx.simulate_input("t");
    paint(&view, cx);
    view.update(cx, |v, cx| v.set_suggestions(&old, Vec::new(), cx));
    assert_eq!(view.read_with(cx, |v, _| v.suggest.items.as_ref().unwrap().len()), 3);
    answer(&view, cx);
    cx.simulate_keystrokes("escape");
    paint(&view, cx);
    assert!(view.read_with(cx, |v, _| v.suggest.dismissed));
    cx.simulate_keystrokes("enter");
    paint(&view, cx);
    assert!(view.read_with(cx, |v, _| v.text().contains('\n')));
}

#[gpui::test]
fn no_pair_in_code_and_no_suggestions_in_input(cx: &mut TestAppContext) {
    let (view, cx) = open("```\n\n```", cx);
    focus(&view, cx);
    cx.simulate_keystrokes("down home");
    paint(&view, cx);
    cx.simulate_input("[");
    paint(&view, cx);
    cx.simulate_input("[");
    paint(&view, cx);
    assert!(view.read_with(cx, |v, _| v.text().contains("\n[[\n")));
    let (input, cx) = cx.add_window_view(|_, cx| Editor::single_line(String::new(), "", cx));
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    cx.update(|_, app| {
        app.subscribe(&input, move |_, event: &EditorEvent, _| sink.borrow_mut().push(event.clone())).detach()
    });
    focus(&input, cx);
    cx.simulate_input("[[No");
    paint(&input, cx);
    assert!(!events.borrow().iter().any(|e| matches!(e, EditorEvent::Suggest(_))));
}

#[gpui::test]
fn click_third_row(cx: &mut TestAppContext) {
    let (view, cx) = open("", cx);
    focus(&view, cx);
    for c in "[[No".chars() {
        cx.simulate_input(&c.to_string());
        paint(&view, cx);
    }
    answer(&view, cx);
    let bounds = view.read_with(cx, |v, _| v.suggest.popup_bounds.get());
    cx.simulate_click(point(bounds.left() + px(20.), bounds.top() + px(4. + 28. * 2. + 14.)), gpui::Modifiers::none());
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.text().to_owned()), "[[Third]]");
}

#[gpui::test]
fn popup_moves_above_bottom_line(cx: &mut TestAppContext) {
    let (view, cx) = open(&"line\n".repeat(40), cx);
    focus(&view, cx);
    view.update(cx, |v, cx| v.move_to_end(cx));
    paint(&view, cx);
    for c in "[[No".chars() {
        cx.simulate_input(&c.to_string());
        paint(&view, cx);
    }
    answer(&view, cx);
    let (popup, caret_y) = view.read_with(cx, |v, _| {
        (v.suggest.popup_bounds.get(), v.text_origin(v.column.get()).y + v.layout.borrow().caret(v.buffer.cursor()).y)
    });
    assert!(popup.bottom() <= caret_y, "popup {popup:?}, caret {caret_y:?}");
}

#[gpui::test]
fn leaving_query_and_empty_answer(cx: &mut TestAppContext) {
    let (view, cx) = open("", cx);
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    cx.update(|_, app| {
        app.subscribe(&view, move |_, event: &EditorEvent, _| sink.borrow_mut().push(event.clone())).detach()
    });
    focus(&view, cx);
    for c in "[[No".chars() {
        cx.simulate_input(&c.to_string());
        paint(&view, cx);
    }
    view.update(cx, |v, cx| {
        let request = v.suggest.current.as_ref().unwrap().0.clone();
        v.set_suggestions(&request, Vec::new(), cx);
    });
    paint(&view, cx);
    let caret = view.read_with(cx, |v, _| v.buffer.cursor());
    cx.simulate_keystrokes("right");
    paint(&view, cx);
    assert!(view.read_with(cx, |v, _| v.buffer.cursor()) > caret);
    cx.simulate_keystrokes("right");
    paint(&view, cx);
    assert_eq!(events.borrow().iter().filter(|e| **e == EditorEvent::Suggest(None)).count(), 1);
}
