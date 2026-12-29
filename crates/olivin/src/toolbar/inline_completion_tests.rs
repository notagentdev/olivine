//! Headless tests of the suffix the writing assistant offers at the caret: a real
//! window on a vault, a fake service, and the keys a user presses.
//!
//! No test reaches the network: `assistant::Transport::Offline` hands back the
//! answers written down here and keeps the questions, so a test can read exactly
//! what would have left the computer.

use std::sync::{Arc, Mutex};

use gpui::{TestAppContext, VisualTestContext, size};

use crate::root::Launch;
use crate::ui_tests::{Fixture, advance, opening, repaint, start, status, workspace};
use crate::workspace::toolbar::assistant::Offline;

use super::*;

/// A window on a vault with `note` open at `a.md`, whose assistant answers from `replies`.
///
/// The fixture is handed back so that the vault stays on disk for the whole test,
/// and the caret is moved to the end of the note, where a completion is asked for.
fn open<'a>(
    cx: &'a mut TestAppContext,
    note: &str,
    consent: bool,
    replies: Vec<Result<String, String>>,
) -> (Entity<Workspace>, Fixture, Arc<Mutex<Offline>>, &'a mut VisualTestContext) {
    let fixture = Fixture::new(&[("a.md", note)]);
    let launch = Launch { open: vec!["a.md".to_owned()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    workspace.update(cx, |workspace, _| {
        let config = &mut workspace.toolbar.config.ai;
        config.enabled = true;
        config.consent = consent;
        config.inline_after_pause = true;
        config.endpoint = "https://writing.example.com/v1".to_owned();
        config.model = "small".to_owned();
    });
    let offline = workspace.update(cx, |workspace, _| workspace.assistant_offline_for_test(replies));
    cx.simulate_resize(size(px(1200.), px(800.)));
    let editor = editor_of(cx, &workspace);
    editor.update(cx, |editor, cx| editor.move_to_end(cx));
    repaint(cx);
    (workspace, fixture, offline, cx)
}

/// The editor of the open note.
fn editor_of(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Entity<Editor> {
    workspace
        .read_with(cx, |workspace, _| {
            workspace.tabs.iter().find_map(|tab| match &tab.kind {
                TabKind::Note(view) => Some(view.clone()),
                _ => None,
            })
        })
        .expect("the fixture opened a note")
}

/// The suffix the editor offers, with the caret it belongs behind.
fn shown(cx: &TestAppContext, editor: &Entity<Editor>) -> Option<(usize, String)> {
    editor.read_with(cx, |editor, _| editor.completion().map(|completion| (completion.at, completion.text.to_string())))
}

/// The text of the note.
fn text_of(cx: &TestAppContext, editor: &Entity<Editor>) -> String {
    editor.read_with(cx, |editor, _| editor.text().to_owned())
}

/// The questions the fake service was asked.
fn asked(offline: &Arc<Mutex<Offline>>) -> Vec<String> {
    offline.lock().expect("the fake service").asks.clone()
}

/// The models the fake service was asked to use.
fn models(offline: &Arc<Mutex<Offline>>) -> Vec<String> {
    offline.lock().expect("the fake service").models.clone()
}

#[gpui::test]
fn the_command_asks_for_the_text_after_the_caret_and_offers_it(cx: &mut TestAppContext) {
    let (setup, _fixture, offline, cx) = open(cx, "The garden has ", true, vec![Ok("a shed.".to_owned())]);
    let editor = editor_of(cx, &setup);
    setup.update(cx, |workspace, cx| workspace.inline_now(cx));
    repaint(cx);

    let question = asked(&offline).first().cloned().unwrap_or_default();
    assert!(question.contains("The note is a.md"), "{question}");
    assert!(question.ends_with("The garden has "), "{question}");
    assert_eq!(shown(cx, &editor), Some((15, "a shed.".to_owned())), "the words wait behind the caret");
    assert_eq!(text_of(cx, &editor), "The garden has ", "the note itself is untouched");
}

#[gpui::test]
fn tab_writes_the_suggestion_in_one_step(cx: &mut TestAppContext) {
    let (setup, _fixture, _offline, cx) = open(cx, "The garden has ", true, vec![Ok("a shed.".to_owned())]);
    let editor = editor_of(cx, &setup);
    setup.update(cx, |workspace, cx| workspace.inline_now(cx));
    repaint(cx);

    cx.simulate_keystrokes("tab");
    repaint(cx);
    assert_eq!(text_of(cx, &editor), "The garden has a shed.");
    assert_eq!(shown(cx, &editor), None, "the suffix is text now");

    cx.simulate_keystrokes("secondary-z");
    repaint(cx);
    assert_eq!(text_of(cx, &editor), "The garden has ", "one undo step, not one per word");
}

#[gpui::test]
fn typing_asks_once_after_the_pause(cx: &mut TestAppContext) {
    let (setup, _fixture, offline, cx) = open(cx, "The garden has ", true, vec![Ok("a shed.".to_owned())]);
    for _ in 0..3 {
        setup.update(cx, |workspace, cx| workspace.inline_typed(cx));
    }
    repaint(cx);
    assert!(asked(&offline).is_empty(), "nothing is asked while the typing goes on");

    advance(cx, 499);
    assert!(asked(&offline).is_empty(), "the pause is not over yet");

    advance(cx, 1);
    assert_eq!(asked(&offline).len(), 1, "one pause, one request");
}

#[gpui::test]
fn a_cursor_move_cancels_the_pending_automatic_request(cx: &mut TestAppContext) {
    let (setup, _fixture, offline, cx) = open(cx, "The garden has ", true, vec![Ok("a shed.".to_owned())]);
    let editor = editor_of(cx, &setup);
    setup.update(cx, |workspace, cx| workspace.inline_typed(cx));
    cx.simulate_keystrokes("left");
    repaint(cx);
    advance(cx, 500);
    assert!(asked(&offline).is_empty());
    assert_eq!(shown(cx, &editor), None);
}

#[gpui::test]
fn a_manual_request_supersedes_the_pending_automatic_request(cx: &mut TestAppContext) {
    let (setup, _fixture, offline, cx) = open(cx, "The garden has ", true, vec![Ok("a shed.".to_owned())]);
    setup.update(cx, |workspace, cx| workspace.inline_typed(cx));
    setup.update(cx, |workspace, cx| workspace.inline_now(cx));
    repaint(cx);
    advance(cx, 500);
    assert_eq!(asked(&offline).len(), 1);
    cx.simulate_keystrokes("tab");
    repaint(cx);
    assert_eq!(text_of(cx, &editor_of(cx, &setup)), "The garden has a shed.");
}

#[gpui::test]
fn an_inline_suggestion_uses_the_configured_fast_model(cx: &mut TestAppContext) {
    let (setup, _fixture, offline, cx) = open(cx, "The garden has ", true, vec![Ok("a shed.".to_owned())]);
    setup.update(cx, |workspace, _| workspace.toolbar.config.ai.routing.fast_model = Some("fast-model".to_owned()));
    setup.update(cx, |workspace, cx| workspace.inline_now(cx));
    repaint(cx);

    assert_eq!(models(&offline), vec!["fast-model"]);
}

#[gpui::test]
fn an_inline_suggestion_without_a_fast_model_uses_the_default_model(cx: &mut TestAppContext) {
    let (setup, _fixture, offline, cx) = open(cx, "The garden has ", true, vec![Ok("a shed.".to_owned())]);
    setup.update(cx, |workspace, cx| workspace.inline_now(cx));
    repaint(cx);

    assert_eq!(models(&offline), vec!["small"]);
}

#[gpui::test]
fn a_blank_fast_model_falls_back_to_the_default_model(cx: &mut TestAppContext) {
    let (setup, _fixture, offline, cx) = open(cx, "The garden has ", true, vec![Ok("a shed.".to_owned())]);
    setup.update(cx, |workspace, _| workspace.toolbar.config.ai.routing.fast_model = Some("  ".to_owned()));
    setup.update(cx, |workspace, cx| workspace.inline_now(cx));
    repaint(cx);

    assert_eq!(models(&offline), vec!["small"]);
}

#[gpui::test]
fn inline_suggestions_after_a_pause_stay_disabled_until_the_user_opts_in(cx: &mut TestAppContext) {
    let (setup, _fixture, offline, cx) = open(cx, "The garden has ", true, vec![Ok("a shed.".to_owned())]);
    setup.update(cx, |workspace, _| workspace.toolbar.config.ai.inline_after_pause = false);
    setup.update(cx, |workspace, cx| workspace.inline_typed(cx));
    advance(cx, 1_000);

    assert!(asked(&offline).is_empty());
}

#[gpui::test]
fn nothing_is_sent_without_consent(cx: &mut TestAppContext) {
    let (setup, _fixture, offline, cx) = open(cx, "The garden has ", false, vec![Ok("a shed.".to_owned())]);
    let editor = editor_of(cx, &setup);
    setup.update(cx, |workspace, cx| workspace.inline_now(cx));
    repaint(cx);

    assert!(asked(&offline).is_empty(), "no text leaves the computer before the user agrees");
    assert_eq!(shown(cx, &editor), None);
    let notice = status(cx, &setup).unwrap_or_default();
    assert!(notice.contains("Agree"), "{notice}");
}

#[gpui::test]
fn a_note_in_the_reading_mode_is_not_asked_about(cx: &mut TestAppContext) {
    let (setup, _fixture, offline, cx) = open(cx, "The garden has ", true, vec![Ok("a shed.".to_owned())]);
    let editor = editor_of(cx, &setup);
    editor.update(cx, |editor, cx| editor.set_mode(Mode::Reading, cx));
    setup.update(cx, |workspace, cx| workspace.inline_now(cx));
    repaint(cx);

    assert!(asked(&offline).is_empty());
    let notice = status(cx, &setup).unwrap_or_default();
    assert!(notice.contains("reading mode"), "{notice}");
}

#[gpui::test]
fn the_request_carries_only_the_end_of_the_note(cx: &mut TestAppContext) {
    let note = format!("Start of the note. {}{}", "Old sentence. ".repeat(100), "The garden has ");
    let (setup, _fixture, offline, cx) = open(cx, &note, true, vec![Ok("a shed.".to_owned())]);
    setup.update(cx, |workspace, cx| workspace.inline_now(cx));
    repaint(cx);

    let question = asked(&offline).first().cloned().unwrap_or_default();
    assert!(question.ends_with("The garden has "), "{question}");
    assert!(!question.contains("Start of the note"), "the beginning of the note stays at home: {question}");
    assert!(question.chars().count() < 1_200, "{} characters are sent", question.chars().count());
}

#[gpui::test]
fn an_answer_is_dropped_when_the_note_the_caret_or_the_settings_moved(cx: &mut TestAppContext) {
    let editor = cx.new(|cx| Editor::new("one two".to_owned(), cx));
    let service = Ai::default();
    let asked = Asked { view: editor.downgrade(), at: 7, digest: digest("one two"), service: service.clone() };
    assert!(
        asked.stands(true, "one two", 7, &service),
        "the note, the caret and the settings are the ones asked about"
    );

    assert!(!asked.stands(false, "one two", 7, &service), "another note stands in front");
    assert!(!asked.stands(true, "one two three", 7, &service), "the text changed");
    assert!(!asked.stands(true, "one two", 3, &service), "the caret moved");
    let mut changed = service.clone();
    changed.model = "large".to_owned();
    assert!(!asked.stands(true, "one two", 7, &changed), "the service changed");
}
