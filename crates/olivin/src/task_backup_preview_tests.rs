//! The preview of the metadata upgrade (X02), both halves: the lines the preview makes from a plan, driven with a
//! probe instead of a disk, and the dialog on a vault in a temporary folder, closed with `escape`.

use gpui::{Entity, TestAppContext, VisualTestContext};
use olivin_core::VaultPath;

use super::task_mdbase_backup::{Kind, Task};
use super::*;
use crate::{
    ui_tests::{Fixture, bounds, disk, opening, repaint, start, workspace},
    workspace::Workspace,
};
use olivin_tasks::mdbase;

const STAMP: &str = "2026-01-02T030405";
const SCHEMA: &str = "version: 0.2\n";
const BASE: &str = "name: Tasks\n";

fn path(rel: &str) -> VaultPath {
    VaultPath::new(rel).expect("a vault path")
}

/// The text of `mdbase.yaml` at `version`.
fn schema(version: &str) -> String {
    format!("version: {version}\n")
}

/// A probe of a vault that holds exactly `files`, as plain files, and nothing anywhere else.
fn only(files: &[VaultPath]) -> impl FnMut(&VaultPath) -> Option<Looked> + '_ {
    move |named| {
        let kind = if files.contains(named) { Kind::File } else { Kind::Missing };
        Some(Looked { kind, link: None })
    }
}

#[test]
fn a_vault_at_0_2_is_previewed_with_the_copy_before_the_rewrite() {
    let config = path("mdbase.yaml");
    let mut files = only(std::slice::from_ref(&config));
    let text = schema(mdbase::PREVIOUS);
    let preview = preflight(Some(&text), &[], &[], STAMP, &mut files);
    assert_eq!(
        preview.lines(),
        [
            "mdbase.yaml: version 0.2 → 0.3",
            "custom Bases: no .base file in this vault, so none is copied aside",
            "chosen to keep: nothing, so no note, template or setting is backed up",
            "TaskNotes: copy 1 file into .tasknotes/migrations/2026-01-02T030405, then rewrite 1 metadata file",
            "copy mdbase.yaml → .tasknotes/migrations/2026-01-02T030405/mdbase.yaml",
            "rewrite mdbase.yaml",
        ]
        .map(str::to_owned)
    );
}

#[test]
fn a_vault_without_the_schema_says_so_and_looks_at_no_path() {
    let mut probe = |_: &VaultPath| -> Option<Looked> { panic!("a vault without mdbase.yaml has no path to look at") };
    let preview = preflight(None, &[], &[], STAMP, &mut probe);
    assert_eq!(preview.outcome, Outcome::Absent);
    assert_eq!(
        preview.lines(),
        [
            "mdbase.yaml: not in this vault, so there is no version to read",
            "custom Bases: no .base file in this vault, so none is copied aside",
            "chosen to keep: nothing, so no note, template or setting is backed up",
            "nothing is planned: no file is copied and no metadata is rewritten",
        ]
        .map(str::to_owned)
    );
}

#[test]
fn a_vault_at_the_current_version_is_not_touched() {
    let docs = [path("mdbase.yaml")];
    let mut files = only(&docs);
    let text = schema(mdbase::CURRENT);
    let preview = preflight(Some(&text), &[], &[], STAMP, &mut files);
    assert_eq!(
        preview.lines(),
        [
            "mdbase.yaml: version 0.3, already current, so nothing is rewritten",
            "custom Bases: no .base file in this vault, so none is copied aside",
            "chosen to keep: nothing, so no note, template or setting is backed up",
            "TaskNotes: the generated metadata is already current",
            "nothing is planned, so no file is copied and no metadata is rewritten",
        ]
        .map(str::to_owned)
    );
}

