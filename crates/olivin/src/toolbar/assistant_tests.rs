//! Headless tests of the writing assistant: a real window on a vault, a fake
//! service, and the clicks and keys a user makes.
//!
//! No test reaches the network: [`assistant::Transport::Offline`] hands back the
//! answers written down here and keeps the questions so they can be read.

use std::sync::{Arc, Mutex};

use gpui::size;

use super::settings_toolbar_tests::{toolbar_click, toolbar_input};
use super::*;
use crate::ui_tests::{apply, selector, status};
use crate::workspace::toolbar::Config;
use crate::workspace::toolbar::ai;
use crate::workspace::toolbar::assistant::Offline;
use olivin_vault::VaultEvent;

/// A window tall enough for the whole dialog of the assistant.
const WIDTH: f32 = 1200.;
const HEIGHT: f32 = 900.;

/// The settings of an assistant that may talk to `https://writing.example.com`.
fn configured(enabled: bool, consent: bool) -> Config {
    let mut config = Config::default();
    config.ai.enabled = enabled;
    config.ai.consent = consent;
    config.ai.endpoint = "https://writing.example.com/v1".to_owned();
    config.ai.model = "small".to_owned();
    config
}

/// A window on `files` with `open` in tabs, whose assistant answers from `replies`.
fn opened<'a>(
    cx: &'a mut TestAppContext,
    files: &[(&str, &str)],
    open: &[&str],
    config: Config,
    replies: Vec<Result<String, String>>,
) -> (Setup, Arc<Mutex<Offline>>, &'a mut VisualTestContext) {
    let (setup, cx) = setup_from(cx, files, open, Some(json!({"editing_toolbar": config})));
    cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
    repaint(cx);
    let offline = setup.workspace.update(cx, |workspace, _| workspace.assistant_offline_for_test(replies));
    (setup, offline, cx)
}

/// A window whose active note is `a.md`, as most of these tests want.
fn open<'a>(
    cx: &'a mut TestAppContext,
    text: &str,
    config: Config,
    replies: Vec<Result<String, String>>,
) -> (Setup, Arc<Mutex<Offline>>, &'a mut VisualTestContext) {
    opened(cx, &[("a.md", text)], &["a.md"], config, replies)
}

/// The questions the fake service was asked.
fn asked(offline: &Arc<Mutex<Offline>>) -> Vec<String> {
    offline.lock().expect("the fake service").asks.clone()
}

/// The models the fake service was asked to use.
fn models(offline: &Arc<Mutex<Offline>>) -> Vec<String> {
    offline.lock().expect("the fake service").models.clone()
}

/// The status line of the dialog of the assistant.
fn status_of(setup: &Setup, cx: &mut VisualTestContext) -> String {
    status(cx, &setup.workspace).unwrap_or_default()
}

/// The status line inside the dialog, where the service answers are reported.
fn notice_of(setup: &Setup, cx: &mut VisualTestContext) -> String {
    setup
        .workspace
        .update(cx, |workspace, _| workspace.assistant_state_for_test())
        .map(|(status, _)| status)
        .unwrap_or_default()
}

/// Whether the dialog holds an answer.
fn ready(setup: &Setup, cx: &mut VisualTestContext) -> bool {
    setup.workspace.update(cx, |workspace, _| workspace.assistant_state_for_test()).is_some_and(|(_, ready)| ready)
}

/// The prompt of the dialog, as the user reads it.
fn prompt_of(setup: &Setup, cx: &mut VisualTestContext) -> String {
    cx.update(|_, app| setup.workspace.read(app).assistant_prompt_for_test(app)).unwrap_or_default()
}

#[gpui::test]
fn assistant_commands_use_their_configured_routing_models(cx: &mut TestAppContext) {
    let mut config = configured(true, true);
    config.ai.routing.fast_model = Some("fast-model".to_owned());
    config.ai.routing.reasoning_model = Some("reasoning-model".to_owned());
    config.layout = vec![crate::workspace::toolbar::Button::new("ai:improve", olivin_ui::IconName::Wand)];
    let (_setup, offline, cx) = open(cx, "one two", config, vec![Ok("FAST".to_owned())]);
    press(cx, "secondary-a");
    click_on(cx, "toolbar-top-0");
    click_on(cx, "assistant-send");
    assert_eq!(models(&offline), vec!["fast-model"]);
}

#[gpui::test]
fn an_assistant_command_without_a_route_uses_the_default_model(cx: &mut TestAppContext) {
    let mut config = configured(true, true);
    config.ai.routing.reasoning_model = Some("reasoning-model".to_owned());
    config.layout = vec![crate::workspace::toolbar::Button::new("ai:correct", olivin_ui::IconName::Wand)];
    let (_setup, offline, cx) = open(cx, "one two", config, vec![Ok("DEFAULT".to_owned())]);
    press(cx, "secondary-a");
    click_on(cx, "toolbar-top-0");
    click_on(cx, "assistant-send");

    assert_eq!(models(&offline), vec!["small"]);
}

#[gpui::test]
fn a_reasoning_toolbar_command_uses_the_reasoning_model(cx: &mut TestAppContext) {
    let mut config = configured(true, true);
    config.ai.routing.reasoning_model = Some("reasoning-model".to_owned());
    config.layout = vec![crate::workspace::toolbar::Button::new("ai:to-list", olivin_ui::IconName::Wand)];
    let (_setup, offline, cx) = open(cx, "one two", config, vec![Ok("LIST".to_owned())]);
    press(cx, "secondary-a");
    click_on(cx, "toolbar-top-0");
    click_on(cx, "assistant-send");
    assert_eq!(models(&offline), vec!["reasoning-model"]);
}

