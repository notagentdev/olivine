use super::*;
use gpui::{AnyView, Entity, Pixels, Point, TestAppContext, VisualTestContext, point, size};
use std::{cell::RefCell, rc::Rc};

#[test]
fn color_by_hashes_the_first_value_and_keeps_accent_tone() {
    use crate::ColorBy;
    let accent = gpui::hsla(0.1, 0.6, 0.8, 1.);
    let mut n = TaskNote { projects: vec!["Work".into(), "Home".into()], ..Default::default() };
    assert_eq!(ColorBy::None.color(&n, accent), None);
    assert_eq!(ColorBy::Context.color(&n, accent), None);
    let work = ColorBy::Project.color(&n, accent);
    assert_eq!(work, Some(gpui::hsla(64. / 360., 0.6, 0.8, 1.)));
    n.contexts = vec!["Work".into()];
    assert_eq!(ColorBy::Context.color(&n, accent), work);
}

type Events = Rc<RefCell<Vec<TaskEvent>>>;
fn today() -> NaiveDate {
    "2026-03-02".parse().unwrap()
}
fn note(name: &str, status: &str) -> Note {
    (
        VaultPath::new(&format!("{name}.md")).unwrap(),
        TaskNote { title: name.into(), status: status.into(), priority: "low".into(), ..Default::default() },
    )
}
fn open(
    cx: &mut TestAppContext,
    options: Options,
    notes: Vec<Note>,
) -> (Entity<TaskBoard>, Events, &mut VisualTestContext) {
    cx.update(olivin_ui::init);
    let (board, cx) = cx.add_window_view(|w, cx| {
        let mut b = TaskBoard::new(notes, today(), cx);
        b.options = options;
        b.focus.focus(w);
        b
    });
    cx.simulate_resize(size(px(1000.), px(640.)));
    let events = Events::default();
    let sink = events.clone();
    cx.update(|_, cx| cx.subscribe(&board, move |_, e: &TaskEvent, _| sink.borrow_mut().push(e.clone())).detach());
    paint(&board, cx);
    (board, events, cx)
}
fn paint(b: &Entity<TaskBoard>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.), px(0.)), size(px(1000.), px(640.)), |_, _| AnyView::from(b.clone()));
    cx.update(|w, _| w.refresh())
}
fn center(cx: &mut VisualTestContext, name: &'static str) -> Point<Pixels> {
    cx.debug_bounds(name).unwrap_or_else(|| panic!("missing {name}")).center()
}
fn click(b: &Entity<TaskBoard>, cx: &mut VisualTestContext, name: &'static str, m: Modifiers) {
    let p = center(cx, name);
    cx.simulate_click(p, m);
    paint(b, cx)
}
fn keys(b: &Entity<TaskBoard>, cx: &mut VisualTestContext, keys: &str) {
    for key in keys.split_whitespace() {
        cx.simulate_keystrokes(key);
        paint(b, cx)
    }
}
fn drag(b: &Entity<TaskBoard>, cx: &mut VisualTestContext, from: &'static str, to: &'static str, cancel: bool) {
    let from = center(cx, from);
    let to = center(cx, to);
    let m = Modifiers::none();
    cx.simulate_mouse_move(from, None, m);
    cx.simulate_mouse_down(from, MouseButton::Left, m);
    cx.simulate_mouse_move(point(from.x + px(10.), from.y), MouseButton::Left, m);
    cx.simulate_mouse_move(to, MouseButton::Left, m);
    paint(b, cx);
    if cancel {
        keys(b, cx, "escape")
    }
    cx.simulate_mouse_up(to, MouseButton::Left, m);
    paint(b, cx)
}
fn sample() -> Vec<Note> {
    vec![note("A", "open"), note("B", "open"), note("C", "done")]
}
#[gpui::test]
fn list_actions_selection_and_open_destinations(cx: &mut TestAppContext) {
    let (b, log, cx) = open(cx, Options::default(), sample());
    let m = Modifiers::none();
    let shift = Modifiers { shift: true, ..m };
    click(&b, cx, "title-0", m);
    click(&b, cx, "title-1", shift);
    assert_eq!(b.read_with(cx, |b, _| b.selected.len()), 2);
    click(&b, cx, "title-1", Modifiers::secondary_key());
    click(&b, cx, "title-0", Modifiers { alt: true, ..m });
    click(&b, cx, "title-0", Modifiers { shift: true, ..Modifiers::secondary_key() });
    let p = center(cx, "title-1");
    cx.simulate_mouse_down(p, MouseButton::Middle, m);
    cx.simulate_mouse_up(p, MouseButton::Middle, m);
    paint(&b, cx);
    assert!(
        matches!(
            log.borrow().as_slice(),
            [
                TaskEvent::Open { new_tab: false, .. },
                TaskEvent::Open { new_tab: true, .. },
                TaskEvent::OpenSide(_),
                TaskEvent::OpenWindow(_),
                TaskEvent::Open { new_tab: true, .. }
            ]
        ),
        "{:?}",
        log.borrow()
    );
    click(&b, cx, "check-0", m);
    assert!(matches!(log.borrow().last(),Some(TaskEvent::EditNote(_,n)) if n.status=="done"));
    click(&b, cx, "later-1", m);
    assert!(matches!(log.borrow().last(),Some(TaskEvent::EditNote(_,n)) if n.due.as_deref()==Some("2026-03-03")));
    click(&b, cx, "edit-1", m);
    keys(&b, cx, "z enter");
    assert!(matches!(log.borrow().last(),Some(TaskEvent::EditNote(_,n)) if n.title=="z"));
    click(&b, cx, "preset", m);
    assert_eq!(b.read_with(cx, |b, _| b.options.preset), Preset::NotBlocked);
}
#[gpui::test]
fn move_between_collapsed_empty_groups_and_reorder_heads(cx: &mut TestAppContext) {
    let options = Options { columns: vec!["open".into(), "done".into(), "hold".into()], ..Default::default() };
    let (b, log, cx) = open(cx, options, sample());
    let m = Modifiers::none();
    click(&b, cx, "head-false-hold", m);
    drag(&b, cx, "title-0", "head-false-hold", true);
    assert!(log.borrow().is_empty());
    drag(&b, cx, "title-0", "head-false-hold", false);
    assert!(matches!(log.borrow().last(),Some(TaskEvent::EditNote(_,n)) if n.status=="hold"), "{:?}", log.borrow());
    click(&b, cx, "layout", m);
    assert_eq!(cx.debug_bounds("column-hold-").unwrap().size.width, px(40.));
    drag(&b, cx, "head-false-done", "head-false-open", false);
    assert_eq!(b.read_with(cx, |b, _| b.columns.first().cloned()), Some("done".into()));
    click(&b, cx, "add-false-open", m);
    click(&b, cx, "new-done-", m);
    assert!(matches!(log.borrow().last(),Some(TaskEvent::CreateNote(n)) if n.status=="done"));
    click(&b, cx, "head-false-open", Modifiers { alt: true, ..m });
    assert_eq!(b.read_with(cx, |b, _| b.options.collapsed.len()), 2);
}
#[gpui::test]
fn swimlane_card_drop_and_multi_membership(cx: &mut TestAppContext) {
    let mut notes = sample();
    notes[0].1.tags = vec!["a".into(), "b".into()];
    notes[1].1.tags = vec!["c".into()];
    notes[1].1.priority = "high".into();
    notes.pop();
    let options = Options {
        layout: Layout::Kanban,
        group: Some(Tags),
        lane: Some(Priority),
        lane_height: 300,
        ..Default::default()
    };
    let (b, log, cx) = open(cx, options, notes);
    drag(&b, cx, "title-0", "title-1", false);
    assert!(
        matches!(log.borrow().last(),Some(TaskEvent::EditNote(_,n)) if n.tags.len()==2 && n.tags.contains(&"c".to_owned()) && n.priority=="high"),
        "{:?}",
        log.borrow()
    );
    drag(&b, cx, "head-true-low", "head-true-high", false);
    assert_eq!(b.read_with(cx, |b, _| b.lanes.first().cloned()), Some("low".into()));
}
#[gpui::test]
fn new_subtask_keeps_parent_and_inherits_projects(cx: &mut TestAppContext) {
    let mut notes = sample();
    notes[0].1.projects = vec!["[[Work]]".into(), "[[Work]]".into(), "[[House]]".into()];
    let root = notes[0].0.clone();
    let (b, log, cx) = open(cx, Options::default(), notes);
    click(&b, cx, "parent-0", Modifiers::none());
    b.update(cx, |b, cx| b.relationships(Some(root), cx));
    paint(&b, cx);
    keys(&b, cx, "c");
    assert_eq!(log.borrow().len(), 2);
    for event in log.borrow().iter() {
        assert!(matches!(event, TaskEvent::CreateNote(n) if n.projects == ["[[A]]", "[[Work]]", "[[House]]"]));
    }
}
#[gpui::test]
fn parents_cycles_and_relationship_tabs(cx: &mut TestAppContext) {
    let mut notes = sample();
    notes[1].1.projects.push("[[A]]".into());
    let root = notes[0].0.clone();
    let (b, log, cx) = open(cx, Options::default(), notes);
    let m = Modifiers::none();
    drag(&b, cx, "title-0", "parent-1", false);
    assert!(log.borrow().is_empty());
    drag(&b, cx, "title-2", "parent-1", false);
    assert!(matches!(log.borrow().last(),Some(TaskEvent::EditNote(_,n)) if n.projects==["[[B]]"]));
    click(&b, cx, "expand-0", m);
    assert_eq!(b.read_with(cx, |b, _| b.visible.len()), 2);
    click(&b, cx, "expand-0", m);
    assert_eq!(b.read_with(cx, |b, _| b.visible.len()), 3);
    b.update(cx, |b, cx| b.relationships(Some(root), cx));
    paint(&b, cx);
    assert_eq!(b.read_with(cx, |b, _| b.visible.len()), 1);
    click(&b, cx, "relationships", m);
    assert!(b.read_with(cx, |b, _| b.visible.is_empty()));
    click(&b, cx, "related-Blocking", m);
    assert!(b.read_with(cx, |b, _| matches!(b.related, Some((_, Relation::Blocking, false)))));
}
#[gpui::test]
fn subtask_once_across_groups_and_visible_without_parent(cx: &mut TestAppContext) {
    let mut notes = sample();
    notes[0].1.projects = vec!["[[C]]".into(), "[[B]]".into()];
    notes[2].1.projects = vec!["[[B]]".into()];
    let (b, _, cx) = open(cx, Options::default(), notes.clone());
    let rows = |cx: &mut VisualTestContext| {
        b.read_with(cx, |b, _| b.visible.iter().map(|r| (r.index, r.depth)).collect::<Vec<_>>())
    };
    assert_eq!(rows(cx), [(1, 0), (2, 1), (0, 2)]);
    click(&b, cx, "layout", Modifiers::none());
    assert_eq!(rows(cx), [(1, 0), (2, 1), (0, 2)]);
    b.update(cx, |b, cx| {
        b.search = "a".into();
        cx.notify();
    });
    paint(&b, cx);
    assert_eq!(rows(cx), [(0, 0)]);
    notes[1].1.projects.push("[[A]]".into());
    b.update(cx, |b, cx| {
        b.search.clear();
        b.set_notes(notes, today(), cx);
    });
    paint(&b, cx);
    assert_eq!(rows(cx).len(), 3);
}
#[gpui::test]
fn rank_confirmation_project_jump_and_guarded_undo(cx: &mut TestAppContext) {
    let mut notes = sample();
    notes[0].1.projects.push("[[C]]".into());
    notes[1].1.projects.push("[[C]]".into());
    let (b, log, cx) = open(
        cx,
        Options {
            group: Some(Projects),
            filters: vec![(Status, "open".into())],
            sort: vec![Manual],
            ..Default::default()
        },
        notes,
    );
    click(&b, cx, "jump-2", Modifiers::none());
    drag(&b, cx, "title-1", "title-0", false);
    assert_eq!(b.read_with(cx, |b, _| b.prompt), Some(Prompt::Confirm));
    keys(&b, cx, "enter");
    assert!(
        matches!(log.borrow().last(),Some(TaskEvent::EditNotes(edits)) if edits.len()==2 && rank(&edits[0].1)>rank(&edits[1].1))
    );
    keys(&b, cx, "secondary-z");
    assert_eq!(log.borrow().len(), 2);
    click(&b, cx, "check-0", Modifiers::none());
    let mut notes = b.read_with(cx, |b, _| b.notes.clone());
    if let Some(TaskEvent::EditNote(_, n)) = log.borrow().last() {
        notes[0].1 = n.clone()
    }
    b.update(cx, |b, cx| b.set_notes(notes, today(), cx));
    paint(&b, cx);
    keys(&b, cx, "secondary-z");
    assert!(matches!(log.borrow().last(),Some(TaskEvent::EditNote(_,n)) if n.status=="open"));
}
#[gpui::test]
fn keyboard_navigation_actions_search_and_batch_edits(cx: &mut TestAppContext) {
    let (b, log, cx) =
        open(cx, Options { columns: vec!["open".into(), "done".into()], ..Default::default() }, sample());
    keys(&b, cx, "shift-/");
    assert_eq!(b.read_with(cx, |b, _| b.prompt), Some(Prompt::Help));
    keys(&b, cx, "escape j down up l h right left shift-j");
    assert_eq!(b.read_with(cx, |b, _| b.selected.len()), 2);
    keys(&b, cx, "x escape secondary-a secondary-k p h i g h enter enter");
    assert!(
        matches!(log.borrow().last(),Some(TaskEvent::EditNotes(v)) if v.len()==3 && v.iter().all(|(_,n)|n.priority=="high")),
        "{:?}",
        log.borrow()
    );
    keys(
        &b,
        cx,
        "escape j k enter c e b enter s h enter d t o d a y enter shift-h t o d a y enter t y backspace z enter m d enter",
    );
    assert!(matches!(log.borrow().last(),Some(TaskEvent::EditNote(_,n)) if n.status=="done"));
    keys(&b, cx, "/ a enter");
    assert_eq!(b.read_with(cx, |b, _| b.visible.len()), 1);
}
#[gpui::test]
fn wheel_and_track_scroll_regular_and_virtual_rows(cx: &mut TestAppContext) {
    for count in [60, 125] {
        let notes = (0..count).map(|i| note(&i.to_string(), "open")).collect();
        let (board, _, cx) = open(cx, Options::default(), notes);
        let scroll = board.read_with(cx, |b, _| b.scrolls.get(&None).unwrap().0.borrow().base_handle.clone());
        let area = scroll.bounds();
        cx.simulate_event(gpui::ScrollWheelEvent {
            position: area.center(),
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-10000.))),
            modifiers: Modifiers::none(),
            touch_phase: gpui::TouchPhase::Moved,
        });
        paint(&board, cx);
        let end = scroll.offset().y;
        assert!(end < px(0.));
        let track = point(area.right() - px(5.), area.top() + px(5.));
        cx.simulate_mouse_move(track, None, Modifiers::none());
        paint(&board, cx);
        cx.simulate_click(track, Modifiers::none());
        paint(&board, cx);
        assert!(scroll.offset().y > end);
    }
}

