//! Vault-wide property renames through the All Properties menu.

use std::fs;

use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};
use olivin_core::FileKind;
use olivin_markdown::{PropertyValue, set_property};
use olivin_vault::{Snapshots, Vault, VaultConfig, generate_vault};

use crate::root::Launch;
use crate::ui_tests::{
    Fixture, advance, bounds, click, disk, opening, path, repaint, right_click, start, status, tabs, text, workspace,
};
use crate::workspace::Workspace;

const BEFORE: &str = "---\nstatus: done\n---\n\nBody α\n";
const AFTER: &str = "---\nstate: done\n---\n\nBody α\n";
const NOW: u64 = 2_000_000_000;

fn launch<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    open: &[&str],
    recovery: bool,
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let mut config = VaultConfig::default();
    config.recovery.on = recovery;
    config.save(&Vault::open(&fixture.root).unwrap()).unwrap();
    let launch = Launch { open: open.iter().map(|name| (*name).to_owned()).collect(), ..opening(fixture) };
    let (root, cx) = start(cx, fixture, launch);
    let workspace = workspace(cx, &root);
    click(cx, "right-tab-properties");
    repaint(cx);
    click(cx, "properties-all");
    repaint(cx);
    (workspace, cx)
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

fn dialog(cx: &mut VisualTestContext, key: &str) {
    let row = bounds(cx, &format!("properties-all-row-{key}")).center();
    cx.simulate_mouse_down(row, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(row, MouseButton::Right, Modifiers::none());
    repaint(cx);
    click(cx, "properties-all-rename");
    repaint(cx);
}

fn rename(cx: &mut VisualTestContext, key: &str, new_key: &str) {
    dialog(cx, key);
    if !new_key.is_empty() {
        cx.simulate_input(new_key);
    } else {
        press(cx, "backspace");
    }
    press(cx, "enter");
}

fn wait_done(cx: &mut VisualTestContext, ws: &Entity<Workspace>) -> String {
    wait_message(cx, ws, "Renamed \"")
}

/// Waits until the status line says what the property change did.
fn wait_message(cx: &mut VisualTestContext, ws: &Entity<Workspace>, start: &str) -> String {
    for _ in 0..2500 {
        if !cx.read(|app| ws.read(app).property_rename_running_for_test())
            && let Some(line) = status(cx, ws).filter(|line| line.starts_with(start))
        {
            return line;
        }
        advance(cx, 16);
    }
    panic!("property change did not finish: {:?}", status(cx, ws));
}

/// Picks the kind `slug` in the row menu of the All tab for `key`.
fn kind(cx: &mut VisualTestContext, key: &str, slug: &str) {
    right_click(cx, &format!("properties-all-row-{key}"));
    click(cx, "properties-all-kind");
    repaint(cx);
    click(cx, &format!("properties-all-kind-{slug}"));
    repaint(cx);
}

/// Takes the last property change back from the row menu of the All tab.
fn undo(cx: &mut VisualTestContext, key: &str) {
    right_click(cx, &format!("properties-all-row-{key}"));
    click(cx, "properties-all-undo");
    repaint(cx);
}

#[gpui::test]
fn renames_only_the_key_and_refreshes_properties_and_search(cx: &mut TestAppContext) {
    let before = [
        ("a.md", "---\nstatus: draft\n---\n\nstatus in the body\n"),
        ("b.md", "---\r\nstatus: [draft, ready]\r\n---\r\n\r\nList\r\n"),
        ("c.md", "---\n# do not change this\nstatus:    'odd  spacing' # keep this too\n---\nBody\n"),
        ("d.md", "---\nStatus: über-fertig\n---\n"),
        ("e.md", "status: no front matter\n"),
        ("f.md", "---\nstatus: held\nstate: untouched\n---\n"),
    ];
    let fixture = Fixture::new(&before);
    let (ws, cx) = launch(cx, &fixture, &[], false);
    rename(cx, "status", "state");
    assert_eq!(wait_done(cx, &ws), "Renamed \"status\" to \"state\" in 4 notes; 1 notes left as they are");
    for (i, (file, original)) in before.into_iter().enumerate() {
        let expected = match i {
            0..=2 => original.replacen("status:", "state:", 1),
            3 => original.replacen("Status:", "state:", 1),
            _ => original.to_owned(),
        };
        assert_eq!(disk(&fixture, file), expected, "{file}");
    }
    assert_eq!(cx.read(|app| ws.read(app).property_rename_reads_for_test()), 9);
    let counts = cx.read(|app| {
        ws.read(app)
            .properties_for_test()
            .read(app)
            .all
            .rows_for_test()
            .into_iter()
            .map(|(key, n, _)| (key.to_owned(), n))
            .collect::<Vec<_>>()
    });
    assert_eq!(counts, [("state".into(), 5), ("status".into(), 1)]);
    click(cx, "properties-all-row-state");
    repaint(cx);
    let search = cx.read(|app| ws.read(app).search_for_test().cloned()).unwrap();
    assert_eq!(cx.read(|app| search.read(app).query().to_owned()), "[state]");
    assert_eq!(cx.read(|app| search.read(app).count_for_test()).as_deref(), Some("5 notes"));
}

#[gpui::test]
fn saves_unsaved_open_note_then_renames_it_in_one_undo_step(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", BEFORE)]);
    let (ws, cx) = launch(cx, &fixture, &["a.md"], false);
    click(cx, "document");
    press(cx, "secondary-a");
    let unsaved = BEFORE.replace("Body α", "Edited β");
    cx.simulate_input(&unsaved);
    repaint(cx);
    assert_eq!(tabs(cx, &ws), [("a".into(), true)]);
    assert_eq!(disk(&fixture, "a.md"), BEFORE);
    rename(cx, "status", "state");
    assert_eq!(wait_done(cx, &ws), "Renamed \"status\" to \"state\" in 1 notes");
    let expected = unsaved.replace("status:", "state:");
    assert_eq!(disk(&fixture, "a.md"), expected);
    assert_eq!(text(cx, &ws).as_deref(), Some(expected.as_str()));
    assert_eq!(tabs(cx, &ws), [("a".into(), false)]);
    press(cx, "secondary-z");
    assert_eq!(text(cx, &ws).as_deref(), Some(unsaved.as_str()));
}

#[gpui::test]
fn a_failed_document_save_aborts_before_background_writes(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", BEFORE), ("b.md", "plain note")]);
    let (ws, cx) = launch(cx, &fixture, &["b.md"], false);
    click(cx, "document");
    press(cx, "secondary-a");
    cx.simulate_input("cannot be saved yet");
    repaint(cx);
    let b = fixture.root.join("b.md");
    let backup = fixture.dir.path().join("b.md");
    fs::rename(&b, &backup).unwrap();
    fs::create_dir(&b).unwrap();
    rename(cx, "status", "state");
    assert!(status(cx, &ws).is_some_and(|line| line.starts_with("cannot save b.md:")));
    assert_eq!(disk(&fixture, "a.md"), BEFORE);
    assert_eq!(fs::read_to_string(backup).unwrap(), "plain note");
    assert_eq!(text(cx, &ws).as_deref(), Some("cannot be saved yet"));
    assert_eq!(cx.read(|app| ws.read(app).property_rename_reads_for_test()), 0);
}

#[gpui::test]
fn one_failed_write_leaves_that_note_unchanged(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", BEFORE), ("b.md", BEFORE)]);
    let (ws, cx) = launch(cx, &fixture, &[], false);
    ws.update(cx, |ws, _| {
        ws.property_rename_write_for_test(|vault, path, text| {
            if path.as_str() != "b.md" {
                return vault.write(path, text).is_ok();
            }
            let file = path.to_fs(vault.root());
            let backup = file.with_extension("backup");
            fs::rename(&file, &backup).unwrap();
            fs::create_dir(&file).unwrap();
            let write = vault.write(path, text);
            fs::remove_dir(&file).unwrap();
            fs::rename(&backup, &file).unwrap();
            assert!(write.is_err());
            false
        })
    });
    rename(cx, "status", "state");
    assert_eq!(wait_done(cx, &ws), "Renamed \"status\" to \"state\" in 1 notes; 1 notes left as they are");
    assert_eq!(disk(&fixture, "a.md"), AFTER);
    assert_eq!(disk(&fixture, "b.md"), BEFORE);
}

#[gpui::test]
fn recovery_forces_a_pre_edit_copy_only_when_enabled(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", BEFORE)]);
    let folder = fixture.dir.path().join("copies");
    let store = Snapshots::open(&folder);
    let note = path("a.md");
    assert!(store.take(&note, "previous text", NOW, 300).unwrap());
    let (ws, cx) = launch(cx, &fixture, &[], true);
    ws.update(cx, |ws, cx| ws.set_snapshot_folder(folder, NOW, cx));
    rename(cx, "status", "state");
    assert_eq!(wait_done(cx, &ws), "Renamed \"status\" to \"state\" in 1 notes");
    assert_eq!(disk(&fixture, "a.md"), AFTER);
    let copies = store.of(&note).unwrap();
    assert_eq!(copies.len(), 2);
    assert_eq!(store.text(&copies[0]).unwrap(), BEFORE);
    assert_eq!(store.text(&copies[1]).unwrap(), "previous text");

    press(cx, "secondary-,");
    click(cx, "settings-section-recovery");
    repaint(cx);
    click(cx, "settings-recovery-on");
    press(cx, "escape");
    rename(cx, "state", "status");
    assert_eq!(wait_done(cx, &ws), "Renamed \"state\" to \"status\" in 1 notes");
    assert_eq!(disk(&fixture, "a.md"), BEFORE);
    assert_eq!(store.of(&note).unwrap(), copies);
}

#[gpui::test]
fn rename_requires_the_recovery_queue_when_enabled(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", BEFORE)]);
    let (ws, cx) = launch(cx, &fixture, &[], true);
    rename(cx, "status", "state");
    assert_eq!(status(cx, &ws).as_deref(), Some("Cannot rename property: file recovery is unavailable"));
    assert!(!cx.read(|app| ws.read(app).property_rename_running_for_test()));
    assert_eq!(disk(&fixture, "note.md"), BEFORE);
}

#[gpui::test]
fn batched_rename_skips_an_open_note_changed_on_disk_and_a_replaced_file(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", BEFORE), ("b.md", BEFORE), ("c.md", BEFORE), ("d.md", BEFORE)]);
    let (ws, cx) = launch(cx, &fixture, &["a.md", "b.md"], false);
    let release = ws.update(cx, |ws, _| ws.property_rename_hold_for_test());
    rename(cx, "status", "state");
    let changed = BEFORE.replace("done", "changed");
    std::fs::write(fixture.root.join("a.md"), &changed).unwrap();
    let replaced = fixture.root.join("d.md");
    std::fs::remove_file(&replaced).unwrap();
    std::fs::create_dir(&replaced).unwrap();
    release.try_send(()).unwrap();
    let message = wait_done(cx, &ws);
    assert!(message.contains("in 2 notes"), "{message}");
    assert_eq!(disk(&fixture, "a.md"), changed);
    assert_eq!(disk(&fixture, "b.md"), AFTER);
    assert_eq!(disk(&fixture, "c.md"), AFTER);
    assert!(replaced.is_dir());
}

#[gpui::test]
fn refuses_a_second_rename_while_the_first_runs(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", BEFORE), ("b.md", "---\npriority: 2\n---\n")]);
    let (ws, cx) = launch(cx, &fixture, &[], false);
    let release = ws.update(cx, |ws, _| ws.property_rename_hold_for_test());
    rename(cx, "status", "state");
    assert_eq!(status(cx, &ws).as_deref(), Some("Renaming property…"));
    assert_eq!(disk(&fixture, "a.md"), BEFORE);
    dialog(cx, "priority");
    assert_eq!(status(cx, &ws).as_deref(), Some("A property change is already in progress"));
    assert!(!cx.read(|app| ws.read(app).property_rename_open_for_test()));
    release.try_send(()).unwrap();
    assert_eq!(wait_done(cx, &ws), "Renamed \"status\" to \"state\" in 1 notes");
    assert_eq!(disk(&fixture, "a.md"), AFTER);
}

#[gpui::test]
fn cancel_empty_same_and_idle_frames_do_not_read_or_write_notes(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", BEFORE)]);
    let (ws, cx) = launch(cx, &fixture, &[], false);
    dialog(cx, "status");
    bounds(cx, "property-rename");
    press(cx, "enter");
    assert!(cx.read(|app| ws.read(app).property_rename_open_for_test()));
    press(cx, "backspace");
    press(cx, "enter");
    assert!(cx.read(|app| ws.read(app).property_rename_open_for_test()));
    for _ in 0..20 {
        repaint(cx);
    }
    assert_eq!(cx.read(|app| ws.read(app).property_rename_reads_for_test()), 0);
    press(cx, "escape");
    assert!(!cx.read(|app| ws.read(app).property_rename_open_for_test()));
    assert_eq!(disk(&fixture, "a.md"), BEFORE);
}

#[gpui::test]
fn a_case_only_rename_changes_other_spellings_but_not_collisions(cx: &mut TestAppContext) {
    let fixture =
        Fixture::new(&[("a.md", "---\nstatus: open\nSTATUS: closed\n---\n"), ("b.md", "---\nStatus: open\n---\n")]);
    let (ws, cx) = launch(cx, &fixture, &[], false);
    rename(cx, "status", "STATUS");
    assert_eq!(wait_done(cx, &ws), "Renamed \"status\" to \"STATUS\" in 1 notes; 1 notes left as they are");
    assert!(!cx.read(|app| ws.read(app).property_rename_open_for_test()));
    assert_eq!(disk(&fixture, "a.md"), "---\nstatus: open\nSTATUS: closed\n---\n");
    assert_eq!(disk(&fixture, "b.md"), "---\nSTATUS: open\n---\n");
    let previous = status(cx, &ws);
    rename(cx, "status", "STATUS");
    assert_eq!(Some(wait_done(cx, &ws)), previous);
    assert!(cx.read(|app| ws.read(app).property_rename_open_for_test()));
    assert_eq!(disk(&fixture, "b.md"), "---\nSTATUS: open\n---\n");
}

#[gpui::test]
fn renames_a_value_of_a_property_in_every_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("a.md", "---\ntags: [draft, ready]\n---\n\nbody\n"),
        ("b.md", "---\ntags: draft\n---\n"),
        ("c.md", "---\ntags: [ready]\n---\n"),
    ]);
    let (ws, cx) = launch(cx, &fixture, &["a.md"], false);
    click(cx, "properties-file");
    repaint(cx);
    right_click(cx, "prop-row-tags");
    click(cx, "prop-value-rename-tags-0");
    repaint(cx);
    cx.simulate_input("final");
    press(cx, "enter");
    assert_eq!(
        wait_message(cx, &ws, "Renamed the value"),
        "Renamed the value \"draft\" of \"tags\" to \"final\" in 2 notes"
    );
    let a = disk(&fixture, "a.md");
    assert!(a.contains("final") && a.contains("ready") && !a.contains("draft"), "{a}");
    assert!(a.ends_with("\nbody\n"), "{a}");
    let b = disk(&fixture, "b.md");
    assert!(b.contains("final") && !b.contains("draft"), "{b}");
    assert_eq!(disk(&fixture, "c.md"), "---\ntags: [ready]\n---\n");
}

