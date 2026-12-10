//! Headless tests of the settings modal: a real window on a vault in a temporary
//! folder, with a temporary settings file, clicked and typed into like a user does.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px};
use olivin_editor::{EditorOptions, Mode};
use olivin_ui::{ThemeCatalog, ThemeMode, theme, theme_catalog};
use olivin_vault::{AttachmentPlace, NewNotePlace, format, now};
use serde_json::{Value, json};

use crate::keys;
use crate::root::Launch;
use crate::settings_view::{FieldId, Section, SettingsView};
use crate::ui_tests::{
    Fixture, bounds, click, editor_modes, opening, repaint, start, text, theme_mode, titles, workspace,
};
use crate::workspace::Workspace;

struct Setup {
    fixture: Fixture,
    /// The settings file of the app, in the temporary folder.
    file: PathBuf,
    workspace: Entity<Workspace>,
}

/// A window on a vault with these files and notes open, whose settings are kept in a temporary file.
fn setup<'a>(cx: &'a mut TestAppContext, files: &[(&str, &str)], open: &[&str]) -> (Setup, &'a mut VisualTestContext) {
    let fixture = Fixture::new(files);
    let launch = Launch { open: open.iter().map(|path| path.to_string()).collect(), ..opening(&fixture) };
    let file = fixture.dir.path().join("settings.json");
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    workspace.update(cx, |workspace, cx| workspace.set_settings_file(file.clone(), cx));
    repaint(cx);
    (Setup { fixture, file, workspace }, cx)
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

fn shown(cx: &VisualTestContext, setup: &Setup) -> Option<Entity<SettingsView>> {
    cx.read(|app| setup.workspace.read(app).settings_view_for_test().cloned())
}

fn open_settings(cx: &mut VisualTestContext, setup: &Setup) -> Entity<SettingsView> {
    press(cx, "secondary-,");
    shown(cx, setup).expect("the settings are open")
}

fn section(cx: &mut VisualTestContext, name: &str) {
    click(cx, &format!("settings-section-{name}"));
    repaint(cx);
}

fn click_on(cx: &mut VisualTestContext, key: &str) {
    click(cx, key);
    repaint(cx);
}

/// Types `text` into the field, replacing what it had, and presses enter.
fn type_in(cx: &mut VisualTestContext, field: &str, text: &str) {
    click_on(cx, &format!("settings-field-{field}"));
    press(cx, "secondary-a");
    if text.is_empty() {
        press(cx, "backspace");
    } else {
        cx.simulate_input(text);
    }
    press(cx, "enter");
}

fn saved(setup: &Setup) -> Value {
    serde_json::from_slice(&fs::read(&setup.file).expect("the settings file")).expect("settings json")
}

fn config_file(setup: &Setup) -> Value {
    let file = setup.fixture.root.join(".olivin").join("config.json");
    serde_json::from_slice(&fs::read(file).expect("the vault config")).expect("config json")
}

fn config(cx: &VisualTestContext, setup: &Setup) -> olivin_vault::VaultConfig {
    cx.read(|app| setup.workspace.read(app).session_for_test().config().clone())
}

fn marked(cx: &VisualTestContext, view: &Entity<SettingsView>, field: FieldId) -> bool {
    cx.read(|app| view.read(app).error_for_test(field))
}

fn rows(cx: &VisualTestContext, view: &Entity<SettingsView>) -> Vec<(&'static str, Option<String>, bool)> {
    cx.read(|app| view.read(app).hot_rows_for_test(app).into_iter().map(|row| (row.id, row.key, row.clash)).collect())
}

fn row(cx: &VisualTestContext, view: &Entity<SettingsView>, id: &str) -> (Option<String>, bool) {
    let (_, key, clash) = rows(cx, view).into_iter().find(|row| row.0 == id).expect("the command has a row");
    (key, clash)
}

#[gpui::test]
fn the_modal_opens_and_closes_and_the_workspace_keys_sleep(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", "one")], &["a.md"]);
    assert!(shown(cx, &setup).is_none());

    open_settings(cx, &setup);
    press(cx, "secondary-n");
    assert_eq!(titles(cx, &setup.workspace), ["a"]);
    press(cx, "escape");
    assert!(shown(cx, &setup).is_none());
    cx.simulate_input("z");
    repaint(cx);
    assert!(text(cx, &setup.workspace).expect("a note").contains('z'));

    open_settings(cx, &setup);
    press(cx, "secondary-,");
    assert!(shown(cx, &setup).is_none());

    open_settings(cx, &setup);
    cx.simulate_click(point(px(4.), px(4.)), Modifiers::none());
    repaint(cx);
    assert!(shown(cx, &setup).is_none());

    open_settings(cx, &setup);
    click_on(cx, "settings-close");
    assert!(shown(cx, &setup).is_none());
    press(cx, "secondary-n");
    assert_eq!(titles(cx, &setup.workspace), ["a", "Untitled"]);
}

#[gpui::test]
fn every_section_is_reached_by_its_row(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    let view = open_settings(cx, &setup);
    let all = [
        ("editor", Section::Editor),
        ("files", Section::Files),
        ("appearance", Section::Appearance),
        ("hotkeys", Section::Hotkeys),
        ("daily", Section::Daily),
        ("templates", Section::Templates),
        ("unique", Section::Unique),
        ("recovery", Section::Recovery),
    ];
    for (name, expected) in all {
        section(cx, name);
        assert_eq!(cx.read(|app| view.read(app).section_for_test()), expected);
    }
}

#[gpui::test]
fn the_editor_mode_and_the_mentions_switch_are_written(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", "one"), ("b.md", "two")], &["a.md", "b.md"]);
    open_settings(cx, &setup);
    click_on(cx, "settings-mode-source");
    assert_eq!(editor_modes(cx, &setup.workspace), [Mode::Source, Mode::Source]);
    assert_eq!(saved(&setup)["editor_mode"], "source");
    click_on(cx, "settings-mode-live");
    assert_eq!(editor_modes(cx, &setup.workspace), [Mode::LivePreview, Mode::LivePreview]);
    assert_eq!(saved(&setup)["editor_mode"], "live");

    click_on(cx, "settings-mentions");
    assert_eq!(saved(&setup)["mentions_in_note"], false);
    click_on(cx, "settings-mentions");
    assert_eq!(saved(&setup)["mentions_in_note"], true);
}

#[gpui::test]
fn the_editor_switches_reach_open_and_new_notes_and_are_written(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", "one"), ("b.md", "two")], &["a.md", "b.md"]);
    let mut expected = EditorOptions::default();
    let options = |cx: &VisualTestContext| cx.read(|app| setup.workspace.read(app).note_options_for_test(app));
    assert_eq!(options(cx), [expected; 2]);
    open_settings(cx, &setup);
    type Flag = fn(&mut EditorOptions) -> &mut bool;
    let switches: [(&str, Flag); 5] = [
        ("readable_line_length", |o| &mut o.readable_line_length),
        ("line_numbers", |o| &mut o.line_numbers),
        ("indentation_guides", |o| &mut o.indentation_guides),
        ("pair_brackets", |o| &mut o.pair_brackets),
        ("pair_markdown", |o| &mut o.pair_markdown),
    ];
    for (key, field) in switches {
        click_on(cx, &format!("settings-{}", key.replace('_', "-")));
        let field = field(&mut expected);
        *field = !*field;
        assert_eq!(saved(&setup)[key], *field);
        assert_eq!(options(cx), [expected; 2]);
    }
    assert_eq!(crate::settings::load_from(&setup.file).editor_options(), expected);
    press(cx, "escape");
    press(cx, "secondary-n");
    assert_eq!(options(cx), [expected; 3]);
}

#[gpui::test]
fn the_theme_is_chosen(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    let folder = setup.file.with_file_name("themes");
    fs::create_dir(&folder).expect("theme folder");
    fs::write(folder.join("my-theme.json"), include_str!("../../olivin-ui/assets/themes/nord-light.json"))
        .expect("custom theme file");
    cx.update(|_, cx| cx.set_global(ThemeCatalog::load(&folder)));
    open_settings(cx, &setup);
    section(cx, "appearance");
    let names = cx.read(|app| theme_catalog(app).names().map(str::to_owned).collect::<Vec<_>>());
    let mut bottom = bounds(cx, "settings-body").top();
    for name in std::iter::once("system").chain(names.iter().map(String::as_str)) {
        let row = bounds(cx, &format!("settings-theme-{name}"));
        assert!(row.top() >= bottom, "separate row for {name}");
        bottom = row.bottom();
    }
    click_on(cx, "settings-theme-light");
    assert_eq!(theme_mode(cx), ThemeMode::Light);
    assert_eq!(saved(&setup)["theme"], "light");
    click_on(cx, "settings-theme-dark");
    assert_eq!(theme_mode(cx), ThemeMode::Dark);
    assert_eq!(saved(&setup)["theme"], "dark");
    click_on(cx, "settings-theme-dracula");
    assert_eq!(theme_mode(cx), ThemeMode::Named("dracula".into()));
    assert_eq!(cx.read(|app| theme(app).background), gpui::rgb(0x21222c).into());
    assert_eq!(saved(&setup)["theme"], "dracula");
    click_on(cx, "settings-theme-my-theme");
    assert_eq!(cx.read(|app| theme(app).background), gpui::rgb(0xeceff4).into());
    assert_eq!(saved(&setup)["theme"], "my-theme");
    let mode = cx.read(|app| crate::settings::load_with_themes(&setup.file, theme_catalog(app)).theme);
    assert_eq!(mode, ThemeMode::Named("my-theme".into()));
}

#[gpui::test]
fn new_notes_go_where_the_setting_says(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    let view = open_settings(cx, &setup);
    section(cx, "files");
    click_on(cx, "settings-new-same");
    assert_eq!(config(cx, &setup).new_notes, NewNotePlace::SameFolder);
    click_on(cx, "settings-new-folder");
    type_in(cx, "new-folder", "Inbox");
    assert_eq!(config_file(&setup)["new_notes"], json!({"place": "folder", "folder": "Inbox"}));
    assert_eq!(config(cx, &setup).new_notes, NewNotePlace::Folder(crate::ui_tests::path("Inbox")));
    assert!(!marked(cx, &view, FieldId::NewFolder));

    type_in(cx, "new-folder", "../outside");
    assert!(marked(cx, &view, FieldId::NewFolder));
    assert_eq!(config_file(&setup)["new_notes"]["folder"], "Inbox");
    click_on(cx, "settings-new-vault");
    assert_eq!(config_file(&setup)["new_notes"]["place"], "vault");
}

#[gpui::test]
fn deleted_files_go_where_the_setting_says(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "files");
    click_on(cx, "settings-deleted-system");
    assert_eq!(saved(&setup)["deleted_files"], "system");
    click_on(cx, "settings-deleted-permanent");
    assert_eq!(saved(&setup)["deleted_files"], "permanent");
    click_on(cx, "settings-deleted-vault");
    assert_eq!(saved(&setup)["deleted_files"], "vault");
}

