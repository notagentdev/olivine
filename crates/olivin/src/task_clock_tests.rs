use super::*;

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
