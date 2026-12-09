use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use gpui::{Entity, KeyBinding, Modifiers, TestAppContext, VisualTestContext, point, px};
use olivin_ui::ThemeMode;
use serde_json::json;

use crate::commands::{all, bindings, find};
use crate::keys::{self, *};
use crate::palette::key_chips;
use crate::root::Launch;
use crate::settings;
use crate::ui_tests::{Fixture, click, opening, repaint, start, switcher_shown, text, theme_mode, titles, workspace};
use crate::workspace::Workspace;

fn rows(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<Vec<(&'static str, Option<String>)>> {
    cx.read(|app| {
        let palette = workspace.read(app).palette_for_test()?.read(app);
        Some(palette.rows_for_test().iter().map(|row| (row.id, row.key.clone())).collect())
    })
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

fn query(cx: &mut VisualTestContext, text: &str) {
    press(cx, "secondary-p");
    cx.simulate_input(text);
    repaint(cx);
}

#[gpui::test]
fn the_palette_runs_a_fuzzy_match_and_remembers_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);
    assert!(rows(cx, &workspace).is_none());

    press(cx, "secondary-p");
    assert_eq!(cx.debug_bounds("palette").unwrap().size.width, px(640.));
    assert_eq!(rows(cx, &workspace).unwrap()[0].0, all()[0].id);
    cx.simulate_input("thm");
    repaint(cx);
    assert_eq!(rows(cx, &workspace).unwrap()[0].0, "app:toggle-theme");
    assert_eq!(theme_mode(cx), ThemeMode::Dark);
    press(cx, "enter");
    assert_eq!(theme_mode(cx), ThemeMode::Light);
    assert!(rows(cx, &workspace).is_none());

    press(cx, "secondary-p");
    assert_eq!(rows(cx, &workspace).unwrap()[0].0, "app:toggle-theme");
    press(cx, "secondary-p");
    assert!(rows(cx, &workspace).is_none());
}