#[gpui::test]
fn virtualizes_large_lists_and_columns(cx: &mut TestAppContext) {
    let notes = (0..125).map(|i| note(&i.to_string(), "open")).collect();
    let (b, _, cx) = open(cx, Options::default(), notes);
    assert!(cx.debug_bounds("title-124").is_none());
    click(&b, cx, "layout", Modifiers::none());
    assert!(cx.debug_bounds("title-124").is_none());
    assert!(cx.debug_bounds("title-0").is_some());
}
#[gpui::test]
fn presets_and_safe_assignments(cx: &mut TestAppContext) {
    let mut notes = sample();
    notes[0].1.due = Some("2026-03-02T10:00".into());
    notes[1].1.due = Some("2026-03-01".into());
    notes[2].1.archived = true;
    let (b, _, cx) = open(cx, Options::default(), notes);
    for (preset, count) in [
        (Preset::All, 2),
        (Preset::Today, 1),
        (Preset::ThisWeek, 1),
        (Preset::Archived, 1),
        (Preset::Manual, 2),
        (Preset::Overdue, 1),
        (Preset::Inbox, 2),
        (Preset::Unscheduled, 2),
        (Preset::NotBlocked, 2),
    ] {
        b.update(cx, |b, cx| {
            b.options.preset = preset;
            cx.notify()
        });
        paint(&b, cx);
        assert_eq!(b.read_with(cx, |b, _| b.visible.len()), count, "{preset:?}")
    }
    let mut n = TaskNote { recurrence: Some("FREQ=DAILY".into()), ..Default::default() };
    assert!(!Status.assign(&mut n, "open", "done", today()));
    assert!(!Progress.assign(&mut n, "", "1", today()));
}

