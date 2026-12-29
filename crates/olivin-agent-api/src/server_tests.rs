use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{Shutdown, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};
use tempfile::{TempDir, tempdir};

use crate::{
    API_VERSION, Agents, Answer, ApiError, Client, ClientError, Decision, Endpoint, ErrorCode, Event, Incoming,
    Otherwise, Profile, Server, endpoints, local_call, new_token,
};

struct Harness {
    _dir: TempDir,
    agents_file: PathBuf,
    run_dir: PathBuf,
    vault_dir: PathBuf,
    token: String,
    server: Arc<Server>,
}

impl Harness {
    fn new(allow: &[&str], ask: &[&str], deny: &[&str], otherwise: Otherwise) -> Self {
        Self::with_timeouts(allow, ask, deny, otherwise, None, None)
    }

    fn with_timeouts(
        allow: &[&str],
        ask: &[&str],
        deny: &[&str],
        otherwise: Otherwise,
        ask_timeout: Option<Duration>,
        call_timeout: Option<Duration>,
    ) -> Self {
        let dir = tempdir().unwrap();
        let agents_file = dir.path().join("agents.json");
        let run_dir = dir.path().join("run");
        let vault_dir = dir.path().join("vault");
        fs::create_dir_all(&vault_dir).unwrap();

        let token = new_token().unwrap();
        let agents = Agents {
            enabled: true,
            profiles: vec![Profile {
                name: "tester".to_string(),
                token: token.clone(),
                allow: allow.iter().map(|s| (*s).to_string()).collect(),
                ask: ask.iter().map(|s| (*s).to_string()).collect(),
                deny: deny.iter().map(|s| (*s).to_string()).collect(),
                otherwise,
            }],
        };
        agents.save_to(&agents_file).unwrap();

        let server = Arc::new(
            Server::start_with_timeouts(agents_file.clone(), &run_dir, &vault_dir, ask_timeout, call_timeout).unwrap(),
        );
        Self { _dir: dir, agents_file, run_dir, vault_dir, token, server }
    }

    fn connect(&self) -> Client {
        Client::connect(self.server.port(), &self.token, "test-client").unwrap()
    }
}

fn params(pairs: &[(&str, Value)]) -> Map<String, Value> {
    pairs.iter().map(|(k, v)| ((*k).to_string(), v.clone())).collect()
}

fn raw_exchange(port: u16, lines: &[&[u8]]) -> Vec<Value> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut replies = Vec::new();
    for line in lines {
        stream.write_all(line).unwrap();
        stream.flush().unwrap();
        let mut resp = String::new();
        let n = reader.read_line(&mut resp).unwrap();
        if n == 0 {
            break;
        }
        replies.push(serde_json::from_str(&resp).unwrap());
    }
    replies
}

#[test]
fn auth_without_a_token_is_unauthorized() {
    let h = Harness::new(&[], &[], &[], Otherwise::Deny);
    let replies = raw_exchange(h.server.port(), &[b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"auth\"}\n"]);
    assert_eq!(replies[0]["error"]["message"], "missing token");
    assert_eq!(replies[0]["error"]["code"], ErrorCode::Unauthorized.number());
}

#[test]
fn invalid_parameter_types_fail_before_permissions() {
    let h = Harness::new(&[], &[], &[], Otherwise::Deny);
    let mut client = h.connect();
    for (method, args, message) in [
        ("files.read", json!({"path": false}), "path must be text"),
        ("files.create", json!({"path":"a.md","open":1}), "open must be a boolean"),
        ("events.subscribe", json!({"kinds":"a"}), "kinds must be a list of strings"),
        ("events.subscribe", json!({"kinds":["a",1]}), "kinds must contain only strings"),
    ] {
        let error = client.call(method, args.as_object().unwrap().clone()).unwrap_err();
        assert!(error.to_string().ends_with(message), "{error}");
        assert!(std::error::Error::source(&error).is_some());
        assert!(matches!(error, ClientError::Api(ApiError { code: ErrorCode::InvalidParams, .. })));
    }
}

#[test]
fn auth_success_wrong_token_and_method_before_auth() {
    let h = Harness::new(&["@read"], &[], &[], Otherwise::Deny);

    let client = h.connect();
    assert_eq!(client.profile(), "tester");

    let err = Client::connect(h.server.port(), "wrong-token", "test").unwrap_err();
    match err {
        ClientError::Api(api) => assert_eq!(api.code, ErrorCode::Unauthorized),
        other => panic!("expected Unauthorized, got {other:?}"),
    }

    // Another method before auth gets Unauthorized and then the server closes the connection.
    let mut stream = TcpStream::connect(("127.0.0.1", h.server.port())).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    stream.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"app.info\"}\n").unwrap();
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let msg: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(msg["error"]["code"], ErrorCode::Unauthorized.number());
    assert_eq!(msg["error"]["data"]["code"], ErrorCode::Unauthorized.name());

    let mut next = String::new();
    let n = reader.read_line(&mut next).unwrap();
    assert_eq!(n, 0, "server must close connection after unauthorized");
}