#[gpui::test]
fn a_manual_prompt_uses_the_default_model(cx: &mut TestAppContext) {
    let mut config = configured(true, true);
    config.ai.routing.fast_model = Some("fast-model".to_owned());
    config.ai.routing.reasoning_model = Some("reasoning-model".to_owned());
    let (_setup, offline, cx) = open(cx, "one two", config, vec![Ok("MANUAL".to_owned())]);
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    click_on(cx, "assistant-prompt");
    press(cx, "secondary-a");
    cx.simulate_input("Write this another way");
    repaint(cx);
    click_on(cx, "assistant-send");

    assert_eq!(models(&offline), vec!["small"]);
}

fn manual_improve_ignores_automatic_rewrite_threshold(cx: &mut TestAppContext, rewrite_enabled: bool) {
    let mut config = configured(true, true);
    config.ai.rewrite_enabled = rewrite_enabled;
    config.ai.rewrite_min_length = 100;
    let (_setup, offline, cx) = open(cx, "short", config, vec![Ok("better".to_owned())]);
    press(cx, "secondary-a");
    assert!(asked(&offline).is_empty(), "selection alone never sends a request");
    press(cx, "secondary-shift-space");
    bounds(cx, "assistant");
    assert!(asked(&offline).is_empty(), "opening the manual command does not send");
    click_on(cx, "assistant-send");
    assert_eq!(asked(&offline).len(), 1);
}

#[gpui::test]
fn manual_improve_works_when_automatic_rewrite_is_off(cx: &mut TestAppContext) {
    manual_improve_ignores_automatic_rewrite_threshold(cx, false);
}

#[gpui::test]
fn manual_improve_works_below_the_automatic_threshold(cx: &mut TestAppContext) {
    manual_improve_ignores_automatic_rewrite_threshold(cx, true);
}

#[gpui::test]
fn the_assistant_waits_for_consent_before_it_sends_anything(cx: &mut TestAppContext) {
    let (setup, offline, cx) = open(cx, "one two", configured(true, false), vec![Ok("ONE TWO".to_owned())]);
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    bounds(cx, "assistant");
    bounds(cx, "assistant-consent");
    assert!(bounds(cx, "assistant-prompt").size.height > px(0.));

    click_on(cx, "assistant-send");
    assert!(asked(&offline).is_empty(), "nothing leaves the computer before the user agrees");
    assert!(notice_of(&setup, cx).contains("Agree"), "{}", notice_of(&setup, cx));

    click_on(cx, "assistant-consent");
    assert!(
        setup.workspace.read_with(cx, |ws, _| ws.assistant_has_consent_for_test()),
        "the notice goes away once agreed"
    );
    press(cx, "enter");
    assert_eq!(asked(&offline).len(), 1, "{}", notice_of(&setup, cx));
    assert!(ready(&setup, cx), "{}", notice_of(&setup, cx));
    let question = asked(&offline).first().cloned().unwrap_or_default();
    assert!(question.contains("The selection:\none two"), "{question}");
}

#[gpui::test]
fn a_turned_off_assistant_says_so_instead_of_asking(cx: &mut TestAppContext) {
    let (setup, offline, cx) = open(cx, "one", configured(false, true), Vec::new());
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    assert!(cx.debug_bounds(selector("assistant")).is_none(), "no dialog opens");
    assert!(status_of(&setup, cx).contains("off"), "{}", status_of(&setup, cx));
    assert!(asked(&offline).is_empty());
}

#[gpui::test]
fn a_note_without_a_selection_is_not_asked_about(cx: &mut TestAppContext) {
    let (setup, offline, cx) = open(cx, "one", configured(true, true), Vec::new());
    press(cx, "secondary-shift-space");
    assert!(cx.debug_bounds(selector("assistant")).is_none());
    assert!(status_of(&setup, cx).contains("Select the text"), "{}", status_of(&setup, cx));
    assert!(asked(&offline).is_empty());
}

#[gpui::test]
fn a_window_without_a_note_has_nothing_to_ask_about(cx: &mut TestAppContext) {
    let (setup, offline, cx) = opened(cx, &[], &[], configured(true, true), Vec::new());
    press(cx, "secondary-shift-space");
    assert!(cx.debug_bounds(selector("assistant")).is_none());
    assert!(status_of(&setup, cx).contains("Open a note"), "{}", status_of(&setup, cx));
    assert!(asked(&offline).is_empty());
}

#[gpui::test]
fn an_endpoint_that_is_missing_is_explained_in_the_dialog(cx: &mut TestAppContext) {
    let mut config = configured(true, true);
    config.ai.endpoint.clear();
    let (setup, offline, cx) = open(cx, "one", config, Vec::new());
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    bounds(cx, "assistant");
    assert!(notice_of(&setup, cx).contains("Name the endpoint"), "{}", notice_of(&setup, cx));
    click_on(cx, "assistant-send");
    assert!(asked(&offline).is_empty());
}

#[gpui::test]
fn an_endpoint_that_carries_a_password_is_refused_in_the_dialog(cx: &mut TestAppContext) {
    let (setup, offline, cx) = open(cx, "one", configured(true, true), Vec::new());
    setup
        .workspace
        .update(cx, |workspace, _| workspace.assistant_endpoint_for_test("https://user:secret@writing.example.com/v1"));
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    bounds(cx, "assistant");
    let notice = notice_of(&setup, cx);
    assert!(notice.contains("user name"), "{notice}");
    assert!(!notice.contains("secret"), "the password never comes back: {notice}");
    click_on(cx, "assistant-send");
    assert!(asked(&offline).is_empty(), "nothing leaves the computer through an address the user did not name");
}

