//! Headless tests of the property dialog of the writing assistant, driven as the app drives it: the names
//! it starts with, the preview of the answer, and the one undo step that fills the note in.

use std::fs;
use std::sync::{Arc, Mutex};

use gpui::{Entity, KeyDownEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext, px, size};
use serde_json::json;

use super::*;
use crate::root::Launch;
use crate::ui_tests::{Fixture, click, disk, opening, repaint, start, status, text, workspace};

/// The note the dialog fills in.
const NOTE: &str = "The garden has a shed.\n";

/// A note beside it, whose properties are the names the dialog starts with.
const NEIGHBOUR: &str = "---\ntopic: Garden\nrating: 4\n---\nThe other note.\n";

/// The assistant on, with an endpoint that needs no network, and the consent the user gave or not.
fn configured(consent: bool) -> Config {
    let mut config = Config::default();
    config.ai.enabled = true;
    config.ai.consent = consent;
    config.ai.endpoint = "https://writing.example.com/v1".to_owned();
    config.ai.model = "small".to_owned();
    config
}

struct Setup {
    fixture: Fixture,
    workspace: Entity<Workspace>,
    offline: Arc<Mutex<Offline>>,
}

/// A window on `files` with `open` in tabs, whose assistant answers from `replies`.
fn opened<'a>(
    cx: &'a mut TestAppContext,
    files: &[(&str, &str)],
    open: &[&str],
    config: Config,
    replies: Vec<Result<String, String>>,
) -> (Setup, &'a mut VisualTestContext) {
    let fixture = Fixture::new(files);
    let launch = Launch { open: open.iter().map(|path| path.to_string()).collect(), ..opening(&fixture) };
    let file = fixture.dir.path().join("settings.json");
    fs::write(&file, json!({"editing_toolbar": config}).to_string()).expect("initial settings");
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    workspace.update(cx, |workspace, cx| workspace.set_settings_file(file.clone(), cx));
    cx.simulate_resize(size(px(1200.), px(900.)));
    repaint(cx);
    let offline = workspace.update(cx, |workspace, _| workspace.assistant_offline_for_test(replies));
    (Setup { fixture, workspace, offline }, cx)
}

/// Opens the dialog, as the command of the app does.
fn open_dialog(cx: &mut VisualTestContext, workspace: &Entity<Workspace>) {
    let entity = workspace.clone();
    cx.update(|window, app| entity.update(app, |workspace, cx| workspace.assistant_properties_open(window, cx)));
    repaint(cx);
}

/// Asks the service for the values, as the button of the dialog does.
fn send(cx: &mut VisualTestContext, workspace: &Entity<Workspace>) {
    let entity = workspace.clone();
    cx.update(|window, app| entity.update(app, |workspace, cx| workspace.assistant_properties_send(window, cx)));
    repaint(cx);
}

/// Takes the values into the note, as the button of the dialog does.
fn apply(cx: &mut VisualTestContext, workspace: &Entity<Workspace>) {
    let entity = workspace.clone();
    cx.update(|window, app| entity.update(app, |workspace, cx| workspace.assistant_properties_apply(window, cx)));
    repaint(cx);
}

/// Passes a raw key to the dialog, as the workspace's key listener does, and says whether it took it.
fn press(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, key: &str, modifiers: Modifiers) -> bool {
    let event =
        KeyDownEvent { keystroke: Keystroke { modifiers, key: key.to_owned(), key_char: None }, is_held: false };
    let entity = workspace.clone();
    let taken = cx.update(|window, app| {
        entity.update(app, |workspace, cx| workspace.assistant_properties_key(&event, window, cx))
    });
    repaint(cx);
    taken
}

