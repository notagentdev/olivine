//! Headless tests of what a menu does with a file: its path, the system, a copy,
//! another folder, and the three ways to delete it.

use std::fs;

use gpui::{TestAppContext, VisualTestContext};

use crate::root::Launch;
use crate::ui_tests::{
    Fixture, active_path, backlinks, click, disk, opening, path, repaint, right_click, row_of, rows, start, status,
    tabs, text, titles, workspace,
};
use crate::workspace::file_actions::SystemRequest;

/// The eight commands a file menu runs.
const FILE_COMMANDS: [(&str, &str); 8] = [
    ("file:copy-path", "Copy path"),
    ("file:copy-full-path", "Copy full path"),
    ("file:reveal-in-navigation", "Reveal file in navigation"),
    ("file:show-in-system", "Show in system explorer"),
    ("file:open-default-app", "Open in default app"),
    ("file:delete", "Delete current file"),
    ("file:duplicate", "Make a copy of the current file"),
    ("file:move", "Move current file to another folder"),
];

fn run(cx: &mut VisualTestContext, id: &str) {
    cx.update(|window, app| {
        let command = crate::commands::find(id).expect("a command");
        window.dispatch_action((command.action)(), app);
    });
    repaint(cx);
}

fn clipboard(cx: &TestAppContext) -> Option<String> {
    cx.update(|app| app.read_from_clipboard().and_then(|item| item.text()))
}

/// A launch that opens one file.
fn opened(fixture: &Fixture, open: &str) -> Launch {
    Launch { open: vec![open.to_owned()], ..opening(fixture) }
}

#[gpui::test]
fn a_file_command_without_a_file_says_so(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, Launch { graph: true, ..opening(&fixture) });
    let workspace = workspace(cx, &root);
    repaint(cx);

    for (id, title) in FILE_COMMANDS {
        run(cx, id);
        assert_eq!(status(cx, &workspace).as_deref(), Some("No file is open"), "{title}");
        assert_eq!(titles(cx, &workspace), ["Graph"], "{title}");
    }
}

#[gpui::test]
fn the_paths_of_a_file_are_copied_from_the_vault_or_from_the_root(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("docs/Plan.md", "plan")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture, "docs/Plan.md"));
    let workspace = workspace(cx, &root);
    repaint(cx);

    run(cx, "file:copy-path");
    assert_eq!(clipboard(cx).as_deref(), Some("docs/Plan.md"));
    assert_eq!(status(cx, &workspace).as_deref(), Some("Copied docs/Plan.md"));

    run(cx, "file:copy-full-path");
    let full = olivin_core::plain_path(&fixture.root.join("docs").join("Plan.md")).display().to_string();
    assert_eq!(clipboard(cx).as_deref(), Some(full.as_str()));
    assert_eq!(status(cx, &workspace).as_deref(), Some(format!("Copied {full}").as_str()));
}

#[gpui::test]
fn showing_a_file_in_the_tree_or_the_system_uses_the_file_of_the_tab(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("docs/Plan.md", "plan")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture, "docs/Plan.md"));
    let workspace = workspace(cx, &root);
    repaint(cx);

    // Folded away while the file stays open: the command opens it again.
    click(cx, "row-0");
    repaint(cx);
    assert_eq!(rows(cx, &workspace), ["docs"]);

    run(cx, "file:reveal-in-navigation");
    assert_eq!(rows(cx, &workspace), ["docs", "docs/Plan.md"]);

    // The window of a test has no file manager and no programs to open with: the
    // commands have to get through without one.
    run(cx, "file:show-in-system");
    run(cx, "file:open-default-app");
    let file = crate::ui_tests::path("docs/Plan.md");
    let requests = cx.read(|app| workspace.read(app).system_requests_for_test());
    assert_eq!(requests, [SystemRequest::Reveal(file.clone()), SystemRequest::Open(file)]);
    assert_eq!(status(cx, &workspace), None);
}

#[gpui::test]
fn a_file_is_copied_beside_itself_under_the_first_free_number(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Plan.md", "plan"), ("other.md", "other")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture, "Plan.md"));
    let workspace = workspace(cx, &root);
    repaint(cx);

    run(cx, "file:duplicate");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("Plan 1.md"));
    assert_eq!(text(cx, &workspace).as_deref(), Some("plan"));
    assert_eq!(disk(&fixture, "Plan 1.md"), "plan");
    assert_eq!(titles(cx, &workspace), ["Plan", "Plan 1"]);
    assert_eq!(disk(&fixture, "Plan.md"), "plan");

    click(cx, "tab-0-label");
    run(cx, "file:duplicate");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("Plan 2.md"));
    assert_eq!(disk(&fixture, "Plan 2.md"), "plan");
    assert_eq!(titles(cx, &workspace), ["Plan", "Plan 1", "Plan 2"]);
}

