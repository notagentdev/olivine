//! Headless tests of the widget methods of the agent API: the errors a widget holds and running code in it.

use gpui::{Entity, TestAppContext, VisualTestContext};
use olivin_agent_api::{Answered, ApiError, ErrorCode, Otherwise, Profile, local_call, new_token};
use serde_json::{Map, Value, json};

use crate::ui_tests::{Fixture, opening, start, workspace};
use crate::workspace::Workspace;
use olivin_core::VaultPath;
use olivin_widgets::{Message, Post};

const WIDGET: &str = "Widgets/Trip.widget";
const NOTE: &str = "notes/a.md";
const MISSING: &str = "Widgets/Gone.widget";

fn profile() -> Profile {
    Profile {
        name: "test".to_owned(),
        token: new_token().unwrap(),
        allow: vec!["*".to_owned()],
        ask: Vec::new(),
        deny: Vec::new(),
        otherwise: Otherwise::Deny,
    }
}

fn args(pairs: &[(&str, Value)]) -> Map<String, Value> {
    pairs.iter().map(|(key, value)| ((*key).to_owned(), value.clone())).collect()
}

fn setup(cx: &mut TestAppContext) -> (Fixture, Entity<Workspace>, &mut VisualTestContext) {
    let fixture = Fixture::new(&[(WIDGET, "show(\"Trip\");"), (NOTE, "a note")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    (fixture, ws, cx)
}

fn send(cx: &mut VisualTestContext, ws: &Entity<Workspace>, method: &str, params: Map<String, Value>) -> Answered {
    let (call, answered) = local_call(&profile(), method, params).unwrap();
    ws.update_in(cx, |ws, window, cx| ws.handle_agent_call(call, window, cx));
    answered
}

fn call(
    cx: &mut VisualTestContext,
    ws: &Entity<Workspace>,
    method: &str,
    params: &[(&str, Value)],
) -> Result<Value, ApiError> {
    let answered = send(cx, ws, method, args(params));
    cx.run_until_parked();
    answered.take().expect("the call is answered")
}

fn code(result: Result<Value, ApiError>) -> (ErrorCode, String) {
    let error = result.unwrap_err();
    (error.code, error.message)
}

#[gpui::test]
fn the_errors_of_a_widget_are_read_and_the_path_must_be_a_widget_that_is_there(cx: &mut TestAppContext) {
    let (_fixture, ws, cx) = setup(cx);
    assert_eq!(call(cx, &ws, "widgets.errors", &[("path", json!(WIDGET))]).unwrap(), json!({ "errors": [] }));

    assert_eq!(
        code(call(cx, &ws, "widgets.errors", &[("path", json!(NOTE))])),
        (ErrorCode::InvalidParams, format!("no widget file: {NOTE}"))
    );
    assert_eq!(
        code(call(cx, &ws, "widgets.errors", &[("path", json!(MISSING))])),
        (ErrorCode::NotFound, format!("{MISSING} not found"))
    );
}

#[gpui::test]
fn running_code_in_a_widget_without_a_place_fails_and_the_path_is_checked_first(cx: &mut TestAppContext) {
    let (_fixture, ws, cx) = setup(cx);
    let run = [("path", json!(WIDGET)), ("code", json!("return 1;"))];
    assert_eq!(code(call(cx, &ws, "widgets.run", &run)), (ErrorCode::Failed, "no place shows the widget".to_owned()));

    let wrong = [("path", json!(NOTE)), ("code", json!("return 1;"))];
    assert_eq!(code(call(cx, &ws, "widgets.run", &wrong)).0, ErrorCode::InvalidParams);
    let gone = [("path", json!(MISSING)), ("code", json!("return 1;"))];
    assert_eq!(code(call(cx, &ws, "widgets.run", &gone)).0, ErrorCode::NotFound);
}

#[gpui::test]
fn code_may_take_as_long_as_the_agent_waits(cx: &mut TestAppContext) {
    let (_fixture, ws, cx) = setup(cx);
    let path = VaultPath::new(WIDGET).unwrap();
    ws.update_in(cx, |ws, window, cx| ws.open_path(&path, window, cx));
    cx.run_until_parked();
    let answered = send(cx, &ws, "widgets.run", args(&[("path", json!(WIDGET)), ("code", json!("return 1;"))]));
    cx.run_until_parked();
    cx.executor().advance_clock(std::time::Duration::from_secs(24));
    cx.run_until_parked();
    ws.update(cx, |ws, cx| {
        ws.widget_frame_of(&path, cx).unwrap().update(cx, |frame, cx| {
            let id = frame.posts().iter().rev().find_map(|post| match post {
                Post::Run { id, .. } => Some(*id),
                _ => None,
            });
            frame.receive(Message::Answer { id: id.unwrap(), value: Some(json!(1)), error: None }, cx);
        });
    });
    cx.run_until_parked();
    assert_eq!(answered.take().expect("the call is answered").unwrap(), json!({ "value": 1 }));
}

#[gpui::test]
fn code_runs_in_the_open_widget_and_its_value_or_its_error_comes_back(cx: &mut TestAppContext) {
    let (_fixture, ws, cx) = setup(cx);
    let path = VaultPath::new(WIDGET).unwrap();
    ws.update_in(cx, |ws, window, cx| ws.open_path(&path, window, cx));
    cx.run_until_parked();
    let mut run = |value: Option<Value>, error: Option<&str>| {
        let answered = send(cx, &ws, "widgets.run", args(&[("path", json!(WIDGET)), ("code", json!("return 1;"))]));
        cx.run_until_parked();
        ws.update(cx, |ws, cx| {
            let frame = ws.widget_frame_of(&path, cx).unwrap();
            frame.update(cx, |frame, cx| {
                let id = frame.posts().iter().rev().find_map(|post| match post {
                    Post::Run { id, code } if code == "return 1;" => Some(*id),
                    _ => None,
                });
                frame.receive(Message::Answer { id: id.unwrap(), value, error: error.map(str::to_owned) }, cx);
            });
        });
        cx.run_until_parked();
        answered.take().expect("the call is answered")
    };
    assert_eq!(run(Some(json!(1)), None).unwrap(), json!({ "value": 1 }));
    assert_eq!(code(run(None, Some("boom"))), (ErrorCode::Failed, "boom".to_owned()));
}
