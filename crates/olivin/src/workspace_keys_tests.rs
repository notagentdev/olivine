use std::thread;

use gpui::TestAppContext;
use olivin_agent_api::{Agents, ApiError, Client, ClientError, ErrorCode, Otherwise};
use serde_json::{Map, json};

use super::agent_ask::agent_ask_tests::await_condition;
use crate::ui_tests::{Fixture, advance, opening, repaint, start, workspace};

#[gpui::test]
fn agent_permission_suspends_workspace_shortcuts_even_if_focus_moves(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "from vault")]);
    let mut launch = opening(&fixture);
    launch.open.push("a.md".into());
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    let profiles = fixture.dir.path().join("agents.json");
    let mut agents = Agents::starter().expect("starter profiles");
    let profile = agents.profiles.first_mut().expect("starter profile");
    profile.allow.clear();
    profile.otherwise = Otherwise::Ask;
    let token = profile.token.clone();
    agents.save_to(&profiles).expect("save profiles");
    ws.update(cx, |ws, cx| ws.set_agents_file(profiles, cx));
    let port = cx.read(|app| ws.read(app).agent_port_for_test()).expect("server started");
    let call = thread::spawn(move || {
        Client::connect(port, &token, "test-cli")
            .expect("connect")
            .call("files.read", Map::from_iter([("path".into(), json!("a.md"))]))
    });
    await_condition(cx, |cx| cx.read(|app| ws.read(app).agent_asks.dialog().is_some()));
    advance(cx, 500);

    cx.simulate_keystrokes("secondary-w");
    assert!(cx.read(|app| ws.read(app).active.is_some()));
    // A view change can request editor focus between frames. The shortcut must still be off.
    ws.update_in(cx, |ws, window, cx| ws.focus_active(window, cx));
    cx.simulate_keystrokes("secondary-w");
    assert!(cx.read(|app| ws.read(app).active.is_some()));

    repaint(cx);
    cx.simulate_keystrokes("escape");
    await_condition(cx, |_| call.is_finished());
    assert!(matches!(
        call.join().expect("client thread panicked"),
        Err(ClientError::Api(ApiError { code: ErrorCode::PermissionDenied, .. }))
    ));
    cx.simulate_keystrokes("secondary-w");
    repaint(cx);
    assert!(cx.read(|app| ws.read(app).active.is_none()));
}
