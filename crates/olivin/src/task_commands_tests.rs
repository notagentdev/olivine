use super::*;
use crate::ui_tests::{active_path, text};

#[gpui::test]
fn priority_commands_replace_the_marker_and_stop_at_the_extremes(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("a.md", "- [ ] 読む")]);
    let (root, cx) = start(cx, &f, Launch { open: vec!["a.md".into()], ..opening(&f) });
    let ws = workspace(cx, &root);
    for (op, marker) in [
        ("highest", "🔺"),
        ("up", "🔺"),
        ("down", "⏫"),
        ("low", "🔽"),
        ("lowest", "⏬"),
        ("down", "⏬"),
        ("up", "🔽"),
        ("medium", "🔼"),
        ("normal", ""),
    ] {
        cx.simulate_keystrokes("secondary-a");
        command(cx, &format!("tasks:priority-{op}"));
        assert_eq!(text(cx, &ws).unwrap(), format!("- [ ] 読む {marker}").trim_end(), "{op}");
    }
}

#[gpui::test]
fn date_commands_preserve_existing_dates_on_add_shift_across_leap_day_and_remove(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("a.md", "- [ ] Open\n- [x] Done\n- [-] Cancelled")]);
    let (root, cx) = start(cx, &f, Launch { open: vec!["a.md".into()], ..opening(&f) });
    let ws = workspace(cx, &root);
    for (field, marker, status, relative) in [
        ("due", "📅", " ", "tomorrow"),
        ("start", "🛫", " ", "tomorrow"),
        ("scheduled", "⏳", " ", "tomorrow"),
        ("created", "➕", " ", "yesterday"),
        ("done", "✅", "x", "yesterday"),
        ("cancelled", "❌", "-", "yesterday"),
    ] {
        let line = format!("- [{status}] Test");
        cx.simulate_keystrokes("secondary-a");
        cx.simulate_input(&format!("{line} {marker} 2024-02-28"));
        repaint(cx);
        for (op, date) in [
            ("add-today", "2024-02-28"),
            (&*format!("add-{relative}"), "2024-02-28"),
            ("next-day", "2024-02-29"),
            ("next-week", "2024-03-07"),
            ("previous-day", "2024-03-06"),
            ("previous-week", "2024-02-28"),
        ] {
            cx.simulate_keystrokes("secondary-a");
            command(cx, &format!("tasks:{field}-{op}"));
            assert_eq!(text(cx, &ws).unwrap(), format!("{line} {marker} {date}"), "{field}-{op}");
        }
        for op in ["today", relative, "remove"] {
            cx.simulate_keystrokes("secondary-a");
            command(cx, &format!("tasks:{field}-{op}"));
            let body = text(cx, &ws).unwrap();
            if op == "remove" {
                assert_eq!(body, line);
            } else {
                assert!(body.contains(marker));
                assert!(chrono::NaiveDate::parse_from_str(body.split_whitespace().last().unwrap(), "%F").is_ok());
            }
        }
    }
}

#[gpui::test]
fn note_only_commands_refuse_plain_notes_without_changing_them(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("a.md", "plain")]);
    let (root, cx) = start(cx, &f, Launch { open: vec!["a.md".into()], ..opening(&f) });
    let ws = workspace(cx, &root);
    for id in ["timer", "edit-note", "archive", "status", "note-priority", "note-due", "note-schedule"] {
        ws.update(cx, |w, _| w.status = None);
        command(cx, &format!("tasks:{id}"));
        ws.read_with(cx, |w, _| assert_eq!(w.status.as_deref(), Some("Open a task note first")));
        assert_eq!(text(cx, &ws).unwrap(), "plain");
    }
}