#[test]
fn step_1_to_4_errors_have_exact_codes_and_names() {
    let h = Harness::new(&["@read"], &[], &["files.read(Private/**)"], Otherwise::Deny);
    let auth = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"auth\",\"params\":{{\"token\":\"{}\",\"client\":\"raw\"}}}}\n",
        h.token
    );

    let replies = raw_exchange(
        h.server.port(),
        &[
            auth.as_bytes(),
            // Step 1: parse_error
            b"not json at all\n",
            // Step 1: invalid_request
            b"{\"jsonrpc\":\"1.0\",\"id\":2,\"method\":\"app.info\"}\n",
            // Step 2: method_not_found
            b"{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"nope.missing\"}\n",
            // Step 3: invalid_params (missing required)
            b"{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"files.read\",\"params\":{}}\n",
            // Step 3: invalid_params (wrong kind: float for integer)
            b"{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"search.query\",\"params\":{\"query\":\"a\",\"limit\":1.5}}\n",
            // Step 3: invalid_params (unknown param)
            b"{\"jsonrpc\":\"2.0\",\"id\":6,\"method\":\"app.info\",\"params\":{\"extra\":1}}\n",
            // Step 3: invalid_params (path with ..)
            b"{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"files.read\",\"params\":{\"path\":\"a/../b.md\"}}\n",
            // Step 4: permission_denied by a deny rule, so no needs
            b"{\"jsonrpc\":\"2.0\",\"id\":8,\"method\":\"files.read\",\"params\":{\"path\":\"Private/x.md\"}}\n",
        ],
    );

    let checks = [
        (1, ErrorCode::ParseError),
        (2, ErrorCode::InvalidRequest),
        (3, ErrorCode::MethodNotFound),
        (4, ErrorCode::InvalidParams),
        (5, ErrorCode::InvalidParams),
        (6, ErrorCode::InvalidParams),
        (7, ErrorCode::InvalidParams),
        (8, ErrorCode::PermissionDenied),
    ];
    for (idx, code) in checks {
        let err = &replies[idx]["error"];
        assert_eq!(err["code"], code.number(), "idx {idx}");
        assert_eq!(err["data"]["code"], code.name(), "idx {idx}");
    }
    let error = &replies[8]["error"];
    assert_eq!(error["message"], "a deny rule of the profile refuses files.read");
    assert_eq!(error["data"].get("needs"), None, "a deny rule needs no rule to be opened");
}

#[test]
fn path_is_normalized_and_call_accessors_work() {
    let h = Harness::new(&["@read", "@write"], &[], &["files.read(Secret/**)"], Otherwise::Deny);
    let server = Arc::clone(&h.server);
    let host = thread::spawn(move || {
        let Incoming::Call(call) = server.recv().unwrap() else {
            panic!("expected Call");
        };
        assert_eq!(call.profile(), "tester");
        assert_eq!(call.client(), "test-client");
        assert_eq!(call.method().name, "files.write");
        assert_eq!(call.text("path"), Some("Notes/sub/a.md"));
        assert_eq!(call.text("text"), Some("hello"));
        assert!(call.flag("force"));
        assert!(call.may_read("Notes/sub/a.md"));
        assert!(!call.may_read("Secret/top.md"));
        assert_eq!(call.decide("files.read", Some("Secret/top.md")), Decision::Deny);
        call.reply(Ok(json!({ "ok": true })));

        let Incoming::Call(call2) = server.recv().unwrap() else {
            panic!("expected Call");
        };
        assert_eq!(call2.integer("limit"), Some(10));
        assert!(!call2.flag("missing_flag"));
        assert_eq!(call2.list("missing_list"), Vec::<String>::new());
        call2.reply(Err(ApiError::new(ErrorCode::NotFound, "missing")));

        let Incoming::Call(call3) = server.recv().unwrap() else {
            panic!("expected Call");
        };
        assert_eq!(call3.text("path"), Some("Notes/a.md"));
        assert_eq!(call3.text("name"), Some("tags"));
        assert_eq!(call3.json("value"), Some(&json!(["x", "y"])));
        call3.reply(Ok(json!(null)));
    });

    let mut client = h.connect();
    let res = client
        .call(
            "files.write",
            params(&[("path", json!("Notes\\sub//./a.md")), ("text", json!("hello")), ("force", json!(true))]),
        )
        .unwrap();
    assert_eq!(res, json!({ "ok": true }));

    let err = client.call("search.query", params(&[("query", json!("rust")), ("limit", json!(10))])).unwrap_err();
    match err {
        ClientError::Api(api) => assert_eq!(api.code, ErrorCode::NotFound),
        other => panic!("expected NotFound, got {other:?}"),
    }

    let prop_res = client
        .call(
            "properties.set",
            params(&[("path", json!("Notes/a.md")), ("name", json!("tags")), ("value", json!(["x", "y"]))]),
        )
        .unwrap();
    assert_eq!(prop_res, json!(null));

    // Path with `..` never reaches host.
    let err = client.call("files.read", params(&[("path", json!("../outside.md"))])).unwrap_err();
    match err {
        ClientError::Api(api) => assert_eq!(api.code, ErrorCode::InvalidParams),
        other => panic!("expected InvalidParams, got {other:?}"),
    }

    host.join().unwrap();
}

