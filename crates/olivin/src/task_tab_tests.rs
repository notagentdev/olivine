#[cfg(test)]
#[path = "task_clock_tests.rs"]
mod task_clock_tests;
#[cfg(test)]
#[path = "task_commands_tests.rs"]
mod task_commands_tests;
#[cfg(test)]
#[path = "task_ics_tests.rs"]
mod task_ics_tests;
#[cfg(test)]
#[path = "task_search_tests.rs"]
mod task_search_tests;

use super::{COMMANDS, Kind, Target};
use crate::{
    root::Launch,
    settings_view_tests::scroll_settings,
    ui_tests::{Fixture, click, opening, repaint, start, workspace},
};
use gpui::{TestAppContext, VisualTestContext};

fn command(cx: &mut VisualTestContext, id: &str) {
    let cmd = COMMANDS.iter().find(|c| c.id == id).unwrap();
    cx.update(|window, app| window.dispatch_action((cmd.action)(), app));
    repaint(cx);
}

#[gpui::test]
fn priority_dialog_and_search_jump_to_source(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("a.md", "- [ ] Read\n- [ ] Write")]);
    let (root, cx) = start(cx, &f, Launch { open: vec!["a.md".into()], ..opening(&f) });
    let ws = workspace(cx, &root);
    command(cx, "tasks:priority-high");
    cx.read(|app| {
        let w = ws.read(app);
        assert!(w.task_source(&w.active_note().unwrap(), app).unwrap().contains('⏫'));
    });
    for id in ["tasks:edit", "tasks:quick-search"] {
        command(cx, id);
        cx.read(|app| assert!(ws.read(app).tasks.dialog.is_some()));
        cx.simulate_keystrokes("escape");
        repaint(cx);
        cx.read(|app| assert!(ws.read(app).tasks.dialog.is_none()));
    }
    command(cx, "tasks:quick-search");
    cx.simulate_keystrokes("down up down enter");
    repaint(cx);
    cx.read(|app| {
        let w = ws.read(app);
        assert!(w.tasks.dialog.is_none());
        let super::TabKind::Note(editor) = &w.tabs.get(w.active.unwrap()).unwrap().kind else { panic!() };
        assert!(editor.read(app).selection().start > 0);
    });
}

#[gpui::test]
fn task_settings_apply_to_the_index(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("a.md", "- [ ] Read")]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    ws.update(cx, |w, cx| w.set_settings_file(f.dir.path().join("settings.json"), cx));
    cx.simulate_keystrokes("secondary-,");
    repaint(cx);
    scroll_settings(cx, "settings-sections", -400.);
    click(cx, "settings-section-tasks");
    repaint(cx);
    click(cx, "tasks-dataview");
    repaint(cx);
    click(cx, "settings-section-task-notes");
    repaint(cx);
    click(cx, "tasks-tag");
    repaint(cx);
    cx.simulate_keystrokes("secondary-a");
    repaint(cx);
    cx.simulate_input("work");
    repaint(cx);
    scroll_settings(cx, "settings-sections", 400.);
    click(cx, "settings-field-search");
    repaint(cx);
    cx.read(|app| {
        let state = &ws.read(app).tasks;
        assert_eq!(state.index.dialect, olivin_tasks::Dialect::Dataview);
        assert!(
            matches!(&state.index.identifier,olivin_tasks::notes::Identifier::Tag(tag) if tag=="work"),
            "{:?}",
            state.index.identifier
        );
    });
}