#[test]
fn the_bases_and_the_chosen_files_are_copied_before_the_rewrite() {
    let base = path("Bases/Tasks.base");
    let note = path("Tasks/a.md");
    let docs = [path("mdbase.yaml"), base.clone(), note.clone()];
    let mut files = only(&docs);
    let text = schema(mdbase::PREVIOUS);
    let preview = preflight(Some(&text), std::slice::from_ref(&base), std::slice::from_ref(&note), STAMP, &mut files);
    let lines = preview.lines();
    assert_eq!(
        lines.get(1).map(String::as_str),
        Some("custom Bases: the .base files of this vault, copied aside before anything is rewritten:")
    );
    assert_eq!(lines.get(2).map(String::as_str), Some("  Bases/Tasks.base"));
    assert_eq!(lines.get(3).map(String::as_str), Some("chosen to keep: copied aside before anything is rewritten:"));
    assert_eq!(lines.get(4).map(String::as_str), Some("  Tasks/a.md"));
    assert_eq!(
        lines.get(5).map(String::as_str),
        Some("TaskNotes: copy 3 files into .tasknotes/migrations/2026-01-02T030405, then rewrite 1 metadata file")
    );
    let Outcome::Ready(prepared) = &preview.outcome else { panic!("a plan, not {:?}", preview.outcome) };
    let copies: Vec<&VaultPath> = prepared
        .tasks()
        .iter()
        .filter_map(|task| match task {
            Task::Copy { from, .. } => Some(from),
            Task::Rewrite { .. } => None,
        })
        .collect();
    assert_eq!(copies, vec![&base, &note, &path("mdbase.yaml")]);
    assert!(matches!(prepared.tasks().last(), Some(Task::Rewrite { to, .. }) if to == &path("mdbase.yaml")));
}

#[test]
fn a_base_that_is_a_symlink_stops_the_preview() {
    let base = path("Bases/Tasks.base");
    let mut probe = |named: &VaultPath| {
        if named == &base {
            Some(Looked { kind: Kind::Missing, link: Some(base.clone()) })
        } else {
            Some(Looked { kind: Kind::File, link: None })
        }
    };
    let text = schema(mdbase::PREVIOUS);
    let preview = preflight(Some(&text), std::slice::from_ref(&base), &[], STAMP, &mut probe);
    assert_eq!(preview.outcome, Outcome::Stopped("TaskNotes: Bases/Tasks.base is a symlink".to_owned()));
}

#[test]
fn a_version_this_app_does_not_upgrade_is_named() {
    let docs = [path("mdbase.yaml")];
    let mut files = only(&docs);
    let text = schema("0.4");
    let preview = preflight(Some(&text), &[], &[], STAMP, &mut files);
    assert_eq!(
        preview.outcome,
        Outcome::Stopped(
            "TaskNotes: mdbase.yaml is version 0.4, this app upgrades 0.2 to 0.3 and nothing else".to_owned()
        )
    );
    assert_eq!(
        preview.lines().first().map(String::as_str),
        Some("mdbase.yaml: version 0.4, this app upgrades 0.2 to 0.3 and nothing else")
    );
}

#[test]
fn a_schema_that_is_not_one_yaml_mapping_is_never_written_back() {
    let docs = [path("mdbase.yaml")];
    let mut files = only(&docs);
    let preview = preflight(Some("- one\n- two\n"), &[], &[], STAMP, &mut files);
    assert_eq!(
        preview.outcome,
        Outcome::Stopped("TaskNotes: mdbase.yaml is not one YAML mapping, so it is never written back".to_owned())
    );
}

#[test]
fn a_schema_without_a_version_field_is_reported_as_it_is() {
    let docs = [path("mdbase.yaml")];
    let mut files = only(&docs);
    let preview = preflight(Some("title: Tasks\n"), &[], &[], STAMP, &mut files);
    assert_eq!(preview.outcome, Outcome::Stopped("TaskNotes: mdbase.yaml has no version field".to_owned()));
    assert_eq!(
        preview.lines().first().map(String::as_str),
        Some("mdbase.yaml: no version field this app reads, so nothing is rewritten")
    );
}

#[test]
fn a_copy_that_would_land_on_a_file_already_there_is_refused() {
    let destination = path(".tasknotes/migrations/2026-01-02T030405/mdbase.yaml");
    let docs = [path("mdbase.yaml"), destination];
    let mut files = only(&docs);
    let text = schema(mdbase::PREVIOUS);
    let preview = preflight(Some(&text), &[], &[], STAMP, &mut files);
    assert_eq!(
        preview.outcome,
        Outcome::Stopped(
            "TaskNotes: the copy of .tasknotes/migrations/2026-01-02T030405/mdbase.yaml is already there".to_owned()
        )
    );
}

