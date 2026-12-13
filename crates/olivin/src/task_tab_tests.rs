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