#[gpui::test]
fn calendar_export_and_local_refresh_protect_other_feeds(cx: &mut TestAppContext) {
    let day = chrono::Utc::now().format("%F");
    let task = format!("---\ntitle: Study\ntags: [task]\ndue: {day}\n---\n");
    let f = Fixture::new(&[("a.md", &task), ("outside.ics", "Other calendar")]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    ws.update(cx, |w, cx| {
        w.set_settings_file(f.dir.path().join("settings.json"), cx);
        let s = &mut w.settings.as_mut().unwrap().1.task_notes;
        s.insert("export_path".into(), "tasks.ics".into());
        s.insert("subscriptions".into(), "tasks.ics".into());
    });
    command(cx, "tasks:export-ics");
    command(cx, "tasks:refresh-ics");
    cx.run_until_parked();
    ws.update(cx, |w, _| {
        assert_eq!(w.tasks.feeds.len(), 1);
        w.settings.as_mut().unwrap().1.task_notes.insert("export_path".into(), "outside.ics".into());
    });
    command(cx, "tasks:export-ics");
    cx.read(|app| {
        assert_eq!(
            ws.read(app).session.vault().read(&olivin_core::VaultPath::new("outside.ics").unwrap()).unwrap(),
            "Other calendar"
        )
    });
}

#[gpui::test]
fn caldav_commands_require_an_account_but_scheduled_sync_waits(cx: &mut TestAppContext) {
    let f = Fixture::new(&[]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    ws.update(cx, |w, cx| {
        w.set_settings_file(f.dir.path().join("settings.json"), cx);
        w.settings.as_mut().unwrap().1.task_notes.insert("caldav_minutes".into(), "30".into());
        w.tasks.caldav_running = true;
        w.sync_caldav(false, cx);
        assert!(w.tasks.last_caldav.is_none());
        w.tasks.caldav_running = false;
        w.sync_caldav(false, cx);
        assert!(w.tasks.last_caldav.is_some());
        assert!(w.status.is_none());
    });
    for id in ["tasks:sync-caldav", "tasks:set-caldav-password"] {
        command(cx, id);
        ws.update(cx, |w, _| {
            assert!(w.status.take().unwrap().contains("Set a CalDAV user"));
            assert!(!w.tasks.caldav_running && w.tasks.dialog.is_none());
        });
    }
}

#[gpui::test]
fn a_completed_focus_interval_is_recorded_only_once_on_resume(cx: &mut TestAppContext) {
    let f = Fixture::new(&[]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    command(cx, "tasks:open-pomodoro");
    ws.update(cx, |w, cx| {
        assert!(w.tasks.pomodoro.start(chrono::DateTime::UNIX_EPOCH, None));
        w.task_tick(cx);
        assert_eq!(w.status.as_deref(), Some("Focus complete"));
        w.task_tick(cx);
        assert_eq!(w.tasks.history.recent().len(), 1);
        assert_eq!(w.tasks.pomodoro.phase, olivin_tasks::time::Phase::Short);
    });
}

#[gpui::test]
fn task_tabs_open_once_and_clock_controls_work(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("a.md", "- [ ] Read")]);
    let (root, cx) = start(cx, &f, Launch { open: vec!["a.md".into()], ..opening(&f) });
    let ws = workspace(cx, &root);
    for id in [
        "tasks:open-tasks",
        "tasks:open-calendar",
        "tasks:open-mini-calendar",
        "tasks:open-board",
        "tasks:open-matrix",
        "tasks:open-agenda",
        "tasks:open-stats",
        "tasks:open-pomodoro",
        "tasks:open-pomodoro",
    ] {
        command(cx, id);
    }
    ws.update(cx, |w, cx| w.refresh_task_tabs(cx));
    command(cx, "tasks:refresh-ics");
    repaint(cx);
    cx.read(|app| {
        let ws = ws.read(app);
        assert_eq!(ws.tabs.iter().filter(|tab| matches!(tab.target, Target::Tasks(_))).count(), 8);
        assert!(ws.tab_of(&Target::Tasks(Kind::Pomodoro)).is_some());
    });
    for label in ["Start", "Pause", "Start", "Stop", "Reset"] {
        click(cx, &format!("pomodoro-{label}"));
        cx.read(|app| assert_eq!(ws.read(app).tasks.pomodoro.finish.is_some(), label == "Start"));
    }
}
