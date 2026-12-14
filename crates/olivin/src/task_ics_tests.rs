use super::*;
use crate::ui_tests::{active_path, disk};
use olivin_task_view::calendar::CalendarEvent;

#[gpui::test]
fn unreadable_calendar_reports_the_path_without_overwriting_it(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("folder.ics/keep.md", "keep")]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    ws.update(cx, |w, cx| {
        w.set_settings_file(f.dir.path().join("settings.json"), cx);
        w.settings.as_mut().unwrap().1.task_notes.insert("export_path".into(), "folder.ics".into());
        w.export_tasks(true, cx);
        assert!(w.status.as_deref().unwrap().starts_with("folder.ics:"));
    });
    assert_eq!(disk(&f, "folder.ics/keep.md"), "keep");
}

#[gpui::test]
fn calendar_blocks_report_unsupported_instead_of_creating_a_note(cx: &mut TestAppContext) {
    let f = Fixture::new(&[]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    let block = olivin_tasks::time::TimeBlock {
        title: "Work".into(),
        tasks: vec![],
        start: "2024-02-29T12:00:00Z".parse().unwrap(),
        end: "2024-02-29T13:00:00Z".parse().unwrap(),
    };
    cx.update(|window, app| {
        ws.update(app, |w, cx| {
            w.calendar_event(&CalendarEvent::Block { previous: None, block }, window, cx);
            assert_eq!(w.status.as_deref(), Some("Daily time blocks are not supported yet"));
            assert!(w.active_note().is_none());
        })
    });
}

#[gpui::test]
fn invalid_export_paths_report_only_on_manual_export(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("a.md", "keep")]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    ws.update(cx, |w, cx| {
        w.set_settings_file(f.dir.path().join("settings.json"), cx);
        for path in ["", "../other.ics", "a.md"] {
            w.settings.as_mut().unwrap().1.task_notes.insert("export_path".into(), path.into());
            w.status = None;
            w.export_tasks(false, cx);
            assert!(w.status.is_none());
            w.export_tasks(true, cx);
            assert_eq!(w.status.as_deref(), Some("Set an .ics export path in Task notes"));
        }
    });
    assert_eq!(disk(&f, "a.md"), "keep");
}

#[gpui::test]
fn automatic_export_skips_a_calendar_that_is_not_due(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("a.ics", "PRODID:-//Olivine//Tasks//EN")]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    ws.update(cx, |w, cx| {
        w.set_settings_file(f.dir.path().join("settings.json"), cx);
        let s = &mut w.settings.as_mut().unwrap().1.task_notes;
        s.insert("export_path".into(), "a.ics".into());
        s.insert("export_minutes".into(), "30".into());
        w.tasks.last_export = None;
        w.export_tasks(false, cx);
    });
    assert_eq!(disk(&f, "a.ics"), "PRODID:-//Olivine//Tasks//EN");
}

#[gpui::test]
fn failed_local_subscriptions_are_counted_and_an_obsolete_refresh_is_ignored(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("bad.ics", "no calendar")]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    ws.update(cx, |w, cx| {
        w.set_settings_file(f.dir.path().join("settings.json"), cx);
        w.settings.as_mut().unwrap().1.task_notes.insert("subscriptions".into(), " bad.ics ; ; missing.ics ".into());
        w.refresh_feeds(cx);
    });
    cx.run_until_parked();
    ws.update(cx, |w, cx| {
        assert_eq!(w.status.as_deref(), Some("Could not load 2 calendar subscriptions"));
        w.status = None;
        w.refresh_feeds(cx);
        w.settings.as_mut().unwrap().1.task_notes.remove("subscriptions");
        w.refresh_feeds(cx);
    });
    cx.run_until_parked();
    ws.read_with(cx, |w, _| {
        assert!(w.tasks.feeds.is_empty());
        assert!(w.status.is_none());
    });
}