#[gpui::test]
fn duplicating_a_dirty_note_saves_it_before_copying(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Plan.md", "plan")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture, "Plan.md"));
    let workspace = workspace(cx, &root);
    repaint(cx);

    cx.simulate_input("new ");
    repaint(cx);
    assert_eq!(disk(&fixture, "Plan.md"), "plan");
    run(cx, "file:duplicate");
    assert_eq!(disk(&fixture, "Plan.md"), "new plan");
    assert_eq!(disk(&fixture, "Plan 1.md"), "new plan");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("Plan 1.md"));
}

#[gpui::test]
fn a_whiteboard_is_copied_too(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", r#"{"nodes":[],"edges":[]}"#)]);
    let (root, cx) = start(cx, &fixture, opened(&fixture, "board.canvas"));
    let workspace = workspace(cx, &root);
    repaint(cx);

    run(cx, "file:duplicate");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("board 1.canvas"));
    assert_eq!(disk(&fixture, "board 1.canvas"), r#"{"nodes":[],"edges":[]}"#);
    assert_eq!(titles(cx, &workspace), ["board.canvas", "board 1.canvas"]);
}

#[gpui::test]
fn move_lists_every_folder_and_moves_where_the_field_is_narrowed_to(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Plan.md", "plan"), ("note.md", "[[Plan]]"), ("docs/Other.md", "other")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture, "Plan.md"));
    let workspace = workspace(cx, &root);
    repaint(cx);

    run(cx, "file:move");
    let folders = cx.read(|app| workspace.read(app).move_file_rows_for_test(app)).expect("the list of folders");
    assert_eq!(folders.first().map(String::as_str), Some("/"));
    assert!(folders.iter().any(|folder| folder == "docs"), "{folders:?}");
    assert!(cx.read(|app| workspace.read(app).move_file_open_for_test()));

    cx.simulate_input("doc");
    repaint(cx);
    let folders = cx.read(|app| workspace.read(app).move_file_rows_for_test(app)).expect("the list of folders");
    assert_eq!(folders, ["docs"]);

    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert!(!cx.read(|app| workspace.read(app).move_file_open_for_test()));
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("docs/Plan.md"));
    assert_eq!(disk(&fixture, "docs/Plan.md"), "plan");
    assert!(!fixture.root.join("Plan.md").exists());
    assert_eq!(disk(&fixture, "note.md"), "[[Plan]]");
    assert_eq!(backlinks(cx, &workspace), ["note"]);
}

#[gpui::test]
fn escape_closes_the_list_of_folders_and_moves_nothing(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Plan.md", "plan"), ("docs/Other.md", "other")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture, "Plan.md"));
    let workspace = workspace(cx, &root);
    repaint(cx);

    run(cx, "file:move");
    cx.simulate_keystrokes("escape");
    repaint(cx);
    assert!(!cx.read(|app| workspace.read(app).move_file_open_for_test()));
    assert_eq!(disk(&fixture, "Plan.md"), "plan");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("Plan.md"));
}

#[gpui::test]
fn a_folder_cannot_move_into_itself_or_into_a_folder_inside_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("docs/a.md", "one"), ("docs/inner/b.md", "two"), ("other/c.md", "three")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    right_click(cx, &row_of(cx, &workspace, "docs"));
    click(cx, "menu-item-3");

    let folders = cx.read(|app| workspace.read(app).move_file_rows_for_test(app)).expect("the list of folders");
    assert_eq!(folders.first().map(String::as_str), Some("/"));
    assert!(folders.iter().any(|folder| folder == "other"), "{folders:?}");
    assert!(!folders.iter().any(|folder| folder == "docs" || folder == "docs/inner"), "{folders:?}");

    cx.simulate_input("oth");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(disk(&fixture, "other/docs/a.md"), "one");
    assert_eq!(disk(&fixture, "other/docs/inner/b.md"), "two");
}

