use super::*;
use gpui::{AnyView, Entity, Modifiers, TestAppContext, VisualTestContext, point, size};
use std::cell::RefCell;

fn day() -> Day {
    "2026-03-06".parse().unwrap()
}
fn note(name: &str, at: &str) -> (VaultPath, TaskNote) {
    (VaultPath::new(name).unwrap(), TaskNote { title: name.into(), scheduled: Some(at.into()), ..Default::default() })
}
fn open(cx: &mut TestAppContext) -> (Entity<TaskCalendar>, &mut VisualTestContext) {
    cx.update(olivin_ui::init);
    cx.update(olivin_editor::init);
    let (view, cx) = cx.add_window_view(|w, cx| {
        let mut cal = TaskCalendar::new(midnight(day()).and_utc(), chrono_tz::UTC, cx);
        cal.focus.focus(w);
        cal.notes = vec![note("A.md", "2026-03-06T09:00"), note("B.md", "2026-03-06T10:00")];
        cal.options.work_hours = 8..18;
        cal.mode = Mode::Week;
        cal
    });
    cx.simulate_resize(size(px(1150.), px(860.)));
    paint(&view, cx);
    paint(&view, cx);
    (view, cx)
}
fn paint(view: &Entity<TaskCalendar>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.), px(0.)), size(px(1150.), px(860.)), |_, _| AnyView::from(view.clone()));
    cx.update(|w, _| w.refresh());
}
fn center(cx: &mut VisualTestContext, id: &'static str) -> Point<Pixels> {
    cx.debug_bounds(id).unwrap_or_else(|| panic!("missing {id}")).center()
}
fn click(view: &Entity<TaskCalendar>, cx: &mut VisualTestContext, id: &'static str) {
    let p = center(cx, id);
    cx.simulate_click(p, Modifiers::none());
    paint(view, cx);
}
fn events<E: Clone + 'static>(view: &Entity<TaskCalendar>, cx: &mut VisualTestContext) -> Rc<RefCell<Vec<E>>>
where
    TaskCalendar: EventEmitter<E>,
{
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    cx.update(|_, app| app.subscribe(view, move |_, e: &E, _| sink.borrow_mut().push(e.clone())).detach());
    log
}

#[gpui::test]
fn overflow_and_mixed_selection_are_safe(cx: &mut TestAppContext) {
    let (v, cx) = open(cx);
    let log = events::<TaskEvent>(&v, cx);
    v.update(cx, |s, cx| {
        s.options.timed_limit = 1;
        s.notes[0].1.due = Some(day().to_string());
        cx.notify();
    });
    paint(&v, cx);
    click(&v, cx, "cal-+1 more");
    assert!(v.read_with(cx, |v, _| v.expanded.contains(&day())));
    click(&v, cx, A);
    let p = center(cx, "cal-Due-0-2026-03-06");
    cx.simulate_click(p, Modifiers::secondary_key());
    paint(&v, cx);
    key(&v, cx, "alt-right");
    assert!(log.borrow().is_empty());
    key(&v, cx, "escape");
    click(&v, cx, "cal-Mini");
    click(&v, cx, "density-2026-03-06");
    assert_eq!(v.read_with(cx, |s, _| (s.mode, s.day)), (Mode::Day, day()));
}

#[gpui::test]
fn dst_gap_rejects_the_whole_batch(cx: &mut TestAppContext) {
    let (v, cx) = open(cx);
    let log = events::<TaskEvent>(&v, cx);
    v.update(cx, |s, cx| {
        s.zone = chrono_tz::America::New_York;
        s.notes[0].1.scheduled = Some("2026-03-07T10:00".into());
        s.notes[1].1.scheduled = Some("2026-03-07T02:30".into());
        s.selection = s.project().remove(&days(day(), 1)).unwrap();
        s.selection.reverse();
        assert_eq!(s.selection.len(), 2);
        assert!(s.change(Delta::days(1), None, None, cx).is_none());
        s.selection.pop();
        s.change(Delta::days(1), None, None, cx).unwrap();
    });
    assert!(
        matches!(log.borrow().as_slice(),[TaskEvent::EditNote(_,n)] if n.scheduled.as_deref()==Some("2026-03-08T10:00"))
    );
}