#[gpui::test]
fn task_note_commands_edit_front_matter_without_changing_the_body(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("a.md", "---\ntags: [task]\npriority: low\nstatus: open\n---\n本文")]);
    let (root, cx) = start(cx, &f, Launch { open: vec!["a.md".into()], ..opening(&f) });
    let ws = workspace(cx, &root);
    let note = |cx: &VisualTestContext| {
        ws.read_with(cx, |w, _| w.tasks.index.notes.get(&w.active_note().unwrap()).unwrap().clone())
    };
    command(cx, "tasks:status");
    assert_eq!(note(cx).status, "in-progress");
    command(cx, "tasks:note-priority");
    assert_eq!(note(cx).priority, "normal");
    command(cx, "tasks:archive");
    assert!(note(cx).archived);
    command(cx, "tasks:archive");
    assert!(!note(cx).archived);
    command(cx, "tasks:note-due");
    assert!(note(cx).due.is_some());
    command(cx, "tasks:note-schedule");
    assert!(note(cx).scheduled.is_some());
    command(cx, "tasks:timer");
    assert!(note(cx).time_entries.last().unwrap().end.is_none());
    command(cx, "tasks:timer");
    assert!(note(cx).time_entries.last().unwrap().end.is_some());
    assert!(text(cx, &ws).unwrap().ends_with("本文"));
}

#[gpui::test]
fn new_task_sanitizes_its_filename_and_adds_the_configured_identifier(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("Inbox/old.md", "")]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    cx.update(|window, app| {
        ws.update(app, |w, cx| {
            w.set_settings_file(f.dir.path().join("settings.json"), cx);
            w.settings.as_mut().unwrap().1.task_notes.insert("folder".into(), "Inbox".into());
            w.tasks.index.identifier =
                olivin_tasks::notes::Identifier::Property { key: "kind".into(), value: "work".into() };
            w.create_task_note(olivin_tasks::TaskNote { title: " 京都:Q/A ".into(), ..Default::default() }, window, cx);
        })
    });
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Inbox/京都-Q-A.md"));
    let body = text(cx, &ws).unwrap();
    assert!(body.contains("kind:") && body.contains("work"));
}

#[gpui::test]
fn task_note_tag_identifier_is_added_once(cx: &mut TestAppContext) {
    let f = Fixture::new(&[]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    for (title, tags) in [("First", vec![]), ("Second", vec!["todo".to_owned()])] {
        ws.update_in(cx, |w, window, cx| {
            w.tasks.index.identifier = olivin_tasks::notes::Identifier::Tag("todo".into());
            w.create_task_note(olivin_tasks::TaskNote { title: title.into(), tags, ..Default::default() }, window, cx);
        });
        assert_eq!(text(cx, &ws).unwrap().matches("todo").count(), 1);
    }
}

#[gpui::test]
fn dismissing_task_dialogs_does_not_create_or_edit_a_note(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("a.md", "---\ntags: [task]\n---\nbody")]);
    let (root, cx) = start(cx, &f, Launch { open: vec!["a.md".into()], ..opening(&f) });
    let ws = workspace(cx, &root);
    let original = text(cx, &ws);
    for id in ["tasks:new-note", "tasks:edit-note", "tasks:edit"] {
        command(cx, id);
        assert!(ws.read_with(cx, |w, _| w.tasks.dialog.is_some()));
        cx.simulate_keystrokes("escape");
        repaint(cx);
        assert!(ws.read_with(cx, |w, _| w.tasks.dialog.is_none()));
        assert_eq!(text(cx, &ws), original);
    }
}

#[gpui::test]
fn bulk_priority_skips_prose_and_undo_restores_both_tasks(cx: &mut TestAppContext) {
    let body = "- [ ] 読む\nNot a task\n- [ ] Schreiben";
    let f = Fixture::new(&[("a.md", body)]);
    let (root, cx) = start(cx, &f, Launch { open: vec!["a.md".into()], ..opening(&f) });
    let ws = workspace(cx, &root);
    repaint(cx);
    cx.simulate_keystrokes("secondary-a");
    command(cx, "tasks:priority-high");
    let changed = text(cx, &ws).unwrap();
    assert_eq!(changed.matches('⏫').count(), 2);
    assert!(changed.contains("\nNot a task\n"));
    cx.simulate_keystrokes("secondary-z");
    repaint(cx);
    assert_eq!(text(cx, &ws).as_deref(), Some(body));
}