#[gpui::test]
fn retry_clears_the_previous_answer_while_waiting(cx: &mut TestAppContext) {
    let (setup, _offline, cx) =
        open(cx, "one", configured(true, true), vec![Ok("first".to_owned()), Ok("second".to_owned())]);
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    click_on(cx, "assistant-send");
    assert!(ready(&setup, cx));
    let workspace = setup.workspace.clone();
    cx.update(|window, app| {
        workspace.update(app, |workspace, cx| {
            workspace.assistant_retry(window, cx);
            assert!(!workspace.assistant_state_for_test().unwrap().1, "old answer must not remain visible");
        });
    });
    repaint(cx);
    assert!(ready(&setup, cx));
    click_on(cx, "assistant-replace");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("second"));
}

#[gpui::test]
fn a_late_reply_cannot_repopulate_a_reopened_dialog(cx: &mut TestAppContext) {
    let (setup, _offline, cx) = open(cx, "one", configured(true, true), vec![Ok("first".to_owned())]);
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    click_on(cx, "assistant-send");
    let generation = setup.workspace.read_with(cx, |workspace, _| workspace.assistant_generation_for_test());
    click_on(cx, "assistant-cancel");
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    bounds(cx, "assistant");
    setup.workspace.update(cx, |workspace, cx| workspace.assistant_reply_for_test(generation, "late", cx));
    repaint(cx);
    assert!(!ready(&setup, cx), "a reply from the dismissed dialog must be ignored");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("one"));
}

#[gpui::test]
fn the_answer_replaces_the_selected_text(cx: &mut TestAppContext) {
    let (setup, offline, cx) = open(cx, "one two", configured(true, true), vec![Ok("ONE TWO".to_owned())]);
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    click_on(cx, "assistant-send");
    assert_eq!(asked(&offline).len(), 1);
    assert!(ready(&setup, cx));
    bounds(cx, "assistant-result");
    click_on(cx, "assistant-replace");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("ONE TWO"));
    assert!(
        setup.workspace.read_with(cx, |ws, _| ws.assistant_state_for_test()).is_none(),
        "the dialog closes after the change"
    );
}

#[gpui::test]
fn answer_applies_to_the_second_editor_and_undoes(cx: &mut TestAppContext) {
    let (setup, _offline, cx) = open(cx, "one", configured(true, true), vec![Ok("two".to_owned())]);
    setup.workspace.update_in(cx, |workspace, window, cx| workspace.duplicate_assistant_note_for_test(window, cx));
    repaint(cx);
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    press(cx, "enter");
    click_on(cx, "assistant-replace");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("two"));
    press(cx, "secondary-z");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("one"));
}

#[gpui::test]
fn requests_refuse_changed_selection_and_another_duplicate(cx: &mut TestAppContext) {
    let (setup, offline, cx) = open(cx, "one two", configured(true, true), vec![Ok("answer".to_owned())]);
    press(cx, "home");
    press(cx, "shift-right");
    press(cx, "secondary-shift-space");
    setup.workspace.update(cx, |workspace, cx| workspace.select_assistant_note_for_test(cx));
    press(cx, "enter");
    assert!(asked(&offline).is_empty());
    assert!(notice_of(&setup, cx).contains("selection changed"));
    setup.workspace.update_in(cx, |workspace, window, cx| workspace.duplicate_assistant_note_for_test(window, cx));
    setup.workspace.update_in(cx, |workspace, window, cx| workspace.assistant_retry(window, cx));
    assert!(asked(&offline).is_empty());
    assert!(notice_of(&setup, cx).contains("original note"));
}

#[gpui::test]
fn answer_refuses_changed_selection_and_another_duplicate(cx: &mut TestAppContext) {
    let (setup, _offline, cx) = open(cx, "one two", configured(true, true), vec![Ok("answer".to_owned())]);
    press(cx, "home");
    press(cx, "shift-right");
    press(cx, "secondary-shift-space");
    press(cx, "enter");
    setup.workspace.update(cx, |workspace, cx| workspace.select_assistant_note_for_test(cx));
    click_on(cx, "assistant-insert");
    assert!(notice_of(&setup, cx).contains("selection changed"));
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("one two"));
    setup.workspace.update_in(cx, |workspace, window, cx| workspace.duplicate_assistant_note_for_test(window, cx));
    repaint(cx);
    click_on(cx, "assistant-replace");
    assert!(notice_of(&setup, cx).contains("original note"));
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("one two"));
}

#[gpui::test]
fn the_answer_can_be_inserted_below_the_selection(cx: &mut TestAppContext) {
    let (setup, _offline, cx) = open(cx, "one", configured(true, true), vec![Ok("more".to_owned())]);
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    press(cx, "enter");
    click_on(cx, "assistant-insert");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("one\n\nmore"));
}

#[gpui::test]
fn the_keys_send_close_and_apply_the_answer(cx: &mut TestAppContext) {
    let (setup, offline, cx) =
        open(cx, "one", configured(true, true), vec![Ok("two".to_owned()), Ok("four".to_owned())]);
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    press(cx, "secondary-enter");
    assert!(ready(&setup, cx), "the first modifier enter asks instead of rewriting");
    press(cx, "secondary-enter");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("two"));

    // In a note again, the other modifier enter puts the answer below the selection.
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    press(cx, "enter");
    assert_eq!(asked(&offline).len(), 2);
    press(cx, "secondary-shift-enter");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("two\n\nfour"));
}

