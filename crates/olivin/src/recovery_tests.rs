//! File recovery tested against real files and headless window input.

use std::fs;
use std::time::Instant;

use gpui::{
    Entity, Keystroke, Modifiers, ScrollDelta, ScrollWheelEvent, TestAppContext, TouchPhase, VisualTestContext, point,
    px,
};
use olivin_vault::{Snapshots, VaultEvent, format, moment_at};

use crate::root::Launch;
use crate::ui_tests::{
    Fixture, active_path, advance, apply, bounds, click, disk, double_click, drag, opening, path, repaint, row_of,
    start, status, tabs, text, titles, workspace,
};
use crate::workspace::{Workspace, recovery::RecoveryView};

const NOW: u64 = 2_000_000_000;

fn launch<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    open: &[&str],
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let (root, cx) =
        start(cx, fixture, Launch { open: open.iter().map(|name| (*name).to_owned()).collect(), ..opening(fixture) });
    let workspace = workspace(cx, &root);
    workspace.update(cx, |workspace, cx| workspace.set_snapshot_folder(fixture.dir.path().join("copies"), NOW, cx));
    repaint(cx);
    (workspace, cx)
}

fn copies(fixture: &Fixture) -> Snapshots {
    Snapshots::open(fixture.dir.path().join("copies"))
}

fn seed(store: &Snapshots, name: &str, taken: u64, text: &str) {
    assert!(store.take(&path(name), text, taken, 0).unwrap());
}