#[gpui::test]
fn navigation_and_modes(cx: &mut TestAppContext) {
    let (v, cx) = open(cx);
    click(&v, cx, "cal-next");
    assert_eq!(v.read_with(cx, |v, _| v.day), days(day(), 7));
    click(&v, cx, "cal-previous");
    assert_eq!(v.read_with(cx, |v, _| v.day), day());
    v.update(cx, |v, _| v.options.first_weekday = Weekday::Sun);
    for (selector, mode) in [
        ("cal-Year", Mode::Year),
        ("cal-Mini", Mode::Mini),
        ("cal-Month", Mode::Month),
        ("cal-List", Mode::List),
        ("cal-Agenda", Mode::Agenda),
        ("cal-Custom", Mode::Custom),
        ("cal-Day", Mode::Day),
        ("cal-Week", Mode::Week),
    ] {
        click(&v, cx, selector);
        assert_eq!(v.read_with(cx, |v, _| v.mode), mode);
        if matches!(mode, Mode::Month | Mode::Mini | Mode::Week) {
            assert_eq!(v.read_with(cx, |v, _| v.bounds().0.weekday()), Weekday::Sun);
        }
    }
    cx.simulate_resize(size(px(620.), px(860.)));
    paint(&v, cx);
    assert_eq!(v.read_with(cx, |v, _| v.mode()), Mode::List);
}

fn key(v: &Entity<TaskCalendar>, cx: &mut VisualTestContext, key: &str) {
    cx.simulate_keystrokes(key);
    paint(v, cx);
}
fn slot(cx: &mut VisualTestContext, id: &'static str, hour: u32) -> Point<Pixels> {
    let b = cx.debug_bounds(id).unwrap();
    point(b.center().x, b.top() + b.size.height * ((hour - 8) as f32 / 10.))
}
fn drag(v: &Entity<TaskCalendar>, cx: &mut VisualTestContext, start: Point<Pixels>, end: Point<Pixels>) {
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
    paint(v, cx);
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    paint(v, cx);
}
const A: &str = "cal-Scheduled-0-2026-03-06";
const B: &str = "cal-Scheduled-1-2026-03-06";
const FRI: &str = "hours-2026-03-06";
const SAT: &str = "hours-2026-03-07";

#[gpui::test]
fn drag_resize_and_batch_moves(cx: &mut TestAppContext) {
    let (v, cx) = open(cx);
    let log = events::<TaskEvent>(&v, cx);
    let from = center(cx, A);
    let to = slot(cx, SAT, 11);
    drag(&v, cx, from, to);
    assert!(
        matches!(log.borrow().last(),Some(TaskEvent::EditNote(_,n)) if n.scheduled.as_deref()==Some("2026-03-07T11:00")),
        "{:?}",
        log.borrow()
    );
    let from = center(cx, "resize-Scheduled-0");
    let to = slot(cx, FRI, 10);
    drag(&v, cx, from, to);
    assert!(matches!(log.borrow().last(),Some(TaskEvent::EditNote(_,n)) if n.time_estimate==Some(60)));
    click(&v, cx, "cal-Open");
    assert!(matches!(log.borrow().last(), Some(TaskEvent::Open { .. })));
    let p = center(cx, B);
    cx.simulate_click(p, Modifiers { shift: true, ..Modifiers::none() });
    paint(&v, cx);
    key(&v, cx, "alt-right");
    assert!(
        matches!(log.borrow().last(),Some(TaskEvent::EditNotes(edits)) if edits.len()==2 && edits[1].1.scheduled.as_deref()==Some("2026-03-07T10:00"))
    );
    click(&v, cx, "cal-−1 day");
    click(&v, cx, "cal-+1 day");
    for key_name in ["alt-left", "alt-up", "alt-down"] {
        key(&v, cx, key_name);
    }
    assert!(
        matches!(log.borrow().last(),Some(TaskEvent::EditNotes(edits)) if edits[0].1.scheduled.as_deref()==Some("2026-03-06T09:15"))
    );
    let p = center(cx, B);
    cx.simulate_click(p, Modifiers::secondary_key());
    paint(&v, cx);
    assert_eq!(v.read_with(cx, |v, _| v.selection.len()), 1);
    click(&v, cx, "cal-Close");
    assert!(v.read_with(cx, |v, _| v.selection.is_empty()));
}

