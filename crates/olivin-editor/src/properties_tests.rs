//! Properties visibility, geometry and caret movement through a headless window.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    AnyView, AppContext, Entity, Modifiers, MouseButton, MouseDownEvent, Pixels, Point, TestAppContext,
    VisualTestContext, point, px, size,
};
use olivin_core::Edit;

use crate::{Editor, EditorEvent, Embed, Mode, fold, init};

const PROPERTIES: &str = "---\ntitle: Secret\n---\n";
const BODY: &str = "first line\nsecond line";

fn open<'a>(source: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
    cx.update(init);
    let (view, cx) = cx.add_window_view(|_, cx| Editor::new(source.to_owned(), cx));
    cx.simulate_resize(size(px(800.), px(600.)));
    let focus = view.read_with(cx, |editor, _| editor.focus_handle.clone());
    cx.update(|window, _| window.focus(&focus));
    paint(&view, cx);
    (view, cx)
}

fn paint(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.), px(0.)), size(px(800.), px(600.)), |_, _| AnyView::from(view.clone()));
}

fn press(view: &Entity<Editor>, cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    paint(view, cx);
}

fn hide(view: &Entity<Editor>, cx: &mut VisualTestContext, hidden: bool) {
    view.update(cx, |editor, cx| editor.set_properties_hidden(hidden, cx));
    paint(view, cx);
}

fn geometry(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize) -> (Vec<Pixels>, Point<Pixels>) {
    view.read_with(cx, |editor, _| {
        let layout = editor.layout.borrow();
        (layout.paragraph_heights(), layout.caret(offset) + editor.text_origin(editor.column.get()))
    })
}

fn first_line(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Option<String> {
    view.read_with(cx, |editor, _| editor.layout.borrow().paragraph_text(0).map(str::to_owned))
}

#[gpui::test]
fn properties_take_no_space_in_preview_or_reading_but_source_draws_them(cx: &mut TestAppContext) {
    let (view, cx) = open(BODY, cx);
    let body = geometry(&view, cx, 0);
    assert!(!view.read_with(cx, |editor, _| editor.properties_hidden()));
    view.update(cx, |editor, cx| editor.set_text(format!("{PROPERTIES}{BODY}"), cx));
    paint(&view, cx);
    assert!(geometry(&view, cx, PROPERTIES.len()).1.y > body.1.y);

    hide(&view, cx, true);
    for mode in [Mode::LivePreview, Mode::Reading, Mode::Source, Mode::LivePreview] {
        view.update(cx, |editor, cx| editor.set_mode(mode, cx));
        paint(&view, cx);
        let actual = geometry(&view, cx, PROPERTIES.len());
        if mode == Mode::Source {
            assert_eq!(first_line(&view, cx).as_deref(), Some("---"));
            assert!(actual.1.y > body.1.y);
        } else {
            assert_eq!(first_line(&view, cx).as_deref(), Some("first line"));
            assert_eq!(actual, body);
        }
        assert!(view.read_with(cx, |editor, _| editor.properties_hidden()));
    }
    hide(&view, cx, false);
    assert!(geometry(&view, cx, PROPERTIES.len()).1.y > body.1.y);
}

#[gpui::test]
fn clicks_and_arrows_skip_properties_but_select_all_copies_them(cx: &mut TestAppContext) {
    let text = format!("{PROPERTIES}{BODY}");
    let (view, cx) = open(&text, cx);
    hide(&view, cx, true);
    let start = PROPERTIES.len();
    let (_, at) = geometry(&view, cx, start);
    for keys in ["up", "left", "shift-up"] {
        press(&view, cx, keys);
        assert_eq!(view.read_with(cx, |editor, _| editor.selection()), start..start);
    }
    let above = point(at.x + px(1.), at.y - px(2.));
    press(&view, cx, "down");
    cx.simulate_click(above, Modifiers::none());
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |editor, _| editor.cursor()), start);

    press(&view, cx, "secondary-a");
    press(&view, cx, "secondary-c");
    assert_eq!(view.read_with(cx, |editor, _| editor.selection()), 0..text.len());
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).unwrap(), text);
    assert_eq!(view.read_with(cx, |editor, _| editor.text().to_owned()), text);
    assert_eq!(first_line(&view, cx).as_deref(), Some("first line"));
    press(&view, cx, "left");
    assert_eq!(view.read_with(cx, |editor, _| editor.selection()), start..start);
    assert_eq!(first_line(&view, cx).as_deref(), Some("first line"));
}