fn history(store: &Snapshots, name: &str) -> Vec<(u64, String)> {
    store.of(&path(name)).unwrap().iter().map(|copy| (copy.taken, store.text(copy).unwrap())).collect()
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

fn input(cx: &mut VisualTestContext, input: &str) {
    cx.simulate_input(input);
    repaint(cx);
}

fn click_on(cx: &mut VisualTestContext, id: &str) {
    click(cx, id);
    repaint(cx);
}

fn shown(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<Entity<RecoveryView>> {
    cx.read(|app| workspace.read(app).recovery_for_test().cloned())
}

fn open_recovery(cx: &mut VisualTestContext, workspace: &Entity<Workspace>) -> Entity<RecoveryView> {
    press(cx, "secondary-p");
    input(cx, "file recovery");
    press(cx, "enter");
    shown(cx, workspace).expect("command opened recovery")
}

fn selected(cx: &TestAppContext, view: &Entity<RecoveryView>) -> (Option<String>, Option<String>) {
    cx.read(|app| {
        let (note, text) = view.read(app).selection_for_test();
        (note.map(ToString::to_string), text.map(str::to_owned))
    })
}

fn recovery_settings(cx: &mut VisualTestContext) {
    press(cx, "secondary-,");
    click_on(cx, "settings-section-recovery");
}

#[gpui::test]
fn a_save_takes_snapshots_only_at_the_configured_interval(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let store = copies(&fixture);
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    input(cx, "a");
    press(cx, "secondary-s");
    let first = disk(&fixture, "a.md");
    assert_eq!(history(&store, "a.md"), [(NOW, first.clone())]);

    workspace.update(cx, |workspace, _| workspace.set_snapshot_time(NOW + 10));
    input(cx, "b");
    press(cx, "secondary-s");
    let second = disk(&fixture, "a.md");
    assert_ne!(first, second);
    assert_eq!(text(cx, &workspace), Some(second.clone()));
    assert_eq!(status(cx, &workspace), None);
    assert_eq!(history(&store, "a.md"), [(NOW, first.clone())]);

    workspace.update(cx, |workspace, _| workspace.set_snapshot_time(NOW + 301));
    press(cx, "secondary-s");
    assert_eq!(history(&store, "a.md"), [(NOW + 301, second), (NOW, first)]);
}

#[gpui::test]
fn disabling_recovery_leaves_saves_working_without_snapshots(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    recovery_settings(cx);
    click_on(cx, "settings-recovery-on");
    press(cx, "escape");
    input(cx, "z");
    press(cx, "secondary-s");
    assert_ne!(disk(&fixture, "a.md"), "one");
    assert_eq!(text(cx, &workspace), Some(disk(&fixture, "a.md")));
    assert!(copies(&fixture).notes().unwrap().is_empty());
}

#[gpui::test]
fn a_save_keeps_an_outside_edit_even_when_recovery_is_off(cx: &mut TestAppContext) {
    for recovery_on in [true, false] {
        let fixture = Fixture::new(&[("a.md", "one")]);
        let store = copies(&fixture);
        seed(&store, "a.md", NOW - 1, "one");
        let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
        if !recovery_on {
            recovery_settings(cx);
            click_on(cx, "settings-recovery-on");
            press(cx, "escape");
        }
        input(cx, "z");
        fs::write(fixture.root.join("a.md"), "outside").unwrap();
        // Save before applying any watcher event.
        press(cx, "secondary-s");
        assert_eq!(disk(&fixture, "a.md"), "zone");
        assert_eq!(history(&store, "a.md"), [(NOW, "outside".to_owned()), (NOW - 1, "one".to_owned())]);
        assert_eq!(
            status(cx, &workspace).as_deref(),
            Some("a.md changed on disk; that version is in the file recovery")
        );
        assert_eq!(tabs(cx, &workspace), [("a".into(), false)]);
        if !recovery_on {
            let view = open_recovery(cx, &workspace);
            assert_eq!(selected(cx, &view), (Some("a.md".into()), Some("outside".into())));
        }
    }
}

#[gpui::test]
fn a_save_waits_for_a_snapshot_before_overwriting_an_outside_edit(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let folder = fixture.dir.path().join("copies");
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    fs::write(&folder, "not a folder").unwrap();
    input(cx, "z");
    fs::write(fixture.root.join("a.md"), "outside").unwrap();
    press(cx, "secondary-s");
    assert_eq!(disk(&fixture, "a.md"), "outside");
    assert_eq!(text(cx, &workspace).as_deref(), Some("zone"));
    assert_eq!(tabs(cx, &workspace), [("a".into(), true)]);
    let message = status(cx, &workspace).unwrap();
    assert!(message.starts_with("cannot save a.md: cannot keep the version on disk in file recovery:"), "{message}");

    fs::remove_file(folder).unwrap();
    press(cx, "secondary-s");
    assert_eq!(disk(&fixture, "a.md"), "zone");
    assert_eq!(history(&copies(&fixture), "a.md"), [(NOW, "outside".to_owned())]);
    assert_eq!(tabs(cx, &workspace), [("a".into(), false)]);
}

#[gpui::test]
fn a_save_goes_on_if_the_outside_version_is_already_kept(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let store = copies(&fixture);
    seed(&store, "a.md", NOW - 1, "outside");
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    input(cx, "z");
    fs::write(fixture.root.join("a.md"), "outside").unwrap();
    press(cx, "secondary-s");
    assert_eq!(disk(&fixture, "a.md"), "zone");
    assert_eq!(tabs(cx, &workspace), [("a".into(), false)]);
    assert!(status(cx, &workspace).unwrap().contains("changed on disk; that version is in the file recovery"));
    assert_eq!(history(&store, "a.md"), [(NOW - 1, "outside".to_owned())]);
}

#[gpui::test]
fn saving_an_identical_disk_version_does_not_write_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    input(cx, "z");
    fs::write(fixture.root.join("a.md"), "zone").unwrap();
    press(cx, "secondary-s");
    assert_eq!(workspace.read_with(cx, |workspace, _| workspace.note_writes_for_test()), 0);
    assert_eq!(tabs(cx, &workspace), [("a".into(), false)]);
    assert_eq!(status(cx, &workspace), None);

    input(cx, "z");
    press(cx, "secondary-s");
    assert_eq!(disk(&fixture, "a.md"), "zzone");
    assert_eq!(status(cx, &workspace), None);
    assert_eq!(history(&copies(&fixture), "a.md"), [(NOW, "zone".to_owned())]);
}

#[gpui::test]
fn saving_in_both_tabs_uses_the_same_disk_base(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    press(cx, "secondary-p");
    input(cx, "Split right");
    press(cx, "enter");
    let store = copies(&fixture);
    seed(&store, "a.md", NOW - 1, "one");

    input(cx, "z");
    press(cx, "secondary-s");
    assert_eq!(disk(&fixture, "a.md"), "zone");
    assert_eq!(tabs(cx, &workspace), [("a".into(), false), ("a".into(), false)]);
    assert_eq!(status(cx, &workspace), None);

    click_on(cx, "group-0-tab-0-label");
    input(cx, "x");
    press(cx, "secondary-s");
    assert_eq!(disk(&fixture, "a.md"), "zxone");
    assert_eq!(tabs(cx, &workspace), [("a".into(), false), ("a".into(), false)]);
    assert_eq!(status(cx, &workspace), None);
    assert_eq!(history(&store, "a.md"), [(NOW - 1, "one".to_owned())]);
}

#[gpui::test]
fn saving_after_a_reload_uses_the_reloaded_base(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    let store = copies(&fixture);
    seed(&store, "a.md", NOW - 1, "one");
    fs::write(fixture.root.join("a.md"), "outside").unwrap();
    apply(cx, &workspace, vec![VaultEvent::Changed(path("a.md"))]);
    assert_eq!(text(cx, &workspace).as_deref(), Some("outside"));
    input(cx, "z");
    press(cx, "secondary-s");
    assert_eq!(disk(&fixture, "a.md"), "zoutside");
    assert_eq!(tabs(cx, &workspace), [("a".into(), false)]);
    assert_eq!(status(cx, &workspace), None);
    assert_eq!(history(&store, "a.md"), [(NOW - 1, "one".to_owned())]);
}

#[gpui::test]
fn the_pending_embed_save_takes_a_snapshot_of_the_closed_source(cx: &mut TestAppContext) {
    let source = "- item ^id\n  - one\n  - two\n\nOutside\n";
    let fixture = Fixture::new(&[("Host.md", "![[Note#^id]]\n"), ("Note.md", source)]);
    let (_, cx) = launch(cx, &fixture, &["Host.md"]);
    let document = bounds(cx, "document");
    cx.simulate_click(point(document.center().x, document.top() + px(101.)), Modifiers::none());
    repaint(cx);
    input(cx, "x");
    assert_eq!(disk(&fixture, "Note.md"), source);
    advance(cx, 1_000);
    let edited = source.replace("item", "itemx");
    assert_eq!(disk(&fixture, "Note.md"), edited);
    assert_eq!(history(&copies(&fixture), "Note.md"), [(NOW, edited)]);
}

#[gpui::test]
fn history_follows_a_rename_and_a_folder_move(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("notes/a.md", "one"), ("notes/c.md", "two"), ("docs/d.md", "three")]);
    let store = copies(&fixture);
    seed(&store, "notes/c.md", NOW, "two");
    let (workspace, cx) = launch(cx, &fixture, &["notes/a.md"]);
    press(cx, "secondary-s");
    press(cx, "f2");
    input(cx, "b");
    press(cx, "enter");
    assert_eq!(history(&store, "notes/b.md"), [(NOW, "one".to_owned())]);
    assert!(store.of(&path("notes/a.md")).unwrap().is_empty());

    let source = bounds(cx, &row_of(cx, &workspace, "notes")).center();
    let destination = bounds(cx, &row_of(cx, &workspace, "docs")).center();
    drag(cx, source, destination);
    repaint(cx);
    assert_eq!(history(&store, "docs/notes/b.md"), [(NOW, "one".to_owned())]);
    assert_eq!(history(&store, "docs/notes/c.md"), [(NOW, "two".to_owned())]);
    assert!(store.of(&path("notes/b.md")).unwrap().is_empty());
    assert!(store.of(&path("notes/c.md")).unwrap().is_empty());
}