#[test]
fn ask_once_always_deny_dropped_and_timeout() {
    let h = Harness::with_timeouts(&["@read"], &[], &[], Otherwise::Ask, Some(Duration::from_millis(150)), None);
    let server = Arc::clone(&h.server);
    let (timeout_seen, after_timeout) = mpsc::channel();

    let host = thread::spawn(move || {
        // 1. Answer::Once -> call runs, rule not saved.
        let Incoming::Ask(ask) = server.recv().unwrap() else { panic!("expected Ask") };
        assert_eq!(ask.profile(), "tester");
        assert_eq!(ask.client(), "test-client");
        assert_eq!(ask.method().name, "files.delete");
        assert_eq!(ask.resource(), Some("a.md"));
        assert_eq!(ask.rule(), "files.delete(a.md)");
        ask.answer(Answer::Once);
        let Incoming::Call(call) = server.recv().unwrap() else { panic!("expected Call") };
        call.reply(Ok(json!({ "deleted": "a.md" })));

        // 2. Same call asks again -> Answer::Deny.
        let Incoming::Ask(ask) = server.recv().unwrap() else { panic!("expected Ask") };
        ask.answer(Answer::Deny);

        // 3. Dropped Ask -> treated as Deny, but not remembered.
        let Incoming::Ask(ask) = server.recv().unwrap() else { panic!("expected Ask") };
        assert_eq!(ask.rule(), "files.delete(c.md)");
        drop(ask);

        // 4. The same rule asks again. A timeout ends waiting and ignores a late answer.
        let Incoming::Ask(ask) = server.recv().unwrap() else { panic!("expected Ask after drop") };
        assert_eq!(ask.rule(), "files.delete(c.md)");
        after_timeout.recv().unwrap();
        assert!(!ask.waiting());
        ask.answer(Answer::Always);

        let Incoming::Ask(ask) = server.recv().unwrap() else { panic!("expected Ask after timeout") };
        assert_eq!(ask.rule(), "files.delete(c.md)");
        ask.answer(Answer::Deny);

        // 5. Answer::Always -> saved to file, call runs.
        let Incoming::Ask(ask) = server.recv().unwrap() else { panic!("expected Ask") };
        assert_eq!(ask.rule(), "files.delete(b.md)");
        ask.answer(Answer::Always);
        let Incoming::Call(call) = server.recv().unwrap() else { panic!("expected Call") };
        call.reply(Ok(json!({ "deleted": "b.md" })));

        // 6. Second call for b.md passes WITHOUT Ask!
        let Incoming::Call(call) = server.recv().unwrap() else { panic!("expected Call without Ask") };
        call.reply(Ok(json!({ "deleted": "b.md-again" })));
    });

    let mut client = h.connect();

    // 1. Once
    assert_eq!(client.call("files.delete", params(&[("path", json!("a.md"))])).unwrap(), json!({ "deleted": "a.md" }));

    // 2. Deny
    match client.call("files.delete", params(&[("path", json!("a.md"))])).unwrap_err() {
        ClientError::Api(api) => {
            assert_eq!(api.code, ErrorCode::PermissionDenied);
            assert_eq!(api.needs.as_deref(), Some("files.delete(a.md)"));
        }
        other => panic!("expected PermissionDenied, got {other:?}"),
    }

    // 3. Dropped, 4. Timed out, then explicitly denied after asking again.
    for attempt in 0..3 {
        match client.call("files.delete", params(&[("path", json!("c.md"))])).unwrap_err() {
            ClientError::Api(api) => {
                assert_eq!(api.code, ErrorCode::PermissionDenied);
                assert_eq!(api.needs.as_deref(), Some("files.delete(c.md)"));
            }
            other => panic!("expected PermissionDenied, got {other:?}"),
        }
        if attempt == 1 {
            timeout_seen.send(()).unwrap();
        }
    }

    // 5. Always
    assert_eq!(client.call("files.delete", params(&[("path", json!("b.md"))])).unwrap(), json!({ "deleted": "b.md" }));

    // Verify agents file contains the new rule.
    let saved = Agents::load_from(&h.agents_file);
    assert!(saved.profiles[0].allow.contains(&"files.delete(b.md)".to_string()));
    assert!(!saved.profiles[0].allow.contains(&"files.delete(c.md)".to_string()));

    // 6. Next call passes without Ask.
    assert_eq!(
        client.call("files.delete", params(&[("path", json!("b.md"))])).unwrap(),
        json!({ "deleted": "b.md-again" })
    );

    host.join().unwrap();

    // Restart server with the same agents file: b.md still passes without Ask!
    h.server.stop();
    let restarted = Arc::new(Server::start(h.agents_file.clone(), &h.run_dir, &h.vault_dir).unwrap());
    let s2 = Arc::clone(&restarted);
    let host2 = thread::spawn(move || {
        let Incoming::Call(call) = s2.recv().unwrap() else { panic!("expected Call without Ask after restart") };
        call.reply(Ok(json!({ "restarted": true })));
    });
    let mut client2 = Client::connect(restarted.port(), &h.token, "after-restart").unwrap();
    assert_eq!(client2.call("files.delete", params(&[("path", json!("b.md"))])).unwrap(), json!({ "restarted": true }));
    host2.join().unwrap();
}

#[test]
fn denied_question_is_not_asked_again_on_the_connection() {
    let h = Harness::new(&["files.move(Allowed/**)"], &[], &[], Otherwise::Ask);
    let server = Arc::clone(&h.server);
    let host = thread::spawn(move || {
        for client in ["test-client", "fresh"] {
            let Incoming::Ask(ask) = server.recv().unwrap() else { panic!("expected Ask") };
            assert_eq!(ask.client(), client);
            assert_eq!(ask.rule(), "files.move(Blocked.md)");
            ask.answer(Answer::Deny);
        }
    });
    let denied = |client: &mut Client, from| {
        let err = client.call("files.move", params(&[("from", json!(from)), ("to", json!("Blocked.md"))]));
        let Err(ClientError::Api(err)) = err else { panic!("expected API error, got {err:?}") };
        assert_eq!(err.code, ErrorCode::PermissionDenied);
        assert_eq!(err.needs.as_deref(), Some("files.move(Blocked.md)"));
    };
    let mut client = h.connect();
    denied(&mut client, "Allowed/a.md");
    denied(&mut client, "Allowed/a.md");
    // The remembered denial for `to` prevents a new question for `from` as well.
    denied(&mut client, "Other/a.md");
    denied(&mut Client::connect(h.server.port(), &h.token, "fresh").unwrap(), "Allowed/a.md");
    host.join().unwrap();
}

#[test]
fn ask_stops_waiting_on_peer_close() {
    let h = Harness::new(&[], &[], &[], Otherwise::Ask);
    let mut stream = TcpStream::connect(("127.0.0.1", h.server.port())).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    writeln!(stream, "{}", json!({"jsonrpc":"2.0","id":1,"method":"auth","params":{"token":h.token}})).unwrap();
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    stream.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"app.info\"}\n").unwrap();
    let Incoming::Ask(ask) = h.server.recv().unwrap() else { panic!("expected Ask") };
    assert!(ask.waiting());

    stream.shutdown(Shutdown::Write).unwrap();
    assert_eq!(reader.read_line(&mut line).unwrap(), 0);
    assert!(!ask.waiting());
    ask.answer(Answer::Always);
    assert!(Agents::load_from(&h.agents_file).profiles[0].allow.is_empty());
}

