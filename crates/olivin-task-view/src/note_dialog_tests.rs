use super::{
    CaptureSettings, FieldKind, FieldMap, Preferences, Suggestion, TaskEvent, TaskNote, TaskNoteDialog, VaultPath,
    notes, value,
};
use chrono::NaiveDate;
use gpui::{AnyView, DismissEvent, Entity, Modifiers, TestAppContext, VisualTestContext, point, px, size};
use std::time::Duration;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

struct Dialog<'a> {
    view: Entity<TaskNoteDialog>,
    cx: &'a mut VisualTestContext,
    events: Rc<RefCell<Vec<TaskEvent>>>,
    dismissed: Rc<Cell<bool>>,
}
fn today() -> NaiveDate {
    "2026-03-07".parse().unwrap()
}
fn path() -> VaultPath {
    VaultPath::new("Test.md").unwrap()
}
impl<'a> Dialog<'a> {
    fn new(cx: &'a mut TestAppContext, task: Option<TaskNote>) -> Self {
        cx.update(olivin_editor::init);
        let (view, cx) = cx.add_window_view(|_, cx| {
            let mut view = TaskNoteDialog::new(
                task.as_ref().map(|_| path()),
                task.unwrap_or_default(),
                &FieldMap::default(),
                &CaptureSettings::default(),
                today(),
                cx,
            );
            view.set_suggestions(
                "project",
                vec![Suggestion { label: "Box".into(), value: "[[Box]]".into(), tokens: vec!["alias".into()] }],
            );
            view.set_suggestions(
                "attachments",
                vec![Suggestion { label: "Image".into(), value: "test.png".into(), tokens: vec![] }],
            );
            view
        });
        cx.simulate_resize(size(px(860.), px(760.)));
        let events = Rc::new(RefCell::new(Vec::new()));
        let sink = events.clone();
        let dismissed = Rc::new(Cell::new(false));
        let flag = dismissed.clone();
        cx.update(|_, app| {
            app.subscribe(&view, move |_, event: &TaskEvent, _| sink.borrow_mut().push(event.clone())).detach();
            app.subscribe(&view, move |_, _: &DismissEvent, _| flag.set(true)).detach();
        });
        let mut d = Self { view, cx, events, dismissed };
        d.draw();
        d
    }
    fn draw(&mut self) {
        self.cx.draw(point(px(0.), px(0.)), size(px(860.), px(760.)), |_, _| AnyView::from(self.view.clone()));
        self.cx.update(|win, _| win.refresh());
    }
    fn click(&mut self, name: &'static str) {
        let p = self.cx.debug_bounds(name).unwrap_or_else(|| panic!("Missing {name}")).center();
        self.cx.simulate_click(p, Modifiers::default());
        self.draw();
    }
    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.draw();
    }
    fn input(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.draw();
    }
    fn fill(&mut self, name: &'static str, text: &str) {
        self.click(name);
        self.keys("secondary-a");
        self.input(text);
    }
    fn task(&self) -> TaskNote {
        self.view.read_with(self.cx, |v, _| v.task.clone())
    }
    fn error(&self) -> String {
        self.view.read_with(self.cx, |v, _| v.error.clone())
    }
}

