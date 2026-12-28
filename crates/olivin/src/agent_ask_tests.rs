//! The permission dialog with real questions from the local server.

use std::io::{BufRead, BufReader, Write};
use std::net::{Shutdown, TcpStream};
use std::path::PathBuf;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px, size};
use olivin_agent_api::{Agents, ApiError, Client, ClientError, ErrorCode, Otherwise, rule_for};
use serde_json::{Map, Value, json};

use super::super::Workspace;
use super::super::notifications::Kind;
use super::AgentAskDialog;
use crate::ui_tests::{Fixture, advance, bounds, click, opening, repaint, start, workspace};

struct Setup {
    _fixture: Fixture,
    workspace: Entity<Workspace>,
    profiles: PathBuf,
    port: u16,
    token: String,
}

impl Setup {
    fn new(cx: &mut TestAppContext) -> (Self, &mut VisualTestContext) {
        let fixture = Fixture::new(&[("a.md", "from vault"), ("b.md", "second")]);
        let (root, cx) = start(cx, &fixture, opening(&fixture));
        let workspace = workspace(cx, &root);
        let profiles = fixture.dir.path().join("agents.json");
        let mut agents = Agents::starter().expect("starter profiles");
        let profile = agents.profiles.first_mut().expect("starter profile");
        profile.allow.clear();
        profile.otherwise = Otherwise::Ask;
        let token = profile.token.clone();
        agents.save_to(&profiles).expect("save profiles");
        workspace.update(cx, |ws, cx| ws.set_agents_file(profiles.clone(), cx));
        let port = cx.read(|app| workspace.read(app).agent_port_for_test()).expect("server started");
        cx.simulate_resize(size(px(1000.), px(800.)));
        repaint(cx);
        (Self { _fixture: fixture, workspace, profiles, port, token }, cx)
    }

    fn call(
        &self,
        client: &str,
        method: &'static str,
        key: &str,
        value: &str,
    ) -> JoinHandle<Result<Value, ClientError>> {
        let (port, token, client) = (self.port, self.token.clone(), client.to_owned());
        let params = Map::from_iter([(key.to_owned(), json!(value))]);
        thread::spawn(move || Client::connect(port, &token, &client).expect("connect").call(method, params))
    }

    fn read(&self, client: &str, path: &str) -> JoinHandle<Result<Value, ClientError>> {
        self.call(client, "files.read", "path", path)
    }

    fn allow(&self) -> Vec<String> {
        Agents::load_from(&self.profiles).profiles.remove(0).allow
    }

    fn dialog(&self, cx: &VisualTestContext) -> Option<Entity<AgentAskDialog>> {
        cx.read(|app| self.workspace.read(app).agent_asks.dialog().cloned())
    }

    fn disconnectable_read(&self) -> BufReader<TcpStream> {
        let stream = TcpStream::connect(("127.0.0.1", self.port)).expect("connect");
        stream.set_read_timeout(Some(Duration::from_secs(5))).expect("socket timeout");
        let mut reader = BufReader::new(stream);
        writeln!(
            reader.get_mut(),
            "{}",
            json!({
                "jsonrpc": "2.0", "id": 1, "method": "auth", "params": {"token": self.token, "client": "disconnecting"}
            })
        )
        .expect("write auth");
        let mut line = String::new();
        reader.read_line(&mut line).expect("read auth");
        assert!(serde_json::from_str::<Value>(&line).expect("auth response").get("result").is_some());
        writeln!(
            reader.get_mut(),
            "{}",
            json!({
                "jsonrpc": "2.0", "id": 2, "method": "files.read", "params": {"path": "a.md"}
            })
        )
        .expect("write request");
        reader
    }
}

pub(in crate::workspace) fn await_condition(
    cx: &mut VisualTestContext,
    mut ready: impl FnMut(&VisualTestContext) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        repaint(cx);
        if ready(cx) {
            break;
        }
        assert!(Instant::now() < deadline, "timed out waiting for the server or client");
        thread::sleep(Duration::from_millis(5));
    }
}