#[gpui::test]
fn opening_a_vault_prunes_its_old_snapshots(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let store = copies(&fixture);
    seed(&store, "a.md", NOW - 8 * 86_400, "old");
    seed(&store, "a.md", NOW - 6 * 86_400, "young");
    seed(&store, "expired.md", NOW - 8 * 86_400, "expired");
    let (_, _) = launch(cx, &fixture, &["a.md"]);
    assert_eq!(history(&store, "a.md"), [(NOW - 6 * 86_400, "young".to_owned())]);
    assert_eq!(store.notes().unwrap(), [path("a.md")]);
}

#[gpui::test]
fn the_modal_filters_surfaces_snapshot_details_and_copies_the_preview(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Alpha.md", "in editor"), ("Zebra.md", "also exists")]);
    let store = copies(&fixture);
    seed(&store, "Alpha.md", NOW - 1, "short");
    seed(&store, "Alpha.md", NOW, &"123456789012345\n".repeat(128));
    seed(&store, "Zebra.md", NOW, "striped");
    let (workspace, cx) = launch(cx, &fixture, &["Zebra.md"]);
    let view = open_recovery(cx, &workspace);
    assert_eq!(cx.read(|app| view.read(app).notes_for_test()), [path("Alpha.md"), path("Zebra.md")]);
    assert_eq!(selected(cx, &view), (Some("Zebra.md".to_owned()), Some("striped".to_owned())));

    click_on(cx, "recovery-filter");
    input(cx, "aLP");
    assert_eq!(cx.read(|app| view.read(app).notes_for_test()), [path("Alpha.md")]);
    click_on(cx, "recovery-note-Alpha.md");
    let rows = cx.read(|app| view.read(app).snapshots_for_test());
    assert_eq!(rows.iter().map(|row| row.0).collect::<Vec<_>>(), [NOW, NOW - 1]);
    for (taken, date, size) in rows {
        assert_eq!(date.as_ref(), format(&moment_at(taken), "YYYY-MM-DD HH:mm"));
        assert_eq!(size.as_ref(), if taken == NOW { "2 KB" } else { "5 B" });
    }
    let preview = bounds(cx, "recovery-preview");
    cx.simulate_event(ScrollWheelEvent {
        position: preview.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-60.))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
    });
    repaint(cx);
    let after_wheel = cx.read(|app| view.read(app).preview_offset_for_test());
    assert!(after_wheel < px(0.));
    // Page farther down using the scrollbar track below the thumb.
    let track = point(preview.right() - px(5.), preview.center().y);
    cx.simulate_mouse_move(track, None, Modifiers::none());
    repaint(cx);
    cx.simulate_click(track, Modifiers::none());
    repaint(cx);
    assert!(cx.read(|app| view.read(app).preview_offset_for_test()) < after_wheel);
    click_on(cx, &format!("recovery-time-{}", NOW - 1));
    assert_eq!(cx.read(|app| view.read(app).preview_offset_for_test()), px(0.));
    assert_eq!(selected(cx, &view), (Some("Alpha.md".to_owned()), Some("short".to_owned())));
    click_on(cx, "recovery-copy");
    assert_eq!(cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text())).as_deref(), Some("short"));
}