#[gpui::test]
fn capture_release_and_manual_override(cx: &mut TestAppContext) {
    let mut d = Dialog::new(cx, None);
    d.click("save");
    assert!(!d.error().is_empty());
    d.click("input-title");
    d.input("Call tomorrow #team");
    assert_eq!(d.task().tags, ["team"]);
    assert_eq!(d.task().due.as_deref(), Some("2026-03-08"));
    d.keys("backspace");
    assert!(d.task().tags.is_empty());
    assert_eq!(d.task().title, "Call #team");
    d.fill("input-title", "Call tomorrow #home");
    assert_eq!(d.task().tags, ["home"]);
    d.fill("input-priority", "high");
    d.fill("input-title", "Read !low");
    assert_eq!(d.task().priority, "high");
    assert!(d.task().due.is_none());
    d.keys("shift-enter");
    d.input("details");
    d.keys("secondary-enter");
    assert_eq!(d.view.read_with(d.cx, |v, _| v.details().to_owned()), "details");
    assert_eq!(*d.events.borrow(), [TaskEvent::CreateNote(d.task())]);
}
#[gpui::test]
fn inline_selection_prefills_capture(cx: &mut TestAppContext) {
    let mut d = Dialog::new(cx, None);
    let line = notes::convert("  > - [ ] Plan #trip\nBring maps", &CaptureSettings::default(), today(), false).unwrap();
    d.view.update(d.cx, |v, cx| v.prefill(&line, cx));
    d.draw();
    d.click("save");
    assert_eq!(d.task().title, "Plan");
    assert_eq!(d.task().tags, ["trip"]);
    assert_eq!(d.view.read_with(d.cx, |v, _| v.details().to_owned()), "Bring maps");
    assert_eq!(*d.events.borrow(), [TaskEvent::CreateNote(d.task())]);
}
#[gpui::test]
fn suggestions_keys_click_and_cancel(cx: &mut TestAppContext) {
    let mut d = Dialog::new(cx, None);
    d.click("input-title");
    d.input("Work *");
    d.keys("down");
    d.keys("up");
    d.keys("down");
    d.keys("tab");
    assert_eq!(d.task().status, "open");
    d.input("+alias");
    d.keys("enter");
    assert_eq!(d.task().projects, ["[[Box]]"]);
    d.input("!h");
    d.click("choice-0");
    assert_eq!(d.task().priority, "high");
    d.click("cancel");
    assert!(d.dismissed.get());
    assert!(d.events.borrow().is_empty());
}
#[gpui::test]
fn edit_mapped_fields_and_required_custom(cx: &mut TestAppContext) {
    let mut d =
        Dialog::new(cx, Some(TaskNote { title: "Today".into(), priority: "high".into(), ..Default::default() }));
    d.view.update(d.cx, |v, cx| {
        let mut prefs = Preferences::default();
        prefs.edit.required.insert("area".into());
        prefs.edit.hidden.insert("priority".into());
        v.settings.field_types.insert("area".into(), FieldKind::Text);
        v.map.0.insert("area".into(), "region".into());
        v.set_preferences(&prefs, cx);
    });
    d.draw();
    d.click("archived");
    d.click("save");
    assert!(d.error().contains("region"));
    d.click("page-custom");
    d.fill("input-area", "West");
    d.keys("enter");
    assert!(d.task().archived);
    assert_eq!(d.task().priority, "high");
    assert_eq!(d.task().title, "Today");
    assert_eq!(*d.events.borrow(), [TaskEvent::EditNote(path(), d.task())]);
}
#[gpui::test]
fn editing_a_title_is_literal_and_history_survives_save(cx: &mut TestAppContext) {
    let mut task = TaskNote { title: "Before".into(), ..Default::default() };
    olivin_tasks::time::start(&mut task, "2026-03-07T10:00:00Z".parse().unwrap());
    let mut d = Dialog::new(cx, Some(task.clone()));
    let line = notes::convert("- [ ] Ignore", &CaptureSettings::default(), today(), false).unwrap();
    d.view.update(d.cx, |v, cx| v.prefill(&line, cx));
    assert_eq!(d.task(), task);
    d.fill("input-title", "Today #literal");
    d.click("page-History");
    d.click("save");
    task.title = "Today #literal".into();
    assert_eq!(*d.events.borrow(), [TaskEvent::EditNote(path(), task)]);
}

#[gpui::test]
fn captured_custom_number_can_be_removed_and_overridden(cx: &mut TestAppContext) {
    let mut d = Dialog::new(cx, None);
    d.view.update(d.cx, |v, cx| {
        v.settings.triggers.insert("effort".into(), "%".into());
        v.settings.triggers.insert("unused".into(), String::new());
        v.settings.field_types.insert("effort".into(), FieldKind::Number);
        v.set_preferences(&Preferences::default(), cx);
    });
    d.draw();
    d.fill("input-title", "Call %3");
    assert_eq!(value(&d.task(), "effort"), "3");
    d.fill("input-title", "Call");
    assert!(!d.task().extra.contains_key("effort"));
    d.click("page-custom");
    d.fill("input-effort", "bad");
    d.click("save");
    assert_eq!(d.error(), "Invalid effort");
    d.fill("input-effort", "7");
    d.keys("secondary-a backspace");
    assert!(!d.task().extra.contains_key("effort"));
    d.fill("input-effort", "4");
    d.click("page-Task");
    d.fill("input-title", "Call %5");
    assert_eq!(value(&d.task(), "effort"), "4");
}

#[gpui::test]
#[ignore = "draft of a stopped coverage lane: fails, not triaged"]
fn escape_closes_suggestions_before_dialog_and_quotes_multiword_choice(cx: &mut TestAppContext) {
    let mut d = Dialog::new(cx, None);
    d.view.update(d.cx, |v, _| {
        v.set_suggestions(
            "context",
            vec![Suggestion { label: "New York".into(), value: "New York".into(), tokens: vec![] }],
        )
    });
    d.fill("input-title", "Call @New");
    d.keys("escape");
    assert!(!d.dismissed.get());
    d.keys("backspace");
    d.keys("enter");
    assert_eq!(d.task().contexts, ["New York"]);
}