#[gpui::test]
fn escape_closes_the_assistant_without_touching_the_note(cx: &mut TestAppContext) {
    let (setup, _offline, cx) = open(cx, "one", configured(true, true), vec![Ok("two".to_owned())]);
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    press(cx, "enter");
    press(cx, "escape");
    assert!(setup.workspace.read_with(cx, |ws, _| ws.assistant_state_for_test()).is_none());
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("one"));
}

#[gpui::test]
fn the_answer_can_be_copied_and_asked_again(cx: &mut TestAppContext) {
    let (setup, offline, cx) =
        open(cx, "one", configured(true, true), vec![Ok("first".to_owned()), Ok("second".to_owned())]);
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    press(cx, "enter");
    assert!(ready(&setup, cx));
    click_on(cx, "assistant-copy");
    let copied = cx.update(|_, app| app.read_from_clipboard().and_then(|item| item.text())).unwrap_or_default();
    assert_eq!(copied, "first");
    assert_eq!(notice_of(&setup, cx), "The answer is on the clipboard");

    click_on(cx, "assistant-retry");
    assert_eq!(asked(&offline).len(), 2, "retrying asks the same question again");
    assert!(notice_of(&setup, cx).contains("ready") || ready(&setup, cx), "{}", notice_of(&setup, cx));
    click_on(cx, "assistant-copy");
    let copied = cx.update(|_, app| app.read_from_clipboard().and_then(|item| item.text())).unwrap_or_default();
    assert_eq!(copied, "second");
}

#[gpui::test]
fn alt_keys_run_ready_result_actions_without_catching_unrelated_keys(cx: &mut TestAppContext) {
    let (setup, offline, cx) = open(
        cx,
        "one",
        configured(true, true),
        vec![Ok("first".to_owned()), Ok("second".to_owned()), Ok("third".to_owned()), Ok("fourth".to_owned())],
    );
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    press(cx, "enter");
    assert!(ready(&setup, cx));

    press(cx, "alt-x");
    assert!(ready(&setup, cx), "an unrelated Alt key leaves the answer alone");

    press(cx, "alt-c");
    let copied = cx.update(|_, app| app.read_from_clipboard().and_then(|item| item.text())).unwrap_or_default();
    assert_eq!(copied, "first");

    press(cx, "alt-t");
    assert_eq!(asked(&offline).len(), 2, "Alt+T asks the same question again");
    assert!(ready(&setup, cx));

    press(cx, "alt-i");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("one\n\nsecond"));

    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    press(cx, "enter");
    press(cx, "alt-r");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("third"));

    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    press(cx, "enter");
    press(cx, "alt-d");
    assert!(setup.workspace.read_with(cx, |workspace, _| workspace.assistant_state_for_test()).is_none());
}

#[gpui::test]
fn a_service_that_fails_says_why_and_changes_nothing(cx: &mut TestAppContext) {
    let (setup, offline, cx) = open(cx, "one", configured(true, true), vec![Err("The service is down".to_owned())]);
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    press(cx, "enter");
    assert_eq!(asked(&offline).len(), 1);
    assert!(!ready(&setup, cx));
    assert_eq!(notice_of(&setup, cx), "The service is down");
    click_on(cx, "assistant-replace");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("one"), "a failure never changes the note");
}

#[gpui::test]
fn an_answer_for_text_that_changed_before_it_arrived_is_refused(cx: &mut TestAppContext) {
    let (setup, _offline, cx) = open(cx, "one", configured(true, true), vec![Ok("two".to_owned())]);
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    press(cx, "enter");
    assert!(ready(&setup, cx), "{}", notice_of(&setup, cx));

    // The note is edited elsewhere while the answer is waiting.
    fs::write(setup.fixture.root.join("a.md"), "changed by another program").expect("a changed note");
    apply(cx, &setup.workspace, vec![VaultEvent::Changed(path("a.md"))]);
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("changed by another program"));

    click_on(cx, "assistant-replace");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("changed by another program"));
    assert!(notice_of(&setup, cx).contains("changed since the question"), "{}", notice_of(&setup, cx));
}

#[gpui::test]
fn a_template_and_a_kept_prompt_fill_the_prompt(cx: &mut TestAppContext) {
    let config = configured(true, true);
    let template = config.ai.templates.first().map(|template| template.prompt.clone()).unwrap_or_default();
    let (setup, offline, cx) = open(cx, "one", config, vec![Ok("two".to_owned())]);
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    bounds(cx, "assistant-template-0");
    click_on(cx, "assistant-template-0");
    assert_eq!(prompt_of(&setup, cx), template);

    // The prompt that was asked is kept, and comes back in the dialog.
    click_on(cx, "assistant-prompt");
    press(cx, "secondary-a");
    cx.simulate_input("Make it shorter");
    repaint(cx);
    press(cx, "enter");
    assert_eq!(
        asked(&offline),
        [
            "Instruction: Make it shorter\n\nThe note is a.md\n\nThe note around the selection:\none\n\nThe selection:\none"
        ]
    );
    press(cx, "escape");
    press(cx, "secondary-shift-space");
    scroll_settings(cx, "assistant-history", -500.);
    click_on(cx, "assistant-recent-0");
    assert_eq!(prompt_of(&setup, cx), "Make it shorter");
}

#[gpui::test]
fn revisiting_an_instruction_preserves_literal_placeholders(cx: &mut TestAppContext) {
    let literal = "Explain {{selection}} in {{note}} on {{date}}.";
    let mut config = configured(true, true);
    config.ai.recent.push(literal.to_owned());
    let (setup, offline, cx) = open(cx, "different text", config, vec![]);
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    scroll_settings(cx, "assistant-history", -500.);
    click_on(cx, "assistant-recent-0");
    assert_eq!(prompt_of(&setup, cx), literal);
    assert!(asked(&offline).is_empty());
}

