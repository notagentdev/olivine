use super::*;
use crate::ui_tests::text;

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
