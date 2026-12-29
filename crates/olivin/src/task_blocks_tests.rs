use super::*;
use crate::ui_tests::{Fixture, disk, opening, start, status, workspace};
use gpui::{Entity, TestAppContext, VisualTestContext};
use olivin_task_view::calendar::CalendarEvent;

fn setup<'a>(
    cx: &'a mut TestAppContext,
    files: &[(&str, &str)],
) -> (Fixture, Entity<Workspace>, &'a mut VisualTestContext) {
    let f = Fixture::new(files);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    ws.update(cx, |w, cx| {
        w.set_settings_file(f.dir.path().join("settings.json"), cx);
        let notes = &mut w.settings.as_mut().unwrap().1.task_notes;
        notes.insert("timeblocks".into(), true.into());
        notes.insert("timezone".into(), "UTC".into());
        w.tasks_changed(&[], true, cx);
    });
    (f, ws, cx)
}

fn block(day: u32, hour: u32) -> TimeBlock {
    let at = |h: u32| format!("2025-03-{day:02}T{h:02}:00:00Z").parse().unwrap();
    TimeBlock { title: "Work".into(), start: at(hour), end: at(hour + 1), ..Default::default() }
}

fn send(ws: &Entity<Workspace>, cx: &mut VisualTestContext, previous: Option<&TimeBlock>, block: Option<&TimeBlock>) {
    let event = CalendarEvent::Block { previous: previous.cloned(), block: block.cloned() };
    ws.update_in(cx, |w, window, cx| w.calendar_event(&event, window, cx));
}

fn history(ws: &Entity<Workspace>, cx: &mut VisualTestContext, redo: bool) {
    ws.update_in(cx, |w, window, cx| w.calendar_event(&CalendarEvent::Undo { redo }, window, cx));
}