#[gpui::test]
fn range_log_block_and_delete(cx: &mut TestAppContext) {
    let (v, cx) = open(cx);
    let log = events::<TaskEvent>(&v, cx);
    let requests = events::<CalendarEvent>(&v, cx);
    let start = slot(cx, FRI, 12);
    let end = slot(cx, FRI, 13);
    drag(&v, cx, start, end);
    click(&v, cx, "cal-Log A.md");
    click(&v, cx, "cal-Block B.md");
    let Some(CalendarEvent::Block { block: Some(block), .. }) = requests.borrow().last().cloned() else {
        panic!("no block")
    };
    assert_eq!(block.tasks, ["[[B]]"]);
    assert_eq!(block.end - block.start, Delta::hours(1));
    let Some(TaskEvent::EditNote(_, n)) = log.borrow().last().cloned() else { panic!("no log") };
    assert_eq!(time::total(&n), Delta::hours(1));
    v.update(cx, |s, cx| {
        s.clear();
        s.notes[0].1 = n;
        s.blocks.push(block);
        cx.notify();
    });
    paint(&v, cx);
    click(&v, cx, "cal-Entry(0)-0-2026-03-06");
    key(&v, cx, "alt-right");
    assert!(
        matches!(log.borrow().last(),Some(TaskEvent::EditNote(_,n)) if n.time_entries[0].start.starts_with("2026-03-07T12:00") && time::total(n)==Delta::hours(1))
    );
    let target = center(cx, "day-2026-03-07");
    let from = center(cx, "cal-Entry(0)-0-2026-03-06");
    let before = log.borrow().len();
    drag(&v, cx, from, target);
    assert_eq!(log.borrow().len(), before);
    click(&v, cx, "cal-Delete entry");
    assert!(matches!(log.borrow().last(),Some(TaskEvent::EditNote(_,n)) if n.time_entries.is_empty()));
    let from = center(cx, "cal-Block-0-2026-03-06");
    drag(&v, cx, from, target);
    assert_eq!(requests.borrow().len(), 1);
    let to = slot(cx, SAT, 11);
    drag(&v, cx, from, to);
    assert!(
        matches!(requests.borrow().last(),Some(CalendarEvent::Block{previous:Some(_),block:Some(block)}) if block.start.date_naive()==days(day(),1))
    );
    cx.simulate_mouse_down(start, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(start, MouseButton::Right, Modifiers::none());
    paint(&v, cx);
    click(&v, cx, "cal-Block");
    assert!(
        matches!(requests.borrow().last(),Some(CalendarEvent::Block{previous:None,block:Some(block)}) if block.tasks.is_empty())
    );
}

#[gpui::test]
fn a_selected_block_is_renamed_linked_unlinked_deleted_and_undone(cx: &mut TestAppContext) {
    let (v, cx) = open(cx);
    let requests = events::<CalendarEvent>(&v, cx);
    let block = time::TimeBlock {
        id: "tb-1".into(),
        title: "Focus".into(),
        start: "2026-03-06T12:00:00Z".parse().unwrap(),
        end: "2026-03-06T13:00:00Z".parse().unwrap(),
        tasks: vec!["[[A]]".into()],
        ..Default::default()
    };
    v.update(cx, |s, cx| {
        s.blocks = vec![block.clone()];
        cx.notify();
    });
    paint(&v, cx);
    let last = || requests.borrow().last().cloned();
    click(&v, cx, "cal-Block-0-2026-03-06");
    click(&v, cx, "cal-Rename block");
    // The field is the editor of the other dialogs: it has a caret and takes text of an input method or the clipboard.
    paint(&v, cx);
    key(&v, cx, "secondary-a");
    cx.simulate_input("Wrte");
    key(&v, cx, "left left i enter");
    assert!(
        matches!(last(), Some(CalendarEvent::Block { previous: Some(p), block: Some(b) }) if p == block && b.title == "Write" && b.id == "tb-1")
    );
    click(&v, cx, "cal-Attach note");
    paint(&v, cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("Plan x".into()));
    key(&v, cx, "secondary-v enter");
    assert!(matches!(last(), Some(CalendarEvent::Block { block: Some(b), .. }) if b.tasks == ["[[A]]", "[[Plan x]]"]));
    click(&v, cx, "cal-Link B.md");
    assert!(matches!(last(), Some(CalendarEvent::Block { block: Some(b), .. }) if b.tasks == ["[[A]]", "[[B]]"]));
    click(&v, cx, "cal-Unlink [[A]]");
    assert!(matches!(last(), Some(CalendarEvent::Block { block: Some(b), .. }) if b.tasks.is_empty()));
    click(&v, cx, "cal-Delete block");
    assert!(matches!(last(), Some(CalendarEvent::Block { previous: Some(p), block: None }) if p.id == "tb-1"));
    key(&v, cx, "secondary-z");
    assert!(matches!(last(), Some(CalendarEvent::Undo { redo: false })));
    key(&v, cx, "secondary-shift-z");
    assert!(matches!(last(), Some(CalendarEvent::Undo { redo: true })));
}

#[gpui::test]
fn recurrence_layers_and_feed_actions(cx: &mut TestAppContext) {
    let (v, cx) = open(cx);
    let log = events::<TaskEvent>(&v, cx);
    let requests = events::<CalendarEvent>(&v, cx);
    v.update(cx, |s, cx| {
        s.notes[0].1.recurrence = Some("DTSTART:20260306T090000Z\nRRULE:FREQ=DAILY;COUNT=3".into());
        s.notes[0].1.skipped_instances = vec!["2026-03-08".into()];
        let feed = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:meet\nSUMMARY:Lunch\n\
                    DTSTART:20260306T120000Z\nDTEND:20260306T130000Z\nEND:VEVENT\nEND:VCALENDAR";
        s.feeds = ics::parse(feed, day(), s.zone);
        assert!(!s.project().contains_key(&days(day(), 2)));
        cx.notify();
    });
    paint(&v, cx);
    let from = center(cx, "cal-Pattern-0-2026-03-07");
    let to = slot(cx, FRI, 11);
    drag(&v, cx, from, to);
    assert!(matches!(log.borrow().last(),Some(TaskEvent::CreateNote(n)) if n.extra["occurrence_date"]=="2026-03-07"));
    let to = slot(cx, SAT, 11);
    drag(&v, cx, from, to);
    assert!(
        matches!(log.borrow().last(),Some(TaskEvent::EditNote(_,n)) if n.scheduled.as_deref()==Some("2026-03-06T11:00"))
    );
    click(&v, cx, "cal-Feed-0-2026-03-06");
    click(&v, cx, "cal-Refresh");
    click(&v, cx, "cal-Series");
    click(&v, cx, "cal-Meeting note");
    assert!(matches!(
        requests.borrow().as_slice(),
        [CalendarEvent::Refresh, CalendarEvent::Meeting { series: true, .. }]
    ));
    click(&v, cx, "cal-Meeting task");
    assert!(matches!(log.borrow().last(),Some(TaskEvent::CreateNote(n)) if n.time_estimate==Some(60)));
    click(&v, cx, "cal-Link A.md");
    assert!(matches!(log.borrow().last(),Some(TaskEvent::EditNote(_,n)) if n.tags.contains(&"ics_event".to_string())));
    let Some(TaskEvent::EditNote(_, linked)) = log.borrow().last().cloned() else { panic!("missing linked note") };
    v.update(cx, |v, cx| {
        v.notes[0].1 = linked;
        cx.notify()
    });
    paint(&v, cx);
    click(&v, cx, "cal-Open A.md");
    assert!(matches!(log.borrow().last(),Some(TaskEvent::Open{path,new_tab:false,..}) if path.stem()=="A"));
    click(&v, cx, "cal-Layers");
    click(&v, cx, "cal-Feeds");
    click(&v, cx, "cal-Skipped");
    assert!(v.read_with(cx, |s, _| !s.visible(Layer::Feeds) && s.project().contains_key(&days(day(), 2))));
}

#[gpui::test]
fn calendar_extra_agenda_uses_creation_date_and_earliest_overdue(cx: &mut TestAppContext) {
    let (v, cx) = open(cx);
    v.update(cx, |s, cx| {
        s.options.hide_subtasks = true;
        s.notes[0].1.scheduled = None;
        s.notes[0].1.date_created = Some(day().to_string());
        s.notes[1].1.extra.insert("parent".into(), "A".into());
        s.notes[1].1.due = Some("2026-03-04".into());
        s.tick(midnight(day()).and_utc() + Delta::hours(11), cx);
    });
    paint(&v, cx);
    assert_eq!(v.read_with(cx, |s, _| s.now), midnight(day()) + Delta::hours(11));
    click(&v, cx, "cal-Agenda");
    v.read_with(cx, |s, _| {
        assert!(matches!(s.project()[&day()].as_slice(), [Item { kind: Kind::Density, index: 0, .. }]))
    });
    click(&v, cx, "cal-Overdue");
    assert_eq!(v.read_with(cx, |s, _| s.day), days(day(), -2));
    click(&v, cx, "cal-1 month");
    click(&v, cx, "cal-next");
    assert_eq!(v.read_with(cx, |s, _| s.day.to_string()), "2026-04-01");
}

#[gpui::test]
fn calendar_extra_month_expands_spans_and_named_properties(cx: &mut TestAppContext) {
    let (v, cx) = open(cx);
    v.update(cx, |s, cx| {
        s.options.week_numbers = true;
        s.options.all_day_limit = 1;
        s.options.hidden.remove(&Layer::Spans);
        s.options.properties.push(PropertyEvent {
            start: "begin".into(),
            end: Some("finish".into()),
            title: Some("label".into()),
            accent: None,
        });
        let n = &mut s.notes[0].1;
        n.due = Some("2026-03-07".into());
        for (k, val) in [("begin", "2026-03-06"), ("finish", "2026-03-07"), ("label", "Release")] {
            n.extra.insert(k.into(), val.into());
        }
        cx.notify();
    });
    click(&v, cx, "cal-Month");
    v.read_with(cx, |s, _| {
        let schedule = s.project();
        let items = &schedule[&day()];
        assert!(items.iter().any(|i| i.kind == Kind::Span && i.end == midnight(days(day(), 2))));
        let item = items.iter().find(|i| i.kind == Kind::Property(0)).unwrap();
        assert_eq!(s.title(*item), "Release");
        assert_eq!(s.property_date(&s.notes[0].1, "begin"), Some(midnight(day())));
    });
    click(&v, cx, "more-2026-03-06");
    assert!(cx.debug_bounds("cal-Property(0)-0-2026-03-06").is_some());
    assert!(cx.debug_bounds("cal-Span-0-2026-03-06").is_some());
}

#[gpui::test]
fn calendar_extra_search_prefers_due_or_mini_property(cx: &mut TestAppContext) {
    let (v, cx) = open(cx);
    v.update(cx, |s, cx| {
        s.notes[1].1.due = Some("2026-03-07".into());
        s.notes[1].1.date_modified = Some("2026-03-08".into());
        cx.notify()
    });
    for offset in [1, 2] {
        if offset == 2 {
            click(&v, cx, "cal-Mini");
            click(&v, cx, "cal-By Modified");
            key(&v, cx, "q");
        }
        click(&v, cx, "cal-Search");
        for k in ["secondary-a", "a", "backspace", "left", "b", "enter"] {
            key(&v, cx, k);
        }
        assert_eq!(v.read_with(cx, |s, _| s.day), days(day(), offset));
    }
}

#[gpui::test]
fn calendar_extra_due_move_and_invalid_resize(cx: &mut TestAppContext) {
    let (v, cx) = open(cx);
    let log = events::<TaskEvent>(&v, cx);
    v.update(cx, |s, cx| {
        s.notes[1].1.due = Some(day().to_string());
        cx.notify()
    });
    paint(&v, cx);
    key(&v, cx, "q");
    let from = center(cx, "resize-Scheduled-0");
    let to = slot(cx, FRI, 8);
    drag(&v, cx, from, to);
    assert!(log.borrow().is_empty());
    click(&v, cx, "cal-Due-1-2026-03-06");
    key(&v, cx, "alt-q");
    key(&v, cx, "alt-right");
    assert!(matches!(log.borrow().as_slice(),[TaskEvent::EditNote(_,n)] if n.due.as_deref()==Some("2026-03-07")));
}

#[gpui::test]
fn keyboard_density_daily_create_and_agenda(cx: &mut TestAppContext) {
    let (v, cx) = open(cx);
    let log = events::<TaskEvent>(&v, cx);
    let requests = events::<CalendarEvent>(&v, cx);
    click(&v, cx, "daily-2026-03-06");
    click(&v, cx, "create-2026-03-06");
    assert!(matches!(requests.borrow().last(),Some(CalendarEvent::Daily{day:d,create:true}) if *d==day()));
    assert!(matches!(log.borrow().last(),Some(TaskEvent::CreateNote(n)) if n.scheduled.as_deref()==Some("2026-03-06")));
    for k in ["m", "[", "]", "n", "p", "d", "w", "t"] {
        key(&v, cx, k);
    }
    assert_eq!(v.read_with(cx, |s, _| (s.day, s.mode)), (day(), Mode::Week));
    click(&v, cx, "cal-Mini");
    click(&v, cx, "cal-By Scheduled");
    assert_eq!(v.read_with(cx, |s, _| s.project()[&day()].len()), 2);
    for k in ["down", "up", "left", "right", "right", "enter"] {
        key(&v, cx, k);
    }
    assert_eq!(v.read_with(cx, |s, _| (s.day, s.mode)), (days(day(), 1), Mode::Day));
    click(&v, cx, "cal-Search");
    key(&v, cx, "a");
    key(&v, cx, "enter");
    assert_eq!(v.read_with(cx, |s, _| s.day), day());
    click(&v, cx, "cal-Agenda");
    click(&v, cx, "cal-1 month");
    click(&v, cx, "cal-previous");
    assert_eq!(v.read_with(cx, |s, _| s.bounds()), (days(day(), -33), days(day(), -6)));
    click(&v, cx, "cal-Today");
    click(&v, cx, "cal-365d");
    click(&v, cx, "cal-Overdue");
    assert_eq!(v.read_with(cx, |s, _| s.bounds()), (day(), days(day(), 364)));
    click(&v, cx, "cal-Today");
    click(&v, cx, "cal-Custom");
    click(&v, cx, "cal-More days");
    click(&v, cx, "cal-More days");
    assert_eq!(v.read_with(cx, |s, _| s.bounds()), (day(), days(day(), 4)));
}

#[gpui::test]
fn a_calendar_shows_any_number_of_days_and_any_height_of_an_hour(cx: &mut TestAppContext) {
    let (v, cx) = open(cx);
    v.update(cx, |v, _| v.mode = Mode::Custom);
    for count in [1, 14, 40] {
        v.update(cx, |v, _| v.options.custom_days = count);
        let (first, last) = v.read_with(cx, |v, _| v.bounds());
        assert_eq!((last - first).num_days() + 1, i64::from(count));
    }
    v.update(cx, |v, _| v.options.custom_days = 10);
    paint(&v, cx);
    click(&v, cx, "cal-More days");
    assert_eq!(v.read_with(cx, |v, _| v.options.custom_days), 11);
}

#[gpui::test]
fn events_of_connected_calendars_are_made_moved_renamed_and_deleted_after_asking(cx: &mut TestAppContext) {
    let (v, cx) = open(cx);
    let requests = events::<CalendarEvent>(&v, cx);
    let event = ics::Event {
        uid: "remote:x".into(),
        instance: None,
        title: "Review".into(),
        description: String::new(),
        location: String::new(),
        url: String::new(),
        start: "2026-03-06T13:00:00Z".parse().unwrap(),
        end: "2026-03-06T14:00:00Z".parse().unwrap(),
        all_day: false,
    };
    v.update(cx, |s, cx| {
        s.feeds = vec![event.clone()];
        s.set_remote(
            vec![RemoteCalendar { key: "google:main".into(), name: "Main".into() }],
            BTreeMap::from([("remote:x".to_owned(), true)]),
            cx,
        );
    });
    paint(&v, cx);
    let last = || match requests.borrow().last() {
        Some(CalendarEvent::Remote(change)) => Some(change.clone()),
        _ => None,
    };
    let from = center(cx, "cal-Feed-0-2026-03-06");
    let to = slot(cx, "day-2026-03-06", 15);
    drag(&v, cx, from, to);
    assert!(matches!(last(), Some(RemoteChange::Update { uid, title: None, start, end }) if uid == "remote:x"
        && start.to_rfc3339().starts_with("2026-03-06T15:00") && (end - start) == Delta::hours(1)));
    click(&v, cx, "cal-Feed-0-2026-03-06");
    click(&v, cx, "cal-Rename event");
    paint(&v, cx);
    key(&v, cx, "secondary-a");
    cx.simulate_input("Retro");
    key(&v, cx, "enter");
    assert!(matches!(last(), Some(RemoteChange::Update { title: Some(t), .. }) if t == "Retro"));
    let before = requests.borrow().len();
    click(&v, cx, "cal-Delete event");
    assert_eq!(requests.borrow().len(), before, "a delete asks first");
    click(&v, cx, "cal-All events");
    assert_eq!(last(), Some(RemoteChange::Delete { uid: "remote:x".into(), series: true }));
    let (a, b) = (slot(cx, "day-2026-03-06", 16), slot(cx, "day-2026-03-06", 17));
    drag(&v, cx, a, b);
    click(&v, cx, "cal-Event in Main");
    paint(&v, cx);
    cx.simulate_input("Call");
    key(&v, cx, "enter");
    assert!(matches!(last(), Some(RemoteChange::Create { calendar, title, all_day: false, .. })
        if calendar == "google:main" && title == "Call"));
}
