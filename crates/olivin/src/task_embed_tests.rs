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
    let host = format!("Host\n\n```tasknotes\nview: {view}\nstatus: open\n```\n{}", "More\n".repeat(80));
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
        // The calendar shows all of its content: the wheel over it scrolls the note.
        let moved = bounds(cx, "tasknotes-view").origin.y - host.origin.y;
        assert!(moved < px(0.));
        assert_eq!(bounds(cx, &card).center().y - from.y, moved);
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

#[gpui::test]
fn a_task_view_in_a_note_is_as_high_as_its_content(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..40).map(|n| format!("Task {n:02}.md")).collect();
    let mut heights = Vec::new();
    for count in [1, 20, 40] {
        let mut files = vec![("Host.md", "Host\n\n```tasknotes\nview: kanban\n```\n")];
        files.extend(names.iter().take(count).map(|name| (name.as_str(), TASK)));
        let fixture = Fixture::new(&files);
        let (_, cx) = open(cx, &fixture);
        repaint(cx);
        repaint(cx);
        heights.push(f32::from(bounds(cx, "tasknotes-view").size.height));
    }
    let [one, twenty, forty] = heights[..] else { panic!("{heights:?}") };
    assert!(one < 250. && twenty > 600. && forty > 1.8 * twenty, "{heights:?}");
}

#[gpui::test]
fn a_long_task_list_scrolls_in_its_own_room(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..201).map(|n| format!("Task {n:03}.md")).collect();
    let mut files = vec![("Host.md", "Host\n\n```tasknotes\nview: kanban\n```\n")];
    files.extend(names.iter().map(|name| (name.as_str(), TASK)));
    let fixture = Fixture::new(&files);
    let (_, cx) = open(cx, &fixture);
    repaint(cx);
    repaint(cx);
    let height = f32::from(bounds(cx, "tasknotes-view").size.height);
    assert!((200. * 72. ..200. * 72. + 200.).contains(&height), "{height}");
}