#[gpui::test]
fn attachments_write_each_variant(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "files");
    click_on(cx, "settings-attachments-same");
    assert_eq!(config(cx, &setup).attachments, AttachmentPlace::SameFolder);
    click_on(cx, "settings-attachments-sub");
    type_in(cx, "attachments-sub", "assets");
    assert_eq!(config(cx, &setup).attachments, AttachmentPlace::Subfolder("assets".into()));
    click_on(cx, "settings-attachments-folder");
    type_in(cx, "attachments-folder", "Files/Images");
    assert_eq!(config(cx, &setup).attachments, AttachmentPlace::Folder(crate::ui_tests::path("Files/Images")));
    assert_eq!(config_file(&setup)["attachments"], json!({"place": "folder", "folder": "Files/Images"}));
    click_on(cx, "settings-attachments-vault");
    assert_eq!(config(cx, &setup).attachments, AttachmentPlace::VaultRoot);
}

#[gpui::test]
fn daily_notes_templates_and_recovery_are_written(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    let view = open_settings(cx, &setup);

    section(cx, "daily");
    type_in(cx, "daily-format", "YYYY/MM/DD");
    type_in(cx, "daily-folder", "Journal");
    type_in(cx, "daily-template", "Templates/Daily.md");
    click_on(cx, "settings-daily-open");
    assert_eq!(
        config_file(&setup)["daily"],
        json!({"format": "YYYY/MM/DD", "folder": "Journal", "template": "Templates/Daily.md", "open_at_start": true})
    );
    assert_eq!(cx.read(|app| view.read(app).preview(FieldId::DailyFormat, app)), format(&now(), "YYYY/MM/DD"));
    type_in(cx, "daily-folder", "");
    assert_eq!(config(cx, &setup).daily.folder, None);
    type_in(cx, "daily-format", "");
    assert!(marked(cx, &view, FieldId::DailyFormat));
    assert_eq!(config(cx, &setup).daily.format, "YYYY/MM/DD");

    section(cx, "templates");
    type_in(cx, "templates-folder", "Templates");
    type_in(cx, "templates-date", "DD.MM.YYYY");
    type_in(cx, "templates-time", "hh:mm A");
    assert_eq!(
        config_file(&setup)["templates"],
        json!({"folder": "Templates", "date_format": "DD.MM.YYYY", "time_format": "hh:mm A"})
    );
    assert_eq!(cx.read(|app| view.read(app).preview(FieldId::TemplateTime, app)), format(&now(), "hh:mm A"));

    section(cx, "recovery");
    click_on(cx, "settings-recovery-on");
    type_in(cx, "recovery-every", "10");
    type_in(cx, "recovery-keep", "30");
    assert_eq!(config_file(&setup)["recovery"], json!({"on": false, "every_minutes": 10, "keep_days": 30}));
    for wrong in ["0", "abc"] {
        type_in(cx, "recovery-every", wrong);
        assert!(marked(cx, &view, FieldId::RecoveryEvery), "{wrong}");
        assert_eq!(config_file(&setup)["recovery"]["every_minutes"], 10);
    }
    type_in(cx, "recovery-every", "15");
    assert!(!marked(cx, &view, FieldId::RecoveryEvery));
    assert_eq!(config_file(&setup)["recovery"]["every_minutes"], 15);
}