/// The status line of the open dialog, and whether it is a failure.
fn state(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<(String, bool)> {
    cx.read(|app| workspace.read(app).assistant_properties_state_for_test())
}

/// The values the service offered, as the dialog shows them.
fn preview(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<Vec<(String, String)>> {
    cx.read(|app| workspace.read(app).assistant_properties_preview_for_test())
}

/// The property names the dialog starts with.
fn names(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<Entity<Editor>> {
    cx.read(|app| workspace.read(app).toolbar.assistant.properties.as_ref().map(|dialog| dialog.names.clone()))
}

/// Replaces the lines of names, as typing into the field does.
fn set_names(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, lines: &str) {
    let names = names(cx, workspace).expect("the dialog is open");
    names.update(cx, |editor, cx| editor.set_text(lines.to_owned(), cx));
    repaint(cx);
}

/// The note the dialog is about.
fn note(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<Entity<Editor>> {
    cx.read(|app| workspace.read(app).note_for_test().cloned())
}

/// The questions the fake service was asked.
fn asked(offline: &Arc<Mutex<Offline>>) -> Vec<String> {
    offline.lock().expect("the fake service").asks.clone()
}

/// The command ids the palette offers, in the order it shows them.
fn palette_rows(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<Vec<&'static str>> {
    cx.read(|app| {
        let palette = workspace.read(app).palette_for_test()?.read(app);
        Some(palette.rows_for_test().iter().map(|row| row.id).collect())
    })
}

#[gpui::test]
fn property_generation_uses_the_reasoning_model_with_default_fallback(cx: &mut TestAppContext) {
    let mut config = configured(true);
    config.ai.routing.reasoning_model = Some("reasoning".into());
    let replies = vec![Ok(r#"{"properties":{"topic":"Garden"}}"#.into()); 2];
    let (setup, cx) = opened(cx, &[("a.md", NOTE)], &["a.md"], config, replies);
    open_dialog(cx, &setup.workspace);
    set_names(cx, &setup.workspace, "topic");
    click(cx, "assistant-properties-send");
    repaint(cx);
    setup.workspace.update(cx, |workspace, _| workspace.toolbar.config.ai.routing.reasoning_model = None);
    click(cx, "assistant-properties-send");
    repaint(cx);
    assert_eq!(setup.offline.lock().expect("the fake service").models, vec!["reasoning", "small"]);
}

#[gpui::test]
fn the_command_opens_the_dialog_with_the_names_of_the_notes_beside_it(cx: &mut TestAppContext) {
    let (setup, cx) = opened(cx, &[("a.md", NOTE), ("b.md", NEIGHBOUR)], &["a.md"], configured(true), Vec::new());

    open_dialog(cx, &setup.workspace);
    let path = cx.read(|app| setup.workspace.read(app).assistant_properties_for_test());
    assert_eq!(path.as_deref(), Some("a.md"));
    let lines = cx.read(|app| setup.workspace.read(app).assistant_properties_names_for_test(app));
    assert_eq!(lines, Some(vec!["rating".to_owned(), "topic".to_owned()]), "the properties of the note beside it");
    let language = cx.read(|app| setup.workspace.read(app).assistant_properties_language_for_test(app));
    assert_eq!(language.as_deref(), Some(""), "no language asked for yet");
    assert_eq!(state(cx, &setup.workspace), Some((String::new(), false)));
    assert!(setup.workspace.update(cx, |workspace, cx| workspace.assistant_properties_panel(cx).is_some()));
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some(NOTE), "opening the dialog writes nothing");
    assert_eq!(disk(&setup.fixture, "b.md"), NEIGHBOUR, "the note beside it stays as it was");
}

#[gpui::test]
fn the_values_of_the_service_are_a_preview_until_the_note_takes_them(cx: &mut TestAppContext) {
    let (setup, cx) = opened(
        cx,
        &[("a.md", NOTE)],
        &["a.md"],
        configured(true),
        vec![Ok(r#"{"properties":{"topic":"Garden","rating":4,"shed":true}}"#.to_owned())],
    );
    open_dialog(cx, &setup.workspace);
    set_names(cx, &setup.workspace, "topic\nrating\nshed");

    send(cx, &setup.workspace);
    let (line, failed) = state(cx, &setup.workspace).expect("the dialog is open");
    assert!(!failed, "{line}");
    assert!(line.contains("The values are ready"), "{line}");
    let mut shown = preview(cx, &setup.workspace).expect("the dialog is open");
    shown.sort();
    assert_eq!(
        shown,
        vec![
            ("rating".to_owned(), "4".to_owned()),
            ("shed".to_owned(), "yes".to_owned()),
            ("topic".to_owned(), "Garden".to_owned()),
        ]
    );
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some(NOTE), "a preview writes nothing");

    apply(cx, &setup.workspace);
    assert_eq!(state(cx, &setup.workspace), None, "the dialog closes with the values");
    assert_eq!(status(cx, &setup.workspace).as_deref(), Some("Filled in the properties of a.md"));
    let filled = text(cx, &setup.workspace).expect("the note");
    assert!(filled.starts_with("---\n"), "{filled}");
    assert!(filled.contains("topic: Garden\n"), "{filled}");
    assert!(filled.contains("rating: 4\n"), "{filled}");
    assert!(filled.contains("shed: true\n"), "{filled}");
    assert!(filled.ends_with("---\nThe garden has a shed.\n"), "{filled}");

    cx.simulate_keystrokes("secondary-z");
    repaint(cx);
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some(NOTE), "one undo step takes all of it back");
}

#[gpui::test]
fn property_preview_does_not_overwrite_unicode_edits_or_a_switched_tab(cx: &mut TestAppContext) {
    let original = "---\ntitle: Café\nsummary: 第一行\n---\nBody before.\n";
    let (setup, cx) = opened(
        cx,
        &[("a.md", original), ("b.md", original)],
        &["b.md", "a.md"],
        configured(true),
        vec![Ok(r#"{"properties":{"topic":"Generated"}}"#.to_owned()); 2],
    );
    open_dialog(cx, &setup.workspace);
    set_names(cx, &setup.workspace, "topic");
    click(cx, "assistant-properties-send");
    repaint(cx);
    assert!(
        preview(cx, &setup.workspace).is_some_and(|values| !values.is_empty()),
        "{:?}",
        state(cx, &setup.workspace)
    );

    let editor = note(cx, &setup.workspace).expect("the original editor");
    cx.update(|window, app| window.focus(&editor.read(app).focus_handle(app)));
    repaint(cx);
    cx.simulate_keystrokes("secondary-end");
    cx.simulate_input(" New body.");
    repaint(cx);
    let changed = text(cx, &setup.workspace).expect("the edited note");
    assert!(changed.contains(" New body."), "{changed}");
    click(cx, "assistant-properties-apply");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some(changed.as_str()));
    assert!(state(cx, &setup.workspace).is_some_and(|(_, failed)| failed));

    click(cx, "assistant-properties-send");
    repaint(cx);
    assert!(
        preview(cx, &setup.workspace).is_some_and(|values| !values.is_empty()),
        "{:?}",
        state(cx, &setup.workspace)
    );
    // Route the tab activation through the host while the modal owns pointer input.
    let activate = |cx: &mut VisualTestContext, path: &str| {
        setup.workspace.update_in(cx, |ws, window, cx| {
            let index = ws.tabs.iter().position(|tab| tab.path().is_some_and(|p| p.as_str() == path)).unwrap();
            ws.activate(index, window, cx);
            assert_eq!(ws.active_path_for_test().as_deref(), Some(path));
        });
        repaint(cx);
    };
    activate(cx, "b.md");
    assert!(preview(cx, &setup.workspace).is_some_and(|values| !values.is_empty()));
    apply(cx, &setup.workspace);
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some(original));
    activate(cx, "a.md");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some(changed.as_str()));
}

#[gpui::test]
fn an_answer_for_a_note_that_changed_is_dropped(cx: &mut TestAppContext) {
    let (setup, cx) = opened(cx, &[("a.md", NOTE)], &["a.md"], configured(true), Vec::new());
    open_dialog(cx, &setup.workspace);
    set_names(cx, &setup.workspace, "topic");
    // The question left with the note as it was, and then the user typed on.
    setup.workspace.update(cx, |workspace, _| workspace.assistant_properties_note_for_test(NOTE));
    let note = note(cx, &setup.workspace).expect("the note");
    note.update(cx, |editor, cx| editor.set_text("The garden has a shed and a bench.\n".to_owned(), cx));
    repaint(cx);

    let generation = cx.read(|app| setup.workspace.read(app).assistant_properties_generation_for_test());
    let answer = Ok(r#"{"properties":{"topic":"Garden"}}"#.to_owned());
    setup.workspace.update(cx, |workspace, cx| workspace.assistant_properties_reply_for_test(generation, answer, cx));
    repaint(cx);

    let (line, failed) = state(cx, &setup.workspace).expect("the dialog is open");
    assert!(failed, "{line}");
    assert!(line.contains("The note changed since the question"), "{line}");
    assert_eq!(preview(cx, &setup.workspace), Some(Vec::new()), "no value is offered");
    assert_eq!(
        text(cx, &setup.workspace).as_deref(),
        Some("The garden has a shed and a bench.\n"),
        "a stale answer writes nothing"
    );
}

#[gpui::test]
fn nothing_leaves_before_the_user_agrees(cx: &mut TestAppContext) {
    let (setup, cx) = opened(cx, &[("a.md", NOTE)], &["a.md"], configured(false), Vec::new());
    open_dialog(cx, &setup.workspace);
    let (line, failed) = state(cx, &setup.workspace).expect("the dialog is open");
    assert!(!failed, "{line}");
    assert!(line.contains("Agree to send the note to the service"), "{line}");
    set_names(cx, &setup.workspace, "topic");

    send(cx, &setup.workspace);
    let (line, failed) = state(cx, &setup.workspace).expect("the dialog is open");
    assert!(failed, "{line}");
    assert!(line.contains("Agree to send the note to the service"), "{line}");
    assert!(asked(&setup.offline).is_empty(), "nothing leaves the computer before the user agreed");
}

#[gpui::test]
fn a_reply_that_is_not_the_shape_we_asked_for_is_refused(cx: &mut TestAppContext) {
    let (setup, cx) = opened(
        cx,
        &[("a.md", NOTE)],
        &["a.md"],
        configured(true),
        vec![Ok("I would rather talk about the garden.".to_owned())],
    );
    open_dialog(cx, &setup.workspace);
    set_names(cx, &setup.workspace, "topic");

    send(cx, &setup.workspace);
    let (line, failed) = state(cx, &setup.workspace).expect("the dialog is open");
    assert!(failed, "{line}");
    assert!(line.contains("The reply is not JSON"), "{line}");
    assert_eq!(preview(cx, &setup.workspace), Some(Vec::new()), "no value is offered");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some(NOTE), "a refusal writes nothing");
}

#[gpui::test]
fn the_keys_close_the_dialog_and_fill_the_note_in(cx: &mut TestAppContext) {
    let (setup, cx) = opened(
        cx,
        &[("a.md", NOTE)],
        &["a.md"],
        configured(true),
        vec![Ok(r#"{"properties":{"topic":"Garden"}}"#.to_owned())],
    );
    open_dialog(cx, &setup.workspace);
    set_names(cx, &setup.workspace, "topic");
    assert!(!press(cx, &setup.workspace, "enter", Modifiers::none()), "Enter belongs to the lines of names");
    assert!(!press(cx, &setup.workspace, "enter", Modifiers::secondary_key()), "there is nothing to fill in yet");

    send(cx, &setup.workspace);
    assert!(press(cx, &setup.workspace, "enter", Modifiers::secondary_key()));
    assert_eq!(state(cx, &setup.workspace), None, "the dialog closes");
    let filled = text(cx, &setup.workspace).expect("the note");
    assert!(filled.contains("topic: Garden\n"), "{filled}");

    open_dialog(cx, &setup.workspace);
    assert!(press(cx, &setup.workspace, "escape", Modifiers::none()));
    assert_eq!(state(cx, &setup.workspace), None, "escape keeps the note as it is");
    assert!(
        !setup.workspace.update(cx, |workspace, cx| workspace.assistant_properties_panel(cx).is_some()),
        "a closed dialog draws nothing"
    );
}

#[gpui::test]
fn the_palette_opens_the_dialog_of_the_properties(cx: &mut TestAppContext) {
    let (setup, cx) = opened(cx, &[("a.md", NOTE), ("b.md", NEIGHBOUR)], &["a.md"], configured(true), Vec::new());

    cx.simulate_keystrokes("secondary-p");
    cx.simulate_input("properties");
    repaint(cx);
    let listed = palette_rows(cx, &setup.workspace).expect("the palette is open");
    let index = listed.iter().position(|id| *id == "assistant:properties").expect("the command is in the palette");

    click(cx, &format!("palette-row-{index}"));
    repaint(cx);
    assert!(palette_rows(cx, &setup.workspace).is_none(), "the palette closes with the command");
    assert_eq!(state(cx, &setup.workspace), Some((String::new(), false)), "the dialog is open");
    let lines = cx.read(|app| setup.workspace.read(app).assistant_properties_names_for_test(app));
    assert_eq!(lines, Some(vec!["rating".to_owned(), "topic".to_owned()]), "the properties of the note beside it");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some(NOTE), "the command writes nothing");
}