fn finish_call(
    cx: &mut VisualTestContext,
    handle: JoinHandle<Result<Value, ClientError>>,
) -> Result<Value, ClientError> {
    await_condition(cx, |_| handle.is_finished());
    handle.join().expect("client thread panicked")
}

fn press(cx: &mut VisualTestContext, key: &str) {
    cx.simulate_keystrokes(key);
    repaint(cx);
}

fn check_denied(cx: &mut VisualTestContext, call: JoinHandle<Result<Value, ClientError>>) {
    assert!(matches!(finish_call(cx, call), Err(ClientError::Api(ApiError { code: ErrorCode::PermissionDenied, .. }))));
}

#[gpui::test]
fn each_answer_by_click_reaches_the_client(cx: &mut TestAppContext) {
    let (test, cx) = Setup::new(cx);
    for (row, succeeds) in [(0, false), (1, true), (2, true)] {
        let call = test.read("test-cli", "a.md");
        await_condition(cx, |cx| test.dialog(cx).is_some());
        assert!(cx.read(|app| test.workspace.read(app).content_covered(app)));
        advance(cx, 500);
        click(cx, &format!("agent-ask-row-{row}"));
        if succeeds {
            assert_eq!(
                finish_call(cx, call).expect("read allowed"),
                json!({"path":"a.md","text":"from vault","unsaved":false})
            );
        } else {
            check_denied(cx, call);
        }
        let rules = if row == 2 { &["files.read(a.md)"][..] } else { &[] };
        assert_eq!(test.allow(), rules);
        assert!(test.dialog(cx).is_none());
        assert!(!cx.read(|app| test.workspace.read(app).content_covered(app)));
    }
}

#[gpui::test]
fn a_question_also_reaches_the_system_once_without_its_details(cx: &mut TestAppContext) {
    let (test, cx) = Setup::new(cx);
    let recorder = cx
        .update(|_, app| test.workspace.update(app, |ws, _| ws.record_notifications_for_test(true, true, true, true)));
    let call = test.read("test-cli", "a.md");
    await_condition(cx, |cx| test.dialog(cx).is_some());
    await_condition(cx, |_| !recorder.shown().is_empty());
    let notes = recorder.shown();
    assert_eq!(notes.len(), 1, "one question, one notification");
    assert_eq!(notes[0].title, "Olivine");
    assert_eq!(notes[0].kind, Kind::Ask);
    assert_eq!(notes[0].body, "An agent asks for permission", "never the client, the rule or the path");
    assert!(!notes[0].body.contains("a.md"));
    advance(cx, 500);
    click(cx, "agent-ask-row-0");
    check_denied(cx, call);
}

#[gpui::test]
fn each_answer_by_keyboard_and_escape_reaches_the_client(cx: &mut TestAppContext) {
    let (test, cx) = Setup::new(cx);
    for (move_key, answer_key, succeeds, persists) in [
        (Some("up"), "escape", false, false),
        (None, "enter", false, false),
        (Some("down"), "enter", true, false),
        (Some("up"), "enter", true, true),
    ] {
        let call = test.read("test-cli", "a.md");
        await_condition(cx, |cx| test.dialog(cx).is_some());
        advance(cx, 500);
        if let Some(key) = move_key {
            press(cx, key);
        }
        press(cx, answer_key);
        if succeeds {
            assert_eq!(finish_call(cx, call).expect("read allowed")["text"], "from vault");
        } else {
            check_denied(cx, call);
        }
        let rules = if persists { &["files.read(a.md)"][..] } else { &[] };
        assert_eq!(test.allow(), rules);
        assert!(test.dialog(cx).is_none());
    }
}