#[gpui::test]
fn the_modal_closes_with_escape_the_scrim_and_the_close_button(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    open_recovery(cx, &workspace);
    bounds(cx, "recovery-empty");
    press(cx, "secondary-n");
    assert_eq!(titles(cx, &workspace), ["a"]);
    press(cx, "escape");
    assert!(shown(cx, &workspace).is_none());
    input(cx, "z");
    assert!(text(cx, &workspace).unwrap().contains('z'));

    open_recovery(cx, &workspace);
    cx.simulate_click(point(px(4.), px(4.)), Modifiers::none());
    repaint(cx);
    assert!(shown(cx, &workspace).is_none());
    open_recovery(cx, &workspace);
    click_on(cx, "recovery-close");
    assert!(shown(cx, &workspace).is_none());
}

#[gpui::test]
fn an_invalid_whiteboard_snapshot_keeps_the_file_and_the_dialog(cx: &mut TestAppContext) {
    let empty = r#"{"nodes":[],"edges":[]}"#;
    let fixture = Fixture::new(&[("board.canvas", empty)]);
    let store = copies(&fixture);
    seed(&store, "board.canvas", NOW, "bad json");
    let (ws, cx) = launch(cx, &fixture, &["board.canvas"]);
    open_recovery(cx, &ws);
    click_on(cx, "recovery-restore");
    assert!(crate::ui_tests::status(cx, &ws).unwrap().starts_with("Cannot restore board.canvas:"));
    assert_eq!(disk(&fixture, "board.canvas"), empty);
    assert!(shown(cx, &ws).is_some());
}