#[test]
fn ask_stops_waiting_when_server_stops() {
    let h = Harness::new(&[], &[], &[], Otherwise::Ask);
    let mut client = h.connect();
    let caller = thread::spawn(move || client.call("app.info", Map::new()));
    let Incoming::Ask(ask) = h.server.recv().unwrap() else { panic!("expected Ask") };
    assert!(ask.waiting());

    h.server.stop();
    assert!(!ask.waiting());
    ask.answer(Answer::Always);
    assert!(matches!(caller.join().unwrap(), Err(ClientError::Io(_))));
    assert!(Agents::load_from(&h.agents_file).profiles[0].allow.is_empty());
}

#[test]
fn auth_sanitizes_client_name_for_both_ask_and_call() {
    let h = Harness::new(&[], &[], &[], Otherwise::Ask);
    let tail = "界".repeat(61);
    let mut client = Client::connect(h.server.port(), &h.token, &format!("é\n\u{85}{tail}trailing")).unwrap();
    let caller = thread::spawn(move || client.call("app.info", Map::new()));
    let expected = format!("é  {tail}trailing");
    let Incoming::Ask(ask) = h.server.recv().unwrap() else { panic!("expected Ask") };
    assert_eq!(ask.client(), expected);
    ask.answer(Answer::Once);
    let Incoming::Call(call) = h.server.recv().unwrap() else { panic!("expected Call") };
    assert_eq!(call.client(), expected);
    call.reply(Ok(Value::Null));
    assert_eq!(caller.join().unwrap().unwrap(), Value::Null);
}

#[test]
fn a_burst_of_local_requests_is_not_paced() {
    let h = Harness::new(&["@read"], &[], &[], Otherwise::Deny);
    let mut client = h.connect();
    let start = Instant::now();
    for _ in 0..160 {
        assert_eq!(client.call("app.access", Map::new()).unwrap()["profile"], "tester");
    }
    // The old bucket queued this burst for six seconds even on an idle server.
    assert!(start.elapsed() < Duration::from_secs(4));
}

#[test]
fn an_unanswered_call_leaves_other_connections_free_and_stops_with_the_server() {
    let h = Harness::new(&["@read"], &[], &[], Otherwise::Deny);
    let mut waiting = h.connect();
    let caller = thread::spawn(move || waiting.call("app.info", Map::new()));
    let Incoming::Call(call) = h.server.recv().unwrap() else { panic!("expected Call") };
    assert_eq!(h.connect().call("app.access", Map::new()).unwrap()["profile"], "tester");
    h.server.stop();
    assert!(caller.join().unwrap().is_err());
    call.reply(Ok(Value::Null));
}

#[test]
fn call_dropped_and_call_timeout() {
    let h = Harness::with_timeouts(&["@read"], &[], &[], Otherwise::Deny, None, Some(Duration::from_millis(150)));
    let server = Arc::clone(&h.server);
    let host = thread::spawn(move || {
        let Incoming::Call(call) = server.recv().unwrap() else { panic!("expected Call") };
        drop(call);

        let Incoming::Call(_slow) = server.recv().unwrap() else { panic!("expected Call") };
        thread::sleep(Duration::from_millis(250));
    });

    let mut client = h.connect();

    match client.call("app.info", Map::new()).unwrap_err() {
        ClientError::Api(api) => assert_eq!(api.code, ErrorCode::Internal),
        other => panic!("expected Internal, got {other:?}"),
    }

    match client.call("app.info", Map::new()).unwrap_err() {
        ClientError::Api(api) => assert_eq!(api.code, ErrorCode::Failed),
        other => panic!("expected Failed, got {other:?}"),
    }

    host.join().unwrap();
}

#[test]
fn built_in_methods_and_event_filtering_and_queuing() {
    // Even with `deny: ["*"]`, `app.access` is never refused and hides the token.
    let h_denied = Harness::new(&[], &[], &["*"], Otherwise::Deny);
    let mut c_denied = h_denied.connect();
    let access = c_denied.call("app.access", Map::new()).unwrap();
    assert_eq!(access["profile"], "tester");
    assert!(access.get("token").is_none());
    assert_eq!(access["deny"], json!(["*"]));
    assert_eq!(access["otherwise"], "deny");
    assert!(matches!(
        c_denied.call("app.methods", Map::new()),
        Err(ClientError::Api(ApiError { code: ErrorCode::PermissionDenied, .. }))
    ));

    // `app.methods` and `events.subscribe` with filtering and queuing during `call`.
    let h = Harness::new(&["@read"], &[], &["files.read(Private/**)"], Otherwise::Deny);
    let mut client = h.connect();

    let list = client.call("app.methods", Map::new()).unwrap();
    assert_eq!(list.as_array().unwrap().len(), 85);

    // Unknown event kind refused.
    assert!(matches!(
        client.call("events.subscribe", params(&[("kinds", json!(["nope.kind"]))])),
        Err(ClientError::Api(ApiError { code: ErrorCode::InvalidParams, .. }))
    ));

    // Missing or empty `kinds` subscribes to all event kinds; a later call replaces it.
    let sub_all = client.call("events.subscribe", Map::new()).unwrap();
    assert_eq!(sub_all["kinds"], json!(crate::methods::EVENT_KINDS));

    // Subscribe to file.changed only.
    let sub = client.call("events.subscribe", params(&[("kinds", json!(["file.changed"]))])).unwrap();
    assert_eq!(sub, json!({ "kinds": ["file.changed"] }));

    // Emit unsubscribed kind and denied path, plus allowed path while a `call` waits.
    let server = Arc::clone(&h.server);
    let host = thread::spawn(move || {
        let Incoming::Call(call) = server.recv().unwrap() else { panic!("expected Call") };
        // Unsubscribed kind: must NOT arrive.
        server.emit(&Event { kind: "tab.active", paths: vec!["a.md".into()], extra: Map::new() });
        // Denied path: must NOT arrive.
        server.emit(&Event { kind: "file.changed", paths: vec!["Private/secret.md".into()], extra: Map::new() });
        // One allowed + one denied path: must NOT arrive.
        server.emit(&Event {
            kind: "file.changed",
            paths: vec!["a.md".into(), "Private/secret.md".into()],
            extra: Map::new(),
        });
        // Two allowed events while `call` is still waiting: must be kept in order.
        let mut extra = Map::new();
        extra.insert("seq".into(), json!(1));
        server.emit(&Event { kind: "file.changed", paths: vec!["a.md".into()], extra });
        let mut extra2 = Map::new();
        extra2.insert("seq".into(), json!(2));
        server.emit(&Event { kind: "file.changed", paths: vec!["b.md".into()], extra: extra2 });
        call.reply(Ok(json!({ "done": true })));
    });

    assert_eq!(client.call("app.info", Map::new()).unwrap(), json!({ "done": true }));
    let ev1 = client.next_event().unwrap();
    assert_eq!(ev1["kind"], "file.changed");
    assert_eq!(ev1["paths"], json!(["a.md"]));
    assert_eq!(ev1["seq"], 1);

    let ev2 = client.next_event().unwrap();
    assert_eq!(ev2["paths"], json!(["b.md"]));
    assert_eq!(ev2["seq"], 2);

    host.join().unwrap();
}