#[gpui::test]
fn keys_and_clicks_only_answer_after_the_dialog_has_shown_for_500_ms(cx: &mut TestAppContext) {
    let (test, cx) = Setup::new(cx);
    for use_keys in [true, false] {
        let call = test.read("test-cli", "a.md");
        await_condition(cx, |cx| test.dialog(cx).is_some());
        let dialog = test.dialog(cx).expect("dialog");
        advance(cx, 499);
        for key in ["down", "up", "down", "enter", "escape"] {
            press(cx, key);
        }
        click(cx, "agent-ask-row-1");
        assert_eq!(test.dialog(cx), Some(dialog.clone()));
        assert_eq!(cx.read(|app| dialog.read(app).marked), None);
        assert!(!call.is_finished());

        advance(cx, 1);
        assert_eq!(cx.read(|app| dialog.read(app).marked), Some(0));
        if use_keys {
            press(cx, "down");
            press(cx, "enter");
        } else {
            click(cx, "agent-ask-row-1");
        }
        assert_eq!(finish_call(cx, call).expect("read allowed")["text"], "from vault");
        assert!(test.dialog(cx).is_none());
    }
}

#[gpui::test]
fn questions_are_fifo_and_each_starts_on_deny(cx: &mut TestAppContext) {
    let (test, cx) = Setup::new(cx);
    let first = test.read("first", "a.md");
    await_condition(cx, |cx| test.dialog(cx).is_some());
    let first_dialog = test.dialog(cx).expect("first dialog");
    let second = test.read("second", "b.md");
    await_condition(cx, |cx| cx.read(|app| first_dialog.read(app).more == 1));
    assert_eq!(test.dialog(cx), Some(first_dialog));
    assert!(cx.debug_bounds("agent-ask-more").is_some());
    advance(cx, 500);
    press(cx, "down");
    click(cx, "agent-ask-row-1");
    repaint(cx);
    let second_dialog = test.dialog(cx).expect("second dialog");
    cx.read(|app| {
        let dialog = second_dialog.read(app);
        assert_eq!(dialog.drawn_client.as_ref().map(gpui::TextLayout::text).as_deref(), Some("Client: second"));
        assert_eq!(dialog.rule.as_ref(), "files.read(b.md)");
        assert_eq!(dialog.marked, None);
        assert_eq!(dialog.more, 0);
    });
    click(cx, "agent-ask-row-1");
    assert_eq!(test.dialog(cx), Some(second_dialog.clone()));
    assert!(!second.is_finished());
    assert_eq!(finish_call(cx, first).expect("first allowed")["text"], "from vault");
    advance(cx, 500);
    assert_eq!(cx.read(|app| second_dialog.read(app).marked), Some(0));
    press(cx, "enter");
    check_denied(cx, second);
    assert!(test.dialog(cx).is_none());
}

#[gpui::test]
fn permission_question_is_above_existing_modal_and_returns_its_focus(cx: &mut TestAppContext) {
    let (test, cx) = Setup::new(cx);
    test.workspace.update_in(cx, |ws, window, cx| ws.open_about(window, cx));
    let before = cx.update(|window, app| window.focused(app)).expect("About focus");
    cx.deactivate_window();
    let call = test.read("test-cli", "a.md");
    await_condition(cx, |cx| test.dialog(cx).is_some());
    assert!(!cx.update(|window, _| window.is_window_active()));
    advance(cx, 500);

    // This would close About if it went through either scrim.
    let scrim = bounds(cx, "agent-ask-scrim");
    cx.simulate_click(scrim.origin + point(px(4.), px(4.)), Modifiers::none());
    repaint(cx);
    assert!(!call.is_finished());
    assert!(test.dialog(cx).is_some());
    assert!(cx.read(|app| test.workspace.read(app).about.is_some()));

    press(cx, "escape");
    check_denied(cx, call);
    assert!(cx.read(|app| test.workspace.read(app).about.is_some()));
    assert_eq!(cx.update(|window, app| window.focused(app)), Some(before));
    press(cx, "escape");
    assert!(cx.read(|app| test.workspace.read(app).about.is_none()));
}

fn disconnect_client(mut client: BufReader<TcpStream>) {
    client.get_ref().shutdown(Shutdown::Write).expect("close client write side");
    assert_eq!(client.read_line(&mut String::new()).expect("wait for server to close"), 0);
}

