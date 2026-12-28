//! Headless tests for generating the TaskNotes mdbase type from the live task settings.

use super::*;

fn preview(cx: &mut VisualTestContext, workspace: &Entity<Workspace>) {
    workspace.update_in(cx, |this, window, cx| this.preview_task_type(window, cx));
    repaint(cx);
    let shown = dialog(cx, workspace).expect("a task type preview");
    cx.read(|app| {
        let view = shown.read(app);
        assert!(matches!(view.pending, Some(Pending::Generate(_))), "{:?}", view.lines);
    });
}

#[gpui::test]
fn previewing_a_type_writes_nothing_before_confirmation(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Tasks/a.md", "---\ntags:\n  - task\n---\n")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);

    preview(cx, &workspace);

    assert!(!path("mdbase.yaml").to_fs(&fixture.root).exists());
    assert!(!path("_types/task.md").to_fs(&fixture.root).exists());
}

#[gpui::test]
fn escape_cancels_type_creation(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Tasks/a.md", "---\ntags:\n  - task\n---\n")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);

    preview(cx, &workspace);
    cx.simulate_keystrokes("escape");
    repaint(cx);
    assert!(dialog(cx, &workspace).is_none());

    assert!(!path("mdbase.yaml").to_fs(&fixture.root).exists());
    assert!(!path("_types/task.md").to_fs(&fixture.root).exists());
}

#[gpui::test]
fn confirming_creates_the_config_and_the_default_type(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Tasks/a.md", "---\ntags:\n  - task\n---\n")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);

    preview(cx, &workspace);
    crate::ui_tests::click(cx, "confirm-task-type");
    repaint(cx);

    let config = disk(&fixture, "mdbase.yaml");
    assert!(config.contains("spec_version: \"0.3.0\""), "{config}");
    let document = disk(&fixture, "_types/task.md");
    assert!(document.contains("kind: mdbase.type"), "{document}");
}

#[gpui::test]
fn confirming_uses_the_configured_types_folder_without_changing_the_config(cx: &mut TestAppContext) {
    let config = "spec_version: \"0.3.0\"\nsettings:\n  types_folder: Custom\n";
    let fixture = Fixture::new(&[("mdbase.yaml", config), ("Tasks/a.md", "---\ntags:\n  - task\n---\n")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);

    preview(cx, &workspace);
    crate::ui_tests::click(cx, "confirm-task-type");
    repaint(cx);

    assert_eq!(disk(&fixture, "mdbase.yaml"), config);
    let document = disk(&fixture, "Custom/task.md");
    assert!(document.contains("kind: mdbase.type"), "{document}");
}

#[gpui::test]
fn a_config_changed_after_the_preview_blocks_type_creation(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("mdbase.yaml", "spec_version: \"0.3.0\"\nsettings:\n  types_folder: Custom\n"),
        ("Tasks/a.md", "---\ntags:\n  - task\n---\n"),
    ]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);

    preview(cx, &workspace);
    std::fs::write(
        path("mdbase.yaml").to_fs(&fixture.root),
        "spec_version: \"0.3.0\"\nsettings:\n  types_folder: Changed\n",
    )
    .expect("change the config after the preview");
    crate::ui_tests::click(cx, "confirm-task-type");
    repaint(cx);

    assert!(!path("Custom/task.md").to_fs(&fixture.root).exists());
    assert!(!path("Changed/task.md").to_fs(&fixture.root).exists());
    assert_eq!(disk(&fixture, "mdbase.yaml"), "spec_version: \"0.3.0\"\nsettings:\n  types_folder: Changed\n");
}