#[test]
fn changed_agents_file_takes_effect_without_restart() {
    let h = Harness::new(&[], &[], &[], Otherwise::Deny);
    let mut client = h.connect();

    assert!(matches!(
        client.call("app.methods", Map::new()),
        Err(ClientError::Api(ApiError { code: ErrorCode::PermissionDenied, .. }))
    ));

    // Update agents.json on disk without restarting the server.
    let mut agents = Agents::load_from(&h.agents_file);
    agents.profiles[0].allow.push("@read".to_string());
    agents.save_to(&h.agents_file).unwrap();

    let list = client.call("app.methods", Map::new()).unwrap();
    assert_eq!(list.as_array().unwrap().len(), 85);

    agents.profiles.clear();
    agents.save_to(&h.agents_file).unwrap();
    h.server.emit(&Event { kind: "file.changed", paths: vec!["a.md".into()], extra: Map::new() });
    assert!(matches!(
        client.call("app.methods", Map::new()),
        Err(ClientError::Api(ApiError { code: ErrorCode::Unauthorized, .. }))
    ));
}

#[test]
fn malformed_server_messages_report_protocol_errors() {
    for (reply, reason) in [
        (json!([]), "not a JSON object"),
        (json!({}), "missing numeric id"),
        (json!({"id":2}), "unexpected response id"),
        (json!({"id":1}), "neither result nor error"),
        (json!({"id":1,"result":{}}), "missing profile"),
        (json!({"id":1,"result":{"profile":"test"}}), "missing api version"),
    ] {
        let error = scripted_server(reply.to_string()).unwrap_err();
        assert!(std::error::Error::source(&error).is_none());
        assert!(matches!(&error, ClientError::Protocol(message) if message.contains(reason)), "{error}");
    }
}

#[test]
fn large_request_and_response_frames_round_trip_without_truncating_the_next_frame() {
    let h = Harness::new(&["@read", "@write"], &[], &[], Otherwise::Deny);
    let server = Arc::clone(&h.server);
    let host = thread::spawn(move || {
        let Incoming::Call(call) = server.recv().unwrap() else { panic!("expected Call") };
        let text = call.text("text").unwrap().to_owned();
        call.reply(Ok(Value::String(text)));
    });
    let mut client = h.connect();
    let body = "界".repeat(2_800_000);
    let reply = client.call("files.write", params(&[("path", json!("a.md")), ("text", json!(body))])).unwrap();
    assert_eq!(reply.as_str(), Some(body.as_str()));
    assert_eq!(client.call("app.access", Map::new()).unwrap()["profile"], "tester");
    host.join().unwrap();
}

fn scripted_server(mut reply: String) -> Result<Client, ClientError> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        BufReader::new(&stream).read_line(&mut String::new()).unwrap();
        reply.push('\n');
        stream.write_all(reply.as_bytes()).unwrap();
    });
    let result = Client::connect(port, "token", "test");
    server.join().unwrap();
    result
}

#[test]
fn event_reader_distinguishes_unexpected_replies_from_disconnects() {
    let mut client =
        scripted_server(format!("{}\n{}", json!({"id":1,"result":{"profile":"test","api":1}}), json!({"id":2})))
            .unwrap();
    assert!(matches!(client.next_event(), Err(ClientError::Protocol(_))));
    let error = client.next_event().unwrap_err();
    assert!(std::error::Error::source(&error).is_some());
    assert!(error.to_string().starts_with("io error:"));
}

#[test]
fn seventeenth_connection_is_served_alongside_existing_clients() {
    let h = Harness::new(&["@read"], &[], &[], Otherwise::Deny);
    let mut clients = Vec::new();
    for i in 0..16 {
        let client = Client::connect(h.server.port(), &h.token, &format!("c{i}")).unwrap();
        clients.push(client);
    }

    let mut next = Client::connect(h.server.port(), &h.token, "c17").unwrap();
    assert_eq!(next.call("app.access", Map::new()).unwrap()["profile"], "tester");

    // Existing clients still work.
    assert_eq!(clients[0].call("app.access", Map::new()).unwrap()["profile"], "tester");
}

#[test]
fn stop_unblocks_recv_closes_idle_clients_and_removes_endpoint() {
    let h = Harness::new(&["@read"], &[], &[], Otherwise::Deny);
    let endpoint_file = h.run_dir.join(format!("{}-{}.json", std::process::id(), h.server.port()));
    assert!(endpoint_file.exists());

    let mut idle_client = h.connect();
    let server_for_recv = Arc::clone(&h.server);
    let recv_thread = thread::spawn(move || server_for_recv.recv());

    // Give recv thread a moment to block.
    thread::sleep(Duration::from_millis(30));
    h.server.stop();

    h.server.emit(&Event { kind: "file.changed", paths: vec!["a.md".into()], extra: Map::new() });
    assert!(recv_thread.join().unwrap().is_none(), "recv must return None after stop");
    assert!(!endpoint_file.exists(), "endpoint file must be deleted by stop");

    let err = idle_client.call("app.access", Map::new()).unwrap_err();
    assert!(matches!(err, ClientError::Io(_)), "idle client must see closed connection, got {err:?}");
}