#[gpui::test]
fn shift_enter_continues_the_prompt_until_submit(cx: &mut TestAppContext) {
    let (setup, offline, cx) = open(cx, "one", configured(true, true), vec![Ok("answer".into())]);
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    click_on(cx, "assistant-prompt");
    press(cx, "secondary-a");
    cx.simulate_input("First");
    press(cx, "shift-enter");
    cx.simulate_input("Second");
    repaint(cx);
    assert!(asked(&offline).is_empty());
    assert_eq!(prompt_of(&setup, cx), "First\nSecond");
    press(cx, "secondary-enter");
    let requests = asked(&offline);
    assert_eq!(requests.len(), 1);
    assert!(requests.first().is_some_and(|s| s.starts_with("Instruction: First\nSecond\n\n")));
}

#[gpui::test]
fn editing_a_template_preserves_its_position_and_cancel_discards_changes(cx: &mut TestAppContext) {
    let (setup, cx) = setup_from(cx, &[], &[], Some(json!({"editing_toolbar": Config::default()})));
    open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    toolbar_click(cx, "AI");
    let original = saved(&setup)["editing_toolbar"]["ai"]["templates"].clone();
    toolbar_click(cx, "ai-template-edit-1");
    assert!(
        cx.debug_bounds("settings-toolbar-ai-template-cancel").is_some(),
        "Edit should open the form. Button {:?}, panel {:?}",
        bounds(cx, "settings-toolbar-ai-template-edit-1"),
        bounds(cx, "settings-body")
    );
    toolbar_input(cx, "Template name", "Discard this");
    toolbar_click(cx, "ai-template-cancel");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["templates"], original);
    toolbar_click(cx, "ai-template-edit-1");
    toolbar_input(cx, "Template name", "New title");
    toolbar_click(cx, "ai-template-save");
    let mut expected = original;
    expected[1]["name"] = json!("New title");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["templates"], expected);
    toolbar_click(cx, "ai-template-edit-1");
    toolbar_input(cx, "Template prompt", "Rephrase {{selection}}");
    toolbar_click(cx, "ai-template-remove-0");
    toolbar_click(cx, "ai-template-save");
    assert_eq!(
        saved(&setup)["editing_toolbar"]["ai"]["templates"][0],
        json!({
            "name": "New title", "prompt": "Rephrase {{selection}}"
        })
    );
}

#[gpui::test]
fn the_settings_page_keeps_the_service_and_no_key(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    toolbar_click(cx, "AI");
    assert!(!Config::default().ai.enabled, "the assistant starts off");
    toolbar_click(cx, "ai-enabled");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["enabled"], true);
    toolbar_click(cx, "ai-consent");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["consent"], true);
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["inline_after_pause"], false);
    toolbar_click(cx, "ai-inline-pause");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["inline_after_pause"], true);
    toolbar_click(cx, "ai-format-Ollama");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["format"], "Ollama");

    toolbar_input(cx, "Endpoint", "http://localhost:11434");
    toolbar_input(cx, "Temperature", "0.5");
    toolbar_click(cx, "ai-service");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["endpoint"], "http://localhost:11434");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["temperature"], 0.5);

    // A temperature outside the range keeps the service as it was.
    toolbar_input(cx, "Temperature", "9");
    toolbar_click(cx, "ai-service");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["temperature"], 0.5);

    let ai = saved(&setup)["editing_toolbar"]["ai"].as_object().cloned().expect("the assistant of the settings");
    assert!(ai.get("key").is_none(), "the key never reaches the settings file: {ai:?}");
    assert!(ai.get("ApiKey").is_none());
}

#[gpui::test]
fn a_template_can_be_added_from_the_settings_page(cx: &mut TestAppContext) {
    let (setup, cx) = setup_from(cx, &[], &[], Some(json!({"editing_toolbar": Config::default()})));
    open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    toolbar_click(cx, "AI");
    let before = saved(&setup)["editing_toolbar"]["ai"]["templates"].as_array().map(Vec::len).unwrap_or_default();
    toolbar_input(cx, "Template name", "Shorter");
    toolbar_input(cx, "Template prompt", "Say {{selection}} in five words.");
    toolbar_click(cx, "ai-template-add");
    let templates = saved(&setup)["editing_toolbar"]["ai"]["templates"].clone();
    assert_eq!(templates.as_array().map(Vec::len), Some(before + 1));
    assert_eq!(templates[before]["name"], "Shorter");
    assert_eq!(templates[before]["prompt"], "Say {{selection}} in five words.");
    assert_eq!(ai::fill("Say {{selection}} in five words.", "this", "a.md"), "Say this in five words.");
}

/// The preview of the canvas in the open dialog: the path it would get and its cards.
fn canvas_of(setup: &Setup, cx: &mut VisualTestContext) -> Option<(String, Vec<String>)> {
    setup.workspace.update(cx, |workspace, _| workspace.assistant_canvas_for_test())
}

