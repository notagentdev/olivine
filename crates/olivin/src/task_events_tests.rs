use super::*;
use crate::root::Launch;
use crate::ui_tests::{Fixture, opening, path, repaint, start, status, text, workspace};
use gpui::TestAppContext;

#[gpui::test]
fn task_open_side_splits_but_open_window_uses_a_tab(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("a.md", "- [ ] Read"), ("b.md", "other")]);
    let (root, cx) = start(cx, &f, Launch { open: vec!["a.md".into()], ..opening(&f) });
    let ws = workspace(cx, &root);
    ws.update_in(cx, |w, window, cx| {
        w.task_event(TaskEvent::OpenSide(path("a.md")), window, cx);
        assert_eq!(w.groups_for_test().1.iter().map(Vec::len).collect::<Vec<_>>(), [1, 1]);
        w.task_event(TaskEvent::OpenWindow(path("b.md")), window, cx);
        assert_eq!(w.groups_for_test().1.iter().map(Vec::len).collect::<Vec<_>>(), [1, 2]);
        w.task_event(TaskEvent::Timer(path("gone.md"), false), window, cx);
        assert!(!f.root.join("gone.md").exists());
    });
}

#[gpui::test]
fn editor_status_changes_skip_examples_in_code_fences(cx: &mut TestAppContext) {
    let source = "```\n- [ ] example\n```\n- [ ] real";
    let f = Fixture::new(&[("a.md", source)]);
    let (root, cx) = start(cx, &f, Launch { open: vec!["a.md".into()], ..opening(&f) });
    let ws = workspace(cx, &root);
    let editor = cx.read(|app| ws.read(app).note_for_test().unwrap().clone());
    for line in [1, 3] {
        editor.update(cx, |_, cx| cx.emit(olivin_editor::EditorEvent::TaskStatus { line, symbol: 'x' }));
        repaint(cx);
    }
    assert!(text(cx, &ws).unwrap().starts_with("```\n- [ ] example\n```\n- [x] real"));
}

#[gpui::test]
fn a_results_view_can_open_a_task_even_after_query_diagnostics(cx: &mut TestAppContext) {
    let source = "東京\n- [ ] Read";
    let f = Fixture::new(&[("a.md", source)]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    let results = cx.update(|window, app| {
        ws.update(app, |w, cx| {
            w.tasks.results("not a supported instruction", Some((&path("a.md"), source)), window.window_handle(), cx)
        })
    });
    results.update(cx, |_, cx| cx.emit(TaskEvent::Open { path: path("a.md"), line: Some(1), new_tab: true }));
    repaint(cx);
    assert_eq!(text(cx, &ws).as_deref(), Some(source));
    cx.read(|app| assert_eq!(ws.read(app).note_for_test().unwrap().read(app).selection().start, "東京\n- [ ] ".len()));
}

#[gpui::test]
#[ignore = "draft of a stopped coverage lane: fails, not triaged"]
fn task_note_events_open_a_dialog_before_creating_and_editing_the_file(cx: &mut TestAppContext) {
    let f = Fixture::new(&[]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    let file = path("Read.md");
    let task = olivin_tasks::TaskNote { title: "Read".into(), ..Default::default() };
    ws.update_in(cx, |w, window, cx| {
        w.task_event(TaskEvent::CreateNote(task.clone()), window, cx);
        assert!(w.tasks.dialog.is_some());
        assert!(!f.root.join("Read.md").exists());
        w.task_event(TaskEvent::CreateNote(task), window, cx);
    });
    repaint(cx);
    cx.simulate_keystrokes("escape");
    repaint(cx);
    ws.update_in(cx, |w, window, cx| {
        assert!(w.tasks.dialog.is_none());
        let mut current = w.tasks.index.notes[&file].clone();
        w.task_event(TaskEvent::EditNote(file.clone(), current.clone()), window, cx);
        assert!(w.tasks.dialog.is_some());
        current.title = "Read twice".into();
        w.task_event(TaskEvent::EditNotes(vec![(file, current)]), window, cx);
    });
    assert!(text(cx, &ws).unwrap().contains("Read twice"));
}

#[gpui::test]
fn task_events_postpone_then_toggle_only_the_requested_line(cx: &mut TestAppContext) {
    let source = "intro\n- [ ] Read 📅 2020-01-01";
    let f = Fixture::new(&[("a.md", source)]);
    let (root, cx) = start(cx, &f, Launch { open: vec!["a.md".into()], ..opening(&f) });
    let ws = workspace(cx, &root);
    let mut r = TaskRef { path: path("a.md"), line: 0, text: "intro".into() };
    cx.update(|window, app| {
        ws.update(app, |w, cx| {
            w.task_event(TaskEvent::Toggle(r.clone()), window, cx);
            r.line = 1;
            r.text = "- [ ] Read 📅 2020-01-01".into();
            let day = chrono::NaiveDate::from_ymd_opt(2024, 2, 29).unwrap();
            w.task_event(TaskEvent::Postpone(r.clone(), day), window, cx);
        })
    });
    r.text = "- [ ] Read 📅 2024-02-29".into();
    assert_eq!(text(cx, &ws).unwrap(), format!("intro\n{}", r.text));
    cx.update(|window, app| ws.update(app, |w, cx| w.task_event(TaskEvent::Toggle(r), window, cx)));
    assert!(text(cx, &ws).unwrap().starts_with("intro\n- [x] Read"));
}

#[gpui::test]
fn task_creation_replaces_selection_and_an_unchanged_edit_opens_the_dialog(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("a.md", "replace me")]);
    let (root, cx) = start(cx, &f, Launch { open: vec!["a.md".into()], ..opening(&f) });
    let ws = workspace(cx, &root);
    cx.simulate_keystrokes("secondary-a");
    cx.update(|window, app| {
        ws.update(app, |w, cx| {
            let parse = |text| line::parse(text, w.tasks.index.dialect, &w.tasks.index.filter).unwrap();
            let task = parse("- [ ] Read");
            let changed = parse("- [ ] Write");
            let r = TaskRef { path: path("a.md"), line: 0, text: "- [ ] Read".into() };
            w.task_event(TaskEvent::Create(task.clone()), window, cx);
            w.task_event(TaskEvent::Edit(r.clone(), task), window, cx);
            assert!(w.tasks.dialog.is_some());
            w.task_event(TaskEvent::EditLines(vec![(r, changed)]), window, cx);
        })
    });
    assert_eq!(text(cx, &ws).as_deref(), Some("- [ ] Write"));
}

#[gpui::test]
fn a_failed_guarded_task_write_does_not_replace_the_newer_file(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("a.md", "changed")]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    ws.update(cx, |w, cx| {
        w.apply_task_edits(Some(vec![(path("a.md"), "old".into(), Edit { range: 0..3, text: "new".into() })]), cx)
    });
    assert!(status(cx, &ws).unwrap().starts_with("Cannot save a.md:"));
    assert_eq!(crate::ui_tests::disk(&f, "a.md"), "changed");
}

#[test]
fn guarded_batch_keeps_intervening_text_and_line_endings() {
    let source = "a\r\nβ\r\nc\r\n";
    let changes = [(0, ("a".into(), "A\nNext".into())), (2, ("c".into(), String::new()))].into();
    let edit = replace_lines(source, &changes).unwrap();
    assert_eq!(edit.text, "A\r\nNext\r\nβ\r\n");
    assert!(replace_lines("a\nβ\nnew", &changes).is_none());
    assert!(replace_lines("a\n", &changes).is_none());
}