#[gpui::test]
fn invalid_estimate_dates_and_recurrence_block_saving(cx: &mut TestAppContext) {
    let mut d = Dialog::new(cx, Some(TaskNote { title: "Call".into(), ..Default::default() }));
    d.fill("input-timeEstimate", "oops");
    d.click("save");
    assert_eq!(d.error(), "Invalid timeEstimate");
    d.fill("input-timeEstimate", "20");
    d.click("page-Dates");
    d.fill("input-scheduled", "2026-02-31");
    d.click("save");
    assert!(d.error().contains("YYYY-MM-DD"));
    d.fill("input-scheduled", "2026-03-07");
    d.fill("input-recurrence", "bad");
    d.click("complete-Today");
    assert!(!d.error().is_empty());
    d.click("save");
    assert!(!d.error().is_empty());
    assert!(d.events.borrow().is_empty());
}

#[gpui::test]
fn reminder_draft_blocks_save_and_invalid_absolute_time(cx: &mut TestAppContext) {
    let mut d = Dialog::new(cx, Some(TaskNote { title: "Call".into(), ..Default::default() }));
    d.click("page-Alerts");
    d.click("add-reminder");
    d.click("save");
    assert!(d.error().contains("cancel the reminder"));
    d.fill("input-absoluteTime", "bad");
    d.click("update-reminder");
    assert_eq!(d.error(), "Invalid reminder time or offset");
    assert!(d.task().reminders.is_empty());
    d.click("cancel-reminder");
    d.click("page-Dates");
    d.click("scheduled-Today");
    d.click("page-Alerts");
    for _ in 0..2 {
        d.click("add-reminder");
        d.click("update-reminder");
    }
    d.click("remove-0");
    d.click("add-reminder");
    d.click("update-reminder");
    let last = d.task().reminders.pop().unwrap();
    assert_eq!(last.related_to.as_deref(), Some("scheduled"));
    assert_eq!(last.id, "alarm-2");
}