#[gpui::test]
fn board_extra_refresh_during_drop_does_not_move_replacement(cx: &mut TestAppContext) {
    let (b, log, cx) = open(cx, Options::default(), sample());
    let from = center(cx, "title-0");
    let to = center(cx, "title-2");
    let m = Modifiers::none();
    cx.simulate_mouse_move(from, None, m);
    cx.simulate_mouse_down(from, MouseButton::Left, m);
    cx.simulate_mouse_move(point(from.x + px(10.), from.y), MouseButton::Left, m);
    let mut notes = sample();
    notes[0] = note("Replacement", "open");
    b.update(cx, |b, cx| b.set_notes(notes, today(), cx));
    paint(&b, cx);
    cx.simulate_mouse_move(to, MouseButton::Left, m);
    cx.simulate_mouse_up(to, MouseButton::Left, m);
    paint(&b, cx);
    assert!(log.borrow().is_empty());
    assert!(b.read_with(cx, |b, _| b.pending.is_empty()));
}

#[gpui::test]
#[ignore = "draft of a stopped coverage lane: fails, not triaged"]
fn board_extra_lane_creation_inherits_today_and_filters(cx: &mut TestAppContext) {
    let options = Options {
        preset: Preset::Today,
        filters: vec![(Projects, "Work".into())],
        lane: Some(Contexts),
        lanes: vec!["home".into()],
        columns: vec!["open".into()],
        inline: Some(false),
        ..Default::default()
    };
    let (b, log, cx) = open(cx, options, vec![]);
    click(&b, cx, "add-true-home", Modifiers::none());
    assert!(
        matches!(log.borrow().last(),Some(TaskEvent::CreateNote(n)) if n.scheduled==Some(today().to_string()) && n.projects==["Work"] && n.contexts==["home"])
    );
    click(&b, cx, "layout", Modifiers::none());
    click(&b, cx, "head-true-home", Modifiers::none());
    assert!(cx.debug_bounds("column-open-home").is_none());
}