#[gpui::test]
fn losing_the_client_discards_the_question_without_allowing_it(cx: &mut TestAppContext) {
    let (test, cx) = Setup::new(cx);
    for attempt_answer in [false, true] {
        let client = test.disconnectable_read();
        await_condition(cx, |cx| test.dialog(cx).is_some());
        if attempt_answer {
            advance(cx, 500);
        }
        disconnect_client(client);
        if attempt_answer {
            click(cx, "agent-ask-row-2");
            repaint(cx);
        } else {
            advance(cx, 1_000);
        }
        assert!(test.dialog(cx).is_none());
        assert!(test.allow().is_empty());
    }
}

#[gpui::test]
fn losing_a_queued_client_updates_the_count_without_replacing_the_dialog(cx: &mut TestAppContext) {
    let (test, cx) = Setup::new(cx);
    let first = test.read("first", "b.md");
    await_condition(cx, |cx| test.dialog(cx).is_some());
    let dialog = test.dialog(cx).expect("first dialog");
    let queued = test.disconnectable_read();
    await_condition(cx, |cx| cx.read(|app| dialog.read(app).more == 1));
    disconnect_client(queued);
    advance(cx, 1_000);
    assert_eq!(test.dialog(cx), Some(dialog.clone()));
    assert_eq!(cx.read(|app| dialog.read(app).more), 0);
    press(cx, "escape");
    check_denied(cx, first);
    assert!(test.dialog(cx).is_none());
}

#[gpui::test]
fn client_name_and_resource_are_literal_text_not_links(cx: &mut TestAppContext) {
    let (test, cx) = Setup::new(cx);
    let client = "**agent** [label](https://example.test/)";
    let url = "https://example.test/**spoof**/[label](relative)";
    let call = test.call(client, "web.open", "url", url);
    await_condition(cx, |cx| test.dialog(cx).is_some());
    let dialog = test.dialog(cx).expect("dialog");
    cx.read(|app| {
        let dialog = dialog.read(app);
        assert_eq!(dialog.drawn_client.as_ref().expect("client text").text(), format!("Client: {client}"));
        assert_eq!(dialog.drawn_rule.text(), rule_for("web.open", Some(url)));
    });
    advance(cx, 500);
    for text in ["agent-ask-client", "agent-ask-rule"] {
        click(cx, text);
        repaint(cx);
        assert_eq!(test.dialog(cx), Some(dialog.clone()));
        assert!(!call.is_finished());
    }
    press(cx, "escape");
    check_denied(cx, call);
}

#[gpui::test]
fn a_long_client_is_one_line_and_a_long_rule_can_be_read_to_its_end(cx: &mut TestAppContext) {
    let (test, cx) = Setup::new(cx);
    cx.simulate_resize(size(px(360.), px(800.)));
    let client = "W".repeat(64);
    let url = format!("https://example.test/{}", "long-word-and-more-words/".repeat(40));
    let call = test.call(&client, "web.open", "url", &url);
    await_condition(cx, |cx| test.dialog(cx).is_some());
    let dialog = test.dialog(cx).expect("dialog");
    cx.read(|app| {
        let dialog = dialog.read(app);
        let client = dialog.drawn_client.as_ref().expect("client text").wrapped_text();
        assert!(client.starts_with("Client: W"));
        assert!(client.ends_with('…'));
        assert_eq!(client.lines().count(), 1);
        let rule = dialog.drawn_rule.wrapped_text();
        assert!(rule.starts_with("web.open(https:"));
        assert_eq!(rule.replace('\n', ""), rule_for("web.open", Some(&url)));
        assert!(rule.lines().count() > 10);
    });
    let (rule, deny) = (bounds(cx, "agent-ask-rule"), bounds(cx, "agent-ask-row-0"));
    assert!(rule.size.height <= px(160.) && deny.bottom() < px(800.), "the answers stay in view");
    cx.simulate_event(gpui::ScrollWheelEvent {
        position: rule.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-5000.))),
        modifiers: gpui::Modifiers::none(),
        touch_phase: gpui::TouchPhase::Moved,
    });
    repaint(cx);
    assert!(cx.read(|app| dialog.read(app).scroll.offset().y) < px(-100.), "it scrolls to its end");
    advance(cx, 500);
    press(cx, "escape");
    check_denied(cx, call);
}