#[test]
fn default_locations_share_the_application_config_directory() {
    let run = crate::default_run_dir();
    assert!(run.ends_with("run"));
    assert_eq!(run.with_file_name("agents.json"), Agents::default_file());
}

#[test]
fn endpoints_lists_running_server_and_deletes_dead_file() {
    let h = Harness::new(&["@read"], &[], &[], Otherwise::Deny);

    // Pick an unused port by binding and dropping a listener.
    let dead_port = {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.local_addr().unwrap().port()
    };
    let dead_file = h.run_dir.join("999999.json");
    let dead = Endpoint { pid: 999_999, port: dead_port, vault: PathBuf::from("/dead"), api: API_VERSION };
    fs::write(&dead_file, serde_json::to_vec(&dead).unwrap()).unwrap();

    fs::create_dir(h.run_dir.join("folder.json")).unwrap();
    fs::write(h.run_dir.join("notes.md"), "not an endpoint").unwrap();
    fs::write(h.run_dir.join("broken.json"), "{").unwrap();
    let found = endpoints(&h.run_dir);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].pid, std::process::id());
    assert_eq!(found[0].port, h.server.port());
    assert_eq!(found[0].vault, h.vault_dir);
    assert_eq!(found[0].api, API_VERSION);
    assert!(!dead_file.exists(), "dead endpoint file must be deleted");
}

#[test]
fn two_servers_of_one_process_have_their_own_endpoint_files() {
    let h = Harness::new(&["@read"], &[], &[], Otherwise::Deny);
    let other_vault = h.run_dir.join("other");
    let second = Server::start(h.agents_file.clone(), &h.run_dir, &other_vault).unwrap();
    let mut found: Vec<_> = endpoints(&h.run_dir).into_iter().map(|endpoint| endpoint.port).collect();
    found.sort_unstable();
    let mut ports = vec![h.server.port(), second.port()];
    ports.sort_unstable();
    assert_eq!(found, ports);
    // An endpoint file of an older version, named by the pid only, is still read.
    let old = Endpoint { pid: std::process::id(), port: h.server.port(), vault: h.vault_dir.clone(), api: API_VERSION };
    fs::write(h.run_dir.join(format!("{}.json", std::process::id())), serde_json::to_vec(&old).unwrap()).unwrap();
    assert_eq!(endpoints(&h.run_dir).len(), 3);
    second.stop();
    let left: Vec<_> = endpoints(&h.run_dir).into_iter().filter(|endpoint| endpoint.vault == h.vault_dir).collect();
    assert!(left.iter().all(|endpoint| endpoint.port == h.server.port()) && !left.is_empty());
    assert_eq!(endpoints(&h.run_dir).iter().filter(|endpoint| endpoint.vault == other_vault).count(), 0);
}

#[test]
fn bad_input_and_disconnect_during_host_wait_never_end_server() {
    let h = Harness::new(&["@read"], &[], &[], Otherwise::Deny);
    let port = h.server.port();

    // 1. Non-UTF-8 line, JSON array, number as method, non-object params, notification without id.
    let auth = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"auth\",\"params\":{{\"token\":\"{}\",\"client\":\"bad\"}}}}\n",
        h.token
    );
    let replies = raw_exchange(
        port,
        &[
            auth.as_bytes(),
            &[0xff, 0xfe, b'\n'],
            b"[1, 2, 3]\n",
            b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":123}\n",
            b"{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"app.info\",\"params\":[1,2]}\n",
            b"{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"app.info\",\"params\":42}\n",
        ],
    );
    assert_eq!(replies[1]["error"]["data"]["code"], "parse_error");
    assert_eq!(replies[2]["error"]["data"]["code"], "invalid_request");
    assert_eq!(replies[3]["error"]["data"]["code"], "invalid_request");
    assert_eq!(replies[4]["error"]["data"]["code"], "invalid_request");
    assert_eq!(replies[5]["error"]["data"]["code"], "invalid_request");

    // 2. Notification without id gets no answer; follow-up request still gets its answer.
    {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut reader = BufReader::new(s.try_clone().unwrap());
        s.write_all(auth.as_bytes()).unwrap();
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();

        s.write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"app.access\"}\n").unwrap();
        s.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":99,\"method\":\"app.access\"}\n").unwrap();
        line.clear();
        reader.read_line(&mut line).unwrap();
        let msg: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(msg["id"], 99);
    }

    // 3. Half a line then closed socket.
    {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1").unwrap();
    }

    // 4. Client closes while the server waits for the host to reply.
    let server = Arc::clone(&h.server);
    let host = thread::spawn(move || {
        let Incoming::Call(call) = server.recv().unwrap() else { panic!("expected Call") };
        thread::sleep(Duration::from_millis(50));
        call.reply(Ok(json!({ "late": true })));
    });
    {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut reader = BufReader::new(s.try_clone().unwrap());
        s.write_all(auth.as_bytes()).unwrap();
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        s.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":10,\"method\":\"app.info\"}\n").unwrap();
        // Close immediately without waiting for reply.
    }
    host.join().unwrap();

    // Server is still completely healthy.
    let mut healthy = h.connect();
    assert_eq!(healthy.call("app.access", Map::new()).unwrap()["profile"], "tester");
}