#[gpui::test]
fn the_answer_becomes_a_canvas_of_one_card_per_idea(cx: &mut TestAppContext) {
    let (setup, _offline, cx) =
        open(cx, "one", configured(true, true), vec![Ok("# Plan\n- first idea\n- second idea".to_owned())]);
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    press(cx, "enter");
    click_on(cx, "assistant-canvas");
    bounds(cx, "assistant-canvas-preview");
    let (path, cards) = canvas_of(&setup, cx).expect("the preview of the canvas");
    assert_eq!(path, "a canvas.canvas");
    assert_eq!(cards, ["Plan", "first idea", "second idea"]);

    click_on(cx, "assistant-canvas-create");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("one"), "a file on its own leaves the note as it is");
    let json = disk(&setup.fixture, "a canvas.canvas");
    let doc = olivin_canvas::CanvasDoc::from_json(&json).expect("the canvas file reads");
    assert_eq!(doc.nodes.len(), 3);
    assert!(status_of(&setup, cx).contains("Created a canvas.canvas"), "{}", status_of(&setup, cx));
    assert!(
        setup.workspace.read_with(cx, |ws, _| ws.assistant_state_for_test()).is_none(),
        "the dialog closes once the file is written"
    );
}

#[gpui::test]
fn the_canvas_can_be_created_and_embedded_in_one_go(cx: &mut TestAppContext) {
    let (setup, _offline, cx) = open(cx, "one", configured(true, true), vec![Ok("an idea".to_owned())]);
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    press(cx, "enter");
    click_on(cx, "assistant-canvas");
    bounds(cx, "assistant-canvas-embed");
    click_on(cx, "assistant-canvas-embed");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("![[a canvas.canvas]]"));
    assert!(setup.fixture.root.join("a canvas.canvas").exists(), "the file is there too");
}

#[gpui::test]
fn canvas_embed_rejects_a_duplicate_editor_but_create_only_still_works(cx: &mut TestAppContext) {
    let (setup, _offline, cx) = open(cx, "one", configured(true, true), vec![Ok("an idea".to_owned())]);
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    press(cx, "enter");
    click_on(cx, "assistant-canvas");
    setup.workspace.update_in(cx, |workspace, window, cx| {
        workspace.duplicate_assistant_note_for_test(window, cx);
    });
    repaint(cx);
    click_on(cx, "assistant-canvas-embed");
    assert!(notice_of(&setup, cx).contains("original note"));
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("one"));
    assert!(!setup.fixture.root.join("a canvas.canvas").exists());
    click_on(cx, "assistant-canvas-create");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("one"));
    assert!(setup.fixture.root.join("a canvas.canvas").exists());
}

#[gpui::test]
fn canvas_embed_rejects_a_changed_selection_without_creating_a_file(cx: &mut TestAppContext) {
    let (setup, offline, cx) = open(cx, "one two", configured(true, true), vec![Ok("an idea".to_owned())]);
    press(cx, "home");
    press(cx, "shift-right");
    press(cx, "secondary-shift-space");
    press(cx, "enter");
    assert_eq!(asked(&offline).len(), 1);
    click_on(cx, "assistant-canvas");
    setup.workspace.update(cx, |workspace, cx| workspace.select_assistant_note_for_test(cx));
    click_on(cx, "assistant-canvas-embed");
    assert!(notice_of(&setup, cx).contains("selection changed"));
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("one two"));
    assert!(!setup.fixture.root.join("a canvas.canvas").exists());
}

#[gpui::test]
fn back_to_the_text_drops_the_canvas_without_a_file(cx: &mut TestAppContext) {
    let (setup, _offline, cx) = open(cx, "one", configured(true, true), vec![Ok("an idea".to_owned())]);
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    press(cx, "enter");
    click_on(cx, "assistant-canvas");
    bounds(cx, "assistant-canvas-preview");
    click_on(cx, "assistant-canvas-cancel");
    assert!(cx.debug_bounds(selector("assistant-canvas-preview")).is_none(), "the preview is gone");
    assert!(canvas_of(&setup, cx).is_none());
    assert!(!setup.fixture.root.join("a canvas.canvas").exists());
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("one"));
}

#[gpui::test]
fn an_answer_without_a_line_makes_no_canvas(cx: &mut TestAppContext) {
    let (setup, _offline, cx) = open(cx, "one", configured(true, true), vec![Ok("#\n>\n---".to_owned())]);
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    press(cx, "enter");
    click_on(cx, "assistant-canvas");
    assert!(notice_of(&setup, cx).contains("no text"), "{}", notice_of(&setup, cx));
    assert!(!setup.fixture.root.join("a canvas.canvas").exists(), "nothing is written without cards");
}

#[gpui::test]
fn a_note_that_changed_keeps_the_canvas_out_of_the_text(cx: &mut TestAppContext) {
    let (setup, _offline, cx) = open(cx, "one", configured(true, true), vec![Ok("an idea".to_owned())]);
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    press(cx, "enter");
    click_on(cx, "assistant-canvas");
    fs::write(setup.fixture.root.join("a.md"), "changed by another program").expect("a changed note");
    apply(cx, &setup.workspace, vec![VaultEvent::Changed(path("a.md"))]);

    click_on(cx, "assistant-canvas-embed");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("changed by another program"));
    assert!(notice_of(&setup, cx).contains("changed since the question"), "{}", notice_of(&setup, cx));
    assert!(!setup.fixture.root.join("a canvas.canvas").exists(), "no canvas is made from text that changed");
}

