use super::{COMMANDS, Kind, Target};
use crate::{
    root::Launch,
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
    click(cx, "settings-section-tasks");
    repaint(cx);
    click(cx, "tasks-dataview");
    repaint(cx);
    click(cx, "settings-section-task-notes");
    repaint(cx);
    click(cx, "tasks-tag");
    repaint(cx);
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("work");
    repaint(cx);
    click(cx, "tasks-folder");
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
fn task_tabs_open_once_and_clock_controls_work(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("a.md", "- [ ] Read")]);
    let (root, cx) = start(cx, &f, Launch { open: vec!["a.md".into()], ..opening(&f) });
    let ws = workspace(cx, &root);
    for id in [
        "tasks:open-tasks",
        "tasks:open-calendar",
        "tasks:open-mini-calendar",
        "tasks:open-board",
        "tasks:open-agenda",
        "tasks:open-stats",
        "tasks:open-pomodoro",
        "tasks:open-pomodoro",
    ] {
        command(cx, id);
    }
    cx.read(|app| {
        let ws = ws.read(app);
        assert_eq!(ws.tabs.iter().filter(|tab| matches!(tab.target, Target::Tasks(_))).count(), 7);
        assert!(ws.tab_of(&Target::Tasks(Kind::Pomodoro)).is_some());
    });
    for label in ["Start", "Pause", "Start", "Stop", "Reset"] {
        click(cx, &format!("pomodoro-{label}"));
        cx.read(|app| assert_eq!(ws.read(app).tasks.pomodoro.finish.is_some(), label == "Start"));
    }
}