#[test]
fn a_path_that_cannot_be_looked_at_is_named() {
    let mut probe = |_: &VaultPath| -> Option<Looked> { None };
    let text = schema(mdbase::PREVIOUS);
    let preview = preflight(Some(&text), &[], &[], STAMP, &mut probe);
    assert_eq!(preview.outcome, Outcome::Stopped("TaskNotes: cannot look at mdbase.yaml".to_owned()));
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

fn dialog(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<Entity<BackupPreviewDialog>> {
    let view = cx.read(|app| workspace.read(app).tasks.dialog.clone())?;
    view.downcast::<BackupPreviewDialog>().ok()
}

#[gpui::test]
fn the_preview_shows_the_copies_and_escape_writes_nothing(cx: &mut TestAppContext) {
    let f = Fixture::new(&[
        ("mdbase.yaml", SCHEMA),
        ("Bases/Tasks.base", BASE),
        ("Tasks/a.md", "---\ntags:\n  - task\n---\n"),
    ]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);

    ws.update_in(cx, |this, window, cx| this.preview_task_mdbase_upgrade(window, cx));
    repaint(cx);

    let shown = dialog(cx, &ws).expect("the dialog of the preview");
    let lines = cx.read(|app| shown.read(app).lines.clone());
    assert_eq!(lines.first().map(String::as_str), Some("mdbase.yaml: version 0.2 → 0.3"));
    assert_eq!(
        lines.get(1).map(String::as_str),
        Some("custom Bases: the .base files of this vault, copied aside before anything is rewritten:")
    );
    assert_eq!(lines.get(2).map(String::as_str), Some("  Bases/Tasks.base"));
    assert!(lines.iter().any(|line| line.starts_with("TaskNotes: copy 2 files")), "{lines:?}");
    bounds(cx, "backup-preflight");

    press(cx, "escape");
    assert!(dialog(cx, &ws).is_none());
    assert_eq!(disk(&f, "mdbase.yaml"), SCHEMA);
    assert!(!f.root.join(".tasknotes").exists());
}

#[gpui::test]
fn a_vault_without_the_schema_shows_why_there_is_no_upgrade(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("a.md", "Body.\n"), ("Bases/Tasks.base", BASE)]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);

    ws.update_in(cx, |this, window, cx| this.preview_task_mdbase_upgrade(window, cx));
    repaint(cx);

    let shown = dialog(cx, &ws).expect("the dialog of the preview");
    let lines = cx.read(|app| shown.read(app).lines.clone());
    assert_eq!(
        lines,
        [
            "mdbase.yaml: not in this vault, so there is no version to read",
            "custom Bases: the .base files of this vault, copied aside before anything is rewritten:",
            "  Bases/Tasks.base",
            "chosen to keep: nothing, so no note, template or setting is backed up",
            "nothing is planned: no file is copied and no metadata is rewritten",
        ]
        .map(str::to_owned)
    );
    bounds(cx, "backup-preflight");

    press(cx, "escape");
    assert!(dialog(cx, &ws).is_none());
    assert!(!f.root.join(".tasknotes").exists());
}

#[gpui::test]
fn the_upgrade_button_keeps_both_originals_before_replacing_the_schema(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("mdbase.yaml", SCHEMA), ("Bases/Tasks.base", BASE), ("a.md", "Body.\n")]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    ws.update_in(cx, |this, window, cx| this.preview_task_mdbase_upgrade(window, cx));
    repaint(cx);
    let shown = dialog(cx, &ws).expect("an upgrade preview");
    let stamp = cx.read(|app| match &shown.read(app).pending {
        Some(Pending::Upgrade(plan, _)) => plan.stamp().to_owned(),
        _ => panic!("a pending upgrade"),
    });
    assert_eq!(disk(&f, "mdbase.yaml"), SCHEMA);
    assert!(!f.root.join(".tasknotes").exists());
    crate::ui_tests::click(cx, "confirm-task-upgrade");
    cx.run_until_parked();
    repaint(cx);
    let status = cx.read(|app| shown.read(app).status.clone());
    assert!(status.starts_with("Metadata upgraded."), "{status}");
    for (name, original) in [("mdbase.yaml", SCHEMA), ("Bases/Tasks.base", BASE)] {
        let copy = mdbase::backup_path(&path(name), &stamp).unwrap();
        assert_eq!(disk(&f, copy.as_str()), original);
    }
    assert_eq!(mdbase::version(&disk(&f, "mdbase.yaml"), &mdbase::Keys::default()).as_deref(), Some(mdbase::CURRENT));
    assert_eq!(disk(&f, "Bases/Tasks.base"), BASE);
    press(cx, "escape");
    assert!(dialog(cx, &ws).is_none());
}