#[gpui::test]
fn a_new_question_drops_the_canvas_of_the_old_answer(cx: &mut TestAppContext) {
    let (setup, _offline, cx) =
        open(cx, "one", configured(true, true), vec![Ok("an idea".to_owned()), Ok("another idea".to_owned())]);
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    press(cx, "enter");
    click_on(cx, "assistant-canvas");
    assert_eq!(canvas_of(&setup, cx).map(|(_, cards)| cards), Some(vec!["an idea".to_owned()]));

    // Asking again answers a different question: the preview of the old answer goes.
    click_on(cx, "assistant-retry");
    repaint(cx);
    assert!(canvas_of(&setup, cx).is_none(), "the preview belongs to the answer it was made from");
    assert!(cx.debug_bounds(selector("assistant-canvas-preview")).is_none(), "the preview leaves the screen");

    click_on(cx, "assistant-canvas");
    assert_eq!(canvas_of(&setup, cx).map(|(_, cards)| cards), Some(vec!["another idea".to_owned()]));
    assert!(!setup.fixture.root.join("a canvas.canvas").exists(), "a preview writes nothing");

    // Closing the dialog with a preview open leaves the vault alone.
    click_on(cx, "assistant-cancel");
    assert!(canvas_of(&setup, cx).is_none(), "closing the dialog drops the preview");
    assert!(!setup.fixture.root.join("a canvas.canvas").exists(), "closing writes nothing");
}

#[gpui::test]
fn a_canvas_whose_name_is_taken_gets_a_number(cx: &mut TestAppContext) {
    let kept = "{\"nodes\":[],\"edges\":[]}";
    let (setup, _offline, cx) = opened(
        cx,
        &[("a.md", "one"), ("a canvas.canvas", kept)],
        &["a.md"],
        configured(true, true),
        vec![Ok("an idea".to_owned())],
    );
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    press(cx, "enter");
    click_on(cx, "assistant-canvas");
    assert_eq!(canvas_of(&setup, cx).map(|(path, _)| path).as_deref(), Some("a canvas.canvas"));

    click_on(cx, "assistant-canvas-embed");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("![[a canvas 1.canvas]]"), "the link reaches the new file");
    assert_eq!(disk(&setup.fixture, "a canvas.canvas"), kept, "the canvas that was there keeps its text");
    let made = disk(&setup.fixture, "a canvas 1.canvas");
    assert_eq!(olivin_canvas::CanvasDoc::from_json(&made).expect("the canvas file reads").nodes.len(), 1);
    assert!(status_of(&setup, cx).contains("Created a canvas 1.canvas"), "{}", status_of(&setup, cx));
}

#[gpui::test]
fn what_the_request_carries_can_be_taken_out_and_put_back(cx: &mut TestAppContext) {
    let (setup, offline, cx) = open(
        cx,
        "---\ntags: alpha\n---\n\nAn intro line.\n\nChosen text.\n",
        configured(true, true),
        vec![Ok("CHOSEN TEXT".to_owned()), Ok("CHOSEN TEXT AGAIN".to_owned())],
    );
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    bounds(cx, "assistant");
    // The dialog shows the text around the selection and the properties before they leave.
    bounds(cx, "assistant-context");
    bounds(cx, "assistant-context-counts");
    bounds(cx, "assistant-context-preview");
    bounds(cx, "assistant-properties-preview");
    bounds(cx, "assistant-context-off");
    bounds(cx, "assistant-properties-off");

    // Both are taken out, one at a time, and the dialog stops showing them as sent.
    click_on(cx, "assistant-context-off");
    // GPUI retains old debug bounds. Check the newly rendered controls and the outgoing request.
    bounds(cx, "assistant-context-on");
    click_on(cx, "assistant-properties-off");
    bounds(cx, "assistant-properties-on");

    click_on(cx, "assistant-send");
    repaint(cx);
    assert!(ready(&setup, cx), "{}", notice_of(&setup, cx));
    let taken_out = asked(&offline).first().cloned().unwrap_or_default();
    assert!(taken_out.contains("The selection:\n---"), "the selection always leaves:\n{taken_out}");
    assert!(
        !taken_out.contains("The note around the selection:"),
        "the removed text is not in the request:\n{taken_out}"
    );
    assert!(!taken_out.contains("Its properties:"), "the removed properties are not in the request:\n{taken_out}");

    // Putting them back sends them again, and the selection stays in both requests.
    click_on(cx, "assistant-context-on");
    click_on(cx, "assistant-properties-on");
    click_on(cx, "assistant-send");
    repaint(cx);
    assert!(ready(&setup, cx), "{}", notice_of(&setup, cx));
    let restored = asked(&offline).get(1).cloned().unwrap_or_default();
    assert!(restored.contains("The note around the selection:"), "{restored}");
    assert!(restored.contains("Its properties:\ntags: alpha"), "{restored}");
    assert!(restored.contains("The selection:\n---"), "{restored}");
}

#[gpui::test]
fn retry_respects_removed_context_after_cancelling_a_mention(cx: &mut TestAppContext) {
    let (setup, offline, cx) = open(
        cx,
        "---\ntags: private-tag\n---\n\nPrivate note text.\n",
        configured(true, true),
        vec![Ok("first".to_owned()), Ok("second".to_owned())],
    );
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    click_on(cx, "assistant-send");
    repaint(cx);
    assert!(ready(&setup, cx), "{}", notice_of(&setup, cx));
    let first = asked(&offline).first().cloned().unwrap_or_default();
    assert!(first.contains("Its properties:\ntags: private-tag"), "{first}");

    click_on(cx, "assistant-context-off");
    click_on(cx, "assistant-properties-off");
    click_on(cx, "assistant-prompt");
    press(cx, "secondary-a");
    cx.simulate_input("Review @");
    repaint(cx);
    bounds(cx, "assistant-mentions");
    press(cx, "escape");
    assert_eq!(prompt_of(&setup, cx), "Review @");
    assert_eq!(asked(&offline).len(), 1);
    click_on(cx, "assistant-retry");
    repaint(cx);
    assert!(ready(&setup, cx), "{}", notice_of(&setup, cx));
    let retry = asked(&offline).get(1).cloned().unwrap_or_default();
    assert!(retry.contains("Review @"), "{retry}");
    assert!(!retry.contains("The note around the selection:"), "{retry}");
    assert!(!retry.contains("Its properties:"), "{retry}");
}

