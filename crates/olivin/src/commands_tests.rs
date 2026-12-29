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
use crate::ui_tests::{
    Fixture, active_path, click, opening, repaint, start, switcher_shown, text, theme_mode, titles, workspace,
};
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
    assert_eq!(
        listed.iter().take(4).map(|row| row.0).collect::<Vec<_>>(),
        ["workspace:new-tab", "file:new-note", "app:new-window", "file:new-whiteboard"]
    );
    press(cx, "down down down enter");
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
        "file:import-notes",
        "view:dock-note",
        "ai:assistant",
        "ai:board-card",
        "ai:board-whole",
        "assistant:properties",
        "workspace:inline-completion",
        "ai:improve",
        "ai:test",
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
        "app:change-theme",
        "app:font-size-increase",
        "app:font-size-decrease",
        "app:font-size-reset",
        "app:toggle-links-panel",
        "app:reset-panels",
        "app:go-back",
        "app:go-forward",
        "app:quit",
        "app:close-vault",
        "app:new-window",
        "window:minimize",
        "window:zoom",
        "switcher:open",
        "global-search:open",
        "graph:open",
        "graph:toggle-mode",
        "editor:toggle-source",
        "file:rename",
        "tags:rename",
        "tags:delete",
        "command-palette:open",
        "app:open-settings",
        "app:about",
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
        "git:toggle",
        "git:open-settings",
        "git:sync",
        "git:commit",
        "git:pull",
        "git:push",
        "git:init",
        "git:show-changes",
        "git:amend",
        "git:open-diff",
        "git:history",
        "git:file-history",
        "git:toggle-line-authorship",
        "git:branches",
        "git:new-branch",
        "git:clone",
        "git:submodules-init",
        "git:submodules-update",
        "agent:open",
        "agent:new",
        "agent:open-tab",
        "agent:ask-selection",
        "agent:stop",
        "widget:new",
        "widget:show",
        "widget:alerts",
        "bookmarks:open",
        "bookmarks:bookmark-current-view",
        "bookmarks:bookmark-current-search",
        "app:random-note",
        "app:new-unique-note",
        "composer:merge",
        "composer:extract-selection",
        "composer:extract-heading",
        "workspace:split-right",
        "workspace:move-tab-right",
        "workspace:move-tab-left",
        "workspace:focus-group-right",
        "workspace:focus-group-left",
        "file:export-pdf",
        "slides:start",
        "workspaces:manage",
        "workspace:split-down",
        "workspace:focus-group-below",
        "workspace:focus-group-above",
        "workspace:move-tab-down",
        "workspace:move-tab-up",
        "workspace:toggle-pin",
        "workspace:stacked-tabs",
        "workspace:close-others",
        "workspace:close-right",
        "workspace:close-all",
        "workspace:reopen-tab",
        "workspace:new-tab",
        "workspace:detach-tab",
        "workspace:drop-html-selection",
        "bookmarks:bookmark-heading",
        "bookmarks:bookmark-block",
        "file:copy-path",
        "file:copy-full-path",
        "file:reveal-in-navigation",
        "file:show-in-system",
        "file:open-default-app",
        "file:delete",
        "file:duplicate",
        "file:move",
        "canvas:jump-to-group",
        "canvas:tool-select",
        "canvas:tool-connector",
        "canvas:tool-shape",
        "canvas:tool-mind-map",
        "canvas:tool-pen",
        "canvas:tool-highlighter",
        "canvas:tool-eraser",
        "web-viewer:open",
        "web-viewer:back",
        "web-viewer:forward",
        "web-viewer:reload",
        "web-viewer:focus-address",
        "web-viewer:copy-address",
        "web-viewer:open-in-browser",
        "web-viewer:reader",
        "web-viewer:save-page",
        "web-viewer:save-selection",
        "web-viewer:history",
        "terminal:open",
        "audio:record",
        "spell:check",
        "spell:choose-dictionary",
        "bases:create",
        "bases:insert",
        "bases:add-view",
        "toolbar:toggle",
        "toolbar:top",
        "toolbar:following",
        "toolbar:fixed",
        "toolbar:note",
        "toolbar:workspace",
        "toolbar:undo",
        "toolbar:redo",
        "toolbar:cut",
        "toolbar:copy",
        "toolbar:paste",
        "toolbar:attach",
        "toolbar:callout",
        "toolbar:link",
        "toolbar:font",
        "toolbar:background",
        "toolbar:plain",
        "toolbar:symbols",
        "toolbar:blanks",
        "toolbar:remove-blanks",
        "toolbar:split",
        "toolbar:merge",
        "toolbar:dedupe",
        "toolbar:wrap",
        "toolbar:number",
        "toolbar:trim",
        "toolbar:compress",
        "toolbar:whitespace",
        "toolbar:to-table",
        "toolbar:to-list",
        "toolbar:extract",
    ];
    // The feature files (Kanban, tasks, PDF) keep their own lists; their ids come after the table.
    let features = crate::workspace::kanban_tab::COMMANDS
        .iter()
        .chain(crate::workspace::task_tab::COMMANDS)
        .chain(crate::workspace::pdf_tab::COMMANDS)
        .chain(crate::workspace::drawn::COMMANDS)
        .chain(crate::workspace::time_lapse::COMMANDS)
        .map(|command| command.id);
    let app: BTreeSet<_> = expected.into_iter().chain(features.clone()).collect();
    let editor = olivin_editor::commands();
    let unique: BTreeSet<_> =
        expected.into_iter().chain(features).chain(editor.iter().map(|command| command.id)).collect();
    assert_eq!(all().len(), unique.len());
    assert_eq!(all().iter().map(|command| command.id).collect::<BTreeSet<_>>(), unique);
    assert_eq!(all().iter().take(app.len()).map(|command| command.id).collect::<BTreeSet<_>>(), app);
    assert!(
        all()
            .iter()
            .skip(app.len())
            .map(|command| command.id)
            .eq(editor.iter().map(|command| command.id).filter(|id| !app.contains(id)))
    );
    assert_eq!(find("editor:toggle-bold").unwrap().title, "Toggle bold");
    let mut keys = BTreeSet::new();
    for key in all().iter().filter_map(|command| command.key) {
        assert!(keys.insert(key), "duplicate default key: {key}");
    }
}