#[gpui::test]
fn restoring_an_open_base_replaces_its_source_and_clears_dirty_state(cx: &mut TestAppContext) {
    let current = "views:\n  - type: table\n    name: Current\n";
    let previous = current.replace("Current", "Previous");
    let fixture = Fixture::new(&[("list.base", current)]);
    let store = copies(&fixture);
    seed(&store, "list.base", NOW, &previous);
    let (ws, cx) = launch(cx, &fixture, &["list.base"]);
    open_recovery(cx, &ws);
    click_on(cx, "recovery-restore");
    assert_eq!(disk(&fixture, "list.base"), previous);
    assert_eq!(history(&store, "list.base")[0].1, current);
    assert!(!crate::ui_tests::tabs(cx, &ws)[0].1);
    assert!(shown(cx, &ws).is_none());
}

#[gpui::test]
fn restoring_an_open_note_keeps_a_snapshot_and_is_one_undo(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "current")]);
    let store = copies(&fixture);
    seed(&store, "a.md", NOW, "previous");
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    open_recovery(cx, &workspace);
    click_on(cx, "recovery-restore");
    assert!(shown(cx, &workspace).is_none());
    assert_eq!(text(cx, &workspace).as_deref(), Some("previous"));
    assert_eq!(history(&store, "a.md"), [(NOW + 1, "current".to_owned()), (NOW, "previous".to_owned())]);
    press(cx, "secondary-z");
    assert_eq!(text(cx, &workspace).as_deref(), Some("current"));
}

#[gpui::test]
fn restoring_closed_or_deleted_notes_writes_the_file_and_shows_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("closed.md", "current"), ("other.md", "other")]);
    let store = copies(&fixture);
    seed(&store, "closed.md", NOW - 10, "previous");
    seed(&store, "folder/gone.md", NOW - 10, "deleted");
    let (workspace, cx) = launch(cx, &fixture, &["other.md"]);
    open_recovery(cx, &workspace);
    click_on(cx, "recovery-note-closed.md");
    click_on(cx, "recovery-restore");
    assert_eq!(disk(&fixture, "closed.md"), "previous");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("closed.md"));
    assert_eq!(history(&store, "closed.md").first().unwrap().1, "current");

    open_recovery(cx, &workspace);
    click_on(cx, "recovery-note-folder/gone.md");
    click_on(cx, "recovery-restore");
    assert!(shown(cx, &workspace).is_none());
    assert_eq!(disk(&fixture, "folder/gone.md"), "deleted");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("folder/gone.md"));
}

#[gpui::test]
fn saving_and_restoring_a_whiteboard_also_keep_its_history(cx: &mut TestAppContext) {
    let empty = r#"{"nodes":[],"edges":[]}"#;
    let fixture = Fixture::new(&[("board.canvas", empty)]);
    let store = copies(&fixture);
    seed(&store, "board.canvas", NOW - 301, empty);
    let (workspace, cx) = launch(cx, &fixture, &["board.canvas"]);
    double_click(cx, "document");
    advance(cx, 1_100);
    let saved = disk(&fixture, "board.canvas");
    assert_eq!(history(&store, "board.canvas"), [(NOW, saved.clone()), (NOW - 301, empty.to_owned())]);

    open_recovery(cx, &workspace);
    click_on(cx, &format!("recovery-time-{}", NOW - 301));
    click_on(cx, "recovery-restore");
    assert_eq!(disk(&fixture, "board.canvas"), empty);
    cx.read(|app| {
        let board = workspace.read(app).whiteboard_for_test().unwrap().read(app);
        assert!(board.doc().nodes.is_empty());
    });
    assert_eq!(history(&store, "board.canvas").first(), Some(&(NOW, saved)));
}

#[gpui::test]
fn settings_can_view_or_clear_snapshots_with_a_confirmation(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let store = copies(&fixture);
    seed(&store, "a.md", NOW, "previous");
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    recovery_settings(cx);
    click_on(cx, "settings-recovery-view");
    assert!(shown(cx, &workspace).is_some());
    press(cx, "escape");

    recovery_settings(cx);
    click_on(cx, "settings-recovery-clear");
    bounds(cx, "settings-recovery-confirm");
    assert_eq!(store.notes().unwrap(), [path("a.md")]);
    click_on(cx, "settings-section-editor");
    click_on(cx, "settings-section-recovery");
    bounds(cx, "settings-recovery-clear");
    click_on(cx, "settings-recovery-clear");
    press(cx, "escape");
    recovery_settings(cx);
    bounds(cx, "settings-recovery-clear");
    assert_eq!(store.notes().unwrap(), [path("a.md")]);

    click_on(cx, "settings-recovery-clear");
    click_on(cx, "settings-recovery-confirm");
    assert!(store.notes().unwrap().is_empty());
    assert_eq!(status(cx, &workspace).as_deref(), Some("Snapshots cleared"));
}