#[gpui::test]
fn a_note_with_only_properties_still_has_a_visible_insertion_point(cx: &mut TestAppContext) {
    let text = PROPERTIES.trim_end();
    let (view, cx) = open(text, cx);
    hide(&view, cx, true);
    let (heights, at) = geometry(&view, cx, text.len());
    assert!(heights.is_empty());
    cx.simulate_event(MouseDownEvent {
        position: at,
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count: 2,
        first_mouse: false,
    });
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    paint(&view, cx);
    press(&view, cx, "up left");
    assert_eq!(view.read_with(cx, |editor, _| editor.selection()), text.len()..text.len());
    assert_eq!(first_line(&view, cx), None);
}

#[gpui::test]
fn find_reveals_properties_until_the_caret_leaves_without_a_fold_event(cx: &mut TestAppContext) {
    let (view, cx) = open(&format!("{PROPERTIES}{BODY}"), cx);
    let events = Rc::new(RefCell::new(Vec::new()));
    let log = events.clone();
    cx.update(|_, app| app.subscribe(&view, move |_, event, _| log.borrow_mut().push(event.clone())).detach());
    hide(&view, cx, true);
    press(&view, cx, "secondary-f");
    cx.simulate_input("Secret");
    paint(&view, cx);
    let hit = PROPERTIES.find("Secret").unwrap();
    assert_eq!(view.read_with(cx, |editor, _| editor.selection()), hit..hit + "Secret".len());
    assert_eq!(geometry(&view, cx, PROPERTIES.len()).0.len(), 5);
    press(&view, cx, "escape");
    press(&view, cx, "secondary-end");
    assert_eq!(first_line(&view, cx).as_deref(), Some("first line"));
    assert!(!events.borrow().contains(&EditorEvent::FoldsChanged));
}

#[gpui::test]
fn properties_follow_host_edits_and_reveal_a_caret_restored_by_undo(cx: &mut TestAppContext) {
    let (view, cx) = open(BODY, cx);
    hide(&view, cx, true);
    view.update(cx, |editor, cx| {
        assert!(editor.edit(&Edit { range: 0..0, text: PROPERTIES.into() }, cx));
    });
    paint(&view, cx);
    assert_eq!(first_line(&view, cx).as_deref(), Some("first line"));

    let at = PROPERTIES.find("Secret").unwrap();
    view.update(cx, |editor, cx| {
        editor.move_to(at, cx);
        editor.insert("New ", cx);
    });
    paint(&view, cx);
    assert_eq!(geometry(&view, cx, PROPERTIES.len() + 4).0.len(), 5);
    press(&view, cx, "secondary-end");
    assert_eq!(first_line(&view, cx).as_deref(), Some("first line"));
    press(&view, cx, "secondary-z");
    assert_eq!(view.read_with(cx, |editor, _| editor.cursor()), at);
    assert_eq!(geometry(&view, cx, PROPERTIES.len()).0.len(), 5);

    view.update(cx, |editor, cx| {
        assert!(editor.edit(&Edit { range: 0..PROPERTIES.len(), text: String::new() }, cx));
    });
    paint(&view, cx);
    assert_eq!(first_line(&view, cx).as_deref(), Some("first line"));
    view.update(cx, |editor, cx| editor.set_text(format!("{PROPERTIES}{BODY}"), cx));
    paint(&view, cx);
    assert_eq!(first_line(&view, cx).as_deref(), Some("first line"));
}

