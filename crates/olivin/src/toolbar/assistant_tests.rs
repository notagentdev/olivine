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

    click_on(cx, "assistant-retry");
    assert_eq!(asked(&offline).len(), 2, "retrying asks the same question again");
    assert!(notice_of(&setup, cx).contains("ready") || ready(&setup, cx), "{}", notice_of(&setup, cx));
    click_on(cx, "assistant-copy");
    let copied = cx.update(|_, app| app.read_from_clipboard().and_then(|item| item.text())).unwrap_or_default();
    assert_eq!(copied, "second");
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
    assert_eq!(asked(&offline), ["Make it shorter"]);
    press(cx, "escape");
    press(cx, "secondary-shift-space");
    bounds(cx, "assistant-recent-0");
    click_on(cx, "assistant-recent-0");
    assert_eq!(prompt_of(&setup, cx), "Make it shorter");
}

#[gpui::test]
fn the_settings_page_keeps_the_service_and_no_key(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    toolbar_click(cx, "AI");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["enabled"], false, "the assistant starts off");
    toolbar_click(cx, "ai-enabled");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["enabled"], true);
    toolbar_click(cx, "ai-consent");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["consent"], true);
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
    let (setup, cx) = setup(cx, &[], &[]);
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