#[gpui::test]
fn deleting_a_file_asks_first_when_the_setting_says_for_good(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Plan.md", "plan"), ("other.md", "other")]);
    let file = fixture.dir.path().join("settings.json");
    fs::write(&file, r#"{"deleted_files": "permanent"}"#).expect("a settings file");
    let (root, cx) = start(cx, &fixture, opened(&fixture, "Plan.md"));
    let workspace = workspace(cx, &root);
    workspace.update(cx, |workspace, cx| workspace.set_settings_file(file, cx));
    repaint(cx);

    right_click(cx, &row_of(cx, &workspace, "Plan.md"));
    click(cx, "menu-item-10");
    repaint(cx);
    let question = cx.read(|app| workspace.read(app).delete_file_question_for_test(app)).expect("the question");
    assert_eq!(question, ("Delete Plan.md for good?".to_owned(), 0));

    // "Cancel" is the row it starts on, and it keeps the file.
    click(cx, "delete-file-row-0");
    repaint(cx);
    assert!(cx.read(|app| workspace.read(app).delete_file_question_for_test(app)).is_none());
    assert_eq!(disk(&fixture, "Plan.md"), "plan");

    right_click(cx, &row_of(cx, &workspace, "Plan.md"));
    click(cx, "menu-item-10");
    repaint(cx);
    click(cx, "delete-file-row-1");
    repaint(cx);
    assert!(!fixture.root.join("Plan.md").exists());
    assert!(!fixture.root.join(".trash/Plan.md").exists());
    assert_eq!(titles(cx, &workspace), Vec::<String>::new());
    assert_eq!(status(cx, &workspace).as_deref(), Some("Deleted Plan.md"));
    assert_eq!(disk(&fixture, "other.md"), "other");
}

#[gpui::test]
fn a_confirming_delete_asks_before_it_trashes_the_file(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Plan.md", "plan"), ("other.md", "other")]);
    let file = fixture.dir.path().join("settings.json");
    fs::write(&file, r#"{"confirm_delete": true}"#).expect("a settings file");
    let (root, cx) = start(cx, &fixture, opened(&fixture, "Plan.md"));
    let workspace = workspace(cx, &root);
    workspace.update(cx, |workspace, cx| workspace.set_settings_file(file, cx));
    repaint(cx);

    run(cx, "file:delete");
    let question = cx.read(|app| workspace.read(app).delete_file_question_for_test(app)).expect("the question");
    assert_eq!(question, ("Move Plan.md to the trash?".to_owned(), 0));
    let rows = cx.read(|app| workspace.read(app).delete_file_rows_for_test(app));
    assert_eq!(rows, Some(["Cancel", "Move to trash"].as_slice()));
    assert_eq!(disk(&fixture, "Plan.md"), "plan");
    assert_eq!(titles(cx, &workspace), ["Plan"]);

    // "Cancel" is the row it starts on, and it keeps the file.
    click(cx, "delete-file-row-0");
    repaint(cx);
    assert!(cx.read(|app| workspace.read(app).delete_file_question_for_test(app)).is_none());
    assert_eq!(disk(&fixture, "Plan.md"), "plan");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("Plan.md"));

    // "Move to trash" moves it to the trash of the vault, not away for good.
    run(cx, "file:delete");
    click(cx, "delete-file-row-1");
    repaint(cx);
    assert!(!fixture.root.join("Plan.md").exists());
    assert_eq!(disk(&fixture, ".trash/Plan.md"), "plan");
    assert_eq!(titles(cx, &workspace), Vec::<String>::new());
    assert_eq!(status(cx, &workspace).as_deref(), Some("Moved Plan.md to the trash"));
    assert_eq!(disk(&fixture, "other.md"), "other");
}

#[gpui::test]
fn a_confirming_delete_for_good_asks_and_deletes_as_before(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Plan.md", "plan")]);
    let file = fixture.dir.path().join("settings.json");
    fs::write(&file, r#"{"deleted_files": "permanent", "confirm_delete": true}"#).expect("a settings file");
    let (root, cx) = start(cx, &fixture, opened(&fixture, "Plan.md"));
    let workspace = workspace(cx, &root);
    workspace.update(cx, |workspace, cx| workspace.set_settings_file(file, cx));
    repaint(cx);

    run(cx, "file:delete");
    let question = cx.read(|app| workspace.read(app).delete_file_question_for_test(app)).expect("the question");
    assert_eq!(question, ("Delete Plan.md for good?".to_owned(), 0));
    let rows = cx.read(|app| workspace.read(app).delete_file_rows_for_test(app));
    assert_eq!(rows, Some(["Cancel", "Delete"].as_slice()));
    assert_eq!(disk(&fixture, "Plan.md"), "plan");

    click(cx, "delete-file-row-1");
    repaint(cx);
    assert!(!fixture.root.join("Plan.md").exists());
    assert!(!fixture.root.join(".trash/Plan.md").exists());
    assert_eq!(status(cx, &workspace).as_deref(), Some("Deleted Plan.md"));
}

#[gpui::test]
fn delete_confirmation_wraps_and_accepts_only_the_marked_row(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Plan.md", "keep")]);
    let file = fixture.dir.path().join("settings.json");
    fs::write(&file, r#"{"deleted_files":"permanent"}"#).unwrap();
    let (root, cx) = start(cx, &fixture, opened(&fixture, "Plan.md"));
    let ws = workspace(cx, &root);
    ws.update(cx, |ws, cx| ws.set_settings_file(file, cx));
    run(cx, "file:delete");
    cx.simulate_keystrokes("down down enter");
    repaint(cx);
    assert_eq!(disk(&fixture, "Plan.md"), "keep");
    assert!(cx.read(|app| ws.read(app).delete_file_question_for_test(app)).is_none());
    run(cx, "file:delete");
    cx.simulate_keystrokes("up enter");
    repaint(cx);
    assert!(!fixture.root.join("Plan.md").exists());
}

#[gpui::test]
fn deleting_a_dirty_note_stops_when_its_save_fails(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Plan.md", "plan")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture, "Plan.md"));
    let workspace = workspace(cx, &root);
    repaint(cx);

    cx.simulate_input("new ");
    repaint(cx);
    fs::write(fixture.root.join("Plan.md"), "outside").unwrap();
    run(cx, "file:delete");
    assert_eq!(disk(&fixture, "Plan.md"), "outside");
    assert!(!fixture.root.join(".trash/Plan.md").exists());
    assert_eq!(text(cx, &workspace).as_deref(), Some("new plan"));
    assert_eq!(tabs(cx, &workspace), [("Plan".to_owned(), true)]);
}

#[gpui::test]
fn the_delete_command_clears_the_tab_and_trashes_the_file(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Plan.md", "plan")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture, "Plan.md"));
    let workspace = workspace(cx, &root);
    repaint(cx);

    run(cx, "file:delete");
    assert!(cx.read(|app| workspace.read(app).delete_file_question_for_test(app)).is_none());
    assert!(tabs(cx, &workspace).is_empty());
    assert_eq!(status(cx, &workspace).as_deref(), Some("Moved Plan.md to the trash"));
    assert_eq!(disk(&fixture, ".trash/Plan.md"), "plan");
}

#[gpui::test]
fn a_file_that_is_no_text_is_copied_byte_for_byte(cx: &mut TestAppContext) {
    let bytes: Vec<u8> =
        [0x89, b'P', b'N', b'G', 0xff, 0xfe].into_iter().chain((0..3_000_000_u32).map(|i| (i % 251) as u8)).collect();
    let fixture = Fixture::new(&[]);
    fs::write(fixture.root.join("p.png"), &bytes).unwrap();
    fs::write(fixture.root.join("p 1.png"), b"taken").unwrap();
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    ws.update_in(cx, |w, window, cx| w.duplicate_file(&path("p.png"), window, cx));
    assert_eq!(fs::read(fixture.root.join("p 2.png")).unwrap(), bytes);
    assert_eq!(fs::read(fixture.root.join("p 1.png")).unwrap(), b"taken");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("p 2.png"));
}

#[gpui::test]
fn tree_folder_copy_preserves_nested_files_empty_folders_and_existing_destinations(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Data.v1/inner/a.md", "body"), ("Data.v1 1/keep.md", "unchanged")]);
    let folder = fixture.root.join("Data.v1");
    fs::create_dir(folder.join("empty")).unwrap();
    fs::write(folder.join("bytes.bin"), [0, 255, 7]).unwrap();
    let (root, cx) = start(cx, &fixture, opened(&fixture, "Data.v1/inner/a.md"));
    let workspace = workspace(cx, &root);
    repaint(cx);
    cx.simulate_input("updated ");
    repaint(cx);
    right_click(cx, &row_of(cx, &workspace, "Data.v1"));
    let menu = cx.read(|app| workspace.read(app).sidebar_for_test().read(app).menu_for_test());
    let index = menu.iter().position(|label| *label == "Make a copy").unwrap();
    click(cx, &format!("menu-item-{index}"));
    repaint(cx);
    let copy = fixture.root.join("Data.v1 2");
    assert_eq!(disk(&fixture, "Data.v1 2/inner/a.md"), "updated body");
    assert_eq!(disk(&fixture, "Data.v1 1/keep.md"), "unchanged");
    assert_eq!(fs::read(copy.join("bytes.bin")).unwrap(), [0, 255, 7]);
    assert!(copy.join("empty").is_dir());
    assert!(rows(cx, &workspace).iter().any(|name| name == "Data.v1 2"));
}

#[gpui::test]
fn tree_paths_as_urls_round_trip_special_characters_for_a_file_and_folder(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a # b/ü %.md", "body")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture, "a # b/ü %.md"));
    let workspace = workspace(cx, &root);
    repaint(cx);
    for name in ["a # b/ü %.md", "a # b"] {
        right_click(cx, &row_of(cx, &workspace, name));
        let menu = cx.read(|app| workspace.read(app).sidebar_for_test().read(app).menu_for_test());
        let index = menu.iter().position(|label| *label == "Copy path as URL").unwrap();
        click(cx, &format!("menu-item-{index}"));
        let url = reqwest::Url::parse(&clipboard(cx).unwrap()).unwrap();
        assert_eq!(url.scheme(), "file");
        assert_eq!(url.fragment(), None);
        assert_eq!(
            fs::canonicalize(url.to_file_path().unwrap()).unwrap(),
            fs::canonicalize(path(name).to_fs(&fixture.root)).unwrap()
        );
    }
}