#[test]
fn the_default_bindings_keep_the_original_shortcuts() {
    let bound = bindings(&BTreeMap::new());
    let font_context = Some("Workspace || (Settings && !Capturing)");
    let originals = [
        KeyBinding::new("secondary-n", NewNote, Some(CONTEXT)),
        KeyBinding::new("secondary-shift-n", NewWhiteboard, Some(CONTEXT)),
        KeyBinding::new("secondary-w", CloseTab, Some(CONTEXT)),
        KeyBinding::new("secondary-g", OpenGraph, Some(CONTEXT)),
        KeyBinding::new("secondary-shift-`", OpenTerminal, Some(CONTEXT)),
        KeyBinding::new("secondary-o", OpenQuickly, Some(CONTEXT)),
        KeyBinding::new("secondary-shift-f", Search, Some(CONTEXT)),
        KeyBinding::new("f2", RenameFile, Some(CONTEXT)),
        KeyBinding::new("secondary-e", ToggleEditorMode, Some(CONTEXT)),
        KeyBinding::new("secondary-shift-g", ToggleGraphMode, Some(CONTEXT)),
        KeyBinding::new("secondary-alt-right", NextTab, Some(CONTEXT)),
        KeyBinding::new("secondary-alt-left", PreviousTab, Some(CONTEXT)),
        KeyBinding::new("secondary-shift-l", ToggleLinksPanel, Some(CONTEXT)),
        KeyBinding::new("secondary-shift-t", ToggleTheme, Some(CONTEXT)),
        KeyBinding::new("secondary-shift-space", AiImprove, Some(CONTEXT)),
        KeyBinding::new("secondary-=", FontSizeIncrease, font_context),
        KeyBinding::new("secondary--", FontSizeDecrease, font_context),
        KeyBinding::new("secondary-0", FontSizeReset, font_context),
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
    assert_eq!(bound.len(), originals.len() + 3);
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

#[gpui::test]
fn the_palette_runs_editor_commands_only_in_the_active_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "word")]);
    let launch = Launch { open: vec!["a.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    press(cx, "secondary-a");
    query(cx, "toggle bold");
    assert_eq!(rows(cx, &ws).unwrap()[0], ("editor:toggle-bold", Some("secondary-b".into())));
    press(cx, "enter");
    assert_eq!(text(cx, &ws).as_deref(), Some("**word**"));
    press(cx, "secondary-z");
    assert_eq!(text(cx, &ws).as_deref(), Some("word"));

    press(cx, "secondary-g");
    assert!(text(cx, &ws).is_none());
    query(cx, "toggle bold");
    press(cx, "enter");
    assert!(text(cx, &ws).is_none());
    press(cx, "secondary-1");
    assert_eq!(text(cx, &ws).as_deref(), Some("word"));
}

#[gpui::test]
fn editor_shortcuts_from_the_settings_file_replace_or_remove_defaults(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "word")]);
    let launch = Launch { open: vec!["a.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    let file = fixture.dir.path().join("settings.json");
    let configure = |cx: &mut VisualTestContext, key| {
        fs::write(&file, json!({"hotkeys": {"editor:toggle-bold": key}}).to_string()).unwrap();
        cx.update(|_, cx| keys::apply_hotkeys(&settings::load_from(&file).hotkeys, cx));
    };
    let bold = (find("editor:toggle-bold").unwrap().action)();
    cx.read(|app| {
        let keymap = app.key_bindings();
        let keymap = keymap.borrow();
        let editor = gpui::KeyBindingContextPredicate::parse(keys::EDITOR_CONTEXT).unwrap();
        let count =
            keymap.bindings_for_action(&*bold).filter(|key| key.predicate().as_deref() == Some(&editor)).count();
        assert_eq!(count, 1);
    });
    configure(cx, Some("secondary-shift-b"));
    press(cx, "secondary-a secondary-b");
    assert_eq!(text(cx, &ws).as_deref(), Some("word"));
    press(cx, "secondary-shift-b");
    assert_eq!(text(cx, &ws).as_deref(), Some("**word**"));
    query(cx, "toggle bold");
    assert_eq!(rows(cx, &ws).unwrap()[0], ("editor:toggle-bold", Some("secondary-shift-b".into())));
    press(cx, "escape secondary-z");
    configure(cx, None);
    press(cx, "secondary-a secondary-b secondary-shift-b");
    assert_eq!(text(cx, &ws).as_deref(), Some("word"));
    cx.read(|app| assert_eq!(app.key_bindings().borrow().bindings_for_action(&NewNote).count(), 1));
}

#[gpui::test]
fn the_settings_view_rebinds_editor_shortcuts_and_marks_cross_context_clashes(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "word")]);
    let launch = Launch { open: vec!["a.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    ws.update(cx, |ws, cx| ws.set_settings_file(fixture.dir.path().join("settings.json"), cx));
    let open_hotkeys = |cx: &mut VisualTestContext| {
        press(cx, "secondary-,");
        click(cx, "settings-section-hotkeys");
        repaint(cx);
        click(cx, "settings-field-filter");
        cx.simulate_input("toggle bold");
        repaint(cx);
    };
    let hot_rows = |cx: &TestAppContext| {
        cx.read(|app| ws.read(app).settings_view_for_test().unwrap().read(app).hot_rows_for_test(app))
    };
    open_hotkeys(cx);
    assert_eq!(hot_rows(cx)[0].key.as_deref(), Some("secondary-b"));
    click(cx, "settings-hotkey-editor:toggle-bold");
    press(cx, "secondary-shift-b");
    assert_eq!(hot_rows(cx)[0].key.as_deref(), Some("secondary-shift-b"));
    press(cx, "escape secondary-a secondary-b");
    assert_eq!(text(cx, &ws).as_deref(), Some("word"));
    press(cx, "secondary-shift-b");
    assert_eq!(text(cx, &ws).as_deref(), Some("**word**"));
    press(cx, "secondary-z");

    open_hotkeys(cx);
    click(cx, "settings-hotkey-editor:toggle-bold-reset");
    repaint(cx);
    assert_eq!(hot_rows(cx)[0].key.as_deref(), Some("secondary-b"));
    press(cx, "escape secondary-a secondary-shift-b");
    assert_eq!(text(cx, &ws).as_deref(), Some("word"));
    press(cx, "secondary-b");
    assert_eq!(text(cx, &ws).as_deref(), Some("**word**"));

    open_hotkeys(cx);
    click(cx, "settings-hotkey-editor:toggle-bold");
    press(cx, "secondary-n");
    click(cx, "settings-field-filter");
    press(cx, "secondary-a backspace");
    let clashes: BTreeSet<_> = hot_rows(cx).into_iter().filter(|row| row.clash).map(|row| row.id).collect();
    assert_eq!(clashes, BTreeSet::from(["file:new-note", "editor:toggle-bold"]));
    cx.simulate_input("toggle bold");
    repaint(cx);
    click(cx, "settings-hotkey-editor:toggle-bold-reset");
    press(cx, "escape secondary-n");
    assert_eq!(titles(cx, &ws), ["a", "Untitled"]);
    cx.read(|app| assert_eq!(app.key_bindings().borrow().bindings_for_action(&NewNote).count(), 1));
}

#[gpui::test]
fn resetting_an_editor_hotkey_restores_the_default_and_undo(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "word")]);
    let launch = Launch { open: vec!["a.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    let baseline = cx.read(|app| app.key_bindings().borrow().bindings().len());
    let bind_undo = BTreeMap::from([("editor:toggle-bold".into(), Some("secondary-z".into()))]);
    for _ in 0..50 {
        cx.update(|_, app| keys::apply_hotkeys(&bind_undo, app));
        cx.read(|app| assert_eq!(app.key_bindings().borrow().bindings().len(), baseline));
        cx.update(|_, app| keys::apply_hotkeys(&BTreeMap::new(), app));
        cx.read(|app| assert_eq!(app.key_bindings().borrow().bindings().len(), baseline));
    }
    cx.update(|_, app| keys::apply_hotkeys(&bind_undo, app));
    press(cx, "secondary-a secondary-z");
    assert_eq!(text(cx, &ws).as_deref(), Some("**word**"));
    cx.update(|_, app| keys::apply_hotkeys(&BTreeMap::new(), app));
    press(cx, "secondary-z");
    assert_eq!(text(cx, &ws).as_deref(), Some("word"));
    press(cx, "secondary-a secondary-b");
    assert_eq!(text(cx, &ws).as_deref(), Some("**word**"));
}

#[gpui::test]
fn applying_hotkeys_preserves_the_shortcuts_in_other_contexts(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "word"), ("b.md", "line")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let mut hotkeys = BTreeMap::from([("file:new-note".into(), Some("down".into()))]);
    cx.update(|_, app| keys::apply_hotkeys(&hotkeys, app));
    hotkeys.insert("editor:toggle-bold".into(), Some("secondary-shift-b".into()));
    cx.update(|_, app| keys::apply_hotkeys(&hotkeys, app));

    // The local Down binding must still win over the workspace's new shortcut.
    press(cx, "secondary-o down enter");
    assert!(!switcher_shown(cx, &ws));
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));
    assert_eq!(titles(cx, &ws), ["b"]);

    press(cx, "secondary-shift-f");
    cx.read(|app| assert!(ws.read(app).search_for_test().is_some()));
    press(cx, "escape");
    cx.read(|app| assert!(ws.read(app).search_for_test().is_none()));

    press(cx, "secondary-,");
    cx.read(|app| assert!(ws.read(app).settings_view_for_test().is_some()));
    press(cx, "escape");
    cx.read(|app| assert!(ws.read(app).settings_view_for_test().is_none()));
}

#[gpui::test]
fn slash_commands_use_both_tables_and_show_current_keys(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "")]);
    let launch = Launch { open: vec!["a.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    cx.update(|_, app| {
        keys::apply_hotkeys(&BTreeMap::from([("editor:toggle-bold".into(), Some("secondary-shift-b".into()))]), app);
    });
    let listed = cx.read(|app| crate::suggest::command_rows("", keys::hotkeys(app)));
    let listed: BTreeMap<_, _> = listed.iter().map(|row| (row.insert.as_str(), row.detail.as_deref())).collect();
    assert_eq!(listed["editor:toggle-bold"], Some("secondary-shift-b"));
    assert_eq!(listed["editor:toggle-source"], Some("secondary-e"));
    assert_eq!(listed.len(), all().iter().filter(|command| command.id.starts_with("editor:")).count());

    cx.simulate_input("/bold");
    press(cx, "enter");
    assert_eq!(text(cx, &ws).as_deref(), Some("****"));
    press(cx, "secondary-a backspace");
    cx.simulate_input("/preview");
    press(cx, "enter");
    assert_eq!(crate::ui_tests::editor_modes(cx, &ws), [olivin_editor::Mode::Source]);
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
