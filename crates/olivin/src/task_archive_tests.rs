use crate::{
    root::Launch,
    ui_tests::{Fixture, opening, repaint, start, workspace},
};
use gpui::TestAppContext;

#[gpui::test]
fn archive_command_moves_blocks_once_and_undo_restores_source(cx: &mut TestAppContext) {
    let source = "- [x] A\n  detail\n  - item\n- [ ] B\n- [-] C\n## Archive\n- [x] Old\n## Next\nBody";
    let f = Fixture::new(&[("a.md", source)]);
    let (root, cx) = start(cx, &f, Launch { open: vec!["a.md".into()], ..opening(&f) });
    let ws = workspace(cx, &root);
    let editor = ws.update(cx, |w, cx| {
        w.set_settings_file(f.dir.path().join("settings.json"), cx);
        w.settings.as_mut().unwrap().1.tasks.insert("archive_target".into(), "## Archive".into());
        w.note_for_test().unwrap().clone()
    });
    let cmd = super::super::COMMANDS.iter().find(|c| c.id == "tasks:archive-done").unwrap();
    for _ in 0..2 {
        cx.update(|window, app| window.dispatch_action((cmd.action)(), app));
        repaint(cx);
        cx.read(|app| {
            assert_eq!(
                editor.read(app).text(),
                "- [ ] B\n## Archive\n- [x] Old\n- [x] A\n  detail\n  - item\n- [-] C\n## Next\nBody"
            )
        });
    }
    cx.simulate_keystrokes("secondary-z");
    repaint(cx);
    cx.read(|app| assert_eq!(editor.read(app).text(), source));
}

#[gpui::test]
fn archive_rejects_non_notes_and_appends_to_existing_markdown(cx: &mut TestAppContext) {
    let source = "- [x] Done\n- [ ] Keep";
    let f = Fixture::new(&[("a.md", source), ("Log.md", "Previous")]);
    let (root, cx) = start(cx, &f, Launch { open: vec!["a.md".into()], ..opening(&f) });
    let ws = workspace(cx, &root);
    let cmd = super::super::COMMANDS.iter().find(|c| c.id == "tasks:archive-done").unwrap();
    for (target, expected, log) in [("Log.png", source, "Previous"), ("Log.md", "- [ ] Keep", "Previous\n- [x] Done")] {
        let editor = ws.update(cx, |w, cx| {
            w.set_settings_file(f.dir.path().join("settings.json"), cx);
            w.settings.as_mut().unwrap().1.tasks.insert("archive_target".into(), target.into());
            w.note_for_test().unwrap().clone()
        });
        cx.update(|window, app| window.dispatch_action((cmd.action)(), app));
        repaint(cx);
        cx.read(|app| assert_eq!(editor.read(app).text(), expected));
        assert_eq!(std::fs::read_to_string(f.root.join("Log.md")).unwrap(), log);
    }
}

#[gpui::test]
fn completing_recurrence_archives_only_the_closed_copy(cx: &mut TestAppContext) {
    let source = "- [ ] A 🔁 every day 📅 2024-01-01\n  detail\n- [ ] B";
    let f = Fixture::new(&[("a.md", source)]);
    let (root, cx) = start(cx, &f, Launch { open: vec!["a.md".into()], ..opening(&f) });
    let ws = workspace(cx, &root);
    let editor = ws.update(cx, |w, cx| {
        w.set_settings_file(f.dir.path().join("settings.json"), cx);
        w.settings.as_mut().unwrap().1.tasks.insert("archive_target".into(), "Log.md".into());
        w.task_status_chosen(w.active.unwrap(), 0, 'x', cx);
        w.note_for_test().unwrap().clone()
    });
    repaint(cx);
    cx.read(|app| assert_eq!(editor.read(app).text(), "- [ ] A 🔁 every day 📅 2024-01-02\n- [ ] B"));
    let log = std::fs::read_to_string(f.root.join("Log.md")).unwrap();
    assert!(log.starts_with("- [x] A 🔁 every day 📅 2024-01-01"));
    assert!(log.ends_with("\n  detail"));
}

#[test]
fn append_missing_heading_keeps_crlf() {
    let edit = super::insert("A\r\nB", Some("## Old"), &["- [x] Task".into()]);
    assert_eq!(edit.text, "\r\n## Old\r\n- [x] Task");
}