#[gpui::test]
fn unique_notes_show_and_write_their_fields(cx: &mut TestAppContext) {
    let existing = json!({"unique": {"format": "YYYY-MM-DD HHmm", "folder": "Zettel"}});
    let (setup, cx) = setup(cx, &[(".olivin/config.json", &existing.to_string())], &[]);
    let view = open_settings(cx, &setup);
    section(cx, "unique");
    assert_eq!(cx.read(|app| view.read(app).text(FieldId::UniqueFormat, app)), "YYYY-MM-DD HHmm");
    assert_eq!(cx.read(|app| view.read(app).text(FieldId::UniqueFolder, app)), "Zettel");
    assert_eq!(cx.read(|app| view.read(app).text(FieldId::UniqueTemplate, app)), "");
    type_in(cx, "unique-format", "YYYYMMDD-HHmm");
    type_in(cx, "unique-folder", "");
    type_in(cx, "unique-template", "Templates/Unique.md");
    assert_eq!(config_file(&setup)["unique"], json!({"format": "YYYYMMDD-HHmm", "template": "Templates/Unique.md"}));
    assert_eq!(cx.read(|app| view.read(app).preview(FieldId::UniqueFormat, app)), format(&now(), "YYYYMMDD-HHmm"));
    type_in(cx, "unique-format", "");
    assert!(marked(cx, &view, FieldId::UniqueFormat));
    assert_eq!(config(cx, &setup).unique.format, "YYYYMMDD-HHmm");
}