#[gpui::test]
fn changes_the_kind_of_a_property_where_the_value_holds_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "---\npriority: 2\n---\n"), ("b.md", "---\npriority: high\n---\n")]);
    let (ws, cx) = launch(cx, &fixture, &[], false);
    kind(cx, "priority", "text");
    assert_eq!(wait_message(cx, &ws, "Changed "), "Changed \"priority\" to Text in 1 notes");
    let a = disk(&fixture, "a.md");
    assert_eq!(a, "---\npriority: \"2\"\n---\n");
    assert_eq!(disk(&fixture, "b.md"), "---\npriority: high\n---\n");
}

#[gpui::test]
fn undo_puts_back_what_the_last_change_wrote(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "---\npriority: 2\n---\n")]);
    let (ws, cx) = launch(cx, &fixture, &[], false);
    kind(cx, "priority", "text");
    assert_eq!(wait_message(cx, &ws, "Changed "), "Changed \"priority\" to Text in 1 notes");
    assert!(cx.read(|app| ws.read(app).property_undo_for_test()).is_some());
    undo(cx, "priority");
    assert_eq!(wait_message(cx, &ws, "Undid "), "Undid the last property change in 1 notes");
    assert_eq!(disk(&fixture, "a.md"), "---\npriority: 2\n---\n");
    assert_eq!(cx.read(|app| ws.read(app).property_undo_for_test()), None);
}

