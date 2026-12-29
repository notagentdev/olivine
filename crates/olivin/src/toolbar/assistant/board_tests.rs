//! Headless tests of the assistant on a whiteboard, clicked and typed into like a user does: the text it
//! reads, the card it adds, and what it refuses.

use std::fs;
use std::sync::{Arc, Mutex};

use gpui::{Entity, TestAppContext, VisualTestContext, px, size};
use olivin_canvas::CanvasDoc;
use olivin_core::Vec2;
use olivin_whiteboard::{BoardSettings, WhiteboardView};
use serde_json::json;

use super::*;
use crate::root::Launch;
use crate::ui_tests::{Fixture, advance, click, disk, opening, repaint, start, status, workspace};

/// A board with one text card and one note card.
const BOARD: &str = r#"{"nodes":[
  {"id":"idea","x":0,"y":0,"width":300,"height":200,"type":"text","text":"first idea"},
  {"id":"note","x":0,"y":220,"width":300,"height":200,"type":"file","file":"note.md"}
],"edges":[]}"#;

/// A board whose only card shows a note, so it holds no text a question could read.
const NOTE_ONLY: &str = r#"{"nodes":[
  {"id":"note","x":0,"y":0,"width":300,"height":200,"type":"file","file":"note.md"}
],"edges":[]}"#;

const NOTE: &str = "# Note\ntext of the note\n";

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