#[gpui::test]
fn an_unwritable_snapshot_store_does_not_break_a_save(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    fs::write(fixture.dir.path().join("copies"), "not a folder").unwrap();
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    input(cx, "z");
    press(cx, "secondary-s");
    assert_ne!(disk(&fixture, "a.md"), "one");
    let message = status(cx, &workspace).unwrap();
    assert!(message.starts_with("File recovery: cannot take a snapshot:"), "{message}");
    assert_eq!(message.lines().count(), 1);
}

#[gpui::test]
#[ignore = "creates 100,000 snapshot files"]
fn saving_with_a_large_recovery_store_does_not_wait_for_it(cx: &mut TestAppContext) {
    let original = "a".repeat(20_000);
    let fixture = Fixture::new(&[("note-0.md", &original)]);
    let store = copies(&fixture);
    for note in 0..2_000 {
        for snapshot in 1..=50 {
            seed(&store, &format!("note-{note}.md"), NOW - 301 * (51 - snapshot), &snapshot.to_string());
        }
    }
    let (_, cx) = launch(cx, &fixture, &["note-0.md"]);
    let save = Keystroke::parse("secondary-s").unwrap();
    // Dispatch without running the test executor, so disk work enqueued by the save cannot run yet.
    let elapsed = cx.update(|window, cx| {
        let start = Instant::now();
        window.dispatch_keystroke(save, cx);
        start.elapsed()
    });
    println!("Foreground save including snapshot enqueue (upper bound): {elapsed:?}");
    assert_eq!(store.of(&path("note-0.md")).unwrap().len(), 50);
    repaint(cx);
    assert_eq!(history(&store, "note-0.md").first(), Some(&(NOW, original)));
}

fn compare(cx: &TestAppContext, view: &Entity<RecoveryView>) -> Option<(String, String, Vec<String>)> {
    cx.read(|app| {
        view.read(app).compare_for_test().map(|(older, newer, lines)| (older.to_string(), newer.to_string(), lines))
    })
}

fn comparing(cx: &TestAppContext, view: &Entity<RecoveryView>) -> bool {
    cx.read(|app| view.read(app).comparing_for_test())
}

#[gpui::test]
fn comparing_shows_the_changes_from_the_older_version_to_the_newer(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "current")]);
    let store = copies(&fixture);
    seed(&store, "a.md", NOW - 30, "alpha\nbeta\ngamma\n");
    seed(&store, "a.md", NOW - 20, "alpha\nBETA\ngamma\n");
    seed(&store, "a.md", NOW - 10, "alpha\nBETA\ngamma\ndelta\n");
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    let view = open_recovery(cx, &workspace);
    assert_eq!(selected(cx, &view).0.as_deref(), Some("a.md"));
    assert!(!comparing(cx, &view));

    click_on(cx, "recovery-compare");
    assert!(comparing(cx, &view));
    assert_eq!(cx.read(|app| view.read(app).compare_other_for_test()), Some(NOW - 20));
    // The newest version is the chosen one, so the diff runs older to newer.
    let older = format(&moment_at(NOW - 20), "YYYY-MM-DD HH:mm");
    let newer = format(&moment_at(NOW - 10), "YYYY-MM-DD HH:mm");
    let (shown_older, shown_newer, lines) = compare(cx, &view).expect("the versions were compared");
    assert_eq!((shown_older.as_str(), shown_newer.as_str()), (older.as_str(), newer.as_str()));
    assert_eq!(lines, ["  alpha", "  BETA", "  gamma", "+ delta"]);
    assert_eq!(cx.read(|app| view.read(app).diff_counts_for_test()), Some((1, 0)));
    bounds(cx, "recovery-diff-header");
    bounds(cx, "recovery-diff-view");

    // Comparing only reads: neither the note nor its snapshots change.
    assert_eq!(disk(&fixture, "a.md"), "current");
    assert_eq!(history(&store, "a.md").len(), 3);
    assert_eq!(selected(cx, &view).1.as_deref(), Some("alpha\nBETA\ngamma\ndelta\n"));

    click_on(cx, "recovery-compare");
    assert!(!comparing(cx, &view));
    assert_eq!(compare(cx, &view), None);
}