#[gpui::test]
fn running_a_command_and_escaping_both_give_focus_back(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let launch = Launch { open: vec!["a.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);

    query(cx, "close tab");
    press(cx, "escape");
    assert!(rows(cx, &workspace).is_none());
    cx.simulate_input("z");
    repaint(cx);
    assert!(text(cx, &workspace).unwrap().contains('z'));
    assert_eq!(titles(cx, &workspace), ["a"]);

    query(cx, "new note");
    press(cx, "enter");
    assert!(rows(cx, &workspace).is_none());
    assert_eq!(titles(cx, &workspace), ["a", "Untitled"]);
    cx.simulate_input("hello");
    repaint(cx);
    assert_eq!(text(cx, &workspace).as_deref(), Some("hello"));
}

#[gpui::test]
fn the_palette_and_switcher_replace_each_other(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    press(cx, "secondary-p");
    assert!(rows(cx, &workspace).is_some());
    assert!(!switcher_shown(cx, &workspace));
    press(cx, "secondary-o");
    assert!(rows(cx, &workspace).is_none());
    assert!(switcher_shown(cx, &workspace));
    press(cx, "secondary-p");
    assert!(rows(cx, &workspace).is_some());
    assert!(!switcher_shown(cx, &workspace));
}

#[gpui::test]
fn palette_rows_respond_to_arrows_and_clicks(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    query(cx, "new");
    let listed = rows(cx, &workspace).unwrap();
    assert_eq!(listed.iter().map(|row| row.0).collect::<Vec<_>>(), ["file:new-note", "file:new-whiteboard"]);
    press(cx, "up down down enter");
    assert!(rows(cx, &workspace).is_none());
    assert_eq!(titles(cx, &workspace), ["Untitled.canvas"]);

    query(cx, "new note");
    click(cx, "palette-row-0");
    repaint(cx);
    assert!(rows(cx, &workspace).is_none());
    assert_eq!(titles(cx, &workspace), ["Untitled.canvas", "Untitled"]);

    press(cx, "secondary-p");
    cx.simulate_click(point(px(4.), px(4.)), Modifiers::none());
    repaint(cx);
    assert!(rows(cx, &workspace).is_none());
    assert_eq!(titles(cx, &workspace), ["Untitled.canvas", "Untitled"]);
}

#[gpui::test]
fn hotkeys_replace_defaults_and_survive_a_settings_save(cx: &mut TestAppContext) {
    let hotkeys = json!({
        "file:new-note": "secondary-alt-n",
        "graph:open": null,
        "no:such-command": "secondary-j",
        "workspace:close": "not a key"
    });
    let settings_dir = tempfile::tempdir().unwrap();
    let file = settings_dir.path().join("settings.json");
    fs::write(&file, json!({"hotkeys": hotkeys}).to_string()).unwrap();
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    cx.update(|_, cx| keys::apply_hotkeys(&settings::load_from(&file).hotkeys, cx));
    workspace.update(cx, |workspace, cx| workspace.set_settings_file(file.clone(), cx));
    repaint(cx);

    press(cx, "secondary-n secondary-g secondary-j");
    assert!(titles(cx, &workspace).is_empty());
    press(cx, "secondary-alt-n");
    assert_eq!(titles(cx, &workspace), ["Untitled"]);
    press(cx, "secondary-w");
    assert!(titles(cx, &workspace).is_empty());

    press(cx, "secondary-p");
    let listed: BTreeMap<_, _> = rows(cx, &workspace).unwrap().into_iter().collect();
    let new_note = listed["file:new-note"].as_deref().unwrap();
    assert_eq!(key_chips(new_note), key_chips("secondary-alt-n"));
    assert_eq!(listed["graph:open"], None);
    assert_eq!(key_chips(listed["workspace:close"].as_deref().unwrap()), key_chips("secondary-w"));
    press(cx, "escape secondary-shift-t");
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(saved["theme"], "light");
    assert_eq!(saved["hotkeys"], hotkeys);
}

#[test]
fn known_command_ids_and_default_keys_are_unique() {
    let expected = [
        "file:new-note",
        "file:new-whiteboard",
        "workspace:close",
        "workspace:next-tab",
        "workspace:previous-tab",
        "workspace:goto-tab-1",
        "workspace:goto-tab-2",
        "workspace:goto-tab-3",
        "workspace:goto-tab-4",
        "workspace:goto-tab-5",
        "workspace:goto-tab-6",
        "workspace:goto-tab-7",
        "workspace:goto-tab-8",
        "workspace:goto-tab-9",
        "app:toggle-theme",
        "app:toggle-links-panel",
        "app:go-back",
        "app:go-forward",
        "app:quit",
        "app:close-vault",
        "switcher:open",
        "global-search:open",
        "graph:open",
        "graph:toggle-mode",
        "editor:toggle-source",
        "file:rename",
        "command-palette:open",
        "app:open-settings",
        "editor:toggle-mentions",
        "editor:copy-block-link",
        "editor:copy-block-embed",
        "daily:open-today",
        "daily:open-previous",
        "daily:open-next",
        "editor:insert-template",
        "editor:insert-date",
        "editor:insert-time",
        "app:file-recovery",
    ];
    assert_eq!(all().len(), expected.len());
    for id in expected {
        assert_eq!(all().iter().filter(|command| command.id == id).count(), 1, "{id}");
        assert_eq!(find(id).unwrap().id, id);
    }
    let mut keys = BTreeSet::new();
    for key in all().iter().filter_map(|command| command.key) {
        assert!(keys.insert(key), "duplicate default key: {key}");
    }
}

#[test]
fn the_default_bindings_keep_the_original_shortcuts() {
    let bound = bindings(&BTreeMap::new());
    let originals = [
        KeyBinding::new("secondary-n", NewNote, Some(CONTEXT)),
        KeyBinding::new("secondary-shift-n", NewWhiteboard, Some(CONTEXT)),
        KeyBinding::new("secondary-w", CloseTab, Some(CONTEXT)),
        KeyBinding::new("secondary-g", OpenGraph, Some(CONTEXT)),
        KeyBinding::new("secondary-o", OpenQuickly, Some(CONTEXT)),
        KeyBinding::new("secondary-shift-f", Search, Some(CONTEXT)),
        KeyBinding::new("f2", RenameFile, Some(CONTEXT)),
        KeyBinding::new("secondary-e", ToggleEditorMode, Some(CONTEXT)),
        KeyBinding::new("secondary-shift-g", ToggleGraphMode, Some(CONTEXT)),
        KeyBinding::new("secondary-alt-right", NextTab, Some(CONTEXT)),
        KeyBinding::new("secondary-alt-left", PreviousTab, Some(CONTEXT)),
        KeyBinding::new("secondary-shift-l", ToggleLinksPanel, Some(CONTEXT)),
        KeyBinding::new("secondary-shift-t", ToggleTheme, Some(CONTEXT)),
        KeyBinding::new("secondary-[", GoBack, Some(CONTEXT)),
        KeyBinding::new("secondary-]", GoForward, Some(CONTEXT)),
        KeyBinding::new("secondary-q", Quit, Some(CONTEXT)),
        KeyBinding::new("secondary-1", Tab1, Some(CONTEXT)),
        KeyBinding::new("secondary-2", Tab2, Some(CONTEXT)),
        KeyBinding::new("secondary-3", Tab3, Some(CONTEXT)),
        KeyBinding::new("secondary-4", Tab4, Some(CONTEXT)),
        KeyBinding::new("secondary-5", Tab5, Some(CONTEXT)),
        KeyBinding::new("secondary-6", Tab6, Some(CONTEXT)),
        KeyBinding::new("secondary-7", Tab7, Some(CONTEXT)),
        KeyBinding::new("secondary-8", Tab8, Some(CONTEXT)),
        KeyBinding::new("secondary-9", Tab9, Some(CONTEXT)),
    ];
    assert_eq!(bound.len(), originals.len() + 2);
    for old in originals {
        assert!(
            bound.iter().any(|key| {
                key.action().partial_eq(old.action())
                    && key.keystrokes() == old.keystrokes()
                    && key.predicate() == old.predicate()
            }),
            "missing default for {}",
            old.action().name()
        );
    }
}

#[test]
fn shortcut_chips_separate_modifiers_from_keys() {
    let chips = key_chips("secondary-alt-p shift-f2");
    if cfg!(target_os = "macos") {
        assert_eq!(chips, ["⌥", "⌘", "P", "⇧", "F2"]);
        assert_eq!(key_chips("ctrl-p"), ["⌃", "P"]);
    } else {
        assert_eq!(chips, ["Ctrl", "Alt", "P", "Shift", "F2"]);
    }
}