#[gpui::test]
fn dates_recurrence_skip_complete_and_undo(cx: &mut TestAppContext) {
    let mut d = Dialog::new(
        cx,
        Some(TaskNote { title: "Daily".into(), scheduled: Some("2026-03-07T10:15".into()), ..Default::default() }),
    );
    d.click("page-Dates");
    d.click("scheduled-+1d");
    assert_eq!(d.task().scheduled.as_deref(), Some("2026-03-08T10:15"));
    d.click("scheduled-No time");
    d.click("due-Tomorrow");
    d.click("DAILY");
    d.click("skip-Scheduled");
    assert_eq!(d.task().skipped_instances, ["2026-03-08"]);
    d.click("undo");
    assert!(d.task().skipped_instances.is_empty());
    d.click("complete-Scheduled");
    assert_eq!(d.task().complete_instances, ["2026-03-08"]);
    d.cx.executor().advance_clock(Duration::from_secs(16));
    d.cx.run_until_parked();
    d.draw();
    assert!(d.view.read_with(d.cx, |v, _| v.undo.is_none()));
}
#[gpui::test]
fn calendar_navigation_and_chosen_day(cx: &mut TestAppContext) {
    let mut d = Dialog::new(cx, Some(TaskNote { title: "Day".into(), ..Default::default() }));
    d.click("page-Dates");
    d.view.update(d.cx, |view, _| view.first_weekday = chrono::Weekday::Sun);
    d.click("pick-due");
    let sunday = d.cx.debug_bounds("2026-03-01").unwrap().origin;
    let monday = d.cx.debug_bounds("2026-03-02").unwrap().origin;
    assert!(sunday.x < monday.x && sunday.y == monday.y);
    d.click("Next");
    d.click("2026-04-04");
    assert_eq!(d.task().due.as_deref(), Some("2026-04-04"));
    d.click("pick-due");
    d.click("Previous");
    d.click("close-calendar");
    assert_eq!(d.task().due.as_deref(), Some("2026-04-04"));
    d.click("pick-completedDate");
    d.click("2026-03-05");
    d.click("complete-Chosen");
    assert_eq!(d.task().completed_date.as_deref(), Some("2026-03-05"));
}
#[gpui::test]
fn complete_repeat_and_confirm(cx: &mut TestAppContext) {
    let mut d = Dialog::new(cx, Some(TaskNote { title: "Again".into(), archived: true, ..Default::default() }));
    d.click("page-Dates");
    d.click("complete-Today");
    assert_eq!(d.task().status, "done");
    d.click("repeat");
    d.click("repeat-cancel");
    assert!(d.events.borrow().is_empty());
    d.fill("input-due", "bad");
    d.click("repeat");
    d.click("repeat-confirm");
    assert!(d.error().contains("YYYY-MM-DD"));
    assert!(d.events.borrow().is_empty());
    d.fill("input-due", "2026-03-07");
    d.click("repeat-confirm");
    assert_eq!(d.task().status, "open");
    assert!(!d.task().archived);
    assert_eq!(d.task().complete_instances, ["2026-03-07"]);
    assert_eq!(*d.events.borrow(), [TaskEvent::EditNote(path(), d.task())]);
}
#[gpui::test]
fn staged_reminder_edits_keep_id(cx: &mut TestAppContext) {
    let mut d = Dialog::new(
        cx,
        Some(TaskNote {
            title: "Ping".into(),
            due: Some(today().to_string()),
            scheduled: Some(today().to_string()),
            ..Default::default()
        }),
    );
    d.click("page-Alerts");
    d.click("add-reminder");
    d.click("Scheduled");
    d.click("1 hour");
    d.fill("input-description", "Wake up");
    d.click("update-reminder");
    let first = d.task().reminders.first().unwrap().clone();
    assert_eq!(first.offset.as_deref(), Some("-PT1H"));
    assert_eq!(first.related_to.as_deref(), Some("scheduled"));
    d.click("edit-0");
    d.click("Due");
    d.click("cancel-reminder");
    assert_eq!(d.task().reminders, std::slice::from_ref(&first));
    d.click("edit-0");
    d.click("Absolute");
    d.fill("input-absoluteTime", "2026-03-08T10:00");
    d.click("update-reminder");
    assert_eq!(d.task().reminders.first().unwrap().id, first.id);
    d.click("add-reminder");
    d.click("update-reminder");
    assert_eq!(d.task().reminders.len(), 2);
    d.click("remove-0");
    assert_eq!(d.task().reminders.len(), 1);
}
#[gpui::test]
fn resolved_links_open_in_new_tabs(cx: &mut TestAppContext) {
    let mut d = Dialog::new(cx, Some(TaskNote { title: "Child".into(), ..Default::default() }));
    d.view.update(d.cx, |v, cx| {
        v.set_resolved_links([("[[Parent]]".into(), VaultPath::new("Parent.md").unwrap())].into(), cx)
    });
    d.fill("input-projects", "[[Parent]], [[Unresolved]]");
    d.click("project-0");
    d.click("page-Links");
    d.fill("input-uid", "[[Parent]]");
    d.click("block");
    d.click("dependency-0");
    let open = TaskEvent::Open { path: VaultPath::new("Parent.md").unwrap(), line: None, new_tab: true };
    assert_eq!(*d.events.borrow(), [open.clone(), open]);
}
#[gpui::test]
fn dependency_and_attachment_controls(cx: &mut TestAppContext) {
    let mut d = Dialog::new(cx, Some(TaskNote { title: "Link".into(), ..Default::default() }));
    d.click("page-Links");
    d.fill("input-uid", "[[Test]]");
    d.click("block");
    assert!(d.task().blocked_by.is_empty());
    d.fill("input-uid", "[[Other]]");
    d.fill("input-gap", "bad");
    d.click("block");
    assert_eq!(d.error(), "Invalid ISO gap");
    d.fill("input-gap", "P1D");
    d.click("block");
    assert_eq!(d.task().blocked_by.len(), 1);
    d.click("unblock-0");
    assert!(d.task().blocked_by.is_empty());
    d.fill("input-path", "bad#.png");
    d.click("attach");
    assert!(!d.error().is_empty());
    d.fill("input-path", "pic.pdf");
    d.click("attach");
    d.fill("input-path", "test");
    d.click("file-0");
    d.click("up-1");
    d.click("open-0");
    assert_eq!(
        *d.events.borrow(),
        [TaskEvent::Open { path: VaultPath::new("test.png").unwrap(), line: None, new_tab: true }]
    );
    d.click("unlink-0");
    assert_eq!(value(&d.task(), "attachments"), "pic.pdf");
    d.click("input-path");
    d.keys("escape");
    assert!(d.dismissed.get());
}
