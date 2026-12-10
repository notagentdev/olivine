//! Headless tests of the rebuild of the vault index: the row of the settings
//! dialog, clicked in a real window on a vault in a temporary folder.

use std::fs;

use gpui::{Entity, TestAppContext, VisualTestContext};

use crate::settings_view::SettingsView;
use crate::ui_tests::{Fixture, click, disk, opening, repaint, rows, start, status, titles, workspace};
use crate::workspace::Workspace;

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

fn shown(cx: &VisualTestContext, workspace: &Entity<Workspace>) -> Option<Entity<SettingsView>> {
    cx.read(|app| workspace.read(app).settings_view_for_test().cloned())
}

fn open_settings(cx: &mut VisualTestContext, workspace: &Entity<Workspace>) -> Entity<SettingsView> {
    press(cx, "secondary-,");
    shown(cx, workspace).expect("the settings are open")
}

/// Opens the dialog and searches for the row, which stands last on its page.
fn show_the_row(cx: &mut VisualTestContext, workspace: &Entity<Workspace>) -> Entity<SettingsView> {
    let view = open_settings(cx, workspace);
    click_on(cx, "settings-field-search");
    cx.simulate_input("rebuild vault index");
    press(cx, "enter");
    view
}

fn click_on(cx: &mut VisualTestContext, key: &str) {
    click(cx, key);
    repaint(cx);
}

/// Clicks the button of the row and waits for the load it starts.
fn rebuild(cx: &mut VisualTestContext) {
    click_on(cx, "settings-rebuild-index");
    cx.run_until_parked();
    repaint(cx);
}

#[gpui::test]
fn the_button_closes_the_dialog_and_opens_the_same_vault_again(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let before = workspace(cx, &root);
    show_the_row(cx, &before);

    rebuild(cx);

    assert!(shown(cx, &before).is_none());
    let after = workspace(cx, &root);
    assert_ne!(before.entity_id(), after.entity_id());
    assert_eq!(cx.read(|app| after.read(app).vault_root().to_path_buf()), fixture.root);
}

#[gpui::test]
fn a_file_created_outside_the_app_is_there_after_the_rebuild(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    fs::write(fixture.root.join("b.md"), "two").expect("a file made outside the app");
    show_the_row(cx, &ws);

    rebuild(cx);

    assert_eq!(rows(cx, &workspace(cx, &root)), ["a.md", "b.md"]);
}

#[gpui::test]
fn unsaved_text_is_written_and_the_same_tabs_stay_open(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let launch = crate::root::Launch { open: vec!["a.md".into(), "b.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    press(cx, "secondary-a");
    cx.simulate_input("typed before the rebuild");
    repaint(cx);
    show_the_row(cx, &ws);

    rebuild(cx);

    assert!(disk(&fixture, "b.md").contains("typed before the rebuild"));
    assert_eq!(titles(cx, &workspace(cx, &root)), ["a", "b"]);
}

#[gpui::test]
fn an_unwritable_tab_keeps_the_workspace_and_says_why(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let launch = crate::root::Launch { open: vec!["a.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    press(cx, "secondary-a");
    cx.simulate_input("cannot be written");
    repaint(cx);
    let file = fixture.root.join("a.md");
    fs::remove_file(&file).expect("remove the note");
    fs::create_dir(&file).expect("a folder where the note was");
    show_the_row(cx, &ws);

    rebuild(cx);

    assert_eq!(workspace(cx, &root).entity_id(), ws.entity_id());
    assert!(status(cx, &ws).is_some_and(|message| message.starts_with("cannot save a.md:")));
}

#[gpui::test]
fn the_search_finds_the_row_of_the_rebuild(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    show_the_row(cx, &ws);

    assert!(cx.debug_bounds("settings-row-rebuild-index").is_some());
}
