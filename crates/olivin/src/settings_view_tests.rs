//! Headless tests of the settings modal: a real window on a vault in a temporary
//! folder, with a temporary settings file, clicked and typed into like a user does.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    ClipboardItem, Entity, Keystroke, Modifiers, ScrollDelta, ScrollWheelEvent, TestAppContext, TouchPhase,
    VisualTestContext, point, px,
};
use olivin_agent_api::{Agents, Otherwise, check_rule};
use olivin_editor::{EditorOptions, HtmlSource, Mode};
use olivin_ui::{Hue, ThemeCatalog, ThemeMode, accent, theme, theme_catalog};
use olivin_vault::{AttachmentPlace, NewNotePlace, VaultRegistry, format, now};
use serde_json::{Value, json};

use crate::keys;
use crate::root::{Launch, Root};
use crate::settings_view::{FieldId, RuleList, Section, SettingsView};
use crate::ui_tests::{
    Fixture, active_path, advance, bounds, click, disk, editor_modes, opening, path, repaint, right_click, row_of,
    start, text, theme_mode, titles, workspace,
};
use crate::workspace::Workspace;

#[cfg(test)]
#[path = "toolbar/ai_tests.rs"]
mod ai_tests;
#[cfg(test)]
#[path = "toolbar/assistant_tests.rs"]
mod assistant_tests;
#[cfg(test)]
#[path = "toolbar/dialogs_tests.rs"]
mod dialogs_tests;
#[cfg(test)]
#[path = "keys_tests.rs"]
mod keys_tests;
#[cfg(test)]
#[path = "settings_appearance_tests.rs"]
mod settings_appearance_tests;
#[cfg(test)]
#[path = "settings_features_tests.rs"]
mod settings_features_tests;
#[cfg(test)]
#[path = "settings_files_tests.rs"]
mod settings_files_tests;
#[cfg(test)]
#[path = "settings_hotkeys_tests.rs"]
mod settings_hotkeys_tests;
#[cfg(test)]
#[path = "settings_search_tests.rs"]
mod settings_search_tests;
#[cfg(test)]
#[path = "settings_tasks_tests.rs"]
mod settings_tasks_tests;
#[cfg(test)]
#[path = "settings_toolbar_layout_tests.rs"]
mod settings_toolbar_layout_tests;
#[cfg(test)]
#[path = "settings_toolbar_tests.rs"]
mod settings_toolbar_tests;
#[cfg(test)]
#[path = "toolbar/surface_tests.rs"]
mod surface_tests;

struct Setup {
    fixture: Fixture,
    /// The settings file of the app, in the temporary folder.
    file: PathBuf,
    workspace: Entity<Workspace>,
}

/// A window on a vault with these files and notes open, whose settings are kept in a temporary file.
fn setup<'a>(cx: &'a mut TestAppContext, files: &[(&str, &str)], open: &[&str]) -> (Setup, &'a mut VisualTestContext) {
    setup_from(cx, files, open, None)
}

