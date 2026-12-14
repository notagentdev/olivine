use crate::ui_tests::{events, focus, open, paint};
use crate::{Editor, EditorEvent, Mode, SuggestKind, SuggestRequest, Suggestion, blocks};
use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px};

fn checkbox(view: &Entity<Editor>, cx: &mut VisualTestContext) -> gpui::Point<gpui::Pixels> {
    paint(view, cx);
    view.read_with(cx, |editor, _| {
        let origin = editor.text_origin(editor.column.get());
        let heights = editor.layout.borrow().paragraph_heights();
        origin + point(blocks::list::BOX / 2., heights[0] + heights[1] / 2.)
    })
}

fn right_click(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    let at = checkbox(view, cx);
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
    paint(view, cx);
    cx.update(|window, _| window.refresh());
}

fn statuses() -> Vec<(char, String)> {
    vec![(' ', "Open".into()), ('/', "Doing".into()), ('x', "Done".into())]
}

#[gpui::test]
fn checking_a_task_collapses_extra_carets_before_the_edit(cx: &mut TestAppContext) {
    let (view, cx) = open("head\n- [ ] work", cx);
    focus(&view, cx);
    view.update(cx, |v, _| v.buffer.toggle_caret(2));
    let at = checkbox(&view, cx);
    cx.simulate_click(at, Modifiers::none());
    paint(&view, cx);
    view.read_with(cx, |v, _| {
        assert_eq!(v.text(), "head\n- [x] work");
        assert!(v.buffer.extra_carets().is_empty());
    });
}

#[gpui::test]
fn right_clicking_the_task_text_does_not_open_the_checkbox_menu(cx: &mut TestAppContext) {
    let (view, cx) = open("head\n- [ ] work", cx);
    view.update(cx, |e, cx| e.set_task_statuses(statuses(), cx));
    paint(&view, cx);
    let at = view.read_with(cx, |editor, _| {
        editor.text_origin(editor.column.get()) + editor.layout.borrow().caret(13) + point(px(0.), px(4.))
    });
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
    paint(&view, cx);
    assert!(view.read_with(cx, |e, _| e.tasks.menu.is_none()));
}

#[gpui::test]
fn checkbox_click_and_keys_request_status_without_editing(cx: &mut TestAppContext) {
    for mode in [Mode::LivePreview, Mode::Reading] {
        let source = "note\n- [x] finish";
        let (view, cx) = open(source, cx);
        let log = events(&view, cx);
        view.update(cx, |editor, cx| {
            editor.set_mode(mode, cx);
            editor.set_task_statuses(statuses(), cx);
        });
        right_click(&view, cx);
        let row = cx.debug_bounds("task-status-1").unwrap();
        cx.simulate_click(row.center(), Modifiers::none());
        paint(&view, cx);
        assert!(view.read_with(cx, |e, _| e.tasks.menu.is_none()));
        right_click(&view, cx);
        for key in ["down", "up", "enter"] {
            cx.simulate_keystrokes(key);
            paint(&view, cx);
        }
        assert!(view.read_with(cx, |e, _| e.tasks.menu.is_none() && e.text() == source));
        assert_eq!(
            log.borrow()
                .iter()
                .filter(|e| matches!(e, EditorEvent::TaskStatus { .. } | EditorEvent::Changed))
                .cloned()
                .collect::<Vec<_>>(),
            [EditorEvent::TaskStatus { line: 1, symbol: '/' }, EditorEvent::TaskStatus { line: 1, symbol: ' ' }]
        );
    }
}

#[gpui::test]
fn custom_symbol_draws_as_a_checkbox_and_checks_its_menu_row(cx: &mut TestAppContext) {
    let (view, cx) = open("head\n- [/] work", cx);
    view.update(cx, |e, cx| e.set_task_statuses(statuses(), cx));
    for mode in [Mode::LivePreview, Mode::Reading] {
        view.update(cx, |e, cx| e.set_mode(mode, cx));
        right_click(&view, cx);
        assert!(view.read_with(cx, |e, _| e.layout.borrow().paragraph_text(1) == Some("work")));
        assert!(cx.debug_bounds("task-checked-1").is_some());
        cx.simulate_keystrokes("escape");
        paint(&view, cx);
    }
}

