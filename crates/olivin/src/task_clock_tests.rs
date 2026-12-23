use super::*;

#[gpui::test]
fn both_break_lengths_can_be_started_and_reset_without_history(cx: &mut TestAppContext) {
    use olivin_tasks::time::Phase;
    let f = Fixture::new(&[]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    for phase in [Phase::Short, Phase::Long] {
        ws.update(cx, |w, _| w.tasks.pomodoro.phase = phase);
        command(cx, "tasks:open-pomodoro");
        click(cx, "pomodoro-Start");
        repaint(cx);
        assert!(ws.read_with(cx, |w, _| w.tasks.pomodoro.finish.is_some()));
        click(cx, "pomodoro-Reset");
        repaint(cx);
        assert!(ws.read_with(cx, |w, _| w.tasks.history.recent().is_empty()));
    }
}

#[gpui::test]
fn statistics_leave_a_paused_attempt_resumable(cx: &mut TestAppContext) {
    let f = Fixture::new(&[]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    command(cx, "tasks:open-pomodoro");
    for button in ["Start", "Pause"] {
        click(cx, &format!("pomodoro-{button}"));
        repaint(cx);
    }
    command(cx, "tasks:open-stats");
    assert_eq!(ws.read_with(cx, |w, _| w.tasks.history.recent().len()), 0);
    command(cx, "tasks:open-pomodoro");
    click(cx, "pomodoro-Start");
    repaint(cx);
    click(cx, "pomodoro-Stop");
    repaint(cx);
    assert_eq!(ws.read_with(cx, |w, _| w.tasks.history.recent().len()), 1);
}

#[gpui::test]
fn reset_discards_the_attempt_but_stop_records_it_once(cx: &mut TestAppContext) {
    let f = Fixture::new(&[]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    command(cx, "tasks:open-pomodoro");
    for (button, attempts) in [("Start", 0), ("Reset", 0), ("Start", 0), ("Pause", 0), ("Stop", 1), ("Stop", 1)] {
        click(cx, &format!("pomodoro-{button}"));
        repaint(cx);
        assert_eq!(ws.read_with(cx, |ws, _| ws.tasks.history.recent().len()), attempts, "{button}");
    }
}