fn all(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<TimeBlock> {
    ws.update(cx, |w, _| w.time_blocks())
}

const A: &str = "2025-03-04.md";
const B: &str = "2025-03-05.md";
const OTHER: &str = "---\ntitle:   Day # mine\nn: 01234\n---\nText\n";

#[gpui::test]
fn each_change_reaches_the_daily_note_and_keeps_the_rest(cx: &mut TestAppContext) {
    let (f, ws, cx) = setup(cx, &[(A, OTHER)]);
    send(&ws, cx, None, Some(&block(4, 9)));
    let made = all(&ws, cx).remove(0);
    assert!(made.id.starts_with("tb-"));
    assert!(
        disk(&f, A).starts_with("---\ntitle:   Day # mine\nn: 01234\ntimeblocks:")
            && disk(&f, A).ends_with("---\nText\n")
    );

    let mut changed = made.clone();
    changed.title = "Write".into();
    changed.tasks = vec!["[[A]]".into()];
    assert!(changed.move_to(block(4, 11).start, block(4, 13).end));
    send(&ws, cx, Some(&made), Some(&changed));
    assert_eq!(all(&ws, cx), std::slice::from_ref(&changed));
    for part in ["title: Write", "11:00", "14:00", "[[A]]"] {
        assert!(disk(&f, A).contains(part), "{part}");
    }
    send(&ws, cx, Some(&changed), None);
    assert_eq!(disk(&f, A), OTHER);
    assert!(all(&ws, cx).is_empty());
}

#[gpui::test]
fn duplicate_titles_keep_identity_and_reject_a_stale_move(cx: &mut TestAppContext) {
    let source = "---\ntimeblocks:\n  - id: a\n    title: Work\n    startTime: \"09:00\"\n    endTime: \"10:00\"\n    mood: calm\n  - id: b\n    title: Work\n    startTime: \"09:30\"\n    endTime: \"10:30\"\n    mood: busy\n---\nOriginal\n";
    let (f, ws, cx) = setup(cx, &[(A, source)]);
    let blocks = all(&ws, cx);
    let first = blocks.iter().find(|b| b.id == "a").unwrap().clone();
    let second = blocks.iter().find(|b| b.id == "b").unwrap().clone();
    let mut moved = second.clone();
    assert!(moved.move_to(block(4, 11).start, block(4, 12).end));
    send(&ws, cx, Some(&second), Some(&moved));
    let result = all(&ws, cx);
    assert!(result.contains(&first));
    assert!(result.contains(&moved));
    let text = disk(&f, A);
    assert!(text.contains("mood: calm") && text.contains("mood: busy"));
    let external = format!("{text}External edit\n");
    std::fs::write(f.root.join(A), &external).unwrap();
    let mut stale = second.clone();
    assert!(stale.move_to(block(4, 15).start, block(4, 16).end));
    send(&ws, cx, Some(&second), Some(&stale));
    assert_eq!(disk(&f, A), external);
    assert!(status(cx, &ws).is_some());
}

#[gpui::test]
fn a_move_to_another_day_is_one_step_of_undo_and_carries_unknown_keys(cx: &mut TestAppContext) {
    let source = "---\ntimeblocks:\n  - id: a\n    title: Work\n    startTime: \"09:00\"\n    endTime: \"10:00\"\n    mood: good\n---\n";
    let (f, ws, cx) = setup(
        cx,
        &[(A, source), ("T.md", "# {{title}}\n"), (".olivin/config.json", r#"{"daily":{"template":"T.md"}}"#)],
    );
    let old = all(&ws, cx).remove(0);
    let mut new = old.clone();
    assert!(new.move_to(block(5, 9).start, block(5, 9).end));
    send(&ws, cx, Some(&old), Some(&new));
    assert!(!disk(&f, A).contains("timeblocks"));
    // The missing note is made from its template.
    assert!(disk(&f, B).contains("# 2025-03-05") && disk(&f, B).contains("mood: good"), "{}", disk(&f, B));
    history(&ws, cx, false);
    assert_eq!(disk(&f, A), source);
    assert_eq!(disk(&f, B), "# 2025-03-05\n");
    assert_eq!(all(&ws, cx), std::slice::from_ref(&old));
    history(&ws, cx, true);
    assert_eq!(all(&ws, cx), [new]);
    assert!(disk(&f, B).contains("mood: good"));
}

#[gpui::test]
fn a_missing_note_is_never_written_as_a_note_without_blocks(cx: &mut TestAppContext) {
    let (f, ws, cx) = setup(cx, &[(A, "text\n")]);
    send(&ws, cx, None, Some(&block(4, 9)));
    let made = all(&ws, cx).remove(0);
    std::fs::remove_file(f.root.join(A)).unwrap();
    send(&ws, cx, Some(&made), Some(&block(5, 9)));
    assert!(status(cx, &ws).unwrap().contains("missing"));
    assert!(!f.root.join(A).exists() && !f.root.join(B).exists());
    history(&ws, cx, false);
    assert!(status(cx, &ws).unwrap().contains("changed"));
    assert!(!f.root.join(A).exists());
}

#[gpui::test]
fn a_failed_second_write_puts_the_first_one_back(cx: &mut TestAppContext) {
    let (f, ws, cx) = setup(cx, &[(A, "text\n"), ("2025-03-05.md/keep.md", "keep")]);
    send(&ws, cx, None, Some(&block(4, 9)));
    let (made, before) = (all(&ws, cx).remove(0), disk(&f, A));
    let mut moved = made.clone();
    assert!(moved.move_to(block(5, 9).start, block(5, 9).end));
    send(&ws, cx, Some(&made), Some(&moved));
    assert!(status(cx, &ws).unwrap().contains("nothing was changed"), "{:?}", status(cx, &ws));
    assert_eq!(disk(&f, A), before);
    assert_eq!(all(&ws, cx), [made]);
}

#[gpui::test]
fn undo_does_not_overwrite_a_change_made_elsewhere_and_stays_on_the_list(cx: &mut TestAppContext) {
    let (f, ws, cx) = setup(cx, &[(A, "text\n")]);
    send(&ws, cx, None, Some(&block(4, 9)));
    let written = disk(&f, A);
    std::fs::write(f.root.join(A), format!("{written}more\n")).unwrap();
    history(&ws, cx, false);
    assert!(status(cx, &ws).unwrap().contains("changed"));
    assert_eq!(disk(&f, A), format!("{written}more\n"));
    std::fs::write(f.root.join(A), &written).unwrap();
    history(&ws, cx, false);
    assert_eq!(disk(&f, A), "text\n");
}

#[gpui::test]
fn blocks_are_off_at_first(cx: &mut TestAppContext) {
    let (f, ws, cx) = setup(cx, &[]);
    ws.update(cx, |w, _| w.settings.as_mut().unwrap().1.task_notes.clear());
    send(&ws, cx, None, Some(&block(4, 9)));
    assert!(status(cx, &ws).unwrap().contains("Turn on time blocks"));
    assert!(!f.root.join(A).exists());
}
