//! The link under the pointer: `EditorEvent::LinkHovered`, in a headless window with a simulated pointer.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyView, Entity, Modifiers, MouseButton, Pixels, Point, ScrollDelta, ScrollWheelEvent, TestAppContext, TouchPhase,
    VisualTestContext, point, px, size,
};

use crate::layout::PADDING;
use crate::{Editor, EditorEvent, Embed, HoveredLink, Mode, PassageSource, init};

type Log = Rc<RefCell<Vec<Option<HoveredLink>>>>;

const WIDTH: f32 = 800.;
const HEIGHT: f32 = 600.;
/// `[[Note]]` starts at 5; the web address after it at 20.
const NOTE: &str = "see [[Note]] and [web](https://example.org)\n\nplain text";

fn open<'a>(source: &str, mode: Mode, cx: &'a mut TestAppContext) -> (Entity<Editor>, Log, &'a mut VisualTestContext) {
    cx.update(init);
    let (view, cx) = cx.add_window_view(|_, cx| Editor::new(source.to_owned(), cx));
    cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
    view.update(cx, |view, cx| view.set_mode(mode, cx));
    paint(&view, cx);
    paint(&view, cx);
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    cx.update(|_, app| {
        app.subscribe(&view, move |_, event: &EditorEvent, _| {
            if let EditorEvent::LinkHovered(hovered) = event {
                sink.borrow_mut().push(hovered.clone());
            }
        })
        .detach()
    });
    (view, log, cx)
}

fn paint(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.), px(0.)), size(px(WIDTH), px(HEIGHT)), |_, _| AnyView::from(view.clone()));
}

fn point_at(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize) -> Point<Pixels> {
    view.read_with(cx, |view, _| {
        let column = view.column.get();
        let caret = view.layout.borrow().caret(offset);
        point(
            column.left() - view.scroll_x.get() + caret.x + px(2.),
            column.top() + px(PADDING) - view.scroll.get() + caret.y + px(3.),
        )
    })
}

fn move_to(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize, modifiers: Modifiers) {
    let at = point_at(view, cx, offset);
    cx.simulate_mouse_move(at, None, modifiers);
}

#[gpui::test]
fn the_pointer_on_a_link_reports_it_once_and_none_when_it_leaves(cx: &mut TestAppContext) {
    for mode in [Mode::Reading, Mode::LivePreview, Mode::Source] {
        let (view, log, cx) = open(NOTE, mode, cx);
        move_to(&view, cx, 9, Modifiers::none());
        {
            let log = log.borrow();
            let hovered = log.first().cloned().flatten();
            assert_eq!(log.len(), 1, "{mode:?}: {log:?}");
            let hovered = hovered.expect("a link");
            assert_eq!(hovered.link.target, "Note");
            assert_eq!(hovered.from, None);
            assert!(!hovered.secondary);
            assert_eq!(hovered.at, point_at(&view, cx, 9));
        }
        move_to(&view, cx, 8, Modifiers::none());
        assert_eq!(log.borrow().len(), 1, "{mode:?}: inside the same link");
        move_to(&view, cx, 1, Modifiers::none());
        assert_eq!(log.borrow().len(), 2, "{mode:?}");
        assert_eq!(log.borrow().last(), Some(&None));
    }
}

#[gpui::test]
fn a_web_address_reports_nothing(cx: &mut TestAppContext) {
    let (view, log, cx) = open(NOTE, Mode::Reading, cx);
    move_to(&view, cx, 25, Modifiers::none());
    assert!(log.borrow().is_empty(), "{:?}", log.borrow());
}

