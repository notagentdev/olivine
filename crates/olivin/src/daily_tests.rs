use super::*;

#[gpui::test]
fn today_command_creates_and_reopens_a_note(cx: &mut gpui::TestAppContext) {
    use crate::ui_tests::{Fixture, active_path, opening, repaint, start, text, workspace};
    let moment = Moment { date: Date { year: 2024, month: 1, day: 3 }, hour: 12, minute: 0, second: 0 };
    TEST_MOMENT.set(Some(moment));
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);
    cx.simulate_keystrokes("secondary-p");
    repaint(cx);
    cx.simulate_input("Open today's daily note");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("2024-01-03.md"));
    assert_eq!(text(cx, &workspace).as_deref(), Some(""));
    assert!(fixture.root.join("2024-01-03.md").is_file());
    TEST_MOMENT.set(None);
}

#[test]
fn navigation_picks_nearest_day() {
    let daily = olivin_vault::DailyNotes::default();
    let paths: Vec<_> =
        ["2024-01-01.md", "2024-01-03.md", "2024-01-05.md"].iter().map(|name| VaultPath::new(name).unwrap()).collect();
    let day = Date { year: 2024, month: 1, day: 3 };
    assert_eq!(nearest(&daily, paths.iter(), day, false), paths.first().cloned());
    assert_eq!(nearest(&daily, paths.iter(), day, true), paths.last().cloned());
}

