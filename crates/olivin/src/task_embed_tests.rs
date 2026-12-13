use super::*;
use crate::root::Launch;
use crate::ui_tests::{Fixture, active_path, bounds, click, disk, drag, opening, path, repaint, start, workspace};
use chrono::Datelike;
use gpui::{Modifiers, ScrollDelta, ScrollWheelEvent, TestAppContext, TouchPhase, VisualTestContext, point};

#[test]
fn tasknotes_filters_use_board_values_and_report_every_unknown_line() {
    let block = parse(
        "view: wrong\nstatus: open\npriority: high\nproject: [[Work]]\ncontext: desk\ntag: a\ndue: 2026-01-02T09:30\nwhat\nfoo: bar\nview: matrix",
    );
    assert_eq!(block.kind, Kind::Kanban);
    assert_eq!(block.errors, ["view: wrong", "what", "foo: bar", "view: matrix"]);
    let note = olivin_tasks::TaskNote {
        status: "open".into(),
        priority: "high".into(),
        projects: vec!["[[Work]]".into()],
        contexts: vec!["desk".into()],
        tags: vec!["task".into(), "a".into()],
        due: Some("2026-01-02T09:30".into()),
        ..Default::default()
    };
    assert_eq!(block.filters.len(), 6);
    for (field, value) in block.filters {
        assert!(field.matches(&note, &value));
        assert!(!field.matches(&note, "missing"));
    }
}

fn open<'a>(cx: &'a mut TestAppContext, fixture: &Fixture) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let (root, cx) = start(cx, fixture, Launch { open: vec!["Host.md".into()], ..opening(fixture) });
    repaint(cx);
    assert_eq!(bounds(cx, "tasknotes-view").size.height, px(360.));
    (workspace(cx, &root), cx)
}

const TASK: &str = "---\ntags: [task]\ntitle: Study\nstatus: open\npriority: normal\n---\n";

#[gpui::test]
fn tasknotes_board_changes_status_and_opens_the_task_not_the_fence(cx: &mut TestAppContext) {
    let host = "Host\n\n```tasknotes\npriority: normal\ninvalid\n```\n";
    let fixture = Fixture::new(&[("Host.md", host), ("Task.md", TASK)]);
    let (ws, cx) = open(cx, &fixture);
    assert!(bounds(cx, "tasknotes-errors").size.height > px(0.));
    click(cx, "check-0");
    repaint(cx);
    cx.read(|app| assert_eq!(ws.read(app).tasks.index.notes.get(&path("Task.md")).unwrap().status, "done"));
    click(cx, "title-0");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Task.md"));
    assert_eq!(disk(&fixture, "Host.md"), host);
}

#[gpui::test]
fn tasknotes_matrix_drag_and_click_use_the_filtered_task(cx: &mut TestAppContext) {
    let host = "Host\n\n```tasknotes\nview: matrix\npriority: normal\n```\n";
    let fixture = Fixture::new(&[("Host.md", host), ("Task.md", TASK), ("Other.md", &TASK.replace("normal", "low"))]);
    let (ws, cx) = open(cx, &fixture);
    assert!(cx.debug_bounds("matrix-1").is_none());
    let from = bounds(cx, "matrix-0").center();
    let to = bounds(cx, "Not important · Urgent").center();
    drag(cx, from, to);
    cx.read(|app| assert!(ws.read(app).tasks.index.notes.get(&path("Task.md")).unwrap().due.is_some()));
    click(cx, "matrix-0");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Task.md"));
    assert_eq!(disk(&fixture, "Host.md"), host);
}

fn calendar_click(cx: &mut TestAppContext, view: &str, day: chrono::NaiveDate) {
    let host = format!("Host\n\n```tasknotes\nview: {view}\nstatus: open\n```\n");
    let task = TASK.replace("title:", &format!("scheduled: {day}\ntitle:"));
    let fixture = Fixture::new(&[("Host.md", &host), ("Task.md", &task)]);
    let (ws, cx) = open(cx, &fixture);
    let card = format!("cal-Scheduled-0-{day}");
    if view == "calendar" {
        let from = bounds(cx, &card).center();
        let host = bounds(cx, "tasknotes-view");
        cx.simulate_event(ScrollWheelEvent {
            position: from,
            delta: ScrollDelta::Pixels(point(px(0.), px(-10.))),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
        });
        repaint(cx);
        assert!(bounds(cx, &card).center().y < from.y);
        assert_eq!(bounds(cx, "tasknotes-view"), host);
    }
    click(cx, &card);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Task.md"));
}

#[gpui::test]
fn tasknotes_calendar_opens_the_task(cx: &mut TestAppContext) {
    calendar_click(cx, "calendar", Local::now().date_naive().with_day(1).unwrap());
}

#[gpui::test]
fn tasknotes_agenda_opens_the_task(cx: &mut TestAppContext) {
    calendar_click(cx, "agenda", Local::now().date_naive());
}