#[gpui::test]
fn comparison_keeps_its_versions_when_a_snapshot_arrives_and_the_note_is_removed(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "current"), ("other.md", "other")]);
    let store = copies(&fixture);
    seed(&store, "a.md", NOW - 20, "older\n");
    seed(&store, "a.md", NOW - 10, "newer\n");
    let (workspace, cx) = launch(cx, &fixture, &["other.md"]);
    let view = open_recovery(cx, &workspace);
    click_on(cx, "recovery-note-a.md");
    click_on(cx, "recovery-compare");
    let original = compare(cx, &view).expect("the versions were compared");

    seed(&store, "a.md", NOW, "latest\n");
    fs::remove_file(fixture.root.join("a.md")).unwrap();
    click_on(cx, &format!("recovery-time-{}", NOW - 20));
    assert_eq!(compare(cx, &view), Some(original));
    assert_eq!(cx.read(|app| view.read(app).compare_other_for_test()), Some(NOW - 20));
    assert_eq!(selected(cx, &view).1.as_deref(), Some("newer\n"));
    click_on(cx, "recovery-restore");
    assert_eq!(disk(&fixture, "a.md"), "newer\n");
}

#[gpui::test]
fn choosing_another_version_replaces_the_other_side_and_keeps_the_older_first(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "current")]);
    let store = copies(&fixture);
    seed(&store, "a.md", NOW - 30, "alpha\nbeta\ngamma\n");
    seed(&store, "a.md", NOW - 20, "alpha\nBETA\ngamma\n");
    seed(&store, "a.md", NOW - 10, "alpha\nBETA\ngamma\ndelta\n");
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    let view = open_recovery(cx, &workspace);
    click_on(cx, "recovery-compare");

    click_on(cx, &format!("recovery-time-{}", NOW - 30));
    assert_eq!(cx.read(|app| view.read(app).compare_other_for_test()), Some(NOW - 30));
    let older = format(&moment_at(NOW - 30), "YYYY-MM-DD HH:mm");
    let newer = format(&moment_at(NOW - 10), "YYYY-MM-DD HH:mm");
    let (shown_older, shown_newer, lines) = compare(cx, &view).expect("the versions were compared");
    assert_eq!((shown_older.as_str(), shown_newer.as_str()), (older.as_str(), newer.as_str()));
    assert!(lines.contains(&"\u{2212} beta".to_owned()), "{lines:?}");
    assert!(lines.contains(&"+ BETA".to_owned()), "{lines:?}");
    assert!(lines.contains(&"+ delta".to_owned()), "{lines:?}");

    // Picking the chosen version itself changes nothing.
    click_on(cx, &format!("recovery-time-{}", NOW - 10));
    assert_eq!(cx.read(|app| view.read(app).compare_other_for_test()), Some(NOW - 30));
    assert_eq!(selected(cx, &view).1.as_deref(), Some("alpha\nBETA\ngamma\ndelta\n"));
}

#[gpui::test]
fn versions_that_differ_only_in_line_endings_are_the_same(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "current")]);
    let store = copies(&fixture);
    seed(&store, "a.md", NOW - 20, "same\nsecond\n");
    seed(&store, "a.md", NOW - 10, "same\r\nsecond\r\n");
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    let view = open_recovery(cx, &workspace);
    click_on(cx, "recovery-compare");
    assert_eq!(cx.read(|app| view.read(app).diff_counts_for_test()), Some((0, 0)));
    bounds(cx, "recovery-versions-equal");
}

#[gpui::test]
fn an_empty_version_compares_as_all_added(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "current")]);
    let store = copies(&fixture);
    seed(&store, "a.md", NOW - 20, "");
    seed(&store, "a.md", NOW - 10, "one\ntwo\n");
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    let view = open_recovery(cx, &workspace);
    click_on(cx, "recovery-compare");
    assert_eq!(cx.read(|app| view.read(app).diff_counts_for_test()), Some((2, 0)));
    let (_, _, lines) = compare(cx, &view).expect("the versions were compared");
    assert_eq!(lines, ["+ one", "+ two"]);
    assert_eq!(disk(&fixture, "a.md"), "current");
}