#[gpui::test]
fn template_is_filtered_inserted_and_undone(cx: &mut gpui::TestAppContext) {
    use crate::root::Launch;
    use crate::ui_tests::{Fixture, opening, repaint, start, text, workspace};
    let fixture =
        Fixture::new(&[("note.md", ""), ("Templates/other.md", "Other"), ("Templates/meeting.md", "Hello {{title}}")]);
    let vault = olivin_vault::Vault::open(&fixture.root).unwrap();
    let mut config = olivin_vault::VaultConfig::default();
    config.templates.folder = Some(VaultPath::new("Templates").unwrap());
    config.save(&vault).unwrap();
    let launch = Launch { open: vec!["note.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    cx.simulate_keystrokes("secondary-p");
    repaint(cx);
    cx.simulate_input("Insert template");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
    cx.simulate_input("meeting");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(text(cx, &workspace).as_deref(), Some("Hello note"));
    cx.simulate_keystrokes("secondary-z");
    repaint(cx);
    assert_eq!(text(cx, &workspace).as_deref(), Some(""));
}

use crate::root::Launch;
use crate::ui_tests::{Fixture, active_path, opening, repaint, start, status, text, workspace};
use gpui::{TestAppContext, VisualTestContext};

fn fixed_time() {
    TEST_MOMENT.set(Some(Moment { date: Date { year: 2024, month: 1, day: 3 }, hour: 12, minute: 34, second: 56 }));
}

fn configure(fixture: &Fixture, configure: impl FnOnce(&mut olivin_vault::VaultConfig)) {
    let vault = olivin_vault::Vault::open(&fixture.root).unwrap();
    let mut config = olivin_vault::VaultConfig::default();
    configure(&mut config);
    config.save(&vault).unwrap();
}

fn command(cx: &mut VisualTestContext, name: &str) {
    cx.simulate_keystrokes("secondary-p");
    repaint(cx);
    cx.simulate_input(name);
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
}

#[gpui::test]
fn today_nested_path_and_template(cx: &mut TestAppContext) {
    fixed_time();
    let fixture = Fixture::new(&[("template.md", "{{title}} {{date}}")]);
    configure(&fixture, |config| {
        config.daily.folder = VaultPath::new("Journal");
        config.daily.format = "YYYY/MM-DD".into();
        config.daily.template = VaultPath::new("template.md");
    });
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    command(cx, "Open today's daily note");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("Journal/2024/01-03.md"));
    assert_eq!(text(cx, &workspace).as_deref(), Some("01-03 2024-01-03"));
    command(cx, "Open today's daily note");
    assert_eq!(std::fs::read_to_string(fixture.root.join("Journal/2024/01-03.md")).unwrap(), "01-03 2024-01-03");
    assert_eq!(std::fs::read_dir(fixture.root.join("Journal/2024")).unwrap().count(), 1);
    TEST_MOMENT.set(None);
}

#[gpui::test]
fn a_new_daily_note_is_told_to_the_agent_conversations(cx: &mut TestAppContext) {
    use olivin_agents::AgentKind;
    fixed_time();
    let fixture = Fixture::new(&[("note.md", "")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    workspace.update_in(cx, |ws, window, cx| ws.new_agent_of_for_test(AgentKind::ClaudeCode, window, cx));
    command(cx, "Open today's daily note");
    let told = workspace.read_with(cx, |ws, _| ws.told_files_for_test());
    assert_eq!(told, [fixture.root.join("2024-01-03.md")], "the new note, told once for the open conversation");
    TEST_MOMENT.set(None);
}

#[gpui::test]
fn today_existing_is_not_changed(cx: &mut TestAppContext) {
    fixed_time();
    let fixture = Fixture::new(&[("2024-01-03.md", "existing")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    command(cx, "Open today's daily note");
    assert_eq!(text(cx, &workspace).as_deref(), Some("existing"));
    assert_eq!(std::fs::read_to_string(fixture.root.join("2024-01-03.md")).unwrap(), "existing");
    TEST_MOMENT.set(None);
}

#[gpui::test]
fn missing_daily_template_reports_and_makes_empty_note(cx: &mut TestAppContext) {
    fixed_time();
    let fixture = Fixture::new(&[]);
    configure(&fixture, |config| config.daily.template = VaultPath::new("missing.md"));
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    command(cx, "Open today's daily note");
    assert_eq!(text(cx, &workspace).as_deref(), Some(""));
    assert!(status(cx, &workspace).unwrap().contains("missing.md"));
    TEST_MOMENT.set(None);
}

#[gpui::test]
fn daily_navigation_between_existing_notes(cx: &mut TestAppContext) {
    fixed_time();
    let fixture =
        Fixture::new(&[("2024-01-01.md", ""), ("2024-01-03.md", ""), ("2024-01-05.md", ""), ("other.md", "")]);
    let launch = Launch { open: vec!["2024-01-03.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    command(cx, "Open previous daily note");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("2024-01-01.md"));
    command(cx, "Open previous daily note");
    assert!(status(cx, &workspace).unwrap().contains("No previous"));
    command(cx, "Open next daily note");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("2024-01-03.md"));
    command(cx, "Open next daily note");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("2024-01-05.md"));
    cx.simulate_keystrokes("secondary-o");
    repaint(cx);
    cx.simulate_input("other");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
    command(cx, "Open previous daily note");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("2024-01-01.md"));
    TEST_MOMENT.set(None);
}

#[gpui::test]
fn daily_opens_at_start_when_enabled(cx: &mut TestAppContext) {
    fixed_time();
    let fixture = Fixture::new(&[]);
    configure(&fixture, |config| config.daily.open_at_start = true);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("2024-01-03.md"));
    TEST_MOMENT.set(None);
}

#[gpui::test]
fn daily_does_not_open_at_start_by_default(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    assert_eq!(active_path(cx, &workspace), None);
}

#[gpui::test]
fn template_requires_folder(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "")]);
    let launch = Launch { open: vec!["note.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    command(cx, "Insert template");
    assert!(status(cx, &workspace).unwrap().contains("templates folder"));
    cx.read(|app| assert!(workspace.read(app).switcher.is_none()));
}

#[gpui::test]
fn date_and_time_use_configured_formats(cx: &mut TestAppContext) {
    fixed_time();
    let fixture = Fixture::new(&[("note.md", "")]);
    configure(&fixture, |config| {
        config.templates.date_format = "DD/MM/YYYY".into();
        config.templates.time_format = "HH:mm:ss".into();
    });
    let launch = Launch { open: vec!["note.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    command(cx, "Insert current date");
    command(cx, "Insert current time");
    assert_eq!(text(cx, &workspace).as_deref(), Some("03/01/202412:34:56"));
    TEST_MOMENT.set(None);
}

fn new_note_case(cx: &mut TestAppContext, place: olivin_vault::NewNotePlace, expected: &str) {
    let fixture = Fixture::new(&[("notes/note.md", "")]);
    configure(&fixture, |config| config.new_notes = place);
    let launch = Launch { open: vec!["notes/note.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    cx.simulate_keystrokes("secondary-n");
    repaint(cx);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some(expected));
    assert!(fixture.root.join(expected).is_file());
}

#[gpui::test]
fn new_note_in_vault(cx: &mut TestAppContext) {
    new_note_case(cx, olivin_vault::NewNotePlace::VaultRoot, "Untitled.md");
}
#[gpui::test]
fn new_note_beside_active(cx: &mut TestAppContext) {
    new_note_case(cx, olivin_vault::NewNotePlace::SameFolder, "notes/Untitled.md");
}
#[gpui::test]
fn new_note_in_configured_folder(cx: &mut TestAppContext) {
    new_note_case(
        cx,
        olivin_vault::NewNotePlace::Folder(VaultPath::new("Inbox/New").unwrap()),
        "Inbox/New/Untitled.md",
    );
}

fn missing_link_case(cx: &mut TestAppContext, target: &str, expected: &str) {
    let fixture = Fixture::new(&[("notes/note.md", "")]);
    configure(&fixture, |config| {
        config.new_notes = olivin_vault::NewNotePlace::Folder(VaultPath::new("Inbox").unwrap())
    });
    let launch = Launch { open: vec!["notes/note.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    let editor = cx.read(|app| {
        let workspace = workspace.read(app);
        let TabKind::Note(editor) = &workspace.tabs.get(workspace.active.unwrap()).unwrap().kind else {
            panic!("note")
        };
        editor.clone()
    });
    let link = olivin_core::Link {
        kind: olivin_core::LinkKind::Wiki,
        target: target.into(),
        heading: None,
        alias: None,
        embed: false,
        range: 0..0,
    };
    cx.update(|_, app| editor.update(app, |_, cx| cx.emit(olivin_editor::EditorEvent::OpenLink(link))));
    repaint(cx);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some(expected));
    assert!(fixture.root.join(expected).is_file());
}

#[gpui::test]
fn missing_link_uses_configured_folder(cx: &mut TestAppContext) {
    missing_link_case(cx, "Name", "Inbox/Name.md");
}
#[gpui::test]
fn missing_link_with_path_keeps_its_folder(cx: &mut TestAppContext) {
    missing_link_case(cx, "sub/Name", "sub/Name.md");
}

#[gpui::test]
fn template_folder_without_notes_reports_an_empty_list(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "keep"), ("Templates/image.png", "")]);
    configure(&fixture, |config| config.templates.folder = VaultPath::new("Templates"));
    let launch = Launch { open: vec!["note.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    command(cx, "Insert template");
    assert_eq!(status(cx, &ws).as_deref(), Some("No templates found in the templates folder"));
    assert_eq!(text(cx, &ws).as_deref(), Some("keep"));
}

#[gpui::test]
fn template_list_does_not_create_notes(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", ""), ("Templates/example.md", "example")]);
    configure(&fixture, |config| config.templates.folder = VaultPath::new("Templates"));
    let launch = Launch { open: vec!["note.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    command(cx, "Insert template");
    cx.simulate_input("missing");
    repaint(cx);
    cx.simulate_keystrokes("shift-enter");
    repaint(cx);
    assert!(!fixture.root.join("missing.md").exists());
    cx.simulate_keystrokes("escape");
    repaint(cx);
    command(cx, "Insert template");
    std::fs::remove_file(fixture.root.join("Templates").join("example.md")).unwrap();
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert!(status(cx, &workspace).unwrap().contains("example.md"));
    assert_eq!(text(cx, &workspace).as_deref(), Some(""));
}

#[gpui::test]
fn template_result_does_not_replace_another_modal(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", ""), ("Templates/example.md", "example")]);
    configure(&fixture, |config| config.templates.folder = VaultPath::new("Templates"));
    let launch = Launch { open: vec!["note.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    cx.update(|window, app| {
        workspace.update(app, |workspace, cx| {
            workspace.insert_template(window, cx);
            workspace.toggle_palette(window, cx);
        })
    });
    repaint(cx);
    cx.read(|app| {
        let workspace = workspace.read(app);
        assert!(workspace.palette.is_some());
        assert!(workspace.switcher.is_none());
    });
}

#[test]
fn create_new_refuses_a_path_that_a_file_has_and_keeps_its_text() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.md"), "mine").unwrap();
    let (mut session, _) = crate::Session::load(dir.path().to_path_buf()).unwrap();
    let a = VaultPath::new("a.md").unwrap();
    assert!(matches!(
        session.create_new(&a, "other"),
        Err(SessionError::Vault(olivin_vault::VaultError::AlreadyExists(_)))
    ));
    assert_eq!(std::fs::read_to_string(dir.path().join("a.md")).unwrap(), "mine");
    let b = VaultPath::new("Journal/b.md").unwrap();
    let change = session.create_new(&b, "[[a]]").unwrap();
    assert!(change.entries && change.graph);
    assert_eq!(std::fs::read_to_string(dir.path().join("Journal/b.md")).unwrap(), "[[a]]");
    assert!(session.entries().iter().any(|entry| entry.path == b));
}

#[gpui::test]
fn the_list_of_templates_does_not_open_over_the_settings_or_file_recovery(cx: &mut TestAppContext) {
    for other in ["app:open-settings", "app:file-recovery"] {
        let fixture = Fixture::new(&[("note.md", ""), ("Templates/meeting.md", "Hello")]);
        configure(&fixture, |config| config.templates.folder = VaultPath::new("Templates"));
        let launch = Launch { open: vec!["note.md".into()], ..opening(&fixture) };
        let (root, cx) = start(cx, &fixture, launch);
        let workspace = workspace(cx, &root);
        repaint(cx);
        // Both are queued before the list of templates, listed in the background, can arrive.
        cx.update(|window, app| {
            for id in ["editor:insert-template", other] {
                let command = crate::commands::find(id).unwrap();
                window.dispatch_action((command.action)(), app);
            }
        });
        repaint(cx);
        assert!(cx.read(|app| workspace.read(app).switcher_for_test().is_none()), "{other}");
        let modal = if other == "app:open-settings" {
            cx.read(|app| workspace.read(app).settings_view_for_test().is_some())
        } else {
            cx.read(|app| workspace.read(app).recovery_for_test().is_some())
        };
        assert!(modal, "{other}");
    }
}
