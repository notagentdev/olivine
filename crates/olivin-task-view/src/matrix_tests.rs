use super::*;
use gpui::{AnyView, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, size};
use std::{cell::RefCell, rc::Rc};

#[gpui::test]
fn matrix_filters_closed_notes_and_drag_sets_priority_and_due(cx: &mut TestAppContext) {
    cx.update(olivin_ui::init);
    let today = "2026-03-02".parse().unwrap();
    let notes = [
        ("low", None),
        ("highest", Some("2026-03-04T12:00")),
        ("low", Some("2026-03-01")),
        ("high", Some("2026-03-05")),
        ("normal", None),
        ("normal", None),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (priority, due))| {
        (
            VaultPath::new(&format!("{i}.md")).unwrap(),
            TaskNote {
                title: i.to_string(),
                priority: priority.into(),
                due: due.map(String::from),
                archived: i == 4,
                status: if i == 5 { "done" } else { "open" }.into(),
                ..Default::default()
            },
        )
    })
    .collect();
    let (view, cx) = cx.add_window_view(|_, cx| Matrix::new(notes, today, ColorBy::None, cx));
    let size = size(px(800.), px(600.));
    cx.simulate_resize(size);
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, event: &TaskEvent, _| {
            if let TaskEvent::EditNote(_, n) = event {
                sink.borrow_mut().push((n.priority.clone(), n.due.clone()));
            }
        })
        .detach()
    });
    let paint = |cx: &mut VisualTestContext| {
        cx.draw(point(px(0.), px(0.)), size, |_, _| AnyView::from(view.clone()));
        cx.update(|w, _| w.refresh());
    };
    paint(cx);
    assert!(cx.debug_bounds("matrix-4").is_none());
    assert!(cx.debug_bounds("matrix-5").is_none());
    let m = Modifiers::none();
    for (step, (from, to)) in [
        ("matrix-0", "Important · Urgent"), // refreshed mid-drag
        ("matrix-0", "Not important · Not urgent"),
        ("matrix-0", "Important · Urgent"),
        ("matrix-1", "Not important · Not urgent"),
        ("matrix-2", "Important · Urgent"),
        ("matrix-3", "Important · Urgent"),
    ]
    .into_iter()
    .enumerate()
    {
        let from = cx.debug_bounds(from).unwrap().center();
        let to = cx.debug_bounds(to).unwrap().center();
        cx.simulate_mouse_move(from, None, m);
        cx.simulate_mouse_down(from, MouseButton::Left, m);
        cx.simulate_mouse_move(point(from.x + px(10.), from.y), MouseButton::Left, m);
        if step == 0 {
            view.update(cx, |v, cx| v.set_notes(v.notes.clone(), today, ColorBy::None, cx));
            paint(cx);
        }
        cx.simulate_mouse_move(to, MouseButton::Left, m);
        paint(cx);
        cx.simulate_mouse_up(to, MouseButton::Left, m);
        paint(cx);
        if step < 2 {
            assert!(events.borrow().is_empty());
        }
    }
    assert_eq!(
        *events.borrow(),
        vec![
            ("high".into(), Some(today.to_string())),
            ("normal".into(), None),
            ("high".into(), Some("2026-03-01".into())),
            ("high".into(), Some(today.to_string()))
        ]
    );
}