#[gpui::test]
fn what_the_app_does_not_know_stays_in_the_vault_config(cx: &mut TestAppContext) {
    let existing =
        json!({"future": {"x": 1}, "recovery": {"on": true, "every_minutes": 5, "keep_days": 7, "extra": 2}});
    let (setup, cx) = setup(cx, &[(".olivin/config.json", &existing.to_string())], &[]);
    open_settings(cx, &setup);
    section(cx, "recovery");
    click_on(cx, "settings-recovery-on");
    let file = config_file(&setup);
    assert_eq!(file["future"], json!({"x": 1}));
    assert_eq!(file["recovery"]["extra"], 2);
    assert_eq!(file["recovery"]["on"], false);
}

#[gpui::test]
fn a_hotkey_is_taken_from_the_next_key_press(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    let view = open_settings(cx, &setup);
    section(cx, "hotkeys");
    assert_eq!(row(cx, &view, "file:new-note").0.as_deref(), Some("secondary-n"));
    assert_eq!(row(cx, &view, "app:close-vault").0, None);

    click_on(cx, "settings-hotkey-file:new-note");
    assert_eq!(cx.read(|app| view.read(app).waiting_for_test()), Some("file:new-note"));
    press(cx, "shift");
    assert_eq!(cx.read(|app| view.read(app).waiting_for_test()), Some("file:new-note"));
    press(cx, "secondary-shift-u");
    assert_eq!(cx.read(|app| view.read(app).waiting_for_test()), None);
    assert_eq!(row(cx, &view, "file:new-note").0.as_deref(), Some("secondary-shift-u"));
    assert_eq!(saved(&setup)["hotkeys"]["file:new-note"], "secondary-shift-u");
    press(cx, "escape");
    assert!(shown(cx, &setup).is_none());
    press(cx, "secondary-n");
    assert!(titles(cx, &setup.workspace).is_empty());
    press(cx, "secondary-shift-u");
    assert_eq!(titles(cx, &setup.workspace), ["Untitled"]);

    // The cross gives the default back, at once.
    let view = open_settings(cx, &setup);
    section(cx, "hotkeys");
    click_on(cx, "settings-hotkey-file:new-note-reset");
    assert_eq!(row(cx, &view, "file:new-note").0.as_deref(), Some("secondary-n"));
    assert!(saved(&setup)["hotkeys"].get("file:new-note").is_none());
    press(cx, "escape");
    press(cx, "secondary-n");
    assert_eq!(titles(cx, &setup.workspace).len(), 2);
    press(cx, "secondary-shift-u");
    assert_eq!(titles(cx, &setup.workspace).len(), 2);

    // `escape` leaves the key, `backspace` takes it away.
    let view = open_settings(cx, &setup);
    section(cx, "hotkeys");
    click_on(cx, "settings-hotkey-file:new-note");
    press(cx, "escape");
    assert_eq!(cx.read(|app| view.read(app).waiting_for_test()), None);
    assert_eq!(row(cx, &view, "file:new-note").0.as_deref(), Some("secondary-n"));
    assert!(saved(&setup)["hotkeys"].get("file:new-note").is_none());
    click_on(cx, "settings-hotkey-file:new-note");
    press(cx, "backspace");
    assert_eq!(row(cx, &view, "file:new-note").0, None);
    assert_eq!(saved(&setup)["hotkeys"]["file:new-note"], Value::Null);
    press(cx, "escape");
    press(cx, "secondary-n");
    assert_eq!(titles(cx, &setup.workspace).len(), 2);
}

