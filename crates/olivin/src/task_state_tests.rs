use super::{SuggestKind, SuggestRequest};
use crate::{
    root::Launch,
    ui_tests::{Fixture, opening, repaint, start, workspace},
};
use gpui::TestAppContext;

#[gpui::test]
fn note_status_completes_and_repeats_in_one_undo(cx: &mut TestAppContext) {
    let source = "Plans\n- [ ] Read 🔁 every day 📅 2024-01-01\n- [ ] Write";
    let f = Fixture::new(&[("a.md", source)]);
    let (root, cx) = start(cx, &f, Launch { open: vec!["a.md".into()], ..opening(&f) });
    let ws = workspace(cx, &root);
    let editor = ws.update(cx, |w, cx| {
        let index = w.active.unwrap();
        w.connect_note_tasks(index, cx);
        w.task_status_chosen(index, 1, 'x', cx);
        w.note_for_test().unwrap().clone()
    });
    repaint(cx);
    let today = chrono::Local::now().date_naive();
    cx.read(|app| assert_eq!(editor.read(app).text(), format!("Plans\n- [ ] Read 🔁 every day 📅 2024-01-02\n- [x] Read 🔁 every day 📅 2024-01-01 ✅ {today}\n- [ ] Write")));
    cx.simulate_keystrokes("secondary-z");
    repaint(cx);
    cx.read(|app| assert_eq!(editor.read(app).text(), source));
}

#[gpui::test]
fn task_dialog_accepts_vault_notes_and_tags_before_saving(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("a.md", "- [ ] Replace"), ("Topic.md", "#project")]);
    let (root, cx) = start(cx, &f, Launch { open: vec!["a.md".into()], ..opening(&f) });
    let ws = workspace(cx, &root);
    let cmd = super::super::task_tab::COMMANDS.iter().find(|c| c.id == "tasks:edit").unwrap();
    cx.update(|window, app| window.dispatch_action((cmd.action)(), app));
    repaint(cx);
    cx.simulate_keystrokes("secondary-a backspace");
    for (query, expected) in [("[[to", "[[Topic]]"), (" #pro", "[[Topic]] #project")] {
        for c in query.chars() {
            cx.simulate_input(&c.to_string());
            repaint(cx);
        }
        cx.simulate_keystrokes("enter");
        repaint(cx);
        cx.read(|app| {
            let dialog = ws
                .read(app)
                .tasks
                .dialog
                .clone()
                .unwrap()
                .downcast::<olivin_task_view::dialog::TaskDialog>()
                .ok()
                .unwrap();
            assert_eq!(dialog.read(app).description_editor().unwrap().read(app).text().trim(), expected);
        });
    }
    crate::ui_tests::click(cx, "apply");
    cx.read(|app| {
        let w = ws.read(app);
        assert!(w.tasks.dialog.is_none());
        assert_eq!(w.note_for_test().unwrap().read(app).text().trim(), "- [ ] [[Topic]] #project");
    });
}

#[gpui::test]
fn note_suggestions_follow_limits_dialect_and_existing_fields(cx: &mut TestAppContext) {
    let text = "- [ ] Read pri";
    let f = Fixture::new(&[("a.md", text)]);
    let (root, cx) = start(cx, &f, Launch { open: vec!["a.md".into()], ..opening(&f) });
    let ws = workspace(cx, &root);
    ws.update(cx, |w, cx| {
        let editor = w.note_for_test().unwrap().clone();
        assert_eq!(w.task_suggestions(text, "due").first().unwrap().insert, "📅");
        w.set_settings_file(f.dir.path().join("settings.json"), cx);
        let settings = &mut w.settings.as_mut().unwrap().1.tasks;
        settings.insert("suggest_min".into(), 3.into());
        settings.insert("suggest_max".into(), 2.into());
        settings.insert("dataview".into(), true.into());
        w.tasks_changed(&[], true, cx);
        let request = SuggestRequest { kind: SuggestKind::Task { line: text.into() }, query: "pri".into() };
        w.answer_task_suggestions(&editor, &request, cx);
        let rows = w.task_suggestions(text, &request.query);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row.insert.starts_with("priority:: ") && row.label == row.insert));
        assert!(w.task_suggestions(text, "pr").is_empty());
        assert!(w.task_suggestions("- [ ] Read [due:: 2024-01-01]", "due").is_empty());
        assert!(w.task_suggestions("Not a task", "due").is_empty());
    });
    repaint(cx);
}
