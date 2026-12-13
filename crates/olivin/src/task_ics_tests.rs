use super::*;
use crate::ui_tests::disk;

#[gpui::test]
fn reexport_replaces_our_calendar_with_only_scheduled_notes(cx: &mut TestAppContext) {
    let f = Fixture::new(&[
        ("a.md", "---\ntags: [task]\ntitle: München\ndue: 2026-03-10\n---\n"),
        ("b.md", "---\ntags: [task]\ntitle: 京都\nscheduled: 2026-03-09\ndue: 2026-03-11\n---\n"),
    ]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    ws.update(cx, |w, cx| {
        w.set_settings_file(f.dir.path().join("settings.json"), cx);
        w.settings.as_mut().unwrap().1.task_notes.insert("export_path".into(), "Plan.ics".into());
    });
    command(cx, "tasks:export-ics");
    assert!(disk(&f, "Plan.ics").contains("SUMMARY:München\r\n"));
    ws.update(cx, |w, _| {
        w.settings.as_mut().unwrap().1.task_notes.insert("export_exclude".into(), "missing scheduled".into());
    });
    command(cx, "tasks:export-ics");
    let calendar = disk(&f, "Plan.ics");
    assert_eq!(calendar.matches("BEGIN:VEVENT").count(), 1);
    assert!(calendar.contains("SUMMARY:京都\r\n"));
    assert!(!calendar.contains("München"));
}
