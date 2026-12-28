//! The repair of the active task note, driven the way a user drives it: the command palette, the dialog, arrow keys,
//! `enter` and `escape`, on a vault in a temporary folder.

use gpui::{Entity, TestAppContext, VisualTestContext};
use olivin_core::Edit;

use crate::{
    root::Launch,
    ui_tests::{Fixture, disk, opening, repaint, start, status, text, workspace},
    workspace::{Workspace, task_tab::COMMANDS},
};

use super::*;

const PATH: &str = "Tasks/both.md";
const NOTE: &str = "---\ntags:\n  - task\ntitle: Both\n---\nBody.\n";
const REPAIRED: &str = "---\ntags:\n  - task\ntitle: Both\nstatus: open\n---\nBody.\n";

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

/// The command as the palette runs it, without going through the palette.
fn command(cx: &mut VisualTestContext, id: &str) {
    let found = COMMANDS.iter().find(|command| command.id == id).expect("a command of the tasks");
    cx.update(|window, app| window.dispatch_action((found.action)(), app));
    repaint(cx);
}

fn dialog(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<Entity<RepairDialog>> {
    let view = cx.read(|app| workspace.read(app).tasks.dialog.clone())?;
    view.downcast::<RepairDialog>().ok()
}

fn offers(cx: &TestAppContext, shown: &Entity<RepairDialog>) -> Vec<mdbase::Repair> {
    cx.read(|app| shown.read(app).preview.choices().to_vec())
}

fn chosen(offers: &[mdbase::Repair], status: &str) -> usize {
    offers
        .iter()
        .position(|offer| matches!(offer, mdbase::Repair::Status(value) if value == status))
        .unwrap_or_else(|| panic!("{status} among {offers:?}"))
}

#[gpui::test]
fn the_palette_offers_the_choices_of_the_active_note_and_escape_writes_nothing(cx: &mut TestAppContext) {
    let f = Fixture::new(&[(PATH, NOTE)]);
    let (root, cx) = start(cx, &f, Launch { open: vec![PATH.into()], ..opening(&f) });
    let ws = workspace(cx, &root);

    press(cx, "secondary-p");
    cx.simulate_input("repair current task note");
    repaint(cx);
    let first = cx.read(|app| ws.read(app).palette_for_test()?.read(app).rows_for_test().first().map(|row| row.id));
    assert_eq!(first, Some("tasks:repair-note"));
    press(cx, "enter");

    let shown = dialog(cx, &ws).expect("the dialog of the repair");
    let offers = offers(cx, &shown);
    assert!(offers.contains(&mdbase::Repair::Status("open".to_owned())), "{offers:?}");
    assert_eq!(text(cx, &ws).unwrap(), NOTE);
    assert_eq!(disk(&f, PATH), NOTE);

    press(cx, "escape");
    assert!(dialog(cx, &ws).is_none());
    assert_eq!(text(cx, &ws).unwrap(), NOTE);
    assert_eq!(disk(&f, PATH), NOTE);
}

#[gpui::test]
fn a_confirmed_status_is_written_as_one_line_before_the_closing_fence(cx: &mut TestAppContext) {
    let f = Fixture::new(&[(PATH, NOTE)]);
    let (root, cx) = start(cx, &f, Launch { open: vec![PATH.into()], ..opening(&f) });
    let ws = workspace(cx, &root);

    command(cx, "tasks:repair-note");
    let shown = dialog(cx, &ws).expect("the dialog of the repair");
    let offers = offers(cx, &shown);
    let at = chosen(&offers, "open");
    for _ in 0..at {
        press(cx, "down");
    }
    assert_eq!(cx.read(|app| shown.read(app).selected), at);
    press(cx, "enter");

    assert!(dialog(cx, &ws).is_none());
    assert_eq!(text(cx, &ws).unwrap(), REPAIRED);
}

#[gpui::test]
fn a_note_that_changed_after_the_preview_is_refused(cx: &mut TestAppContext) {
    let f = Fixture::new(&[(PATH, NOTE)]);
    let (root, cx) = start(cx, &f, Launch { open: vec![PATH.into()], ..opening(&f) });
    let ws = workspace(cx, &root);

    command(cx, "tasks:repair-note");
    assert!(dialog(cx, &ws).is_some());
    // The user types into the note while the dialog is open: the preview no longer describes the note.
    ws.update(cx, |this, cx| {
        let edit = Edit { range: 0..0, text: "x".to_owned() };
        this.apply_task_edits(Some(vec![(VaultPath::new(PATH).expect("a vault path"), NOTE.to_owned(), edit)]), cx);
    });
    repaint(cx);

    press(cx, "enter");
    assert_eq!(status(cx, &ws).unwrap(), "TaskNotes: the note changed since the check, check again");
    assert!(dialog(cx, &ws).is_some());
    assert_eq!(text(cx, &ws).unwrap(), format!("x{NOTE}"));
}

#[gpui::test]
fn a_note_that_is_not_a_task_note_is_refused(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("a.md", "Body only.\n")]);
    let (root, cx) = start(cx, &f, Launch { open: vec!["a.md".into()], ..opening(&f) });
    let ws = workspace(cx, &root);

    command(cx, "tasks:repair-note");
    assert!(dialog(cx, &ws).is_none());
    assert_eq!(status(cx, &ws).unwrap(), "TaskNotes: the note is not a task note");
    assert_eq!(text(cx, &ws).unwrap(), "Body only.\n");
}

#[gpui::test]
fn a_note_that_already_has_one_of_the_two_values_is_reported(cx: &mut TestAppContext) {
    let f = Fixture::new(&[(PATH, "---\ntags:\n  - task\ntitle: Both\nstatus: open\n---\nBody.\n")]);
    let (root, cx) = start(cx, &f, Launch { open: vec![PATH.into()], ..opening(&f) });
    let ws = workspace(cx, &root);

    command(cx, "tasks:repair-note");
    assert!(dialog(cx, &ws).is_none());
    assert_eq!(status(cx, &ws).unwrap(), "TaskNotes: the note already has a created time or a status");
}