#[gpui::test]
fn undo_checks_all_notes_before_writing_and_can_be_retried(cx: &mut TestAppContext) {
    let before = "---\npriority: 2\n---\n";
    let after = "---\npriority: \"2\"\n---\n";
    let fixture = Fixture::new(&[("a.md", before), ("b.md", before)]);
    let (ws, cx) = launch(cx, &fixture, &[], false);
    kind(cx, "priority", "text");
    assert_eq!(wait_message(cx, &ws, "Changed "), "Changed \"priority\" to Text in 2 notes");
    fs::write(fixture.root.join("b.md"), "---\npriority: outside\n---\n").unwrap();
    undo(cx, "priority");
    assert_eq!(wait_message(cx, &ws, "Undid "), "Undid the last property change in 0 notes; 2 notes left as they are");
    assert_eq!(disk(&fixture, "a.md"), after);
    assert_eq!(disk(&fixture, "b.md"), "---\npriority: outside\n---\n");
    assert!(cx.read(|app| ws.read(app).property_undo_for_test()).is_some());

    fs::write(fixture.root.join("b.md"), after).unwrap();
    undo(cx, "priority");
    assert_eq!(wait_message(cx, &ws, "Undid "), "Undid the last property change in 2 notes");
    assert_eq!(disk(&fixture, "a.md"), before);
    assert_eq!(disk(&fixture, "b.md"), before);
    assert_eq!(cx.read(|app| ws.read(app).property_undo_for_test()), None);
}