#[gpui::test]
fn mention_keys_and_clicks_edit_the_prompt_without_sending(cx: &mut TestAppContext) {
    let (setup, offline, cx) = open(cx, "one two", configured(true, true), Vec::new());
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    click_on(cx, "assistant-context-off");
    click_on(cx, "assistant-prompt");
    press(cx, "secondary-a");
    cx.simulate_input("Review @");
    repaint(cx);
    bounds(cx, "assistant-mentions");
    press(cx, "down");
    press(cx, "tab");
    assert_eq!(prompt_of(&setup, cx), "Review @context ");
    bounds(cx, "assistant-context-on");
    cx.simulate_input("@sel");
    repaint(cx);
    press(cx, "enter");
    assert_eq!(prompt_of(&setup, cx), "Review @context @selection ");
    assert!(asked(&offline).is_empty());
    cx.simulate_input("@");
    repaint(cx);
    press(cx, "escape");
    assert_eq!(prompt_of(&setup, cx), "Review @context @selection @");
    cx.simulate_input("prop");
    repaint(cx);
    click_on(cx, "assistant-mention-0");
    assert_eq!(prompt_of(&setup, cx), "Review @context @selection @properties ");
    assert!(asked(&offline).is_empty());
}

#[gpui::test]
fn dragging_the_prompt_header_stops_on_release_outside_it(cx: &mut TestAppContext) {
    use gpui::MouseButton;
    let (setup, offline, cx) = open(cx, "one two", configured(true, true), Vec::new());
    press(cx, "secondary-a");
    press(cx, "secondary-shift-space");
    let prompt = prompt_of(&setup, cx);
    let initial = bounds(cx, "assistant").origin;
    let grip = bounds(cx, "assistant-grip").center();
    let delta = point(px(90.), px(-36.));
    cx.simulate_mouse_down(grip, MouseButton::Left, Modifiers::default());
    repaint(cx);
    cx.simulate_mouse_move(grip + delta, Some(MouseButton::Left), Modifiers::default());
    repaint(cx);
    assert_eq!(bounds(cx, "assistant").origin, initial + delta);
    let outside = point(px(5.), px(4.));
    cx.simulate_mouse_move(outside, Some(MouseButton::Left), Modifiers::default());
    repaint(cx);
    cx.simulate_mouse_up(outside, MouseButton::Left, Modifiers::default());
    repaint(cx);
    let moved = bounds(cx, "assistant").origin;
    assert!(moved.x >= px(0.) && moved.y >= px(0.), "{moved:?}");
    cx.simulate_mouse_move(grip, None, Modifiers::default());
    repaint(cx);
    assert_eq!(bounds(cx, "assistant").origin, moved);
    assert_eq!(prompt_of(&setup, cx), prompt);
    assert!(asked(&offline).is_empty());
    click_on(cx, "assistant-cancel");
    assert_eq!(prompt_of(&setup, cx), "");
}

#[gpui::test]
fn discovery_uses_the_saved_service_and_only_saves_the_chosen_model(cx: &mut TestAppContext) {
    let config = configured(true, false);
    let (setup, cx) = setup_from(cx, &[], &[], Some(json!({"editing_toolbar":config})));
    let view = open_settings(cx, &setup);
    view.update(cx, |view, _| view.model_choices_for_test(vec!["first".into(), "next".into()]));
    section(cx, "editing-toolbar");
    toolbar_click(cx, "AI");
    toolbar_click(cx, "ai-models");
    assert!(!view.read_with(cx, |v, _| v.has_model_choices_for_test()));
    toolbar_click(cx, "ai-consent");
    toolbar_click(cx, "ai-models");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["model"], "small");
    toolbar_click(cx, "ai-model-1");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["model"], "next");
    assert!(!view.read_with(cx, |v, _| v.has_model_choices_for_test()));
    toolbar_click(cx, "ai-models");
    assert!(view.read_with(cx, |v, _| v.has_model_choices_for_test()));
    bounds(cx, "settings-toolbar-ai-model-0");
    toolbar_click(cx, "ai-format-Ollama");
    assert!(!view.read_with(cx, |v, _| v.has_model_choices_for_test()));
    toolbar_input(cx, "Endpoint", "http://localhost:11434");
    toolbar_click(cx, "ai-models");
    assert!(!view.read_with(cx, |v, _| v.has_model_choices_for_test()));
}

#[gpui::test]
fn edited_service_drafts_discard_delayed_model_results(cx: &mut TestAppContext) {
    let (setup, cx) = setup_from(cx, &[], &[], Some(json!({"editing_toolbar": configured(true, true)})));
    let view = open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    toolbar_click(cx, "AI");

    for (field, value) in [("Endpoint", "https://other.example.com/v1"), ("Fast model", "my-model")] {
        let version = view.update(cx, |view, _| view.pending_model_lookup_for_test());
        toolbar_input(cx, field, value);
        view.update(cx, |view, _| view.finish_model_lookup_for_test(version));
        assert!(!view.read_with(cx, |view, _| view.has_model_choices_for_test()));
        assert_eq!(view.read_with(cx, |view, app| view.toolbar_value_for_test(field, app)), value);
    }
}

#[path = "assistant_selection_tests.rs"]
mod selection_tests;