#[gpui::test]
fn properties_do_not_have_fold_state_or_affordances(cx: &mut TestAppContext) {
    let (view, cx) = open(&format!("{PROPERTIES}first line\n# Heading\ninside"), cx);
    assert_eq!(view.read_with(cx, |editor, _| editor.layout.borrow().fold_affordances(0)), (None, None, None));
    hide(&view, cx, true);
    view.update(cx, |editor, cx| editor.set_folds(&[0], cx));
    paint(&view, cx);
    assert!(view.read_with(cx, |editor, _| editor.folds().is_empty()));
    assert_eq!(view.read_with(cx, |editor, _| editor.layout.borrow().fold_affordances(0)), (None, None, None));

    cx.update(|window, app| window.dispatch_action(Box::new(fold::FoldAll), app));
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |editor, _| editor.folds()), [PROPERTIES.len() + "first line\n".len()]);
    assert_eq!(first_line(&view, cx).as_deref(), Some("first line"));
    cx.update(|window, app| window.dispatch_action(Box::new(fold::UnfoldAll), app));
    paint(&view, cx);
    assert!(view.read_with(cx, |editor, _| editor.folds().is_empty()));
    assert_eq!(first_line(&view, cx).as_deref(), Some("first line"));
}

#[gpui::test]
fn notes_without_properties_fields_and_passages_are_unchanged(cx: &mut TestAppContext) {
    let (view, cx) = open(BODY, cx);
    let before = geometry(&view, cx, 0);
    hide(&view, cx, true);
    assert_eq!(geometry(&view, cx, 0), before);

    let field = cx.new(|cx| Editor::single_line("---".into(), "Name", cx));
    paint(&field, cx);
    let before = geometry(&field, cx, 0);
    hide(&field, cx, true);
    assert_eq!(geometry(&field, cx, 0), before);
    assert!(!field.read_with(cx, |editor, _| editor.properties_hidden()));

    view.update(cx, |editor, cx| {
        editor.set_text("before\n![[Note]]\nnext".into(), cx);
        let link = editor.embeds().remove(0);
        editor.set_embeds(vec![(link, Embed::Note { name: "Note".into(), text: format!("{PROPERTIES}{BODY}") })], cx);
    });
    paint(&view, cx);
    let (_, child) = view.read_with(cx, |editor, _| editor.embed_passage("before\n".len())).unwrap();
    let before = geometry(&child, cx, 0);
    child.update(cx, |editor, cx| editor.set_properties_hidden(true, cx));
    paint(&view, cx);
    assert_eq!(geometry(&child, cx, 0), before);
    assert!(!child.read_with(cx, |editor, _| editor.properties_hidden()));
}

#[gpui::test]
#[ignore = "a benchmark, not a test"]
fn typing_at_the_end_of_a_big_note_with_hidden_properties_is_fast(cx: &mut TestAppContext) {
    let note = format!("{PROPERTIES}{}", crate::ui_tests::bench_note());
    let (view, cx) = open(&note, cx);
    for hidden in [false, true] {
        view.update(cx, |editor, cx| editor.set_text(note.clone(), cx));
        hide(&view, cx, hidden);
        view.update(cx, |editor, cx| editor.move_to_end(cx));
        paint(&view, cx);
        crate::timing::take();
        let start = Instant::now();
        cx.simulate_input("x");
        paint(&view, cx);
        let elapsed = start.elapsed();
        let stages = crate::timing::take();
        println!(
            "editor: one character typed at the end of {} bytes (properties hidden: {hidden}) took {elapsed:?} ({:?} in layout syntax)",
            note.len(),
            crate::timing::of(&stages, "syntax")
        );
        assert_eq!(view.read_with(cx, |editor, _| editor.text().len()), note.len() + 1);
    }
}