#[gpui::test]
fn status_menu_requires_statuses_and_formatted_mode_and_dismisses(cx: &mut TestAppContext) {
    let (view, cx) = open("head\n- [ ] work", cx);
    let log = events(&view, cx);
    right_click(&view, cx);
    assert!(view.read_with(cx, |e, _| e.tasks.menu.is_none()));
    view.update(cx, |e, cx| {
        e.set_task_statuses(statuses(), cx);
        e.set_mode(Mode::Source, cx);
    });
    right_click(&view, cx);
    assert!(view.read_with(cx, |e, _| e.tasks.menu.is_none()));
    view.update(cx, |e, cx| e.set_mode(Mode::Reading, cx));
    for escape in [true, false] {
        right_click(&view, cx);
        assert!(view.read_with(cx, |e, _| e.tasks.menu.is_some()));
        if escape {
            cx.simulate_keystrokes("escape");
        } else {
            cx.simulate_click(point(px(2.), px(2.)), Modifiers::none());
        }
        paint(&view, cx);
        assert!(view.read_with(cx, |e, _| e.tasks.menu.is_none()));
    }
    assert!(!log.borrow().iter().any(|e| matches!(e, EditorEvent::TaskStatus { .. })));
}

fn answer(view: &Entity<Editor>, cx: &mut VisualTestContext, request: &SuggestRequest) {
    view.update(cx, |editor, cx| {
        let items = ["📅", "🔁"]
            .into_iter()
            .map(|s| Suggestion { label: s.into(), insert: s.into(), detail: None, whole: None })
            .collect();
        editor.set_suggestions(request, items, cx);
    });
    paint(view, cx);
    assert!(view.read_with(cx, |e, _| e.suggestions_shown()));
}

#[gpui::test]
fn task_suggestion_replaces_only_the_token_before_the_caret(cx: &mut TestAppContext) {
    let source = "title\n> - [ ] café  later\nend";
    let (view, cx) = open(source, cx);
    let log = events(&view, cx);
    focus(&view, cx);
    view.update(cx, |e, cx| {
        e.set_task_suggestions(true, cx);
        e.move_to(source.find(" later").unwrap(), cx);
    });
    paint(&view, cx);
    cx.simulate_input("ré");
    paint(&view, cx);
    let request =
        SuggestRequest { kind: SuggestKind::Task { line: "> - [ ] café ré later".into() }, query: "ré".into() };
    assert!(log.borrow().contains(&EditorEvent::Suggest(Some(request.clone()))));
    answer(&view, cx, &request);
    for key in ["down", "down", "up", "enter"] {
        cx.simulate_keystrokes(key);
        paint(&view, cx);
    }
    assert_eq!(view.read_with(cx, |e, _| e.text().to_owned()), "title\n> - [ ] café 📅 later\nend");
}

#[gpui::test]
fn task_suggestions_are_opt_in_and_enter_normally_continues_the_list(cx: &mut TestAppContext) {
    let (view, cx) = open("- [ ] note ", cx);
    focus(&view, cx);
    cx.simulate_keystrokes("end");
    cx.simulate_input("d");
    paint(&view, cx);
    assert!(view.read_with(cx, |e, _| e.suggest.current.is_none()));
    view.update(cx, |e, cx| e.set_task_suggestions(true, cx));
    cx.simulate_input("u");
    paint(&view, cx);
    let request = SuggestRequest { kind: SuggestKind::Task { line: "- [ ] note du".into() }, query: "du".into() };
    answer(&view, cx, &request);
    cx.simulate_keystrokes("enter");
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |e, _| e.text().to_owned()), "- [ ] note du\n- [ ] ");
    view.update(cx, |e, cx| e.set_task_suggestions(false, cx));
    assert!(view.read_with(cx, |e, _| e.suggest.current.is_none()));
}