fn board_view(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Entity<WhiteboardView> {
    cx.read(|app| workspace.read(app).whiteboard_for_test().cloned()).expect("a board tab")
}

/// Asks the assistant about the active whiteboard, as the command of the app does.
fn ask(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, whole: bool) {
    let id = if whole { "ai:board-whole" } else { "ai:board-card" };
    let entity = workspace.clone();
    cx.update(|window, app| entity.update(app, |workspace, cx| workspace.assistant_action(id, window, cx)));
    repaint(cx);
}

/// The status line of the open board dialog, and whether it holds an answer.
fn state(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<(String, bool)> {
    cx.read(|app| workspace.read(app).assistant_board_state_for_test())
}

/// The text of the open board dialog that a question would send.
fn context(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<String> {
    cx.read(|app| workspace.read(app).assistant_board_context_for_test())
}

fn prompt(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<String> {
    cx.read(|app| workspace.read(app).assistant_board_prompt_for_test(app))
}

/// The board this dialog is about, and how many cards it reads.
fn asked_board(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<(String, usize)> {
    cx.read(|app| workspace.read(app).assistant_board_for_test())
}

/// The questions the fake service was asked.
fn asked(offline: &Arc<Mutex<Offline>>) -> Vec<String> {
    offline.lock().expect("the fake service").asks.clone()
}

/// The text of every text card of the open board, in board order.
fn texts(cx: &TestAppContext, workspace: &Entity<Workspace>) -> String {
    let view = board_view(cx, workspace);
    cx.read(|app| {
        view.read(app).doc().nodes.iter().filter_map(|node| node.text.as_deref()).collect::<Vec<_>>().join("|")
    })
}

fn click_on(cx: &mut VisualTestContext, id: &str) {
    click(cx, id);
    repaint(cx);
}

#[gpui::test]
fn board_generation_uses_the_reasoning_model_with_default_fallback(cx: &mut TestAppContext) {
    let mut config = configured(true);
    config.ai.routing.reasoning_model = Some("reasoning".into());
    let (setup, cx) = opened(
        cx,
        &[("board.canvas", BOARD)],
        &["board.canvas"],
        config,
        vec![Ok("idea".into()), Ok("another idea".into())],
    );
    ask(cx, &setup.workspace, true);
    click_on(cx, "assistant-board-send");
    setup.workspace.update(cx, |workspace, _| workspace.toolbar.config.ai.routing.reasoning_model = None);
    click_on(cx, "assistant-board-send");
    assert_eq!(setup.offline.lock().expect("the fake service").models, vec!["reasoning", "small"]);
}

#[gpui::test]
fn the_answer_about_a_board_becomes_a_card(cx: &mut TestAppContext) {
    let (setup, cx) = opened(
        cx,
        &[("board.canvas", BOARD), ("note.md", NOTE)],
        &["board.canvas"],
        configured(true),
        vec![Ok("a second idea".to_owned())],
    );
    ask(cx, &setup.workspace, true);
    assert_eq!(asked_board(cx, &setup.workspace), Some(("board.canvas".to_owned(), 1)), "a note card gives no text");
    assert_eq!(context(cx, &setup.workspace).as_deref(), Some("first idea"));
    assert_eq!(prompt(cx, &setup.workspace), Some(board::INSTRUCTION.to_owned()));

    click_on(cx, "assistant-board-send");
    let (line, ready) = state(cx, &setup.workspace).expect("the dialog is open");
    assert!(ready, "{line}");
    let questions = asked(&setup.offline);
    let question = questions.first().expect("the service was asked");
    assert!(question.contains("first idea"), "{question}");
    assert!(question.contains("board.canvas"), "{question}");
    assert!(!question.contains("text of the note"), "the note of a card is never read: {question}");

    click_on(cx, "assistant-board-add");
    assert_eq!(state(cx, &setup.workspace), None, "the dialog closes with the card");
    assert_eq!(status(cx, &setup.workspace).as_deref(), Some("Added a card to board.canvas"));
    assert_eq!(texts(cx, &setup.workspace), "first idea|a second idea");
    advance(cx, 1500);
    let saved = CanvasDoc::from_json(&disk(&setup.fixture, "board.canvas")).expect("a canvas");
    assert_eq!(saved.nodes.len(), 3, "two text cards and the note card, and nothing else");
}

#[gpui::test]
fn a_question_about_one_card_reads_only_that_card(cx: &mut TestAppContext) {
    let (setup, cx) = opened(
        cx,
        &[("board.canvas", BOARD), ("note.md", NOTE)],
        &["board.canvas"],
        configured(true),
        vec![Ok("a card".to_owned())],
    );
    // A card the user pasted is the one card that is selected.
    let view = board_view(cx, &setup.workspace);
    setup.workspace.update(cx, |_, app| {
        view.update(app, |board, cx| board.paste_at(Vec2::new(0.0, 440.0), "chosen", cx));
    });
    repaint(cx);

    ask(cx, &setup.workspace, false);
    assert_eq!(context(cx, &setup.workspace).as_deref(), Some("chosen"));
    assert_eq!(asked_board(cx, &setup.workspace), Some(("board.canvas".to_owned(), 1)));

    click_on(cx, "assistant-board-send");
    let question = asked(&setup.offline).first().cloned().expect("the service was asked");
    assert!(question.contains("chosen"), "{question}");
    assert!(!question.contains("first idea"), "the other cards stay here: {question}");
}

#[gpui::test]
fn the_text_of_the_board_leaves_only_after_consent(cx: &mut TestAppContext) {
    let (setup, cx) = opened(
        cx,
        &[("board.canvas", BOARD), ("note.md", NOTE)],
        &["board.canvas"],
        configured(false),
        vec![Ok("a second idea".to_owned())],
    );
    ask(cx, &setup.workspace, true);
    let has_consent =
        |cx: &TestAppContext| cx.read(|app| setup.workspace.read(app).assistant_board_has_consent_for_test());
    assert!(!has_consent(cx));

    click_on(cx, "assistant-board-send");
    let (line, ready) = state(cx, &setup.workspace).expect("the dialog is open");
    assert!(!ready);
    assert!(line.contains("Agree to send the text of the board"), "{line}");
    assert!(asked(&setup.offline).is_empty(), "nothing leaves before the user agreed");

    click_on(cx, "assistant-board-consent");
    assert!(has_consent(cx));
    let (line, _) = state(cx, &setup.workspace).expect("the dialog is open");
    assert!(line.contains("press Enter to ask"), "{line}");

    click_on(cx, "assistant-board-send");
    let (line, ready) = state(cx, &setup.workspace).expect("the dialog is open");
    assert!(ready, "{line}");
    assert_eq!(asked(&setup.offline).len(), 1);
}

#[gpui::test]
fn switching_boards_does_not_add_the_answer_to_either_board(cx: &mut TestAppContext) {
    let (setup, cx) = opened(
        cx,
        &[("a.canvas", BOARD), ("b.canvas", BOARD)],
        &["b.canvas", "a.canvas"],
        configured(true),
        vec![Ok("generated".to_owned())],
    );
    ask(cx, &setup.workspace, true);
    click_on(cx, "assistant-board-send");
    assert!(state(cx, &setup.workspace).is_some_and(|(_, ready)| ready));
    // Route the tab activation through the host while the modal owns pointer input.
    let activate = |cx: &mut VisualTestContext, path: &str| {
        setup.workspace.update_in(cx, |ws, window, cx| {
            let index = ws.tabs.iter().position(|tab| tab.path().is_some_and(|p| p.as_str() == path)).unwrap();
            ws.activate(index, window, cx);
            assert_eq!(ws.active_path_for_test().as_deref(), Some(path));
        });
        repaint(cx);
    };
    activate(cx, "b.canvas");
    click_on(cx, "assistant-board-add");
    assert_eq!(texts(cx, &setup.workspace), "first idea");
    activate(cx, "a.canvas");
    assert_eq!(texts(cx, &setup.workspace), "first idea");
}

#[gpui::test]
fn removing_the_selected_card_refuses_its_answer(cx: &mut TestAppContext) {
    let (setup, cx) =
        opened(cx, &[("board.canvas", BOARD)], &["board.canvas"], configured(true), vec![Ok("generated".to_owned())]);
    let view = board_view(cx, &setup.workspace);
    view.update(cx, |board, cx| board.paste_at(Vec2::new(0.0, 440.0), "chosen", cx));
    repaint(cx);
    ask(cx, &setup.workspace, false);
    click_on(cx, "assistant-board-send");
    assert!(state(cx, &setup.workspace).is_some_and(|(_, ready)| ready));
    view.update(cx, |board, cx| board.remove_selection(cx));
    repaint(cx);
    click_on(cx, "assistant-board-add");
    let (line, _) = state(cx, &setup.workspace).expect("the dialog remains open");
    assert!(line.contains("The board changed since the question"), "{line}");
    assert_eq!(texts(cx, &setup.workspace), "first idea");
}

#[gpui::test]
fn a_board_that_changed_takes_the_answer_no_more(cx: &mut TestAppContext) {
    let (setup, cx) = opened(
        cx,
        &[("board.canvas", BOARD), ("note.md", NOTE)],
        &["board.canvas"],
        configured(true),
        vec![Ok("a second idea".to_owned())],
    );
    ask(cx, &setup.workspace, true);
    click_on(cx, "assistant-board-send");
    assert!(state(cx, &setup.workspace).is_some_and(|(_, ready)| ready));

    // Meanwhile the user changed the board the question read.
    let view = board_view(cx, &setup.workspace);
    setup.workspace.update(cx, |_, app| {
        view.update(app, |board, cx| board.paste_at(Vec2::new(0.0, 440.0), "meanwhile", cx));
    });
    repaint(cx);

    click_on(cx, "assistant-board-add");
    let (line, _) = state(cx, &setup.workspace).expect("the dialog stays open, so the board can be asked again");
    assert!(line.contains("The board changed since the question"), "{line}");
    assert_eq!(texts(cx, &setup.workspace), "first idea|meanwhile", "the answer stayed out of the board");
}

#[gpui::test]
fn closing_the_dialog_drops_the_answer_that_is_still_out(cx: &mut TestAppContext) {
    let (setup, cx) = opened(
        cx,
        &[("board.canvas", BOARD), ("note.md", NOTE)],
        &["board.canvas"],
        configured(true),
        vec![Ok("a second idea".to_owned())],
    );
    ask(cx, &setup.workspace, true);
    click_on(cx, "assistant-board-close");
    assert_eq!(state(cx, &setup.workspace), None);

    setup.workspace.update(cx, |workspace, cx| {
        workspace.assistant_board_reply_for_test(0, Ok("late".to_owned()), cx);
    });
    repaint(cx);
    assert_eq!(state(cx, &setup.workspace), None, "an answer for a closed dialog opens nothing");
    assert_eq!(texts(cx, &setup.workspace), "first idea");
}

#[gpui::test]
fn asking_about_a_note_says_to_open_a_board(cx: &mut TestAppContext) {
    let (setup, cx) = opened(cx, &[("a.md", "# A\ntext")], &["a.md"], configured(true), Vec::new());
    ask(cx, &setup.workspace, true);
    assert_eq!(
        status(cx, &setup.workspace).as_deref(),
        Some("Open a whiteboard before you ask the assistant about it")
    );
    assert_eq!(state(cx, &setup.workspace), None);
}

#[gpui::test]
fn a_board_without_text_has_nothing_to_ask_about(cx: &mut TestAppContext) {
    let (setup, cx) =
        opened(cx, &[("board.canvas", NOTE_ONLY), ("note.md", NOTE)], &["board.canvas"], configured(true), Vec::new());
    ask(cx, &setup.workspace, true);
    assert_eq!(status(cx, &setup.workspace).as_deref(), Some("The board has no text to ask about"));
    assert_eq!(state(cx, &setup.workspace), None);

    ask(cx, &setup.workspace, false);
    assert_eq!(status(cx, &setup.workspace).as_deref(), Some("Select one text card before you ask about it"));
    assert_eq!(state(cx, &setup.workspace), None);
}

#[gpui::test]
fn a_read_only_board_takes_no_card(cx: &mut TestAppContext) {
    let (setup, cx) = opened(
        cx,
        &[("board.canvas", BOARD), ("note.md", NOTE)],
        &["board.canvas"],
        configured(true),
        vec![Ok("a second idea".to_owned())],
    );
    let view = board_view(cx, &setup.workspace);
    let settings = cx.read(|app| view.read(app).settings());
    view.update(cx, |board, cx| board.set_settings(BoardSettings { read_only: true, ..settings }, cx));
    repaint(cx);

    ask(cx, &setup.workspace, true);
    click_on(cx, "assistant-board-send");
    assert!(state(cx, &setup.workspace).is_some_and(|(_, ready)| ready));

    click_on(cx, "assistant-board-add");
    let (line, _) = state(cx, &setup.workspace).expect("the dialog stays open");
    assert!(line.contains("The board is read only"), "{line}");
    assert_eq!(texts(cx, &setup.workspace), "first idea");
}