#[gpui::test]
fn restoration_waits_for_a_click_and_keeps_the_backup(cx: &mut TestAppContext) {
    let source = mdbase::backup_path(&path(mdbase::CONFIG), STAMP).unwrap();
    let f = Fixture::new(&[("a.md", "Body.\n"), (source.as_str(), SCHEMA), ("Tasks.base", BASE)]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    for confirm in [false, true] {
        ws.update_in(cx, |this, window, cx| this.preview_task_mdbase_restore(window, cx));
        cx.run_until_parked();
        repaint(cx);
        let shown = dialog(cx, &ws).expect("a restoration preview");
        bounds(cx, "confirm-task-restore");
        assert!(!f.root.join(mdbase::CONFIG).exists());
        if confirm {
            crate::ui_tests::click(cx, "confirm-task-restore");
            cx.run_until_parked();
            repaint(cx);
            let status = cx.read(|app| shown.read(app).status.clone());
            assert!(status.starts_with("Metadata restored."), "{status}");
            assert_eq!(disk(&f, mdbase::CONFIG), SCHEMA);
        }
        press(cx, "escape");
        assert!(dialog(cx, &ws).is_none());
        assert_eq!(disk(&f, source.as_str()), SCHEMA);
        assert_eq!(disk(&f, "Tasks.base"), BASE);
    }
}

#[gpui::test]
fn the_reviewed_files_are_copied_only_after_confirmation(cx: &mut TestAppContext) {
    let f = Fixture::new(&[
        ("a.md", "Body.\n"),
        ("mdbase.yaml", SCHEMA),
        ("Templates/Task.md", "Template\n"),
        ("settings.json", "{}\n"),
    ]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    ws.update_in(cx, |this, window, cx| this.preview_task_mdbase_upgrade(window, cx));
    repaint(cx);
    let shown = dialog(cx, &ws).expect("an upgrade preview");
    crate::ui_tests::click(cx, "task-backup-files");
    cx.simulate_input("../outside.md");
    repaint(cx);
    crate::ui_tests::click(cx, "review-task-files");
    assert!(cx.read(|app| shown.read(app).pending.is_none()));
    assert_eq!(disk(&f, "mdbase.yaml"), SCHEMA);
    crate::ui_tests::click(cx, "task-backup-files");
    press(cx, "secondary-a");
    cx.simulate_input("a.md\nTemplates/Task.md\nsettings.json");
    repaint(cx);
    crate::ui_tests::click(cx, "review-task-files");
    let stamp = cx.read(|app| match &shown.read(app).pending {
        Some(Pending::Upgrade(plan, _)) => plan.stamp().to_owned(),
        _ => panic!("missing plan: {}", shown.read(app).status),
    });
    assert!(!f.root.join(".tasknotes").exists());
    crate::ui_tests::click(cx, "confirm-task-upgrade");
    cx.run_until_parked();
    repaint(cx);
    for name in ["a.md", "Templates/Task.md", "settings.json"] {
        let copy = mdbase::backup_path(&path(name), &stamp).unwrap();
        assert_eq!(disk(&f, copy.as_str()), disk(&f, name));
    }
}

#[gpui::test]
fn changed_late_base_aborts_the_reviewed_upgrade_before_any_copy(cx: &mut TestAppContext) {
    let f = Fixture::new(&[
        ("mdbase.yaml", SCHEMA),
        ("Bases/First.base", BASE),
        ("Bases/Second.base", BASE),
        ("a.md", "original\n"),
    ]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    ws.update_in(cx, |this, window, cx| this.preview_task_mdbase_upgrade(window, cx));
    repaint(cx);
    let shown = dialog(cx, &ws).expect("an upgrade preview");
    crate::ui_tests::click(cx, "task-backup-files");
    cx.simulate_input("a.md");
    repaint(cx);
    crate::ui_tests::click(cx, "review-task-files");
    assert!(cx.read(|app| shown.read(app).pending.is_some()));
    std::fs::write(f.root.join("Bases/Second.base"), "changed\n").unwrap();
    crate::ui_tests::click(cx, "confirm-task-upgrade");
    cx.run_until_parked();
    repaint(cx);
    let status = cx.read(|app| shown.read(app).status.clone());
    assert!(status.starts_with("Upgrade stopped."), "{status}");
    assert_eq!(disk(&f, "mdbase.yaml"), SCHEMA);
    assert_eq!(disk(&f, "Bases/First.base"), BASE);
    assert_eq!(disk(&f, "Bases/Second.base"), "changed\n");
    assert_eq!(disk(&f, "a.md"), "original\n");
    assert!(!f.root.join(".tasknotes").exists());
}

#[path = "task_type_ui_tests.rs"]
mod task_type_ui_tests;