#[gpui::test]
fn daily_navigation_creates_a_missing_note_only_when_requested(cx: &mut TestAppContext) {
    let f = Fixture::new(&[]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    let day = chrono::NaiveDate::from_ymd_opt(2024, 2, 29).unwrap();
    for create in [false, true] {
        cx.update(|window, app| {
            ws.update(app, |w, cx| w.calendar_event(&CalendarEvent::Daily { day, create }, window, cx))
        });
        assert_eq!(active_path(cx, &ws).is_some(), create);
    }
    let name = active_path(cx, &ws).unwrap();
    assert!(name.contains("2024-02-29"));
    assert_eq!(disk(&f, &name), "");
}

#[gpui::test]
fn meeting_note_expands_a_template_and_quotes_the_series_id(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("template.md", "{{icsEventTitle}} · {{icsEventLocation}}"), ("Meetings/old.md", "")]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    let start = "2024-02-29T12:00:00Z".parse().unwrap();
    let event = olivin_tasks::ics::Event {
        uid: "a\"b".into(),
        instance: Some(start),
        title: "A:B/京都".into(),
        location: "München".into(),
        start,
        end: start,
        description: String::new(),
        url: String::new(),
        all_day: false,
    };
    cx.update(|window, app| {
        ws.update(app, |w, cx| {
            w.set_settings_file(f.dir.path().join("settings.json"), cx);
            let s = &mut w.settings.as_mut().unwrap().1.task_notes;
            s.insert("meeting_folder".into(), "Meetings".into());
            s.insert("meeting_name".into(), "Visit {{icsEventTitle}}".into());
            s.insert("meeting_template".into(), "missing.md".into());
            let request = CalendarEvent::Meeting { event, series: true };
            w.calendar_event(&request, window, cx);
            assert!(w.status.as_deref().unwrap().contains("missing.md"));
            assert!(w.active_note().is_none());
            w.settings.as_mut().unwrap().1.task_notes.remove("meeting_template");
            w.calendar_event(&request, window, cx);
            let default = disk(&f, "Meetings/Visit A-B-京都.md");
            assert!(default.contains("# A:B/京都\n\n") && default.contains(" · München"));
            w.settings.as_mut().unwrap().1.task_notes.insert("meeting_name".into(), "Template".into());
            w.settings.as_mut().unwrap().1.task_notes.insert("meeting_template".into(), "template.md".into());
            w.calendar_event(&request, window, cx);
        })
    });
    let path = "Meetings/Template.md";
    assert_eq!(active_path(cx, &ws).as_deref(), Some(path));
    assert_eq!(disk(&f, path), "---\nicsEventId: [\"a\\\"b\"]\ntags: [ics_event]\n---\nA:B/京都 · München");
}

#[gpui::test]
fn reexport_replaces_our_calendar_with_only_scheduled_notes(cx: &mut TestAppContext) {
    let f = Fixture::new(&[
        ("a.md", "---\ntags: [task]\ntitle: München\ndue: 2026-03-10\n---\n"),
        ("b.md", "---\ntags: [task]\ntitle: 京都\nscheduled: 2026-03-09\ndue: 2026-03-11\n---\n"),
    ]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    ws.update(cx, |w, cx| {
        w.set_settings_file(f.dir.path().join("settings.json"), cx);
        w.settings.as_mut().unwrap().1.task_notes.insert("export_path".into(), "Plan.ics".into());
    });
    command(cx, "tasks:export-ics");
    assert!(disk(&f, "Plan.ics").contains("SUMMARY:München\r\n"));
    ws.update(cx, |w, _| {
        w.settings.as_mut().unwrap().1.task_notes.insert("export_exclude".into(), "missing scheduled".into());
    });
    command(cx, "tasks:export-ics");
    let calendar = disk(&f, "Plan.ics");
    assert_eq!(calendar.matches("BEGIN:VEVENT").count(), 1);
    assert!(calendar.contains("SUMMARY:京都\r\n"));
    assert!(!calendar.contains("München"));
}