fn setup_from<'a>(
    cx: &'a mut TestAppContext,
    files: &[(&str, &str)],
    open: &[&str],
    initial: Option<Value>,
) -> (Setup, &'a mut VisualTestContext) {
    let fixture = Fixture::new(files);
    let launch = Launch { open: open.iter().map(|path| path.to_string()).collect(), ..opening(&fixture) };
    let file = fixture.dir.path().join("settings.json");
    if let Some(initial) = initial {
        fs::write(&file, initial.to_string()).expect("initial settings");
    }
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

/// Installs a reader of the clipboard's HTML, as `main.rs` does, that finds a heading.
fn install_html(cx: &mut TestAppContext) {
    let reader: HtmlSource = Rc::new(|| Some("<h1>Title</h1>".to_owned()));
    cx.update(|cx| crate::set_html_paste(Some(reader), cx));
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
fn toolbar_buttons_menus_and_position_switches(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", "one")], &["a.md"]);
    press(cx, "secondary-a");
    click_on(cx, "toolbar-top-7");
    assert_eq!(text(cx, &setup.workspace).unwrap(), "**one**");
    click_on(cx, "toolbar-top-6");
    click_on(cx, "toolbar-menu-0");
    assert!(text(cx, &setup.workspace).unwrap().starts_with("# "));
    open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    reveal(cx, "settings-toolbar-enabled");
    click_on(cx, "settings-toolbar-enabled");
    assert_eq!(saved(&setup)["editing_toolbar"]["enabled"], false);
    for id in ["enabled", "following", "fixed"] {
        let key = format!("settings-toolbar-{id}");
        reveal(cx, &key);
        click_on(cx, &key);
    }
    press(cx, "escape");
    press(cx, "secondary-a");
    for label in ["toolbar-top", "toolbar-following", "toolbar-fixed"] {
        assert!(cx.debug_bounds(label).is_some(), "{label}");
    }
}

#[gpui::test]
fn toolbar_layout_drag_and_atomic_import(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", "one")], &["a.md"]);
    open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    click_on(cx, "settings-toolbar-Layout");
    reveal(cx, "settings-toolbar-item-None-1");
    let from = bounds(cx, "settings-toolbar-item-None-0").center();
    let to = bounds(cx, "settings-toolbar-item-None-1").center();
    cx.simulate_mouse_down(from, gpui::MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(from + point(px(7.), px(0.)), Some(gpui::MouseButton::Left), Modifiers::none());
    repaint(cx);
    cx.simulate_mouse_move(to, Some(gpui::MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(to, gpui::MouseButton::Left, Modifiers::none());
    repaint(cx);
    scroll_settings_body(cx, 1000.);
    let before = saved(&setup)["editing_toolbar"].clone();
    assert_eq!(before["layout"][0]["id"], "toolbar:redo");
    click_on(cx, "settings-toolbar-Import / Export");
    click_on(cx, "settings-toolbar-JSON");
    cx.simulate_input("{broken");
    repaint(cx);
    click_on(cx, "settings-toolbar-merge");
    assert_eq!(saved(&setup)["editing_toolbar"], before);
    click_on(cx, "settings-toolbar-JSON");
    press(cx, "secondary-a");
    cx.simulate_input(r#"{"enabled":false}"#);
    repaint(cx);
    click_on(cx, "settings-toolbar-overwrite");
    assert_eq!(saved(&setup)["editing_toolbar"], before);
    click_on(cx, "settings-toolbar-overwrite");
    assert_eq!(saved(&setup)["editing_toolbar"]["enabled"], false);
}

#[gpui::test]
fn toolbar_status_appearance_and_focus(cx: &mut TestAppContext) {
    use crate::workspace::toolbar::{Button, Config};
    use olivin_ui::IconName;
    let config = Config {
        layout: vec![
            Button::new("toolbar:note", IconName::ScreenFull),
            Button::new("toolbar:workspace", IconName::Layout),
        ],
        ..Default::default()
    };
    let (setup, cx) = setup_from(cx, &[("a.md", "one")], &["a.md"], Some(json!({"editing_toolbar":config})));
    click_on(cx, "toolbar-status");
    click_on(cx, "toolbar-menu-4");
    click_on(cx, "settings-toolbar-Tiny");
    assert_eq!(saved(&setup)["editing_toolbar"]["top"]["style"], "Tiny");
    press(cx, "escape");
    click_on(cx, "toolbar-top-0");
    press(cx, "escape");
    click_on(cx, "toolbar-top-1");
    click_on(cx, "toolbar-top-1");
    click_on(cx, "toolbar-status");
    click_on(cx, "toolbar-menu-0");
    assert_eq!(saved(&setup)["editing_toolbar"]["enabled"], false);
}

#[gpui::test]
fn toolbar_custom_clipboard_and_image_link(cx: &mut TestAppContext) {
    use crate::workspace::toolbar::{Button, Config, Recipe};
    use olivin_ui::IconName;
    let mut button = Button::new("custom:braces", IconName::Edit);
    button.name = "Braces".into();
    let recipe =
        Recipe { button: button.clone(), before: "{".into(), after: "}".into(), clipboard: true, ..Default::default() };
    let config = Config {
        layout: vec![button, Button::new("toolbar:link", IconName::Link)],
        custom: vec![recipe],
        ..Default::default()
    };
    let (setup, cx) = setup_from(cx, &[("a.md", "")], &["a.md"], Some(json!({"editing_toolbar":config})));
    cx.update(|_, app| app.write_to_clipboard(ClipboardItem::new_string("text".into())));
    click_on(cx, "toolbar-top-0");
    assert_eq!(text(cx, &setup.workspace).unwrap(), "{text}");
    // With a selection the recipe wraps it in the editor (wrap_selection).
    press(cx, "secondary-a");
    click_on(cx, "toolbar-top-0");
    assert_eq!(text(cx, &setup.workspace).unwrap(), "{{text}}");
    press(cx, "secondary-z");
    assert_eq!(text(cx, &setup.workspace).unwrap(), "{text}");
    cx.update(|_, app| app.write_to_clipboard(ClipboardItem::new_string("https://example.com".into())));
    press(cx, "secondary-a");
    click_on(cx, "toolbar-top-1");
    click_on(cx, "toolbar-Image");
    click_on(cx, "toolbar-Fit width");
    press(cx, "secondary-enter");
    assert_eq!(text(cx, &setup.workspace).unwrap(), "![{text}|100%](https://example.com)");
}

#[gpui::test]
fn toolbar_palette_and_callout(cx: &mut TestAppContext) {
    use crate::workspace::toolbar::{Button, Config};
    use olivin_ui::IconName;
    let config = Config {
        layout: vec![
            Button::new("toolbar:font", IconName::SymbolColor),
            Button::new("toolbar:callout", IconName::Info),
        ],
        ..Default::default()
    };
    let (setup, cx) = setup_from(cx, &[("a.md", "one")], &["a.md"], Some(json!({"editing_toolbar":config})));
    press(cx, "secondary-a");
    let pos = bounds(cx, "toolbar-top-0").center();
    cx.simulate_mouse_move(pos, None, Modifiers::none());
    repaint(cx);
    click_on(cx, "toolbar-brush");
    let other = bounds(cx, "toolbar-top-1").center();
    cx.simulate_mouse_move(other, None, Modifiers::none());
    repaint(cx);
    cx.simulate_mouse_move(pos, None, Modifiers::none());
    repaint(cx);
    click_on(cx, "toolbar-swatch-0");
    assert_ne!(saved(&setup)["editing_toolbar"]["font"], config.font);
    let painted = text(cx, &setup.workspace).unwrap();
    assert!(painted.contains("<font color=") && painted.contains("one</font>"), "{painted:?}");
    // The brush stays on until its button is pressed again; turn it off before the callout.
    cx.simulate_mouse_move(other, None, Modifiers::none());
    repaint(cx);
    cx.simulate_mouse_move(pos, None, Modifiers::none());
    repaint(cx);
    click_on(cx, "toolbar-brush");
    press(cx, "secondary-a");
    click_on(cx, "toolbar-top-1");
    click_on(cx, "toolbar-fold");
    click_on(cx, "toolbar-apply");
    let note = text(cx, &setup.workspace).unwrap();
    assert!(note.starts_with("> [!note]") && note.contains("one</font>"), "{note:?}");
}

#[gpui::test]
fn every_section_is_reached_by_its_row(cx: &mut TestAppContext) {
    let (agents, cx) = setup_agents(cx);
    let view = open_settings(cx, &agents.setup);
    assert_eq!(cx.read(|app| view.read(app).section_for_test()), Section::General);
    assert!(cx.debug_bounds("settings-row-version").is_some());

    let groups = [
        (
            "options",
            &[
                ("general", Section::General),
                ("editor", Section::Editor),
                ("editing-toolbar", Section::Toolbar),
                ("search", Section::Search),
                ("files", Section::Files),
                ("appearance", Section::Appearance),
                ("interface", Section::Interface),
                ("hotkeys", Section::Hotkeys),
                ("agents", Section::Agents),
            ][..],
        ),
        (
            "core-features",
            &[
                ("daily", Section::Daily),
                ("templates", Section::Templates),
                ("unique", Section::Unique),
                ("recovery", Section::Recovery),
                ("terminal", Section::Terminal),
            ][..],
        ),
    ];
    let mut above = bounds(cx, "settings-field-search").top();
    for (group, sections) in groups {
        let heading = bounds(cx, &format!("settings-group-{group}"));
        assert!(heading.top() > above);
        above = heading.top();
        for (name, expected) in sections {
            let row = bounds(cx, &format!("settings-section-{name}"));
            assert!(row.top() > above);
            above = row.top();
            section(cx, name);
            assert_eq!(cx.read(|app| view.read(app).section_for_test()), *expected);
        }
    }
}

#[gpui::test]
fn search_lists_rows_and_saves_typos_and_weights(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    let view = open_settings(cx, &setup);
    section(cx, "search");
    let mut above = bounds(cx, "settings-row-search-typos").top();
    for key in [
        "search-reset",
        "name",
        "aliases",
        "directory",
        "heading1",
        "heading2",
        "heading3",
        "tags",
        "body",
        "search-recency",
        "search-downranked",
        "search-pdf",
        "search-office",
        "search-images",
    ] {
        let row = bounds(cx, &format!("settings-row-{key}"));
        assert!(row.top() > above);
        above = row.top();
    }
    click_on(cx, "settings-search-typos");
    assert_eq!(saved(&setup)["search_typos"], false);
    let defaults = saved(&setup)["search_weights"].clone();
    type_in(cx, "name", "20");
    assert_eq!(saved(&setup)["search_weights"]["name"], 20);
    type_in(cx, "name", "210");
    assert_eq!(saved(&setup)["search_weights"]["name"], 210);
    type_in(cx, "name", "many");
    assert!(marked(cx, &view, FieldId::Weight("name")));
    assert_eq!(saved(&setup)["search_weights"]["name"], 210);
    click_on(cx, "settings-search-reset");
    assert_eq!(saved(&setup)["search_weights"], defaults);
    assert!(!marked(cx, &view, FieldId::Weight("name")));
}

#[gpui::test]
fn search_saves_recency_and_folders(cx: &mut TestAppContext) {
    let notes = [("Archive/a.md", "pear"), ("New/b.md", "pear")];
    let (setup, cx) = setup_from(cx, &notes, &[], Some(json!({"search_downranked": ["New"]})));
    let first = |cx: &VisualTestContext| {
        cx.read(|app| {
            let index = setup.workspace.read(app).session_for_test().search_index();
            index.search("pear", 2).into_iter().next().unwrap().path
        })
    };
    assert_eq!(first(cx), path("Archive/a.md"));
    let view = open_settings(cx, &setup);
    section(cx, "search");
    reveal(cx, "settings-field-downranked");
    click_on(cx, "settings-recency-Week");
    assert_eq!(saved(&setup)["search_recency"], "week");
    click_on(cx, "settings-field-downranked");
    press(cx, "secondary-a");
    cx.simulate_input("Archive");
    press(cx, "enter");
    cx.simulate_input("Old notes");
    repaint(cx);
    assert_eq!(cx.read(|app| view.read(app).text(FieldId::Downranked, app)), "Archive\nOld notes");
    section(cx, "editor");
    assert!(!marked(cx, &view, FieldId::Downranked));
    assert_eq!(saved(&setup)["search_downranked"], json!(["Archive", "Old notes"]));
    assert_eq!(first(cx), path("New/b.md"));
}

#[gpui::test]
fn search_saves_file_types_and_asks_before_downloading_models(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "search");
    reveal(cx, "settings-search-images");
    click_on(cx, "settings-search-pdf");
    click_on(cx, "settings-search-office");
    assert_eq!(saved(&setup)["search_pdf"], true);
    assert_eq!(saved(&setup)["search_office"], true);
    click_on(cx, "settings-search-images");
    reveal(cx, "settings-ocr-cancel");
    bounds(cx, "settings-ocr-download");
    click_on(cx, "settings-ocr-cancel");
    assert_eq!(saved(&setup)["search_images"], false);
    let dir = setup.fixture.dir.path().join("olivin").join("ocr");
    fs::create_dir_all(&dir).unwrap();
    for file in olivin_extract::Ocr::MODEL_FILES {
        fs::write(dir.join(file), "model").unwrap();
    }
    click_on(cx, "settings-search-images");
    assert_eq!(saved(&setup)["search_images"], true);
}

#[gpui::test]
fn search_picture_download_failure_keeps_the_switch_off(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    // A file in place of the model directory fails before any network request.
    let dir = setup.fixture.dir.path().join("olivin");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("ocr"), "not a directory").unwrap();
    open_settings(cx, &setup);
    type_in(cx, "search", "Search text in pictures");
    click_on(cx, "settings-search-images");
    click_on(cx, "settings-ocr-download");
    bounds(cx, "settings-ocr-error");
    click_on(cx, "settings-search-images");
    bounds(cx, "settings-ocr-cancel");
}

#[gpui::test]
fn search_trims_and_ignores_case_and_groups_matching_rows(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    click_on(cx, "settings-field-search");
    // Paste in one edit: GPUI keeps debug bounds for rows shown by partial queries.
    cx.update(|_, app| app.write_to_clipboard(ClipboardItem::new_string("  dAtE FoRmAt  ".to_owned())));
    press(cx, "secondary-v");
    let daily = bounds(cx, "settings-row-daily-format");
    let templates = bounds(cx, "settings-row-templates-date");
    assert!(daily.bottom() < templates.top());
    assert!(cx.debug_bounds("settings-row-daily-folder").is_none());
    assert!(cx.debug_bounds("settings-row-templates-time").is_none());
    assert!(cx.debug_bounds("settings-row-line-numbers").is_none());

    type_in(cx, "daily-format", "YYYY/MM/DD");
    assert_eq!(config_file(&setup)["daily"]["format"], "YYYY/MM/DD");
}

#[gpui::test]
fn desktop_notifications_default_to_off_and_save_the_category_switches(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    for (title, key, expected) in [
        ("Show system notifications", "enabled", true),
        ("Task reminders", "reminders", false),
        ("Widget alerts", "alerts", false),
        ("Agent questions", "asks", false),
    ] {
        type_in(cx, "search", title);
        click_on(cx, &format!("settings-notifications-{key}"));
        assert_eq!(saved(&setup)["notifications"][key], expected);
    }
    let settings = crate::settings::load_from(&setup.file);
    assert_eq!(settings.notifications.get("enabled"), Some(&true.into()));
    assert_eq!(settings.notifications.get("reminders"), Some(&false.into()));
    assert_eq!(settings.notifications.get("alerts"), Some(&false.into()));
    assert_eq!(settings.notifications.get("asks"), Some(&false.into()));
}

#[gpui::test]
fn search_matches_help_and_its_switch_writes_the_setting(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    type_in(cx, "search", "below its text");
    click_on(cx, "settings-mentions");
    assert_eq!(saved(&setup)["mentions_in_note"], false);
}

#[gpui::test]
fn search_finds_the_new_editor_and_ribbon_switches_by_title(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    for (title, key) in [
        ("Always focus new tabs", "focus-new-tabs"),
        ("Show editing mode in status bar", "mode-in-status"),
        ("Inline title", "inline-title"),
        ("Quick switcher", "ribbon-switcher"),
        ("Graph", "ribbon-graph"),
        ("New whiteboard", "ribbon-whiteboard"),
        ("Web viewer", "ribbon-web-viewer"),
        ("Terminal", "ribbon-terminal"),
        ("Theme", "ribbon-theme"),
    ] {
        type_in(cx, "search", title);
        bounds(cx, &format!("settings-row-{key}"));
    }
}

#[gpui::test]
fn the_search_shortcut_focuses_the_field_and_escape_clears_then_closes(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    let view = open_settings(cx, &setup);
    press(cx, "secondary-f");
    cx.simulate_input("no such setting");
    repaint(cx);
    assert!(cx.debug_bounds("settings-no-results").is_some());
    assert_eq!(cx.read(|app| view.read(app).text(FieldId::Search, app)), "no such setting");
    press(cx, "escape");
    assert!(shown(cx, &setup).is_some());
    assert!(cx.read(|app| view.read(app).text(FieldId::Search, app)).is_empty());
    press(cx, "escape");
    assert!(shown(cx, &setup).is_none());
}

#[gpui::test]
fn clicking_a_section_clears_the_search(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    let view = open_settings(cx, &setup);
    type_in(cx, "search", "version");
    section(cx, "editor");
    assert_eq!(cx.read(|app| view.read(app).section_for_test()), Section::Editor);
    assert!(cx.read(|app| view.read(app).text(FieldId::Search, app)).is_empty());
    assert!(cx.debug_bounds("settings-row-default-editing-mode").is_some());
}

#[gpui::test]
fn a_custom_page_matches_its_section_name_and_opens_from_the_result(cx: &mut TestAppContext) {
    let (agents, cx) = setup_agents(cx);
    let view = open_settings(cx, &agents.setup);
    type_in(cx, "search", "Agent API");
    assert!(cx.debug_bounds("settings-no-results").is_some());
    for (key, expected, control) in
        [("hotkeys", Section::Hotkeys, "settings-field-filter"), ("agents", Section::Agents, "settings-agents-enabled")]
    {
        type_in(cx, "search", key);
        bounds(cx, &format!("settings-row-{key}"));
        click_on(cx, &format!("settings-open-{key}"));
        assert_eq!(cx.read(|app| view.read(app).section_for_test()), expected);
        assert!(cx.read(|app| view.read(app).text(FieldId::Search, app)).is_empty());
        assert!(cx.debug_bounds(control).is_some());
    }
}

#[gpui::test]
fn about_opens_the_about_dialog(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    click_on(cx, "settings-about");
    assert!(shown(cx, &setup).is_none());
    assert!(cx.debug_bounds("about-version").is_some());
}

#[gpui::test]
fn the_editor_mode_and_the_mentions_switch_are_written(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", "one"), ("b.md", "two")], &["a.md", "b.md"]);
    open_settings(cx, &setup);
    section(cx, "editor");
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
    section(cx, "editor");
    type Flag = fn(&mut EditorOptions) -> &mut bool;
    let switches: [(&str, Flag); 9] = [
        ("readable_line_length", |o| &mut o.readable_line_length),
        ("line_numbers", |o| &mut o.line_numbers),
        ("indentation_guides", |o| &mut o.indentation_guides),
        ("pair_brackets", |o| &mut o.pair_brackets),
        ("pair_markdown", |o| &mut o.pair_markdown),
        ("fold_headings", |o| &mut o.fold_headings),
        ("fold_indent", |o| &mut o.fold_indent),
        ("smart_lists", |o| &mut o.smart_lists),
        ("indent_with_tabs", |o| &mut o.indent_with_tabs),
    ];
    for (key, field) in switches {
        let row = format!("settings-row-{}", key.replace('_', "-"));
        reveal(cx, &row);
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
fn the_seven_new_switches_flip_twice_on_their_pages(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    for (page, control, key, default) in [
        ("editor", "settings-fold-headings", "fold_headings", true),
        ("editor", "settings-fold-indent", "fold_indent", true),
        ("editor", "settings-smart-lists", "smart_lists", true),
        ("editor", "settings-indent-with-tabs", "indent_with_tabs", true),
        ("files", "settings-confirm-delete", "confirm_delete", false),
        ("interface", "settings-tab-header", "tab_header", true),
        ("interface", "settings-ribbon", "ribbon", true),
    ] {
        section(cx, page);
        let row = format!("settings-row-{}", key.replace('_', "-"));
        reveal(cx, &row);
        click_on(cx, control);
        assert_eq!(saved(&setup)[key], !default, "{key}");
        click_on(cx, control);
        assert_eq!(saved(&setup)[key], default, "{key}");
    }
}

#[gpui::test]
fn the_pdf_theme_switch_writes_the_pdf_object_and_keeps_other_keys(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "files");
    reveal(cx, "settings-row-pdf-adapt-to-theme");
    click_on(cx, "settings-pdf-adapt-to-theme");
    assert_eq!(saved(&setup)["pdf"]["adapt_to_theme"], true);
    click_on(cx, "settings-pdf-adapt-to-theme");
    assert_eq!(saved(&setup)["pdf"]["adapt_to_theme"], false);
    assert_eq!(saved(&setup)["kanban"], serde_json::json!({}));
    assert_eq!(crate::settings::load_from(&setup.file).pdf.get("adapt_to_theme"), Some(&false.into()));
}

#[gpui::test]
fn search_finds_the_ribbon_and_its_switch_writes_the_setting(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    type_in(cx, "search", "show ribbon");
    assert!(cx.debug_bounds("settings-row-ribbon").is_some());
    click_on(cx, "settings-ribbon");
    assert_eq!(saved(&setup)["ribbon"], false);
}

#[gpui::test]
fn search_finds_new_switches_and_they_save(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    type_in(cx, "search", "translucent window");
    assert!(cx.debug_bounds("settings-row-translucent-window").is_some());
    click_on(cx, "settings-translucent-window");
    assert_eq!(saved(&setup)["translucent_window"], true);
}

#[gpui::test]
fn translucent_switch_changes_chrome_colors_immediately(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    let colors = |cx: &VisualTestContext| cx.read(|app| setup.workspace.read(app).chrome_colors_for_test(app));
    let opaque = colors(cx);
    open_settings(cx, &setup);
    type_in(cx, "search", "translucent window");
    click_on(cx, "settings-translucent-window");
    assert_eq!(saved(&setup)["translucent_window"], true);
    let translucent = colors(cx);
    for color in translucent.iter().take(5) {
        assert_eq!(color.a, crate::TRANSLUCENT_ALPHA);
    }
    assert_eq!(translucent[5], opaque[5]);
    assert_eq!(translucent[5].a, 1.);
    click_on(cx, "settings-translucent-window");
    assert_eq!(saved(&setup)["translucent_window"], false);
    assert_eq!(colors(cx), opaque);
}

#[gpui::test]
fn the_window_is_asked_for_its_background_only_when_it_changes(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    let requests = |cx: &VisualTestContext| cx.read(|app| setup.workspace.read(app).background_requests_for_test());
    assert_eq!(requests(cx), 1);
    repaint(cx);
    repaint(cx);
    assert_eq!(requests(cx), 1, "the same background is not asked for again");

    open_settings(cx, &setup);
    type_in(cx, "search", "translucent window");
    click_on(cx, "settings-translucent-window");
    repaint(cx);
    repaint(cx);
    assert_eq!(requests(cx), 2);
    click_on(cx, "settings-translucent-window");
    repaint(cx);
    repaint(cx);
    assert_eq!(requests(cx), 3);
}

#[gpui::test]
fn saved_translucency_and_startup_notice_load(cx: &mut TestAppContext) {
    let (setup, cx) = setup_from(cx, &[], &[], Some(json!({"translucent_window": true, "startup_notice": true})));
    cx.read(|app| {
        let workspace = setup.workspace.read(app);
        for color in workspace.chrome_colors_for_test(app).iter().take(5) {
            assert_eq!(color.a, crate::TRANSLUCENT_ALPHA);
        }
        assert!(workspace.startup_notice_for_test());
    });
}

#[gpui::test]
fn startup_notice_is_reported_once_and_its_row_is_shown_either_way(cx: &mut TestAppContext) {
    use std::time::{Duration, Instant};
    let (setup, cx) = setup_from(cx, &[], &[], Some(json!({"startup_notice": true})));
    let now = Instant::now();
    setup.workspace.update(cx, |workspace, cx| {
        workspace.startup_pending =
            Some((now - Duration::from_secs(7), now - Duration::from_secs(6), now - Duration::from_secs(1)));
        cx.notify();
    });
    repaint(cx);
    assert!(cx.read(|app| setup.workspace.read(app).status_for_test().is_some_and(|s| s.contains("Last start:"))));
    setup.workspace.update(cx, |workspace, cx| {
        workspace.clear_status_for_test();
        cx.notify();
    });
    repaint(cx);
    assert!(cx.read(|app| setup.workspace.read(app).status_for_test().is_none()));
    open_settings(cx, &setup);
    section(cx, "general");
    bounds(cx, "startup-time");
    click_on(cx, "settings-startup-notice");
    bounds(cx, "startup-time");
    press(cx, "escape");
    setup.workspace.update(cx, |workspace, cx| {
        workspace.startup_pending =
            Some((now - Duration::from_secs(7), now - Duration::from_secs(6), now - Duration::from_secs(1)));
        cx.notify();
    });
    repaint(cx);
    assert!(cx.read(|app| setup.workspace.read(app).status_for_test().is_none()));
}

#[gpui::test]
fn search_finds_startup_notice_and_it_saves(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    type_in(cx, "search", "notify if startup takes longer than expected");
    assert!(cx.debug_bounds("settings-row-startup-notice").is_some());
    click_on(cx, "settings-startup-notice");
    assert_eq!(saved(&setup)["startup_notice"], true);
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
    reveal(cx, "settings-theme-system");
    click_on(cx, "settings-theme-system");
    assert_eq!(theme_mode(cx), ThemeMode::System);
    reveal(cx, "settings-theme-light");
    click_on(cx, "settings-theme-light");
    assert_eq!(theme_mode(cx), ThemeMode::Light);
    assert_eq!(saved(&setup)["theme"], "light");
    reveal(cx, "settings-theme-dark");
    click_on(cx, "settings-theme-dark");
    assert_eq!(theme_mode(cx), ThemeMode::Dark);
    assert_eq!(saved(&setup)["theme"], "dark");
    reveal(cx, "settings-theme-dracula");
    click_on(cx, "settings-theme-dracula");
    assert_eq!(theme_mode(cx), ThemeMode::Named("dracula".into()));
    assert_eq!(cx.read(|app| theme(app).background), gpui::rgb(0x21222c).into());
    assert_eq!(saved(&setup)["theme"], "dracula");
    reveal(cx, "settings-theme-my-theme");
    click_on(cx, "settings-theme-my-theme");
    assert_eq!(cx.read(|app| theme(app).background), gpui::rgb(0xeceff4).into());
    assert_eq!(saved(&setup)["theme"], "my-theme");
    let mode = cx.read(|app| crate::settings::load_with_themes(&setup.file, theme_catalog(app)).theme);
    assert_eq!(mode, ThemeMode::Named("my-theme".into()));
}

#[gpui::test]
fn every_accent_swatch_recolours_and_saves(cx: &mut TestAppContext) {
    let (setup, cx) = setup_from(cx, &[], &[], Some(json!({"theme": "dark", "accent": "purple"})));
    let assert_accent = |cx: &VisualTestContext, picked| {
        cx.read(|app| {
            let base = theme_catalog(app).get("dark").expect("dark theme");
            assert_eq!(accent(app), picked);
            assert_eq!(theme(app).accent, picked.map_or(base.accent, |hue| base.hue(hue)));
        });
    };
    assert_accent(cx, Some(Hue::Purple));
    open_settings(cx, &setup);
    section(cx, "appearance");
    reveal(cx, "settings-row-accent");
    for picked in Hue::ALL.map(Some).into_iter().chain([None]) {
        let name = picked.map_or("default", Hue::as_str);
        click_on(cx, &format!("settings-accent-{name}"));
        assert_eq!(saved(&setup)["accent"], name);
        assert_accent(cx, picked);
    }
}

#[gpui::test]
fn font_size_buttons_and_keys_change_the_note_scale_and_the_file(cx: &mut TestAppContext) {
    let files = [("a.md", "one"), ("b.md", "two")];
    let (setup, cx) = setup_from(cx, &files, &["a.md", "b.md"], Some(json!({"font_size": 20})));
    let scales = |cx: &VisualTestContext| cx.read(|app| setup.workspace.read(app).note_scales_for_test(app));
    assert_eq!(scales(cx), [1.25; 2]);
    let view = open_settings(cx, &setup);
    section(cx, "appearance");
    reveal(cx, "settings-row-font-size");
    let assert_size = |cx: &mut VisualTestContext, size| {
        assert_eq!(saved(&setup)["font_size"], size);
        assert_eq!(cx.read(|app| view.read(app).font_size_for_test()), size);
        assert!(cx.debug_bounds("settings-font-size-value").is_some());
        assert_eq!(scales(cx), [size as f32 / 16.; 2]);
    };
    for size in 21..=32 {
        click_on(cx, "settings-font-size-more");
        assert_size(cx, size);
    }
    for size in (10..32).rev() {
        click_on(cx, "settings-font-size-less");
        assert_size(cx, size);
    }
    for (shortcut, key, size) in [("secondary-=", "=", 11), ("secondary--", "-", 10), ("secondary-0", "0", 16)] {
        let parsed = Keystroke::parse(shortcut).expect("valid font size shortcut");
        assert_eq!(parsed.key, key);
        assert_eq!(parsed.modifiers, Modifiers::secondary_key());
        press(cx, shortcut);
        assert_size(cx, size);
    }
    press(cx, "escape");
    press(cx, "secondary-=");
    assert_eq!(saved(&setup)["font_size"], 17);
    press(cx, "secondary-n");
    assert_eq!(scales(cx), [17. / 16.; 3]);

    press(cx, "secondary-1");
    press(cx, "secondary-p");
    cx.simulate_input("Start presentation");
    repaint(cx);
    press(cx, "enter");
    let slide_scale = cx.read(|app| {
        let (editor, _) = setup.workspace.read(app).slides_for_test().expect("presentation");
        editor.read(app).scale()
    });
    assert_eq!(slide_scale, 1.5);

    press(cx, "escape");
    press(cx, "secondary-p");
    cx.simulate_input("Split right");
    repaint(cx);
    press(cx, "enter");
    assert_eq!(scales(cx), [17. / 16.; 4]);
}

#[gpui::test]
fn font_fields_load_trim_commit_and_clear(cx: &mut TestAppContext) {
    let (setup, cx) = setup_from(
        cx,
        &[],
        &[],
        Some(json!({"interface_font": "Initial UI", "text_font": "Initial Text", "monospace_font": "Initial Mono"})),
    );
    cx.update(|window, _| window.activate_window());
    let view = open_settings(cx, &setup);
    section(cx, "appearance");
    for (row, key, field, initial) in [
        ("interface-font", "interface_font", FieldId::InterfaceFont, "Initial UI"),
        ("text-font", "text_font", FieldId::TextFont, "Initial Text"),
        ("monospace-font", "monospace_font", FieldId::MonospaceFont, "Initial Mono"),
    ] {
        let shown = |cx: &VisualTestContext| cx.read(|app| view.read(app).text(field, app));
        let selector = format!("settings-{row}");
        reveal(cx, &format!("settings-row-{row}"));
        assert_eq!(shown(cx), initial);
        click_on(cx, &selector);
        press(cx, "secondary-a");
        cx.simulate_input("  Blurred Family  ");
        repaint(cx);
        assert_eq!(shown(cx), "  Blurred Family  ");
        click_on(cx, "settings-field-search");
        assert_eq!(saved(&setup)[key], "Blurred Family");
        assert_eq!(shown(cx), "Blurred Family");

        click_on(cx, &selector);
        press(cx, "secondary-a");
        cx.simulate_input("  Entered Family  ");
        press(cx, "enter");
        assert_eq!(saved(&setup)[key], "Entered Family");
        assert_eq!(shown(cx), "Entered Family");

        press(cx, "secondary-a backspace enter");
        assert_eq!(saved(&setup)[key], "");
        assert_eq!(shown(cx), "");
    }
}

#[gpui::test]
fn fonts_reach_open_and_new_note_tabs_and_empty_text_inherits_interface(cx: &mut TestAppContext) {
    let (setup, cx) = setup_from(
        cx,
        &[("a.md", "one"), ("b.md", "two")],
        &["a.md", "b.md"],
        Some(json!({"interface_font": "Initial UI", "text_font": "Initial Text", "monospace_font": "Initial Mono"})),
    );
    let check = |cx: &VisualTestContext, interface, text, monospace| {
        cx.read(|app| {
            let workspace = setup.workspace.read(app);
            let note = workspace.note_for_test().unwrap().read(app);
            assert_eq!(workspace.interface_family().as_ref().map(gpui::SharedString::as_str), Some(interface));
            assert_eq!(note.shaped_text_family().as_ref().map(gpui::SharedString::as_str), Some(text));
            assert_eq!(note.code_font().map(gpui::SharedString::as_str), Some(monospace));
        });
    };
    for shortcut in ["secondary-1", "secondary-2"] {
        press(cx, shortcut);
        check(cx, "Initial UI", "Initial Text", "Initial Mono");
    }
    open_settings(cx, &setup);
    section(cx, "appearance");
    for (row, family) in [("interface-font", "Live UI"), ("text-font", "Live Text"), ("monospace-font", "Live Mono")] {
        reveal(cx, &format!("settings-row-{row}"));
        click_on(cx, &format!("settings-{row}"));
        press(cx, "secondary-a");
        cx.simulate_input(family);
        press(cx, "enter");
    }
    press(cx, "escape");
    for shortcut in ["secondary-1", "secondary-2", "secondary-n"] {
        press(cx, shortcut);
        check(cx, "Live UI", "Live Text", "Live Mono");
    }
    open_settings(cx, &setup);
    section(cx, "appearance");
    reveal(cx, "settings-row-text-font");
    click_on(cx, "settings-text-font");
    press(cx, "secondary-a backspace enter escape");
    check(cx, "Live UI", "Live UI", "Live Mono");
}

#[gpui::test]
fn properties_in_document_buttons_reach_every_note_and_the_file(cx: &mut TestAppContext) {
    let files = [("a.md", "---\ntag: one\n---\none"), ("b.md", "two")];
    let (setup, cx) = setup(cx, &files, &["a.md", "b.md"]);
    let hidden = |cx: &VisualTestContext| cx.read(|app| setup.workspace.read(app).note_properties_hidden_for_test(app));
    assert_eq!(hidden(cx), [false; 2]);
    open_settings(cx, &setup);
    section(cx, "editor");
    reveal(cx, "settings-row-properties-in-document");
    let choose = |cx: &mut VisualTestContext, key: &str, value: bool| {
        click_on(cx, key);
        assert_eq!(saved(&setup)["properties_in_document"], if value { "hidden" } else { "source" });
        assert_eq!(hidden(cx), [value; 2]);
    };
    for (key, value) in [
        ("settings-properties-hidden", true),
        ("settings-properties-source", false),
        ("settings-properties-hidden", true),
        ("settings-properties-hidden", true),
    ] {
        choose(cx, key, value);
    }

    press(cx, "escape");
    press(cx, "secondary-n");
    assert_eq!(hidden(cx), [true; 3]);
    press(cx, "secondary-p");
    cx.simulate_input("Split right");
    repaint(cx);
    press(cx, "enter");
    assert_eq!(hidden(cx), [true; 4]);
}

#[gpui::test]
fn file_icons_switch_moves_file_and_tab_titles_but_not_folders_and_saves(cx: &mut TestAppContext) {
    use crate::tabs::DrawnTabTitles;
    use olivin_ui::ICON_SIZE;

    cx.set_global(DrawnTabTitles::default());
    let (setup, cx) = setup(cx, &[("folder/b.md", "two"), ("a.md", "one")], &["a.md"]);
    let offsets = |cx: &mut VisualTestContext| {
        let folder = bounds(cx, "row-0-name").left() - bounds(cx, "row-0").left();
        let file = bounds(cx, "row-1-name").left() - bounds(cx, "row-1").left();
        let title = cx.read(|app| app.global::<DrawnTabTitles>().0[&0].1.left());
        (folder, file, title - bounds(cx, "tab-0-label").left())
    };
    let toggle = |cx: &mut VisualTestContext| {
        open_settings(cx, &setup);
        section(cx, "appearance");
        reveal(cx, "settings-file-icons");
        click_on(cx, "settings-file-icons");
        press(cx, "escape");
    };
    let on = offsets(cx);
    assert_eq!(on.1, ICON_SIZE);
    assert!(on.2 >= ICON_SIZE);
    toggle(cx);
    assert_eq!(saved(&setup)["file_icons"], false);
    assert_eq!(offsets(cx), (on.0, px(0.), px(0.)));
    toggle(cx);
    assert_eq!(saved(&setup)["file_icons"], true);
    assert_eq!(offsets(cx), on);
}

#[gpui::test]
fn inline_title_switch_reaches_open_and_new_notes_and_the_settings_file(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", "one"), ("b.md", "two")], &["a.md", "b.md"]);
    let shown = |cx: &VisualTestContext| cx.read(|app| setup.workspace.read(app).note_inline_titles_for_test());
    assert_eq!(shown(cx), [false; 2]);
    open_settings(cx, &setup);
    section(cx, "editor");
    reveal(cx, "settings-row-inline-title");
    let mode = bounds(cx, "settings-row-mode-in-status");
    let title = bounds(cx, "settings-row-inline-title");
    assert!(mode.top() < title.top());
    click_on(cx, "settings-inline-title");
    assert_eq!(saved(&setup)["inline_title"], true);
    assert_eq!(shown(cx), [true; 2]);
    press(cx, "escape");
    press(cx, "secondary-n");
    assert_eq!(shown(cx), [true; 3]);
    bounds(cx, "inline-title");
    open_settings(cx, &setup);
    section(cx, "editor");
    reveal(cx, "settings-row-inline-title");
    click_on(cx, "settings-inline-title");
    press(cx, "escape");
    assert_eq!(saved(&setup)["inline_title"], false);
    assert_eq!(shown(cx), [false; 3]);
}

#[gpui::test]
fn properties_in_document_in_the_file_reaches_open_and_new_notes(cx: &mut TestAppContext) {
    let files = [("a.md", "---\ntag: one\n---\none"), ("b.md", "two")];
    let (setup, cx) = setup_from(cx, &files, &["a.md", "b.md"], Some(json!({"properties_in_document": "hidden"})));
    let hidden = |cx: &VisualTestContext| cx.read(|app| setup.workspace.read(app).note_properties_hidden_for_test(app));
    assert_eq!(hidden(cx), [true; 2]);
    press(cx, "secondary-n");
    assert_eq!(hidden(cx), [true; 3]);

    open_settings(cx, &setup);
    section(cx, "editor");
    reveal(cx, "settings-row-properties-in-document");
    click_on(cx, "settings-properties-source");
    assert_eq!(saved(&setup)["properties_in_document"], "source");
    assert_eq!(hidden(cx), [false; 3]);
}

#[gpui::test]
fn strict_line_breaks_switch_reaches_open_and_new_notes_and_the_file(cx: &mut TestAppContext) {
    let files = [("a.md", "one\ntwo"), ("b.md", "two")];
    let (setup, cx) = setup(cx, &files, &["a.md", "b.md"]);
    let strict =
        |cx: &VisualTestContext| cx.read(|app| setup.workspace.read(app).note_strict_line_breaks_for_test(app));
    assert_eq!(strict(cx), [false; 2]);
    let view = open_settings(cx, &setup);
    section(cx, "editor");
    reveal(cx, "settings-row-strict-line-breaks");
    let length = bounds(cx, "settings-row-readable-line-length");
    let row = bounds(cx, "settings-row-strict-line-breaks");
    let numbers = bounds(cx, "settings-row-line-numbers");
    assert!(length.top() < row.top() && row.top() < numbers.top());
    click_on(cx, "settings-strict-line-breaks");
    assert_eq!(saved(&setup)["strict_line_breaks"], true);
    assert_eq!(strict(cx), [true; 2]);
    assert!(cx.read(|app| view.read(app).strict_line_breaks_for_test()));
    press(cx, "escape");
    press(cx, "secondary-n");
    assert_eq!(strict(cx), [true; 3]);
    press(cx, "secondary-p");
    cx.simulate_input("Split right");
    repaint(cx);
    press(cx, "enter");
    assert_eq!(strict(cx), [true; 4]);

    open_settings(cx, &setup);
    section(cx, "editor");
    reveal(cx, "settings-row-strict-line-breaks");
    click_on(cx, "settings-strict-line-breaks");
    press(cx, "escape");
    assert_eq!(saved(&setup)["strict_line_breaks"], false);
    assert_eq!(strict(cx), [false; 4]);
}

#[gpui::test]
fn indent_width_buttons_reach_every_note(cx: &mut TestAppContext) {
    let files = [("a.md", "one"), ("b.md", "two")];
    let (setup, cx) = setup_from(cx, &files, &["a.md", "b.md"], Some(json!({"indent_visual_width": 15})));
    let widths = |cx: &VisualTestContext| cx.read(|app| setup.workspace.read(app).note_tab_widths_for_test(app));
    assert_eq!(widths(cx), [15; 2]);
    let view = open_settings(cx, &setup);
    section(cx, "editor");
    reveal(cx, "settings-row-indent-visual-width");
    let tabs = bounds(cx, "settings-row-indent-with-tabs");
    let row = bounds(cx, "settings-row-indent-visual-width");
    assert!(tabs.top() < row.top());
    let check = |cx: &mut VisualTestContext, width: u8| {
        assert_eq!(saved(&setup)["indent_visual_width"], width);
        assert_eq!(cx.read(|app| view.read(app).indent_visual_width_for_test()), width);
        assert!(cx.debug_bounds("settings-indent-width-value").is_some());
        assert_eq!(widths(cx), [width; 2]);
    };
    click_on(cx, "settings-indent-width-more");
    check(cx, 16);
    click_on(cx, "settings-indent-width-more");
    check(cx, 17);
    for width in (1..17).rev() {
        click_on(cx, "settings-indent-width-less");
        check(cx, width);
    }
    click_on(cx, "settings-indent-width-less");
    check(cx, 1);

    press(cx, "escape");
    press(cx, "secondary-n");
    assert_eq!(widths(cx), [1; 3]);
    press(cx, "secondary-p");
    cx.simulate_input("Split right");
    repaint(cx);
    press(cx, "enter");
    assert_eq!(widths(cx), [1; 4]);
}

#[gpui::test]
fn vim_keys_is_the_last_editor_row_and_reaches_open_and_new_notes(cx: &mut TestAppContext) {
    let files = [("a.md", "one"), ("b.md", "two")];
    let (setup, cx) = setup(cx, &files, &["a.md", "b.md"]);
    let vim = |cx: &VisualTestContext| cx.read(|app| setup.workspace.read(app).note_vim_keys_for_test(app));
    assert_eq!(vim(cx), [false; 2]);
    let view = open_settings(cx, &setup);
    section(cx, "editor");
    let rows = view.update(cx, |view, cx| view.editor_rows_for_test(cx));
    assert_eq!(rows.last(), Some(&"vim-keys"));
    reveal(cx, "settings-row-vim-keys");
    let width = bounds(cx, "settings-row-indent-visual-width");
    let row = bounds(cx, "settings-row-vim-keys");
    assert!(width.top() < row.top());
    click_on(cx, "settings-vim-keys");
    assert_eq!(saved(&setup)["vim_keys"], true);
    assert_eq!(vim(cx), [true; 2]);
    assert!(cx.read(|app| view.read(app).vim_keys_for_test()));
    press(cx, "escape");
    press(cx, "secondary-n");
    assert_eq!(vim(cx), [true; 3]);
    press(cx, "secondary-p");
    cx.simulate_input("Split right");
    repaint(cx);
    press(cx, "enter");
    assert_eq!(vim(cx), [true; 4]);

    open_settings(cx, &setup);
    section(cx, "editor");
    reveal(cx, "settings-row-vim-keys");
    click_on(cx, "settings-vim-keys");
    press(cx, "escape");
    assert_eq!(saved(&setup)["vim_keys"], false);
    assert_eq!(vim(cx), [false; 4]);
}

#[gpui::test]
fn vim_keys_in_the_file_reach_a_note_from_its_first_frame(cx: &mut TestAppContext) {
    let files = [("a.md", "one")];
    let (setup, cx) = setup_from(cx, &files, &["a.md"], Some(json!({"vim_keys": true})));
    let vim = |cx: &VisualTestContext| cx.read(|app| setup.workspace.read(app).note_vim_keys_for_test(app));
    assert_eq!(vim(cx), [true]);
    press(cx, "secondary-p");
    cx.simulate_input("Split right");
    repaint(cx);
    press(cx, "enter");
    assert_eq!(vim(cx), [true; 2]);
    press(cx, "secondary-n");
    assert_eq!(vim(cx), [true; 3]);
}

#[gpui::test]
fn convert_pasted_html_sits_after_indent_width_and_reaches_every_note(cx: &mut TestAppContext) {
    install_html(cx);
    let files = [("a.md", "one"), ("b.md", "two")];
    let (setup, cx) = setup(cx, &files, &["a.md", "b.md"]);
    let convert = |cx: &VisualTestContext| cx.read(|app| setup.workspace.read(app).note_html_paste_for_test(app));
    assert_eq!(convert(cx), [true; 2]);
    let view = open_settings(cx, &setup);
    section(cx, "editor");
    reveal(cx, "settings-row-convert-pasted-html");
    let width = bounds(cx, "settings-row-indent-visual-width");
    let row = bounds(cx, "settings-row-convert-pasted-html");
    let vim = bounds(cx, "settings-row-vim-keys");
    assert!(width.top() < row.top() && row.top() < vim.top());
    click_on(cx, "settings-convert-pasted-html");
    assert_eq!(saved(&setup)["convert_pasted_html"], false);
    assert_eq!(convert(cx), [false; 2]);
    assert!(!cx.read(|app| view.read(app).convert_pasted_html_for_test()));
    press(cx, "escape");
    press(cx, "secondary-n");
    assert_eq!(convert(cx), [false; 3]);
    press(cx, "secondary-p");
    cx.simulate_input("Split right");
    repaint(cx);
    press(cx, "enter");
    assert_eq!(convert(cx), [false; 4]);

    open_settings(cx, &setup);
    section(cx, "editor");
    reveal(cx, "settings-row-convert-pasted-html");
    click_on(cx, "settings-convert-pasted-html");
    press(cx, "escape");
    assert_eq!(saved(&setup)["convert_pasted_html"], true);
    assert_eq!(convert(cx), [true; 4]);
}

#[gpui::test]
fn a_paste_of_html_becomes_markdown_until_the_option_is_turned_off(cx: &mut TestAppContext) {
    install_html(cx);
    let (setup, cx) = setup(cx, &[("a.md", "")], &["a.md"]);
    cx.update(|_, app| app.write_to_clipboard(ClipboardItem::new_string("plain".to_owned())));
    press(cx, "secondary-v");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("# Title"));

    open_settings(cx, &setup);
    section(cx, "editor");
    reveal(cx, "settings-row-convert-pasted-html");
    click_on(cx, "settings-convert-pasted-html");
    assert_eq!(saved(&setup)["convert_pasted_html"], false);
    press(cx, "escape");
    press(cx, "secondary-v");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("# Titleplain"));
}

#[gpui::test]
fn convert_pasted_html_in_the_file_keeps_a_note_from_converting_at_its_first_frame(cx: &mut TestAppContext) {
    install_html(cx);
    let (setup, cx) = setup_from(cx, &[("a.md", "")], &["a.md"], Some(json!({"convert_pasted_html": false})));
    let convert = |cx: &VisualTestContext| cx.read(|app| setup.workspace.read(app).note_html_paste_for_test(app));
    assert_eq!(convert(cx), [false]);
    cx.update(|_, app| app.write_to_clipboard(ClipboardItem::new_string("<h1>Title</h1>".to_owned())));
    press(cx, "secondary-v");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("<h1>Title</h1>"));
    press(cx, "secondary-p");
    cx.simulate_input("Split right");
    repaint(cx);
    press(cx, "enter");
    assert_eq!(convert(cx), [false; 2]);
    press(cx, "secondary-n");
    assert_eq!(convert(cx), [false; 3]);
}

#[gpui::test]
fn without_an_installed_reader_paste_never_converts(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", "")], &["a.md"]);
    let convert = |cx: &VisualTestContext| cx.read(|app| setup.workspace.read(app).note_html_paste_for_test(app));
    assert_eq!(convert(cx), [false]);
    cx.update(|_, app| app.write_to_clipboard(ClipboardItem::new_string("<h1>Title</h1>".to_owned())));
    press(cx, "secondary-v");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("<h1>Title</h1>"));
}

#[gpui::test]
fn the_window_frame_is_the_last_interface_row_and_saves_both_styles(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    let view = open_settings(cx, &setup);
    section(cx, "interface");
    let interface = view.update(cx, |view, cx| view.interface_rows_for_test(cx));
    assert_eq!(interface.last(), Some(&"window-frame"));
    reveal(cx, "settings-row-window-frame");
    click_on(cx, "settings-frame-native");
    assert_eq!(saved(&setup)["window_frame"], "native");
    click_on(cx, "settings-frame-custom");
    assert_eq!(saved(&setup)["window_frame"], "custom");
}

#[gpui::test]
fn link_format_reaches_suggestions_and_unlinked_mentions(cx: &mut TestAppContext) {
    let files = [
        ("topics/Topic.md", ""),
        ("notes/from.md", ""),
        ("phrases/A.md", "Before Topic after\n"),
        ("phrases/B.md", "Before Topic after\n"),
    ];
    let (setup, cx) = setup(cx, &files, &["topics/Topic.md", "notes/from.md"]);
    for (format, spelling, mentioned_in) in [
        ("shortest", "Topic", None),
        ("relative", "../topics/Topic", Some("phrases/A.md")),
        ("absolute", "topics/Topic", Some("phrases/B.md")),
    ] {
        open_settings(cx, &setup);
        section(cx, "files");
        reveal(cx, "settings-row-link-format");
        click_on(cx, &format!("settings-link-format-{format}"));
        assert_eq!(saved(&setup)["link_format"], format);
        press(cx, "escape");
        press(cx, "secondary-2");
        press(cx, "secondary-a backspace");
        for input in ["[", "[", "t", "o"] {
            cx.simulate_input(input);
            repaint(cx);
        }
        press(cx, "enter");
        let link = format!("[[{spelling}]]");
        assert_eq!(text(cx, &setup.workspace).as_deref(), Some(link.as_str()));

        if let Some(mentioned_in) = mentioned_in {
            press(cx, "secondary-1");
            if cx.debug_bounds("unlinked-link-1").is_none() {
                click_on(cx, "unlinked-heading");
            }
            click_on(cx, "unlinked-link-1");
            advance(cx, 1100);
            assert_eq!(disk(&setup.fixture, mentioned_in), format!("Before [[{spelling}|Topic]] after\n"));
        }
    }
}

fn type_suggestion(cx: &mut VisualTestContext, input: &str) {
    for key in input.chars() {
        cx.simulate_input(&key.to_string());
        repaint(cx);
    }
}

#[gpui::test]
fn use_wikilinks_changes_generated_links_and_one_undo_restores_the_query(cx: &mut TestAppContext) {
    let files = [
        ("topics/Topic.md", "## Heading\nneedle"),
        ("notes/from.md", ""),
        ("assets/picture.png", ""),
        ("phrases/A.md", "Before Topic after\n"),
        ("phrases/B.md", "Before Topic after\n"),
    ];
    let (setup, cx) = setup(cx, &files, &["topics/Topic.md", "notes/from.md"]);
    for (wiki, mentioned_in) in [(false, "phrases/A.md"), (true, "phrases/B.md")] {
        open_settings(cx, &setup);
        section(cx, "files");
        reveal(cx, "settings-row-use-wikilinks");
        click_on(cx, "settings-use-wikilinks");
        assert_eq!(saved(&setup)["use_wikilinks"], wiki);
        press(cx, "escape");
        press(cx, "secondary-2");
        for (input, wiki_text, markdown, file) in [
            ("[[to", "[[Topic]]", "[Topic](Topic.md)", "topics/Topic.md"),
            ("[[Topic#He", "[[Topic#Heading]]", "[Topic](Topic.md#Heading)", "topics/Topic.md"),
            ("![[pic", "![[picture.png]]", "![picture.png](picture.png)", "assets/picture.png"),
        ] {
            press(cx, "secondary-a backspace");
            type_suggestion(cx, input);
            let typed = text(cx, &setup.workspace);
            press(cx, "enter");
            let generated = text(cx, &setup.workspace).expect("the edited note");
            assert_eq!(generated, if wiki { wiki_text } else { markdown });
            let parsed = olivin_markdown::parse(&generated);
            assert_eq!(parsed.links.len(), 1);
            let link = &parsed.links[0];
            assert_eq!(link.embed, input.starts_with('!'));
            assert_eq!(link.heading.as_deref(), input.contains('#').then_some("Heading"));
            cx.read(|app| {
                let index = setup.workspace.read(app).session_for_test().index();
                assert_eq!(index.resolve(&link.target, &path("notes/from.md")), Some(&path(file)));
            });
            press(cx, "secondary-z");
            assert_eq!(text(cx, &setup.workspace), typed);
        }
        press(cx, "secondary-a backspace");
        press(cx, "secondary-1");
        if !wiki {
            click_on(cx, "unlinked-heading");
        }
        click_on(cx, "unlinked-link-1");
        advance(cx, 1100);
        let mention = if wiki { "[[Topic]]" } else { "[Topic](Topic.md)" };
        assert_eq!(disk(&setup.fixture, mentioned_in), format!("Before {mention} after\n"));

        click_on(cx, "search-toggle");
        cx.simulate_input("needle");
        repaint(cx);
        click_on(cx, "search-more");
        click_on(cx, "search-more-copy");
        let copied = cx.update(|_, app| app.read_from_clipboard().and_then(|item| item.text()));
        assert_eq!(copied.as_deref(), Some(if wiki { "- [[topics/Topic]]\n" } else { "- [Topic](Topic.md)\n" }));
        click_on(cx, "search-toggle");
    }
}

#[gpui::test]
fn excluded_files_refresh_open_views_and_move_to_the_end_of_file_pickers(cx: &mut TestAppContext) {
    let files = [
        ("Topic.md", "[[Archive/Match]] [[Visible/Matchmore]]"),
        ("Archive/Match.md", "Topic needle"),
        ("Visible/Matchmore.md", "Topic needle"),
    ];
    let (setup, cx) = setup(cx, &files, &["Topic.md"]);
    cx.update(|window, _| window.activate_window());
    let check_search = |cx: &VisualTestContext, expected| {
        cx.read(|app| {
            let panel = setup.workspace.read(app).search_for_test().expect("the search stays open");
            assert_eq!(panel.read(app).count_for_test().as_deref(), Some(expected));
        });
    };
    let check_graph = |cx: &VisualTestContext, included| {
        cx.read(|app| {
            let workspace = setup.workspace.read(app);
            let nodes = workspace.graph_ids_for_test();
            let edges = workspace.graph_edges_for_test();
            assert_eq!(nodes.contains(&"Archive/Match.md".into()), included, "{nodes:?}");
            assert_eq!(edges.contains(&("Archive/Match.md".into(), "Topic.md".into())), included);
            assert!(edges.contains(&("Topic.md".into(), "Visible/Matchmore.md".into())));
        });
    };
    let check_mentions = |cx: &VisualTestContext, expected, archived| {
        cx.read(|app| {
            let workspace = setup.workspace.read(app);
            let (count, rows) = workspace.links_for_test().read(app).unlinked_for_test().expect("open mentions");
            assert_eq!(count, expected);
            assert_eq!(rows.contains(&"Match".into()), archived);
        });
    };
    click_on(cx, "Graph");
    check_graph(cx, true);
    press(cx, "secondary-1");
    click_on(cx, "unlinked-heading");
    check_mentions(cx, 2, true);
    click_on(cx, "search-toggle");
    cx.simulate_input("needle");
    repaint(cx);
    check_search(cx, "2 notes");

    let settings = open_settings(cx, &setup);
    section(cx, "files");
    reveal(cx, "settings-row-excluded-files");
    type_in(cx, "excluded-files", " /Archive/, \\Other\\Folder\\ , Archive, ,, ");
    assert_eq!(config_file(&setup)["excluded"], json!(["Archive", "Other/Folder"]));
    let field = |cx: &VisualTestContext, settings: &Entity<SettingsView>| {
        cx.read(|app| settings.read(app).text(FieldId::ExcludedFiles, app))
    };
    assert_eq!(field(cx, &settings), "Archive, Other/Folder");
    press(cx, "escape");
    check_mentions(cx, 1, false);
    check_search(cx, "1 note");
    check_graph(cx, false);
    press(cx, "secondary-2");
    click_on(cx, "graph-controls");
    click_on(cx, "graph-note");
    check_graph(cx, false);
    click_on(cx, "graph-controls");
    press(cx, "secondary-1");

    let switch_to = |cx: &mut VisualTestContext, keys, expected| {
        press(cx, "secondary-o");
        cx.simulate_input("Match");
        repaint(cx);
        press(cx, keys);
        assert_eq!(active_path(cx, &setup.workspace).as_deref(), Some(expected));
        press(cx, "secondary-1");
    };
    let take_link = |cx: &mut VisualTestContext, keys, spelling| {
        press(cx, "end");
        type_suggestion(cx, "\n[[Match");
        press(cx, keys);
        assert!(text(cx, &setup.workspace).expect("Topic note").ends_with(spelling));
        press(cx, "secondary-a");
        cx.simulate_input(files[0].1);
        repaint(cx);
    };
    switch_to(cx, "enter", "Visible/Matchmore.md");
    switch_to(cx, "down enter", "Archive/Match.md");
    take_link(cx, "enter", "[[Matchmore]]");
    take_link(cx, "down enter", "[[Match]]");

    let settings = open_settings(cx, &setup);
    section(cx, "files");
    reveal(cx, "settings-row-excluded-files");
    assert_eq!(field(cx, &settings), "Archive, Other/Folder");
    click_on(cx, "settings-field-excluded-files");
    press(cx, "secondary-a");
    press(cx, "backspace");
    assert_eq!(field(cx, &settings), "");
    click_on(cx, "settings-field-search"); // Commit on blur, not Enter.
    assert!(config_file(&setup).get("excluded").is_none());
    press(cx, "escape");
    check_search(cx, "2 notes");
    check_mentions(cx, 2, true);
    check_graph(cx, true);
    switch_to(cx, "enter", "Archive/Match.md");
    take_link(cx, "enter", "[[Match]]");
}

#[gpui::test]
fn all_file_types_filters_the_tree_switcher_and_link_suggestions(cx: &mut TestAppContext) {
    let known = ["NoteMatch.md", "BoardMatch.canvas", "BaseMatch.base", "PictureMatch.png"];
    let (setup, cx) = setup(
        cx,
        &[
            ("main.md", ""),
            (known[0], ""),
            (known[1], ""),
            (known[2], ""),
            (known[3], ""),
            ("Misc/UnknownMatch.xyz", ""),
        ],
        &["main.md"],
    );
    let folder = row_of(cx, &setup.workspace, "Misc");
    click_on(cx, &folder);
    let take_link = |cx: &mut VisualTestContext, query, expected| {
        press(cx, "secondary-a backspace");
        type_suggestion(cx, query);
        press(cx, "enter");
        let actual = text(cx, &setup.workspace).unwrap();
        assert!(actual.ends_with(expected), "{actual:?}");
    };
    let check = |cx: &mut VisualTestContext, all| {
        cx.read(|app| {
            let workspace = setup.workspace.read(app);
            let rows = workspace.sidebar_for_test().read(app).rows_for_test();
            for path in known.into_iter().chain(["Misc"]) {
                assert!(rows.iter().any(|row| row == path), "{rows:?}");
            }
            assert_eq!(rows.iter().any(|row| row == "Misc/UnknownMatch.xyz"), all);
            assert!(
                workspace
                    .session_for_test()
                    .entries()
                    .iter()
                    .any(|entry| entry.path.as_str() == "Misc/UnknownMatch.xyz")
            );
        });
        press(cx, "secondary-o");
        cx.simulate_input("Match");
        repaint(cx);
        let count = cx.read(|app| setup.workspace.read(app).switcher_for_test().unwrap().read(app).count_for_test());
        assert_eq!(count, known.len() + usize::from(all));
        press(cx, "escape secondary-1");
        take_link(cx, "[[UnknownMatch", if all { "UnknownMatch.xyz]]" } else { "[[UnknownMatch\n]]" });
    };
    check(cx, true);
    for all in [false, true] {
        open_settings(cx, &setup);
        section(cx, "files");
        reveal(cx, "settings-row-all-file-types");
        click_on(cx, "settings-all-file-types");
        assert_eq!(saved(&setup)["all_file_types"], all);
        press(cx, "escape");
        check(cx, all);
        if !all {
            for (query, expected) in [
                ("[[NoteMatch", "[[NoteMatch]]"),
                ("[[BoardMatch", "[[BoardMatch.canvas]]"),
                ("[[BaseMatch", "[[BaseMatch.base]]"),
                ("[[PictureMatch", "[[PictureMatch.png]]"),
            ] {
                take_link(cx, query, expected);
            }
        }
    }
}

#[gpui::test]
fn update_links_controls_renames_in_the_file_tree(cx: &mut TestAppContext) {
    let files = [("a.md", "one"), ("b.md", "two"), ("links.md", "see [[a]] and [[b]]")];
    let (setup, cx) = setup_from(cx, &files, &["a.md"], Some(json!({"update_links": false})));
    let rename = |cx: &mut VisualTestContext, old, new| {
        right_click(cx, &row_of(cx, &setup.workspace, old));
        click_on(cx, "menu-item-9");
        cx.simulate_input(new);
        repaint(cx);
        press(cx, "enter");
        assert!(setup.fixture.root.join(format!("{new}.md")).is_file());
    };
    rename(cx, "a.md", "z");
    assert_eq!(disk(&setup.fixture, "links.md"), "see [[a]] and [[b]]");

    open_settings(cx, &setup);
    section(cx, "files");
    reveal(cx, "settings-row-update-links");
    for enabled in [true, false, true] {
        click_on(cx, "settings-update-links");
        assert_eq!(saved(&setup)["update_links"], enabled);
    }
    press(cx, "escape");
    rename(cx, "b.md", "y");
    assert_eq!(disk(&setup.fixture, "links.md"), "see [[a]] and [[y]]");
}

#[gpui::test]
fn new_notes_go_where_the_setting_says(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "files");
    click_on(cx, "settings-new-same");
    assert_eq!(config(cx, &setup).new_notes, NewNotePlace::SameFolder);
    press(cx, "escape");
    open_settings(cx, &setup);
    section(cx, "files");
    click_on(cx, "settings-new-folder");
    type_in(cx, "new-folder", "Inbox");
    assert_eq!(config_file(&setup)["new_notes"], json!({"place": "folder", "folder": "Inbox"}));
    assert_eq!(config(cx, &setup).new_notes, NewNotePlace::Folder(crate::ui_tests::path("Inbox")));
    press(cx, "escape");
    let view = open_settings(cx, &setup);
    section(cx, "files");
    assert_eq!(view.read_with(cx, |v, cx| v.text(FieldId::NewFolder, cx)), "Inbox");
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
    reveal(cx, "settings-row-deleted-files");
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
    press(cx, "escape");
    open_settings(cx, &setup);
    section(cx, "files");
    click_on(cx, "settings-attachments-sub");
    type_in(cx, "attachments-sub", "assets");
    assert_eq!(config(cx, &setup).attachments, AttachmentPlace::Subfolder("assets".into()));
    press(cx, "escape");
    let view = open_settings(cx, &setup);
    section(cx, "files");
    assert_eq!(view.read_with(cx, |v, cx| v.text(FieldId::AttachSub, cx)), "assets");
    click_on(cx, "settings-attachments-folder");
    type_in(cx, "attachments-folder", "Files/Images");
    assert_eq!(config(cx, &setup).attachments, AttachmentPlace::Folder(crate::ui_tests::path("Files/Images")));
    assert_eq!(config_file(&setup)["attachments"], json!({"place": "folder", "folder": "Files/Images"}));
    press(cx, "escape");
    let view = open_settings(cx, &setup);
    section(cx, "files");
    assert_eq!(view.read_with(cx, |v, cx| v.text(FieldId::AttachFolder, cx)), "Files/Images");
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
    assert!(titles.contains(&"toolbar:to-table") && titles.contains(&"toolbar:to-list"));
    let mut tabs = titles.iter().filter(|id| {
        !matches!(
            **id,
            "toolbar:to-table" | "toolbar:to-list" | "editor:insert-table" | "kanban:view-table" | "agent:open-tab"
        )
    });
    assert_eq!(tabs.clone().count(), 23);
    assert!(tabs.all(|id| id.starts_with("workspace:") || *id == "bookmarks:bookmark-current-view"), "{titles:?}");

    press(cx, "secondary-a");
    cx.simulate_input("shift");
    repaint(cx);
    let found: Vec<_> = rows(cx, &view).iter().map(|row| row.0).collect();
    assert_eq!(
        found,
        [
            "file:new-whiteboard",
            "terminal:open",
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
    section(cx, "editor");
    click_on(cx, "settings-mode-reading");
    assert_eq!(editor_modes(cx, &setup.workspace), [Mode::Reading]);
    assert_eq!(saved(&setup)["editor_mode"], "reading");
}

struct AgentsSetup {
    setup: Setup,
    agents_file: PathBuf,
}

fn setup_agents(cx: &mut TestAppContext) -> (AgentsSetup, &mut VisualTestContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    cx.update(|window, _| window.activate_window());
    let agents_file = setup.fixture.dir.path().join("agents.json");
    setup.workspace.update(cx, |workspace, cx| workspace.set_agents_file(agents_file.clone(), cx));
    repaint(cx);
    (AgentsSetup { setup, agents_file }, cx)
}

fn open_agents_section(cx: &mut VisualTestContext, setup: &AgentsSetup) -> Entity<SettingsView> {
    let view = open_settings(cx, &setup.setup);
    section(cx, "agents");
    view
}

fn scroll_settings_body(cx: &mut VisualTestContext, dy: f32) {
    scroll_settings(cx, "settings-body", dy);
}

pub(crate) fn scroll_settings(cx: &mut VisualTestContext, area: &str, dy: f32) {
    let position = bounds(cx, area).center();
    cx.simulate_event(ScrollWheelEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
    });
    repaint(cx);
}

/// Scrolls the settings body until the row is inside it: a page longer than the modal
/// keeps painting the rows below the fold, but a click there reaches nothing.
pub(crate) fn reveal(cx: &mut VisualTestContext, key: &str) {
    for _ in 0..10 {
        let body = bounds(cx, "settings-body");
        let center = bounds(cx, key).center();
        if body.contains(&center) {
            return;
        }
        let dy = if center.y < body.origin.y { 400. } else { -400. };
        scroll_settings_body(cx, dy);
    }
}

#[gpui::test]
fn the_agents_page_is_always_there_and_its_profiles_need_a_profiles_file(cx: &mut TestAppContext) {
    let (plain, cx) = setup(cx, &[], &[]);
    let view = open_settings(cx, &plain);
    assert!(!cx.read(|app| view.read(app).has_agents_section_for_test()));
    // The card "Agent window" needs no profiles file (`settings_agent_window.rs`).
    assert!(cx.debug_bounds("settings-section-agents").is_some());
    press(cx, "escape");

    let agents_file = plain.fixture.dir.path().join("agents.json");
    plain.workspace.update(cx, |workspace, cx| workspace.set_agents_file(agents_file, cx));
    repaint(cx);
    let view = open_settings(cx, &plain);
    assert!(cx.read(|app| view.read(app).has_agents_section_for_test()));
    section(cx, "agents");
    assert_eq!(cx.read(|app| view.read(app).section_for_test()), Section::Agents);
}

#[gpui::test]
fn agents_switch_starts_and_stops_the_server_and_seeds_starter_profile(cx: &mut TestAppContext) {
    let (agents, cx) = setup_agents(cx);
    let view = open_agents_section(cx, &agents);
    assert!(cx.read(|app| agents.setup.workspace.read(app).agent_port_for_test()).is_none());
    assert_eq!(cx.read(|app| view.read(app).agent_status_for_test()), (None, None));

    // Turning on with no profiles creates the starter profile and starts the server.
    click_on(cx, "settings-agents-enabled");
    let on_disk = Agents::load_from(&agents.agents_file);
    assert!(on_disk.enabled);
    assert_eq!(on_disk.profiles.len(), 1);
    assert_eq!(on_disk.profiles[0].name, "default");
    assert_eq!(on_disk.profiles[0].allow, ["@read"]);
    assert_eq!(on_disk.profiles[0].otherwise, Otherwise::Ask);

    let port = cx.read(|app| agents.setup.workspace.read(app).agent_port_for_test()).expect("server running");
    assert_eq!(cx.read(|app| view.read(app).agent_status_for_test()), (Some(port), None));

    // Turning off stops the server while keeping the profiles.
    click_on(cx, "settings-agents-enabled");
    let after_off = Agents::load_from(&agents.agents_file);
    assert!(!after_off.enabled);
    assert_eq!(after_off.profiles.len(), 1);
    assert_eq!(after_off.profiles[0].name, "default");
    assert!(cx.read(|app| agents.setup.workspace.read(app).agent_port_for_test()).is_none());
    assert_eq!(cx.read(|app| view.read(app).agent_status_for_test()), (None, None));
}

#[gpui::test]
fn agents_profile_name_writes_at_enter_and_blur_and_rejects_empty_and_duplicate(cx: &mut TestAppContext) {
    let (agents, cx) = setup_agents(cx);
    let mut initial = Agents::starter().expect("starter");
    initial.enabled = false;
    let mut second = Agents::starter().expect("second").profiles.remove(0);
    second.name = "other".to_owned();
    initial.profiles.push(second);
    initial.save_to(&agents.agents_file).expect("save initial");

    let view = open_agents_section(cx, &agents);
    type_in(cx, "agent-name-0", "assistant");
    assert!(!cx.read(|app| view.read(app).agent_name_error_for_test(0)));
    assert_eq!(Agents::load_from(&agents.agents_file).profiles[0].name, "assistant");

    // Empty name is refused and not written.
    type_in(cx, "agent-name-0", "");
    assert!(cx.read(|app| view.read(app).agent_name_error_for_test(0)));
    assert_eq!(Agents::load_from(&agents.agents_file).profiles[0].name, "assistant");

    // Duplicate name is refused and not written.
    type_in(cx, "agent-name-0", "other");
    assert!(cx.read(|app| view.read(app).agent_name_error_for_test(0)));
    assert_eq!(Agents::load_from(&agents.agents_file).profiles[0].name, "assistant");

    // Valid rename committed by losing focus (blur).
    click_on(cx, "settings-field-agent-name-0");
    press(cx, "secondary-a");
    cx.simulate_input("helper");
    repaint(cx);
    click_on(cx, "settings-field-agent-rule-0-allow");
    assert_eq!(Agents::load_from(&agents.agents_file).profiles[0].name, "helper");
    assert!(!cx.read(|app| view.read(app).agent_name_error_for_test(0)));
}

#[gpui::test]
fn agents_copy_token_puts_token_on_clipboard_without_drawing_it(cx: &mut TestAppContext) {
    let (agents, cx) = setup_agents(cx);
    let mut initial = Agents::starter().expect("starter");
    initial.enabled = false;
    initial.save_to(&agents.agents_file).expect("save initial");
    let token = initial.profiles[0].token.clone();

    let view = open_agents_section(cx, &agents);
    let drawn = cx.read(|app| view.read(app).agent_drawn_texts_for_test(app));
    assert!(drawn.iter().all(|text| !text.contains(&token)), "the page must never draw a token");

    click_on(cx, "settings-agent-copy-0");
    let clipboard = cx.update(|_, app| app.read_from_clipboard().and_then(|item| item.text()));
    assert!(clipboard.as_deref() == Some(token.as_str()), "clipboard holds the profile token");
}

#[gpui::test]
fn agents_new_token_writes_another_token(cx: &mut TestAppContext) {
    let (agents, cx) = setup_agents(cx);
    let mut initial = Agents::starter().expect("starter");
    initial.enabled = false;
    initial.save_to(&agents.agents_file).expect("save initial");
    let before = initial.profiles[0].token.clone();

    open_agents_section(cx, &agents);
    click_on(cx, "settings-agent-rotate-0");

    let after = Agents::load_from(&agents.agents_file).profiles[0].token.clone();
    assert!(after != before, "a new token replaced the old one");
    assert!(after.len() >= 32, "new token has full length");
}

#[gpui::test]
fn agents_remove_needs_two_clicks_and_resets_when_pointer_leaves(cx: &mut TestAppContext) {
    let (agents, cx) = setup_agents(cx);
    let mut initial = Agents::starter().expect("starter");
    initial.enabled = false;
    initial.save_to(&agents.agents_file).expect("save initial");

    let view = open_agents_section(cx, &agents);
    let remove_pos = bounds(cx, "settings-agent-remove-0").center();
    cx.simulate_mouse_move(remove_pos, None, Modifiers::none());
    repaint(cx);
    click_on(cx, "settings-agent-remove-0");
    assert!(cx.read(|app| view.read(app).agent_confirm_remove_for_test(0)));
    assert_eq!(Agents::load_from(&agents.agents_file).profiles.len(), 1);

    // Moving the pointer outside the profile block resets the confirmation.
    let outside = bounds(cx, "settings-agents-enabled").center();
    cx.simulate_mouse_move(outside, None, Modifiers::none());
    repaint(cx);
    assert!(!cx.read(|app| view.read(app).agent_confirm_remove_for_test(0)));
    assert_eq!(Agents::load_from(&agents.agents_file).profiles.len(), 1);

    // Clicking twice in place removes the profile.
    cx.simulate_mouse_move(remove_pos, None, Modifiers::none());
    repaint(cx);
    click_on(cx, "settings-agent-remove-0");
    assert!(cx.read(|app| view.read(app).agent_confirm_remove_for_test(0)));
    assert_eq!(Agents::load_from(&agents.agents_file).profiles.len(), 1);
    click_on(cx, "settings-agent-remove-0");
    assert!(Agents::load_from(&agents.agents_file).profiles.is_empty());
}

#[gpui::test]
fn renaming_a_replaced_agent_reloads_the_new_profile_instead(cx: &mut TestAppContext) {
    let (agents, cx) = setup_agents(cx);
    let mut initial = Agents::starter().unwrap();
    initial.enabled = false;
    initial.save_to(&agents.agents_file).unwrap();
    let view = open_agents_section(cx, &agents);
    let mut replacement = Agents::starter().unwrap();
    replacement.enabled = false;
    replacement.profiles[0].name = "replacement".into();
    replacement.save_to(&agents.agents_file).unwrap();
    type_in(cx, "agent-name-0", "stale");
    assert_eq!(Agents::load_from(&agents.agents_file).profiles[0].name, "replacement");
    assert!(cx.read(|app| view.read(app).agent_drawn_texts_for_test(app)).iter().any(|s| s == "replacement"));
}

#[gpui::test]
fn agents_remove_does_not_remove_a_replacement_profile(cx: &mut TestAppContext) {
    let (agents, cx) = setup_agents(cx);
    let mut initial = Agents::starter().expect("starter");
    initial.enabled = false;
    initial.save_to(&agents.agents_file).expect("save initial");
    let view = open_agents_section(cx, &agents);

    click_on(cx, "settings-agent-remove-0");
    assert!(cx.read(|app| view.read(app).agent_confirm_remove_for_test(0)));

    let mut replacement = Agents::starter().expect("replacement");
    replacement.enabled = false;
    replacement.profiles[0].name = "replacement".to_owned();
    replacement.save_to(&agents.agents_file).expect("replace profiles file");

    click_on(cx, "settings-agent-remove-0");
    let saved = Agents::load_from(&agents.agents_file);
    assert_eq!(saved.profiles.len(), 1);
    assert_eq!(saved.profiles[0].name, "replacement");
    assert!(saved.profiles[0].token == replacement.profiles[0].token, "replacement token must not change");
}

#[gpui::test]
fn agents_add_profile_names_agent_and_agent_2(cx: &mut TestAppContext) {
    let (agents, cx) = setup_agents(cx);
    open_agents_section(cx, &agents);

    click_on(cx, "settings-agents-add");
    let first = Agents::load_from(&agents.agents_file);
    assert_eq!(first.profiles.len(), 1);
    assert_eq!(first.profiles[0].name, "agent");
    assert_eq!(first.profiles[0].allow, ["@read"]);
    assert_eq!(first.profiles[0].otherwise, Otherwise::Ask);

    scroll_settings_body(cx, -400.);
    click_on(cx, "settings-agents-add");
    let second = Agents::load_from(&agents.agents_file);
    let names: Vec<_> = second.profiles.iter().map(|profile| profile.name.as_str()).collect();
    assert_eq!(names, ["agent", "agent-2"]);
}

#[gpui::test]
fn agents_rules_add_validate_deduplicate_and_remove(cx: &mut TestAppContext) {
    let (agents, cx) = setup_agents(cx);
    let mut initial = Agents::starter().expect("starter");
    initial.enabled = false;
    initial.save_to(&agents.agents_file).expect("save initial");

    let view = open_agents_section(cx, &agents);
    scroll_settings_body(cx, -100.);

    // Adding a valid rule by Enter writes it to that list.
    type_in(cx, "agent-rule-0-deny", "files.*(Private/**)");
    assert_eq!(Agents::load_from(&agents.agents_file).profiles[0].deny, ["files.*(Private/**)"]);
    assert_eq!(cx.read(|app| view.read(app).agent_rule_error_for_test(0, RuleList::Deny)), None);

    // Adding the same rule again does not add it twice.
    type_in(cx, "agent-rule-0-deny", "files.*(Private/**)");
    assert_eq!(Agents::load_from(&agents.agents_file).profiles[0].deny, ["files.*(Private/**)"]);

    // Refused rule shows the sentence of `check_rule` and is not written.
    let bad = "not.a.method";
    let expected_reason = check_rule(bad).expect_err("invalid rule");
    type_in(cx, "agent-rule-0-ask", bad);
    assert_eq!(cx.read(|app| view.read(app).agent_rule_error_for_test(0, RuleList::Ask)), Some(expected_reason));
    assert!(Agents::load_from(&agents.agents_file).profiles[0].ask.is_empty());

    type_in(cx, "agent-rule-0-ask", "  ");
    assert_eq!(cx.read(|app| view.read(app).agent_rule_error_for_test(0, RuleList::Ask)), None);
    type_in(cx, "agent-rule-0-ask", "files.write(Notes/**)");
    assert_eq!(Agents::load_from(&agents.agents_file).profiles[0].ask, ["files.write(Notes/**)"]);

    // Clicking the cross of a rule chip removes the rule.
    click_on(cx, "settings-agent-rule-remove-0-deny-0");
    assert!(Agents::load_from(&agents.agents_file).profiles[0].deny.is_empty());
}

#[gpui::test]
fn agents_otherwise_choice_is_written(cx: &mut TestAppContext) {
    let (agents, cx) = setup_agents(cx);
    let mut initial = Agents::starter().expect("starter");
    initial.enabled = false;
    initial.save_to(&agents.agents_file).expect("save initial");

    open_agents_section(cx, &agents);
    assert_eq!(Agents::load_from(&agents.agents_file).profiles[0].otherwise, Otherwise::Ask);

    click_on(cx, "settings-agent-otherwise-deny-0");
    assert_eq!(Agents::load_from(&agents.agents_file).profiles[0].otherwise, Otherwise::Deny);

    click_on(cx, "settings-agent-otherwise-ask-0");
    assert_eq!(Agents::load_from(&agents.agents_file).profiles[0].otherwise, Otherwise::Ask);
}

#[gpui::test]
fn agents_keeps_a_rule_written_externally_between_changes(cx: &mut TestAppContext) {
    let (agents, cx) = setup_agents(cx);
    let mut initial = Agents::starter().expect("starter");
    initial.enabled = false;
    initial.save_to(&agents.agents_file).expect("save initial");

    open_agents_section(cx, &agents);

    // First change through the page.
    type_in(cx, "agent-rule-0-allow", "files.write(Notes/**)");
    assert_eq!(Agents::load_from(&agents.agents_file).profiles[0].allow, ["@read", "files.write(Notes/**)"]);

    // Another writer (such as the server on "Always allow") adds a rule directly to the file.
    let mut external = Agents::load_from(&agents.agents_file);
    external.profiles[0].allow.push("workspace.open(Inbox.md)".to_owned());
    external.save_to(&agents.agents_file).expect("external write");

    // Second change through the page must preserve the externally added rule.
    click_on(cx, "settings-agent-otherwise-deny-0");
    let final_state = Agents::load_from(&agents.agents_file);
    assert_eq!(final_state.profiles[0].otherwise, Otherwise::Deny);
    assert_eq!(final_state.profiles[0].allow, ["@read", "files.write(Notes/**)", "workspace.open(Inbox.md)"]);
}

#[gpui::test]
fn a_second_window_follows_the_agent_switch_at_once(cx: &mut TestAppContext) {
    let (agents, cx) = setup_agents(cx);
    let second_fixture = Fixture::new(&[]);
    let mut second_registry = VaultRegistry::load_from(second_fixture.dir.path().join("vaults.json"));
    second_registry.touch(&second_fixture.root).expect("remember second vault");
    let second_window = cx.add_window(|window, cx| Root::with(opening(&second_fixture), second_registry, window, cx));
    cx.run_until_parked();
    let second_root = second_window.entity(cx).expect("second root");
    let second_workspace = workspace(cx, &second_root);
    second_workspace.update(cx, |workspace, cx| workspace.set_agents_file(agents.agents_file.clone(), cx));
    repaint(cx);

    assert!(cx.read(|app| agents.setup.workspace.read(app).agent_port_for_test()).is_none());
    assert!(cx.read(|app| second_workspace.read(app).agent_port_for_test()).is_none());

    open_agents_section(cx, &agents);
    click_on(cx, "settings-agents-enabled");

    let port_a = cx.read(|app| agents.setup.workspace.read(app).agent_port_for_test());
    let port_b = cx.read(|app| second_workspace.read(app).agent_port_for_test());
    assert!(port_a.is_some(), "first window server started");
    assert!(port_b.is_some(), "second window server started");
    assert_ne!(port_a, port_b, "each window runs its own server");

    click_on(cx, "settings-agents-enabled");
    assert!(cx.read(|app| agents.setup.workspace.read(app).agent_port_for_test()).is_none());
    assert!(cx.read(|app| second_workspace.read(app).agent_port_for_test()).is_none());
}

#[gpui::test]
fn agents_failed_start_and_failed_save_show_their_errors(cx: &mut TestAppContext) {
    // A regular file where the `run` folder must be created makes server start fail.
    let (agents, cx) = setup_agents(cx);
    fs::write(agents.setup.fixture.dir.path().join("run"), "not a folder").expect("block run dir");
    let view = open_agents_section(cx, &agents);
    click_on(cx, "settings-agents-enabled");
    let (port, server_error) = cx.read(|app| view.read(app).agent_status_for_test());
    assert!(port.is_none());
    assert!(server_error.is_some(), "failed server start shows its error");
    press(cx, "escape");

    // A directory at the profiles file path makes saving fail and keeps the file state as it is.
    let bad_file = agents.setup.fixture.dir.path().join("unwritable-agents");
    fs::create_dir(&bad_file).expect("dir at file path");
    agents.setup.workspace.update(cx, |workspace, cx| workspace.set_agents_file(bad_file, cx));
    repaint(cx);
    let view = open_agents_section(cx, &agents);
    click_on(cx, "settings-agents-enabled");
    assert!(cx.read(|app| view.read(app).agent_save_error_for_test()).is_some());
}

/// The controls of the page "Appearance", from its top to its bottom.
fn appearance_controls(cx: &VisualTestContext) -> Vec<String> {
    let mut keys = vec!["settings-theme-system".to_owned()];
    let themes: Vec<String> =
        cx.read(|app| theme_catalog(app).names().map(|name| format!("settings-theme-{name}")).collect());
    keys.extend(themes);
    keys.extend(
        Hue::ALL
            .map(Some)
            .into_iter()
            .chain([None])
            .map(|hue| format!("settings-accent-{}", hue.map_or("default", Hue::as_str))),
    );
    keys.extend(
        [
            "file-icons",
            "interface-font",
            "text-font",
            "monospace-font",
            "font-size-less",
            "font-size-value",
            "font-size-more",
            "translucent-window",
        ]
        .map(|key| format!("settings-{key}")),
    );
    keys
}

#[gpui::test]
fn the_close_button_stands_in_a_bar_and_the_page_is_cut_below_it(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "appearance");
    let bar = bounds(cx, "settings-bar");
    let close = bounds(cx, "settings-close");
    let page = bounds(cx, "settings-body");
    assert_eq!(bar.size.height, px(44.));
    assert_eq!(close.origin.y - bar.origin.y, px(12.));
    assert_eq!(bar.bottom_right().x - close.bottom_right().x, px(12.));
    assert_eq!(page.origin.y, bar.bottom_right().y, "the page starts at the lower edge of the bar");
    assert!(page.origin.y >= close.bottom_right().y, "the page starts below the close button");

    // Scroll a row of the page up to where the close button stands: the page is cut there.
    let mut passed = false;
    for _ in 0..60 {
        scroll_settings_body(cx, -10.);
        if bounds(cx, "settings-theme-dark").intersects(&close) {
            passed = true;
            break;
        }
    }
    assert!(passed, "a row of the page passes the close button");
    assert_eq!(bounds(cx, "settings-close"), close, "the bar holds the close button while the page scrolls");
    assert_eq!(bounds(cx, "settings-body"), page);
    assert!(
        bounds(cx, "settings-theme-dark").origin.y < page.origin.y,
        "the row scrolled up into the bar, where the page is cut"
    );
    for key in appearance_controls(cx) {
        let control = bounds(cx, &key);
        let top = control.origin.y.max(page.origin.y);
        let shown = control.bottom_right().y.min(page.bottom_right().y) > top;
        assert!(!shown || top >= close.bottom_right().y, "{key} lies under the close button");
    }

    click_on(cx, "settings-close");
    assert!(shown(cx, &setup).is_none(), "a click on the close button closes the settings");
}