#[gpui::test]
fn comparing_needs_two_versions(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "current")]);
    let store = copies(&fixture);
    seed(&store, "a.md", NOW, "only");
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    let view = open_recovery(cx, &workspace);
    click_on(cx, "recovery-compare");
    assert!(!comparing(cx, &view));
    assert_eq!(compare(cx, &view), None);
}

#[gpui::test]
fn a_version_that_cannot_be_read_reports_an_error(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "current")]);
    let store = copies(&fixture);
    seed(&store, "a.md", NOW - 20, "one\n");
    seed(&store, "a.md", NOW - 10, "two\n");
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    let view = open_recovery(cx, &workspace);
    // The versions disappear after the list was read, before the comparison reads them.
    fs::remove_dir_all(fixture.dir.path().join("copies")).unwrap();
    click_on(cx, "recovery-compare");
    let message = status(cx, &workspace).expect("the failure was reported");
    assert!(message.starts_with("File recovery: cannot read a version to compare"), "{message}");
    assert!(comparing(cx, &view));
    assert_eq!(compare(cx, &view), None);
    bounds(cx, "recovery-compare-hint");
}

#[gpui::test]
fn switching_notes_clears_the_comparison(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "in a"), ("b.md", "in b")]);
    let store = copies(&fixture);
    for note in ["a.md", "b.md"] {
        seed(&store, note, NOW - 20, "one\n");
        seed(&store, note, NOW - 10, "two\n");
    }
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    let view = open_recovery(cx, &workspace);
    click_on(cx, "recovery-compare");
    assert!(comparing(cx, &view));
    click_on(cx, "recovery-note-b.md");
    assert_eq!(selected(cx, &view).0.as_deref(), Some("b.md"));
    assert!(!comparing(cx, &view));
    assert_eq!(compare(cx, &view), None);
}

#[gpui::test]
fn a_comparison_still_running_when_the_note_changes_never_lands(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "in a"), ("b.md", "in b")]);
    let store = copies(&fixture);
    for note in ["a.md", "b.md"] {
        seed(&store, note, NOW - 20, "one\n");
        seed(&store, note, NOW - 10, "two\n");
    }
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    let view = open_recovery(cx, &workspace);
    // Start the diff without letting it finish, then change the note under it.
    click(cx, "recovery-compare");
    click(cx, "recovery-note-b.md");
    repaint(cx);
    repaint(cx);
    assert!(shown(cx, &workspace).is_some());
    assert_eq!(selected(cx, &view).0.as_deref(), Some("b.md"));
    assert!(!comparing(cx, &view));
    assert_eq!(compare(cx, &view), None);
}

#[gpui::test]
fn the_comparison_scrolls_through_many_changes(cx: &mut TestAppContext) {
    let old: String = (0..400).map(|line| format!("line {line}\n")).collect();
    let new: String = (0..400)
        .map(|line| if line % 5 == 0 { format!("changed {line}\n") } else { format!("line {line}\n") })
        .collect();
    let fixture = Fixture::new(&[("a.md", "current")]);
    let store = copies(&fixture);
    seed(&store, "a.md", NOW - 20, &old);
    seed(&store, "a.md", NOW - 10, &new);
    let (workspace, cx) = launch(cx, &fixture, &["a.md"]);
    let view = open_recovery(cx, &workspace);
    click_on(cx, "recovery-compare");
    let viewport = bounds(cx, "recovery-diff-view");
    assert!(cx.read(|app| view.read(app).diff_is_scrollable_for_test()));
    assert_eq!(cx.read(|app| view.read(app).diff_offset_for_test()), px(0.));
    cx.simulate_event(ScrollWheelEvent {
        position: viewport.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-240.))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
    });
    repaint(cx);
    let after_wheel = cx.read(|app| view.read(app).diff_offset_for_test());
    assert!(after_wheel < px(0.), "the wheel did not move the diff: {after_wheel:?}");
}
