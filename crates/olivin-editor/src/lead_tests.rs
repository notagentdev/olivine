use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    ClickEvent, Entity, Modifiers, ScrollDelta, ScrollWheelEvent, TestAppContext, TouchPhase, VisualTestContext,
};

use super::*;
use crate::layout::paragraph_metrics;
use crate::ui_tests::{focus, open, paint};

const LEAD_HEIGHT: f32 = 52.;

struct Lead(usize);

impl Render for Lead {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().id("lead-test").size_full().on_click(cx.listener(|lead, _: &ClickEvent, _, _| lead.0 += 1))
    }
}

fn geometry(note: &Entity<Editor>, cx: &mut VisualTestContext) -> (Point<Pixels>, Point<Pixels>, Pixels) {
    note.read_with(cx, |editor, _| {
        let origin = editor.text_origin(editor.column.get());
        let layout = editor.layout.borrow();
        let arrow = layout.fold_affordances(0).0.expect("heading fold arrow");
        let (number, y, _, _) = layout.number_rows(editor.cursor(), px(0.), px(600.)).next().unwrap();
        assert_eq!(number, 1);
        (origin + layout.caret(0), origin + arrow, origin.y + y)
    })
}

#[gpui::test]
fn a_lead_shifts_text_clicks_folds_and_line_numbers_and_scrolls_with_them(cx: &mut TestAppContext) {
    let (note, cx) = open(&format!("# Heading\n{}", "a line\n".repeat(90)), cx);
    focus(&note, cx);
    note.update(cx, |note, cx| note.set_options(EditorOptions { line_numbers: true, ..note.options() }, cx));
    paint(&note, cx);
    let (line, arrow, number) = geometry(&note, cx);
    let at = line + point(px(4.), px(4.));
    let wheel = ScrollWheelEvent {
        position: at,
        delta: ScrollDelta::Pixels(point(px(0.), px(-200.))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
    };
    cx.simulate_event(wheel.clone());
    paint(&note, cx);
    let scrolled = note.read_with(cx, |note, _| note.scroll_top());
    assert!(scrolled > LEAD_HEIGHT);
    note.update(cx, |note, cx| note.set_scroll_top(0., cx));
    paint(&note, cx);
    let lead = cx.new(|_| Lead(0));
    let height = px(LEAD_HEIGHT);
    note.update(cx, |note, cx| note.set_lead(Some(HostView { view: lead.clone().into(), height, fit: None }), cx));
    paint(&note, cx);
    let dy = point(px(0.), height);
    assert_eq!(geometry(&note, cx), (line + dy, arrow + dy, number + height));

    note.update(cx, |note, cx| note.move_to(16, cx));
    paint(&note, cx);
    let before = note.read_with(cx, |note, _| note.cursor());
    cx.simulate_click(at, Modifiers::none());
    assert_eq!(lead.read_with(cx, |lead, _| lead.0), 1);
    assert_eq!(note.read_with(cx, |note, _| note.cursor()), before);
    cx.simulate_click(at + dy, Modifiers::none());
    paint(&note, cx);
    assert_eq!(note.read_with(cx, |note, _| note.cursor()), 0);

    cx.simulate_click(arrow + dy, Modifiers::none());
    paint(&note, cx);
    assert_eq!(note.read_with(cx, |note, _| note.folds()), [0]);
    cx.simulate_click(arrow + dy, Modifiers::none());
    paint(&note, cx);
    assert!(note.read_with(cx, |note, _| note.folds()).is_empty());

    cx.simulate_event(wheel);
    paint(&note, cx);
    assert_eq!(note.read_with(cx, |note, _| note.scroll_top()), scrolled);
    cx.simulate_click(at, Modifiers::none());
    assert_eq!(lead.read_with(cx, |lead, _| lead.0), 1, "the lead scrolled out of the viewport");

    note.update(cx, |note, cx| {
        note.set_lead(None, cx);
        note.set_lead(None, cx); // A repeated removal leaves the text at the same origin.
        note.set_scroll_top(0., cx);
    });
    paint(&note, cx);
    assert_eq!(geometry(&note, cx), (line, arrow, number));
    cx.simulate_click(at, Modifiers::none());
    assert_eq!(note.read_with(cx, |note, _| note.cursor()), 0);
}

#[gpui::test]
fn up_on_the_first_drawn_line_requests_the_lead_and_focus_start_returns_to_zero(cx: &mut TestAppContext) {
    let properties = "---\ntag: one\n---\n";
    let source = format!("{properties}first line\nsecond line");
    let (note, cx) = open(&source, cx);
    let lead = cx.new(|_| Lead(0));
    let events = Rc::new(Cell::new(0));
    let count = events.clone();
    cx.update(|_, app| {
        app.subscribe(&note, move |_, event, _| {
            if matches!(event, EditorEvent::LeadRequested) {
                count.set(count.get() + 1);
            }
        })
        .detach();
    });
    note.update(cx, |note, cx| {
        note.set_properties_hidden(true, cx);
        note.set_lead(Some(HostView { view: lead.into(), height: px(LEAD_HEIGHT), fit: None }), cx);
        note.move_to_end(cx);
    });
    focus(&note, cx);
    cx.simulate_keystrokes("up");
    paint(&note, cx);
    assert_eq!(events.get(), 0);
    cx.simulate_keystrokes("up");
    paint(&note, cx);
    assert_eq!(events.get(), 1);
    note.read_with(cx, |note, _| assert_eq!(note.layout.borrow().paragraph_text(0), Some("first line")));
    cx.update(|window, app| note.update(app, |note, cx| note.focus_start(window, cx)));
    paint(&note, cx);
    assert_eq!(note.read_with(cx, |note, _| note.selection()), 0..0);
    assert!(cx.update(|window, app| note.focus_handle(app).is_focused(window)));
}

#[gpui::test]
fn a_heading_field_shapes_literal_text_in_note_heading_metrics(cx: &mut TestAppContext) {
    let (field, cx) = cx.add_window_view(|_, cx| Editor::single_line_heading("# Literal title".into(), cx));
    field.update(cx, |field, cx| field.set_scale(1.5, cx));
    paint(&field, cx);
    let (font, height) = paragraph_metrics(Some(1), FONT_TEXT * 1.5);
    field.read_with(cx, |field, _| {
        let layout = field.layout.borrow();
        assert_eq!(layout.shaped_font_size(0), Some(font));
        assert_eq!(layout.paragraph_heights(), [height]);
        assert_eq!(layout.paragraph_text(0), Some("# Literal title"));
    });
}