#[gpui::test]
fn a_key_two_commands_have_is_marked_in_both_rows(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    let view = open_settings(cx, &setup);
    section(cx, "hotkeys");
    click_on(cx, "settings-hotkey-file:new-whiteboard");
    press(cx, "secondary-n");
    let clashing: BTreeSet<_> = rows(cx, &view).into_iter().filter(|row| row.2).map(|row| row.0).collect();
    assert_eq!(clashing, BTreeSet::from(["file:new-note", "file:new-whiteboard"]));
    // The default of the whiteboard is not written: the file has what the user pressed.
    assert_eq!(saved(&setup)["hotkeys"]["file:new-whiteboard"], "secondary-n");
    assert_eq!(row(cx, &view, "file:new-note").0.as_deref(), Some("secondary-n"));
}

#[gpui::test]
fn the_filter_matches_titles_and_keys(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    let view = open_settings(cx, &setup);
    section(cx, "hotkeys");
    assert_eq!(rows(cx, &view).len(), crate::commands::all().len());
    click_on(cx, "settings-field-filter");
    cx.simulate_input("tab");
    repaint(cx);
    let titles: Vec<_> = rows(cx, &view).iter().map(|row| row.0).collect();
    assert_eq!(titles.len(), 23);
    assert!(
        titles.iter().all(|id| id.starts_with("workspace:") || *id == "bookmarks:bookmark-current-view"),
        "{titles:?}"
    );

    press(cx, "secondary-a");
    cx.simulate_input("shift");
    repaint(cx);
    let found: Vec<_> = rows(cx, &view).iter().map(|row| row.0).collect();
    assert_eq!(
        found,
        [
            "file:new-whiteboard",
            "global-search:open",
            "graph:toggle-mode",
            "app:toggle-links-panel",
            "app:toggle-theme",
            "editor:delete-line",
        ]
    );
}

#[gpui::test]
fn hotkeys_applied_again_swap_keys_and_give_them_back(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    let hotkeys = |note: &str, board: &str| {
        BTreeMap::from([
            ("file:new-note".to_string(), Some(note.to_string())),
            ("file:new-whiteboard".to_string(), Some(board.to_string())),
        ])
    };
    cx.update(|_, cx| keys::apply_hotkeys(&hotkeys("secondary-shift-n", "secondary-n"), cx));
    press(cx, "secondary-n");
    assert_eq!(titles(cx, &setup.workspace), ["Untitled.canvas"]);
    press(cx, "secondary-shift-n");
    assert_eq!(titles(cx, &setup.workspace), ["Untitled.canvas", "Untitled"]);
    cx.update(|_, cx| keys::apply_hotkeys(&BTreeMap::new(), cx));
    press(cx, "secondary-n");
    assert_eq!(titles(cx, &setup.workspace).len(), 3);
    press(cx, "secondary-shift-n");
    assert_eq!(titles(cx, &setup.workspace).len(), 4);
    assert!(titles(cx, &setup.workspace)[3].ends_with(".canvas"));
}

#[gpui::test]
fn the_reading_button_puts_the_open_note_in_the_reading_view(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", "one")], &["a.md"]);
    open_settings(cx, &setup);
    click_on(cx, "settings-mode-reading");
    assert_eq!(editor_modes(cx, &setup.workspace), [Mode::Reading]);
    assert_eq!(saved(&setup)["editor_mode"], "reading");
}