#[test]
fn multi_resource_deny_short_circuits_before_ask() {
    // `from` is Ask, `to` is Deny -> must return PermissionDenied for `to` without asking. A deny rule matched, so
    // there is no rule to suggest.
    let h = Harness::new(&[], &["files.move(Inbox/**)"], &["files.move(Private/**)"], Otherwise::Deny);
    let mut client = h.connect();

    let err =
        client.call("files.move", params(&[("from", json!("Inbox/a.md")), ("to", json!("Private/a.md"))])).unwrap_err();
    match err {
        ClientError::Api(api) => {
            assert_eq!(api.code, ErrorCode::PermissionDenied);
            assert_eq!(api.message, "a deny rule of the profile refuses files.move");
            assert_eq!(api.needs, None);
        }
        other => panic!("expected PermissionDenied, got {other:?}"),
    }
}

#[test]
fn ask_always_for_wildcard_resource_only_allows_that_exact_resource() {
    let h = Harness::new(&[], &[], &[], Otherwise::Ask);
    let server = Arc::clone(&h.server);

    let host = thread::spawn(move || {
        // 1. `files.delete` for literal path `**` -> Always saves `files.delete(\*\*)`.
        let Incoming::Ask(ask) = server.recv().unwrap() else { panic!("expected Ask") };
        assert_eq!(ask.resource(), Some("**"));
        assert_eq!(ask.rule(), r"files.delete(\*\*)");
        ask.answer(Answer::Always);
        let Incoming::Call(call) = server.recv().unwrap() else { panic!("expected Call") };
        call.reply(Ok(json!({ "deleted": "**" })));

        // 2. Another path MUST ask again (saved rule must not match it).
        let Incoming::Ask(ask) = server.recv().unwrap() else { panic!("expected Ask for other.md") };
        assert_eq!(ask.resource(), Some("other.md"));
        ask.answer(Answer::Deny);

        // 3. `commands.run` for literal id `*` -> Always saves `commands.run(\*)`.
        let Incoming::Ask(ask) = server.recv().unwrap() else { panic!("expected Ask") };
        assert_eq!(ask.resource(), Some("*"));
        assert_eq!(ask.rule(), r"commands.run(\*)");
        ask.answer(Answer::Always);
        let Incoming::Call(call) = server.recv().unwrap() else { panic!("expected Call") };
        call.reply(Ok(json!({ "ran": "*" })));

        // 4. Another command id MUST ask again (saved rule must not match it).
        let Incoming::Ask(ask) = server.recv().unwrap() else { panic!("expected Ask for app:quit") };
        assert_eq!(ask.resource(), Some("app:quit"));
        ask.answer(Answer::Deny);
    });

    let mut client = h.connect();

    assert_eq!(client.call("files.delete", params(&[("path", json!("**"))])).unwrap(), json!({ "deleted": "**" }));
    let saved = Agents::load_from(&h.agents_file);
    assert!(saved.profiles[0].allow.contains(&r"files.delete(\*\*)".to_string()));

    assert!(matches!(
        client.call("files.delete", params(&[("path", json!("other.md"))])),
        Err(ClientError::Api(ApiError { code: ErrorCode::PermissionDenied, .. }))
    ));

    assert_eq!(client.call("commands.run", params(&[("id", json!("*"))])).unwrap(), json!({ "ran": "*" }));
    let saved = Agents::load_from(&h.agents_file);
    assert!(saved.profiles[0].allow.contains(&r"commands.run(\*)".to_string()));

    assert!(matches!(
        client.call("commands.run", params(&[("id", json!("app:quit"))])),
        Err(ClientError::Api(ApiError { code: ErrorCode::PermissionDenied, .. }))
    ));

    host.join().unwrap();
}

#[test]
fn downloads_local_and_server_enforce_the_same_page_rule() {
    let page = "https://example.com/a";
    let h = Harness::new(&["*"], &[], &[], Otherwise::Ask);
    let mut client = h.connect();
    let args = || params(&[("url", json!(page))]);
    let profile = Agents::load_from(&h.agents_file).profiles.remove(0);
    assert_eq!(local_call(&profile, "web.downloads", args()).unwrap_err().code, ErrorCode::PermissionDenied);
    assert!(matches!(
        client.call("web.downloads", args()),
        Err(ClientError::Api(ApiError { code: ErrorCode::PermissionDenied, .. }))
    ));
    // Existing wildcard permissions still authorize unrelated web methods.
    assert!(local_call(&profile, "web.snapshot", args()).is_ok());

    let scoped = Profile { allow: vec!["web.downloads(https://example.com/**)".into()], ..profile.clone() };
    let (call, answered) = local_call(&scoped, "web.downloads", args()).unwrap();
    assert_eq!(call.text("url"), Some(page));
    call.reply(Ok(json!([])));
    assert_eq!(answered.take(), Some(Ok(json!([]))));
    let other = params(&[("url", json!("https://other.example/a"))]);
    assert_eq!(local_call(&scoped, "web.downloads", other).unwrap_err().code, ErrorCode::PermissionDenied);
    let denied = Profile { deny: vec!["web.*".into()], ..scoped };
    assert_eq!(local_call(&denied, "web.downloads", args()).unwrap_err().code, ErrorCode::PermissionDenied);
}

#[test]
fn cancel_download_local_and_server_require_its_own_page_permission() {
    let page = "https://example.com/a";
    let args = || params(&[("url", json!(page)), ("id", json!("opaque/../id"))]);
    let h = Harness::new(&["*", "web.downloads(https://example.com/**)"], &[], &[], Otherwise::Deny);
    let mut client = h.connect();
    let profile = Agents::load_from(&h.agents_file).profiles.remove(0);
    assert_eq!(local_call(&profile, "web.cancelDownload", args()).unwrap_err().code, ErrorCode::PermissionDenied);
    assert!(matches!(
        client.call("web.cancelDownload", args()),
        Err(ClientError::Api(ApiError { code: ErrorCode::PermissionDenied, .. }))
    ));
    let scoped = Profile { allow: vec!["web.cancelDownload(https://example.com/**)".into()], ..profile };
    let (call, _) = local_call(&scoped, "web.cancelDownload", args()).unwrap();
    assert_eq!(call.text("id"), Some("opaque/../id"));
    assert_eq!(
        local_call(&scoped, "web.cancelDownload", params(&[("url", json!(page))])).unwrap_err().code,
        ErrorCode::InvalidParams
    );
    assert_eq!(
        local_call(&scoped, "web.cancelDownload", params(&[("id", json!("x"))])).unwrap_err().code,
        ErrorCode::InvalidParams
    );
    assert_eq!(
        local_call(
            &scoped,
            "web.cancelDownload",
            params(&[("url", json!("https://other.example/a")), ("id", json!("x"))])
        )
        .unwrap_err()
        .code,
        ErrorCode::PermissionDenied
    );
    assert_eq!(
        local_call(&scoped, "web.downloads", params(&[("url", json!(page))])).unwrap_err().code,
        ErrorCode::PermissionDenied
    );
}