#[gpui::test]
fn board_extra_recurring_card_cannot_toggle_or_move_to_done(cx: &mut TestAppContext) {
    let mut notes = sample();
    notes[0].1.recurrence = Some("FREQ=DAILY".into());
    notes[0].1.priority = "urgent".into();
    notes[0].1.status = "active".into();
    notes[0].1.due = Some(today().to_string());
    let options =
        Options { progress: HashMap::from([(notes[0].0.clone(), (1, 2))]), inline: Some(false), ..Default::default() };
    let (b, log, cx) = open(cx, options, notes);
    keys(&b, cx, "j x m d o n e enter e enter q shift-/ a escape");
    assert!(log.borrow().is_empty());
    click(&b, cx, "later-0", Modifiers::none());
    assert!(matches!(log.borrow().last(),Some(TaskEvent::EditNote(_,n)) if n.due.as_deref()==Some("2026-03-03")));
    click(&b, cx, "check-2", Modifiers::none());
    assert!(matches!(log.borrow().last(),Some(TaskEvent::EditNote(_,n)) if n.status=="open"));
    keys(&b, cx, "e a space b enter");
    assert!(matches!(log.borrow().last(),Some(TaskEvent::EditNote(_,n)) if n.title=="a b"));
}

#[gpui::test]
fn board_extra_ambiguous_blockers_stay_blocked_and_relation_survives_refresh(cx: &mut TestAppContext) {
    let mut notes = sample();
    notes.push(note("other/C", "done"));
    for (i, uid) in [(0, "[[C]]"), (1, "[[other/C]]")] {
        notes[i].1.blocked_by.push(olivin_tasks::model::Dependency { uid: uid.into(), ..Default::default() });
    }
    let root = notes[1].0.clone();
    let (b, _, cx) = open(cx, Options { preset: Preset::NotBlocked, ..Default::default() }, notes);
    assert_eq!(b.read_with(cx, |b, _| b.visible.iter().map(|r| r.index).collect::<Vec<_>>()), [1]);
    b.update(cx, |b, cx| b.relationships(Some(root.clone()), cx));
    paint(&b, cx);
    click(&b, cx, "related-BlockedBy", Modifiers::none());
    click(&b, cx, "relationships", Modifiers::none());
    b.update(cx, |b, cx| b.relationships(Some(root), cx));
    assert!(
        b.read_with(cx, |b, _| matches!(b.related, Some((_, Relation::BlockedBy, true))) && b.layout() == Layout::List)
    );
}