#[gpui::test]
fn undo_leaves_a_note_that_changed_since_the_change_alone(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "---\npriority: 2\n---\n")]);
    let (ws, cx) = launch(cx, &fixture, &[], false);
    kind(cx, "priority", "text");
    assert_eq!(wait_message(cx, &ws, "Changed "), "Changed \"priority\" to Text in 1 notes");
    fs::write(fixture.root.join("a.md"), "---\npriority: 3\n---\n").unwrap();
    undo(cx, "priority");
    assert_eq!(wait_message(cx, &ws, "Undid "), "Undid the last property change in 0 notes; 1 notes left as they are");
    assert_eq!(disk(&fixture, "a.md"), "---\npriority: 3\n---\n");
}

#[gpui::test]
#[ignore]
fn rename_property_in_two_thousand_of_ten_thousand_notes(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    generate_vault(&fixture.root, 10_000, 7).unwrap();
    let vault = Vault::open(&fixture.root).unwrap();
    for entry in vault
        .scan()
        .unwrap()
        .into_iter()
        .filter(|entry| entry.path.kind() == FileKind::Note && !entry.is_dir)
        .take(2_000)
    {
        let text = vault.read(&entry.path).unwrap();
        let edit = set_property(&text, "000-bulk-state", &PropertyValue::Text("done".into()));
        vault.write(&entry.path, &edit.apply(&text).unwrap()).unwrap();
    }
    let (ws, cx) = launch(cx, &fixture, &[], false);
    rename(cx, "000-bulk-state", "000-bulk-status");
    assert_eq!(wait_done(cx, &ws), "Renamed \"000-bulk-state\" to \"000-bulk-status\" in 2000 notes");
    let (background, max_frame) = cx.read(|app| ws.read(app).property_rename_timing_for_test());
    eprintln!(
        "property rename, 10,000 notes / 2,000 changed: background {background:?}; longest intake frame {max_frame:?}"
    );
}