#[test]
fn local_call_runs_steps_2_to_4_and_returns_answer() {
    let profile = Profile {
        name: "local".to_string(),
        token: new_token().unwrap(),
        allow: vec!["@read".to_string(), "files.move(Inbox/**)".to_string()],
        ask: vec!["files.write".to_string(), "files.move(Drafts/**)".to_string()],
        deny: vec!["files.read(Private/**)".to_string(), "files.move(Private/**)".to_string()],
        otherwise: Otherwise::Deny,
    };

    // Unknown method and the three server-only methods are `method_not_found`.
    for name in ["nope.method", "app.methods", "app.access", "events.subscribe"] {
        let err = local_call(&profile, name, Map::new()).unwrap_err();
        assert_eq!(err.code, ErrorCode::MethodNotFound, "{name}");
    }

    // Invalid params and invalid vault paths are rejected.
    let err = local_call(&profile, "files.read", Map::new()).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidParams);
    let err = local_call(&profile, "files.read", params(&[("path", json!("../secret.md"))])).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidParams);

    // Explicit deny returns PermissionDenied; a deny rule matched, so no needs.
    let err = local_call(&profile, "files.read", params(&[("path", json!("Private/x.md"))])).unwrap_err();
    assert_eq!(err.code, ErrorCode::PermissionDenied);
    assert_eq!(err.message, "a deny rule of the profile refuses files.read");
    assert_eq!(err.needs, None);

    // Ask is counted as Deny, with needs.
    let err =
        local_call(&profile, "files.write", params(&[("path", json!("a.md")), ("text", json!("hi"))])).unwrap_err();
    assert_eq!(err.code, ErrorCode::PermissionDenied);
    assert_eq!(err.needs.as_deref(), Some("files.write(a.md)"));

    // Deny takes precedence over Ask across multiple resources.
    let err =
        local_call(&profile, "files.move", params(&[("from", json!("Drafts/a.md")), ("to", json!("Private/a.md"))]))
            .unwrap_err();
    assert_eq!(err.code, ErrorCode::PermissionDenied);
    assert_eq!(err.message, "a deny rule of the profile refuses files.move");
    assert_eq!(err.needs, None);

    // Allowed call normalizes path and delivers reply via Answered.
    let (call, answered) = local_call(&profile, "files.read", params(&[("path", json!("Notes\\./a.md"))])).unwrap();
    assert_eq!(call.profile(), "local");
    assert_eq!(call.method().name, "files.read");
    assert_eq!(call.text("path"), Some("Notes/a.md"));
    assert!(call.may_read("Notes/a.md"));
    assert!(!call.may_read("Private/x.md"));
    assert!(answered.take().is_none(), "None before reply");
    call.reply(Ok(json!({ "text": "hello" })));
    assert_eq!(answered.take(), Some(Ok(json!({ "text": "hello" }))));
    assert!(answered.take().is_none(), "None after take");

    // Dropped Call answers Internal.
    let (call, answered) = local_call(&profile, "app.info", Map::new()).unwrap();
    drop(call);
    assert_eq!(answered.take().unwrap().unwrap_err().code, ErrorCode::Internal);
}

#[test]
fn a_client_that_reads_nothing_does_not_hold_up_the_one_who_emits() {
    let h = Harness::new(&["@read"], &[], &[], Otherwise::Deny);
    let mut client = h.connect();
    client.call("events.subscribe", Map::new()).unwrap();
    let mut extra = Map::new();
    extra.insert("text".into(), json!("x".repeat(100_000)));
    let start = Instant::now();
    // More than the buffers of a socket take.
    for _ in 0..300 {
        h.server.emit(&Event { kind: "file.changed", paths: vec!["a.md".into()], extra: extra.clone() });
    }
    assert!(start.elapsed() < Duration::from_secs(3), "{:?}", start.elapsed());
    let start = Instant::now();
    h.server.stop();
    assert!(start.elapsed() < Duration::from_secs(3), "{:?}", start.elapsed());
}

#[test]
fn uploading_requires_a_scoped_page_and_a_readable_source() {
    let h = Harness::new(&["*"], &[], &[], Otherwise::Deny);
    let mut profile = Agents::load_from(&h.agents_file).profiles.remove(0);
    let call = |profile: &Profile, file: &str| {
        local_call(
            profile,
            "web.upload",
            params(&[("url", json!("https://example.com/a")), ("ref", json!("e1")), ("path", json!(file))]),
        )
    };
    assert_eq!(call(&profile, "a.md").unwrap_err().code, ErrorCode::PermissionDenied);
    profile.allow = vec!["web.upload(https://example.com/**)".into()];
    assert_eq!(call(&profile, "a.md").unwrap_err().code, ErrorCode::PermissionDenied);
    profile.allow.push("files.read(a.md)".into());
    assert!(call(&profile, "a.md").is_ok());
    assert_eq!(call(&profile, "b.md").unwrap_err().code, ErrorCode::PermissionDenied);
    profile.deny.push("files.read(a.md)".into());
    assert_eq!(call(&profile, "a.md").unwrap_err().code, ErrorCode::PermissionDenied);
}