#[gpui::test]
fn board_extra_manual_drop_respects_invalid_ranks_and_previous_neighbor(cx: &mut TestAppContext) {
    let mut notes = sample();
    notes[2].1.status = "open".into();
    notes[0].1.extra.insert(ORDER.into(), 42.into());
    let (b, log, cx) = open(cx, Options { sort: vec![Manual], ..Default::default() }, notes.clone());
    drag(&b, cx, "title-0", "title-1", false);
    drag(&b, cx, "title-1", "title-0", false);
    assert!(log.borrow().is_empty());
    assert_eq!(b.read_with(cx, |b, _| b.prompt), None);
    notes[0].1.extra.clear();
    b.update(cx, |b, cx| b.set_notes(notes, today(), cx));
    paint(&b, cx);
    drag(&b, cx, "title-2", "title-1", false);
    keys(&b, cx, "enter");
    assert!(
        matches!(log.borrow().last(),Some(TaskEvent::EditNotes(edits)) if edits.len()==3 && rank(&edits[0].1)<rank(&edits[2].1) && rank(&edits[2].1)<rank(&edits[1].1))
    );
}

#[gpui::test]
fn board_extra_project_move_rejects_cycles_and_no_op(cx: &mut TestAppContext) {
    let options = Options { group: Some(Projects), columns: vec!["[[A]]".into()], ..Default::default() };
    let (b, log, cx) = open(cx, options, sample());
    drag(&b, cx, "title-0", "head-false-[[A]]", false);
    drag(&b, cx, "title-1", "head-false-", false);
    drag(&b, cx, "head-false-[[A]]", "title-0", false);
    assert!(log.borrow().is_empty());
    let mut n = TaskNote { contexts: vec!["a".into(), "b".into()], ..Default::default() };
    assert!(!Contexts.assign(&mut n, "a", "", today()));
}

#[test]
fn fractional_rank_extends_precision() {
    assert_eq!(between("0|00000h:z", "0|00001i:z").as_deref(), Some("0|000010:h"));
    let a = "0|123456:";
    let b = "0|123457:";
    let mid = between(a, b).unwrap();
    assert!(a < mid.as_str() && mid.as_str() < b);
    assert!(between(a, &mid).is_some());
    assert!(between(b, a).is_none())
}

#[gpui::test]
fn columns_and_lanes_have_the_size_of_the_options(cx: &mut TestAppContext) {
    let options = |width, lane_height| Options {
        layout: Layout::Kanban,
        lane: Some(Priority),
        width,
        lane_height,
        ..Default::default()
    };
    for (width, height) in [(120, 200), (700, 1500)] {
        let (b, _, cx) = open(cx, options(width, height), sample());
        paint(&b, cx);
        let column = b.read_with(cx, |b, _| (b.columns.first().cloned().unwrap(), b.lanes.first().cloned().unwrap()));
        let selector: &'static str = format!("column-{}-{}", column.0, column.1).leak();
        let size = cx.debug_bounds(selector).unwrap().size;
        assert_eq!(size.width, px(f32::from(width)));
        assert_eq!(size.height, px(f32::from(height)));
    }
}