#[gpui::test]
fn a_late_undo_conflict_rolls_back_earlier_writes(cx: &mut TestAppContext) {
    let before = "---\npriority: 2\n---\n";
    let after = "---\npriority: \"2\"\n---\n";
    let fixture = Fixture::new(&[("a.md", before), ("b.md", before)]);
    let (ws, cx) = launch(cx, &fixture, &[], false);
    kind(cx, "priority", "text");
    assert_eq!(wait_message(cx, &ws, "Changed "), "Changed \"priority\" to Text in 2 notes");
    ws.update(cx, |ws, _| {
        ws.property_rename_write_for_test(|vault, path, text| {
            let other = if path.as_str() == "a.md" { "b.md" } else { "a.md" };
            fs::write(vault.root().join(other), "outside").unwrap();
            vault.write(path, text).is_ok()
        })
    });
    undo(cx, "priority");
    assert_eq!(wait_message(cx, &ws, "Undid "), "Undid the last property change in 0 notes; 2 notes left as they are");
    let pair = [disk(&fixture, "a.md"), disk(&fixture, "b.md")];
    assert!(pair.iter().any(|text| text == "outside"));
    assert!(pair.iter().any(|text| text == after));
    assert!(cx.read(|app| ws.read(app).property_undo_for_test()).is_some());
}

#[gpui::test]
fn a_failed_type_change_rolls_back_the_successful_write(cx: &mut TestAppContext) {
    let before = "---\npriority: 2\n---\n";
    let fixture = Fixture::new(&[("a.md", before), ("b.md", before)]);
    let (ws, cx) = launch(cx, &fixture, &[], false);
    ws.update(cx, |ws, _| {
        ws.property_rename_write_for_test(|vault, path, text| {
            let other = if path.as_str() == "a.md" { "b.md" } else { "a.md" };
            fs::read_to_string(vault.root().join(other)).unwrap() != text && vault.write(path, text).is_ok()
        })
    });
    kind(cx, "priority", "text");
    assert_eq!(wait_message(cx, &ws, "Changed "), "Changed \"priority\" to Text in 0 notes; 2 notes left as they are");
    assert_eq!(disk(&fixture, "a.md"), before);
    assert_eq!(disk(&fixture, "b.md"), before);
    assert!(cx.read(|app| ws.read(app).property_undo_for_test()).is_none());
}