#[gpui::test]
fn a_one_line_field_reports_nothing(cx: &mut TestAppContext) {
    cx.update(init);
    let (field, cx) = cx.add_window_view(|_, cx| Editor::single_line("[[Note]]".into(), "", cx));
    cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
    paint(&field, cx);
    let seen = Rc::new(RefCell::new(0));
    let sink = seen.clone();
    cx.update(|_, app| {
        app.subscribe(&field, move |_, event: &EditorEvent, _| {
            if matches!(event, EditorEvent::LinkHovered(_)) {
                *sink.borrow_mut() += 1;
            }
        })
        .detach()
    });
    move_to(&field, cx, 4, Modifiers::none());
    assert_eq!(*seen.borrow(), 0);
}

#[gpui::test]
fn secondary_over_the_link_reports_it_again(cx: &mut TestAppContext) {
    let (view, log, cx) = open(NOTE, Mode::LivePreview, cx);
    let handle = view.read_with(cx, |view, _| view.focus_handle.clone());
    cx.update(|window, _| window.focus(&handle));
    paint(&view, cx);
    move_to(&view, cx, 9, Modifiers::none());
    move_to(&view, cx, 9, Modifiers::secondary_key());
    assert_eq!(
        log.borrow().iter().map(|h| h.as_ref().map(|h| h.secondary)).collect::<Vec<_>>(),
        [Some(false), Some(true)]
    );
    cx.simulate_modifiers_change(Modifiers::none());
    assert_eq!(log.borrow().last().cloned().flatten().map(|h| h.secondary), Some(false));
    assert_eq!(log.borrow().len(), 3);
}

#[gpui::test]
fn a_button_and_a_scroll_take_the_link_away(cx: &mut TestAppContext) {
    let long = format!("{NOTE}{}", "\n\nmore text".repeat(80));
    let (view, log, cx) = open(&long, Mode::Reading, cx);
    move_to(&view, cx, 9, Modifiers::none());
    let at = point_at(&view, cx, 9);
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    assert_eq!(log.borrow().len(), 2);
    assert_eq!(log.borrow().last(), Some(&None));

    move_to(&view, cx, 9, Modifiers::none());
    assert_eq!(log.borrow().len(), 3);
    cx.simulate_event(ScrollWheelEvent {
        position: at,
        delta: ScrollDelta::Pixels(point(px(0.), px(-200.))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
    });
    paint(&view, cx);
    assert_eq!(log.borrow().len(), 4, "{:?}", log.borrow());
    assert_eq!(log.borrow().last(), Some(&None));
}

#[gpui::test]
fn a_link_in_an_embedded_note_comes_from_the_host_with_its_source(cx: &mut TestAppContext) {
    let (host, log, cx) = open("before\n![[Note]]\nnext", Mode::Reading, cx);
    let link = host.update(cx, |editor, cx| {
        let link = editor.embeds().remove(0);
        editor
            .set_embeds(vec![(link.clone(), Embed::Note { name: "Note".into(), text: "go [[Other]] now".into() })], cx);
        link
    });
    paint(&host, cx);
    paint(&host, cx);
    let Some((bounds, child)) = host.read_with(cx, |editor, _| editor.embed_passage("before\n".len())) else {
        panic!("the embed has a passage");
    };
    let at = child.read_with(cx, |child, _| {
        let caret = child.layout.borrow().caret(5);
        point(bounds.left() + caret.x + px(3.), bounds.top() + px(5.))
    });
    cx.simulate_mouse_move(at, None, Modifiers::none());
    let seen = log.borrow().iter().flatten().cloned().collect::<Vec<_>>();
    assert!(
        seen.iter().any(|h| h.link.target == "Other" && h.from == Some(PassageSource::Embed(link.clone()))),
        "{seen:?}"
    );
}

#[gpui::test]
fn the_pointer_leaving_the_editor_reports_none(cx: &mut TestAppContext) {
    let (view, log, cx) = open(NOTE, Mode::Reading, cx);
    move_to(&view, cx, 9, Modifiers::none());
    cx.simulate_mouse_move(point(px(WIDTH + 50.), px(10.)), None, Modifiers::none());
    assert_eq!(log.borrow().len(), 2, "{:?}", log.borrow());
    assert_eq!(log.borrow().last(), Some(&None));
}
