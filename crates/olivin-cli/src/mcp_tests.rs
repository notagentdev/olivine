use std::fs;
use std::sync::Arc;
use std::thread;

use olivin_agent_api::{Incoming, Server, method};
use tempfile::tempdir;

use super::*;
use crate::run_tests::{App, Fake, Outcome, echo_reply, run_cli};

fn rpc(id: Value, method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

fn modern(id: Value, method: &str, mut params: Value) -> Value {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {}
    });
    rpc(id, method, params)
}

fn initialize(version: &str) -> Value {
    rpc(
        json!(1),
        "initialize",
        json!({
            "protocolVersion": version, "capabilities": {},
            "clientInfo": {"name": "vault-test", "version": "0.1"}
        }),
    )
}

fn initialized() -> Value {
    json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
}

fn call_tool(name: &str, args: Value) -> Value {
    modern(json!("call"), "tools/call", json!({"name": name, "arguments": args}))
}

fn transcript(requests: &[Value]) -> String {
    requests.iter().map(Value::to_string).collect::<Vec<_>>().join("\n") + "\n"
}

fn responses(outcome: Outcome) -> Vec<Value> {
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert!(outcome.stderr.is_empty());
    assert!(outcome.stdout.is_empty() || outcome.stdout.ends_with('\n'));
    outcome.stdout.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

fn without_app(input: &str) -> Vec<Value> {
    let dir = tempdir().unwrap();
    responses(run_cli(
        &["mcp"],
        &Surroundings::default(),
        &dir.path().join("agents.json"),
        &dir.path().join("run"),
        input,
    ))
}

fn with_app(app: &App, requests: &[Value]) -> Vec<Value> {
    responses(run_cli(&["mcp"], &app.surroundings(), &app.agents_file, &app.run_dir, &transcript(requests)))
}

fn expected_versions() -> Value {
    json!(["2026-07-28", "2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"])
}

fn expected_server() -> Value {
    json!({"name": "olivin-cli", "version": env!("CARGO_PKG_VERSION")})
}

fn modern_result(response: &Value, id: Value) -> &Value {
    assert_eq!(response["jsonrpc"], "2.0");
    assert_eq!(response["id"], id);
    assert!(response.get("error").is_none());
    let result = &response["result"];
    assert_eq!(result["resultType"], "complete");
    assert_eq!(result["_meta"]["io.modelcontextprotocol/serverInfo"], expected_server());
    result
}

fn tool_named<'a>(list: &'a Value, name: &str) -> &'a Value {
    list.as_array().unwrap().iter().find(|tool| tool["name"] == name).unwrap()
}

fn text(result: &Value) -> &str {
    let content = result["content"].as_array().unwrap();
    assert_eq!(content.len(), 1);
    assert_eq!(content[0]["type"], "text");
    content[0]["text"].as_str().unwrap()
}

fn tool_error(response: &Value, code: &str) -> Value {
    let result = modern_result(response, json!("call"));
    assert_eq!(result["isError"], true);
    assert!(result.get("structuredContent").is_none());
    let error: Value = serde_json::from_str(text(result)).unwrap();
    assert_eq!(error["error"]["code"], code);
    assert!(!error["error"]["message"].as_str().unwrap().is_empty());
    error
}

#[test]
fn modern_discovery_and_tool_list_do_not_need_an_app_or_handshake() {
    let response = without_app(&transcript(&[
        modern(json!("discover"), "server/discover", json!({})),
        modern(json!(41), "tools/list", json!({})),
    ]));
    assert_eq!(response.len(), 2);
    let discovery = modern_result(&response[0], json!("discover"));
    assert_eq!(discovery["supportedVersions"], expected_versions());
    assert_eq!(discovery["capabilities"], json!({"tools": {}}));
    let list = modern_result(&response[1], json!(41));
    assert!(list.get("nextCursor").is_none());
    for result in [discovery, list] {
        assert_eq!(result["cacheScope"], "public");
        assert!(result["ttlMs"].as_u64().unwrap() > 0);
    }
    let tools = list["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 78);
    let tasks: Vec<_> =
        tools.iter().filter(|tool| tool["name"].as_str().is_some_and(|name| name.starts_with("tasks_"))).collect();
    assert_eq!(tasks.len(), 31);
    let get = tool_named(&list["tools"], "tasks_get");
    assert_eq!(get["inputSchema"]["required"], json!(["path"]));
    assert_eq!(get["inputSchema"]["properties"]["path"]["type"], "string");
    let cancel = tool_named(&list["tools"], "web_cancelDownload");
    assert_eq!(cancel["inputSchema"]["required"], json!(["url", "id"]));
    assert_eq!(cancel["inputSchema"]["properties"]["url"]["type"], "string");
    assert_eq!(cancel["inputSchema"]["properties"]["id"]["type"], "string");
    let delete = tool_named(&list["tools"], "tasks_delete");
    assert_eq!(delete["inputSchema"]["required"], json!(["path"]));
    let exposed = methods().iter().filter(|entry| !matches!(entry.name, "events.subscribe" | "app.methods"));
    for (tool, entry) in tools.iter().zip(exposed) {
        assert_eq!(tool["name"], entry.name.replace('.', "_"));
        let description = tool["description"].as_str().unwrap();
        assert!(description.contains(entry.summary));
        assert!(description.contains(access_name(entry.access)));
    }
    let read = tool_named(&list["tools"], "files_read");
    assert_eq!(
        read["inputSchema"],
        json!({
            "type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"], "additionalProperties": false
        })
    );
    assert_eq!(read["annotations"]["readOnlyHint"], true);
    assert!(tool_named(&list["tools"], "files_delete").get("annotations").is_none());
    assert_eq!(
        tool_named(&list["tools"], "search_query")["inputSchema"]["properties"]["limit"],
        json!({"type": "integer"})
    );
    assert_eq!(
        tool_named(&list["tools"], "files_list")["inputSchema"]["properties"]["recursive"],
        json!({"type": "boolean"})
    );
    let properties = &tool_named(&list["tools"], "properties_set")["inputSchema"];
    assert_eq!(properties["properties"]["value"], json!({}));
    assert_eq!(properties["required"], json!(["path", "name", "value"]));
}

#[test]
fn list_parameter_of_the_excluded_subscription_uses_strings() {
    let entry = method("events.subscribe").unwrap();
    assert_eq!(
        tool(entry, Revision::Modern)["inputSchema"]["properties"]["kinds"],
        json!({"type": "array", "items": {"type": "string"}})
    );
    assert!(validate_arguments(entry, json!({"kinds": ["file_changed"]}).as_object().unwrap()).is_ok());
    assert!(validate_arguments(entry, json!({"kinds": [7]}).as_object().unwrap()).is_err());
}

#[test]
fn omitting_optional_tool_arguments_sends_an_empty_object() {
    let app = App::start(echo_reply());
    let reply = with_app(&app, &[modern(json!(1), "tools/call", json!({"name":"files_list"}))]);
    assert_eq!(modern_result(&reply[0], json!(1))["structuredContent"], json!({}));
}

#[test]
fn modern_tool_calls_pass_typed_arguments_and_return_json_in_both_forms() {
    let app = App::start(echo_reply());
    let requests = [
        ("files_read", json!({"path": "Notes/Ideas.md"})),
        ("search_query", json!({"query": "moss", "limit": 8})),
        ("files_list", json!({"recursive": true})),
        ("files_append", json!({"path": "Notes/Ideas.md", "text": "First line\nSecond line"})),
        ("properties_set", json!({"path": "Notes/Ideas.md", "name": "priority", "value": [2, null]})),
    ];
    let input: Vec<_> = requests
        .iter()
        .enumerate()
        .map(|(i, (name, args))| modern(json!(i), "tools/call", json!({"name": name, "arguments": args})))
        .collect();
    let response = with_app(&app, &input);
    assert_eq!(response.len(), requests.len());
    for (i, (response, (_, args))) in response.iter().zip(requests).enumerate() {
        let result = modern_result(response, json!(i));
        assert_eq!(result["structuredContent"], args);
        assert_eq!(serde_json::from_str::<Value>(text(result)).unwrap(), args);
        assert_ne!(result["isError"], true);
    }
    assert_eq!(app.called(), ["files.read", "search.query", "files.list", "files.append", "properties.set"]);
}

#[test]
fn mcp_uses_common_vault_profile_and_token_options_and_keeps_permission_needs() {
    let app = App::start(echo_reply());
    let input = transcript(&[call_tool("files_list", json!({}))]);
    let vault = app.vault.to_str().unwrap();
    let surroundings =
        Surroundings { vault: Some(app.vault.join("wrong").display().to_string()), ..Surroundings::default() };
    for args in
        [["--vault", vault, "--profile", "limited", "mcp"], ["--vault", vault, "--token", app.limited.as_str(), "mcp"]]
    {
        let response = responses(run_cli(&args, &surroundings, &app.agents_file, &app.run_dir, &input));
        let error = tool_error(&response[0], "permission_denied");
        assert_eq!(error["error"]["needs"], "files.list");
    }
    assert!(app.called().is_empty());
}

#[test]
fn app_selection_and_connection_failures_are_tool_errors() {
    let input = transcript(&[call_tool("files_list", json!({}))]);
    tool_error(&without_app(&input)[0], "no_app");

    let app = App::start(echo_reply());
    let response = responses(run_cli(&["mcp"], &Surroundings::default(), &app.agents_file, &app.run_dir, &input));
    tool_error(&response[0], "no_token");

    app.server.stop();
    let fake = Fake::garbage();
    fake.write_endpoint(&app.run_dir, 42, &app.vault);
    let response = responses(run_cli(&["mcp"], &app.surroundings(), &app.agents_file, &app.run_dir, &input));
    tool_error(&response[0], "io");
}

#[test]
fn every_legacy_revision_negotiates_and_only_returns_supported_fields() {
    let app = App::start(echo_reply());
    for (version, annotations, structured) in [
        ("2025-11-25", true, true),
        ("2025-06-18", true, true),
        ("2025-03-26", true, false),
        ("2024-11-05", false, false),
    ] {
        let args = json!({"path": "Clippings.md"});
        let reply = with_app(
            &app,
            &[
                initialize(version),
                initialized(),
                rpc(json!(2), "ping", json!({})),
                rpc(json!(3), "tools/list", json!({"_meta": {"progressToken": 10}})),
                rpc(json!(4), "tools/call", json!({"name": "files_read", "arguments": args})),
            ],
        );
        assert_eq!(reply.len(), 4, "{version}");
        assert_eq!(
            reply[0],
            json!({"jsonrpc": "2.0", "id": 1, "result": {
                "protocolVersion": version, "capabilities": {"tools": {}}, "serverInfo": expected_server(),
                "instructions": INSTRUCTIONS
            }})
        );
        assert_eq!(reply[1], json!({"jsonrpc": "2.0", "id": 2, "result": {}}));
        assert_eq!(reply[2]["id"], 3);
        assert_eq!(reply[3]["id"], 4);
        let list = &reply[2]["result"];
        let result = &reply[3]["result"];
        for result in [list, result] {
            for field in ["resultType", "_meta", "ttlMs", "cacheScope"] {
                assert!(result.get(field).is_none(), "{version} unexpectedly returned {field}");
            }
        }
        let read = tool_named(&list["tools"], "files_read");
        assert_eq!(read.get("annotations"), annotations.then_some(json!({"readOnlyHint": true})).as_ref());
        assert_eq!(result.get("structuredContent"), structured.then_some(&args));
        assert_eq!(serde_json::from_str::<Value>(text(result)).unwrap(), args);
    }
}

#[test]
fn any_json_is_structured_in_modern_and_only_objects_in_recent_legacy() {
    for value in [json!(["chapter"]), json!("chapter"), json!(4), json!(true), Value::Null] {
        for revision in [Revision::Modern, Revision::November2025, Revision::June2025] {
            let result = tool_content(revision, value.clone());
            assert_eq!(result.get("structuredContent"), (revision == Revision::Modern).then_some(&value));
            assert_eq!(serde_json::from_str::<Value>(text(&result)).unwrap(), value);
        }
    }
}

#[test]
fn legacy_version_fallback_does_not_change_stateless_modern_requests() {
    let reply = without_app(&transcript(&[
        rpc(json!(0), "ping", json!({})),
        initialize("1995-10-12"),
        initialized(),
        modern(json!(2), "tools/list", json!({})),
        rpc(json!(3), "tools/list", json!({})),
        rpc(json!(4), "server/discover", json!({})),
        initialize("2025-06-18"),
        initialized(),
        modern(Value::Null, "tools/list", json!({})),
    ]));
    assert_eq!(reply.len(), 7);
    assert_eq!(reply[0]["result"], json!({}));
    assert_eq!(reply[1]["result"]["protocolVersion"], "2025-11-25");
    modern_result(&reply[2], json!(2));
    assert!(reply[3]["result"].get("tools").is_some());
    assert!(reply[3]["result"].get("resultType").is_none());
    assert_eq!(reply[4]["error"]["code"], -32601);
    assert_eq!(reply[6]["error"]["code"], -32600);
    assert!(reply[6].get("id").is_none());
}

#[test]
fn modern_metadata_is_required_and_an_unknown_version_reports_all_supported_versions() {
    let mut unknown = modern(json!(1), "tools/list", json!({}));
    unknown["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"] = json!("1995-10-12");
    let mut legacy = unknown.clone();
    legacy["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"] = json!("2025-11-25");
    let mut malformed = modern(json!(7), "tools/list", json!({}));
    malformed["params"]["_meta"][CLIENT_INFO_KEY] = json!({"name":"test"});
    let reply = without_app(&transcript(&[
        unknown,
        legacy,
        rpc(json!(3), "server/discover", json!({})),
        rpc(json!(4), "tools/list", json!({"_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"}})),
        rpc(json!(5), "tools/list", json!({})),
        rpc(json!(6), "initialize", json!({"protocolVersion": "2025-11-25"})),
        malformed,
        rpc(json!(8), "tools/list", json!({"_meta":false})),
    ]));
    assert_eq!(reply.len(), 8);
    assert_eq!(reply[0]["id"], 1);
    assert_eq!(reply[0]["error"]["code"], -32022);
    assert_eq!(reply[0]["error"]["data"], json!({"supported": expected_versions(), "requested": "1995-10-12"}));
    for response in &reply[1..] {
        assert_eq!(response["error"]["code"], -32602);
    }
}

#[test]
fn unsupported_methods_unknown_tools_and_malformed_params_are_rpc_errors() {
    let reply = without_app(&transcript(&[
        modern(json!(1), "resources/list", json!({})),
        modern(json!(2), "ping", json!({})),
        call_tool("events_subscribe", json!({})),
        call_tool("app_methods", json!({})),
        call_tool("files.read", json!({})),
        call_tool("files_list", json!([])),
        modern(json!(7), "tools/call", json!({})),
        modern(json!(8), "tools/list", json!({"cursor": "not-issued"})),
        rpc(json!(9), "tools/list", json!(3)),
        initialize("2025-11-25"),
        rpc(json!(10), "logging/setLevel", json!({})),
    ]));
    let codes = [-32601, -32601, -32602, -32602, -32602, -32602, -32602, -32602, -32602];
    assert_eq!(reply.len(), 11);
    for (response, code) in reply.iter().zip(codes) {
        assert_eq!(response["error"]["code"], code);
        assert!(response.get("result").is_none());
    }
    assert_eq!(reply[10]["error"]["code"], -32601);
}

#[test]
fn argument_schema_violations_name_the_argument_without_contacting_the_app() {
    let app = App::start(echo_reply());
    let cases = [
        ("files_read", json!({}), "path"),
        ("files_read", json!({"path": 2}), "path"),
        ("files_read", json!({"path": "Note.md", "paths": []}), "paths"),
        ("search_query", json!({"query": "fern", "limit": 2.5}), "limit"),
        ("files_list", json!({"recursive": "true"}), "recursive"),
        ("properties_set", json!({"path": "Note.md", "name": "pin"}), "value"),
    ];
    let requests: Vec<_> = cases.iter().map(|(name, args, _)| call_tool(name, args.clone())).collect();
    let reply = with_app(&app, &requests);
    assert_eq!(reply.len(), cases.len());
    for (response, (_, _, argument)) in reply.iter().zip(cases) {
        let result = modern_result(response, json!("call"));
        assert_eq!(result["isError"], true);
        assert!(text(result).contains(argument));
    }
    assert!(app.called().is_empty());
}

#[test]
fn malformed_input_does_not_end_the_session_and_eof_is_success() {
    assert!(without_app("").is_empty());
    let input = format!(
        "not JSON\n27\n{{\"jsonrpc\":\"1.0\",\"id\":15,\"method\":\"ping\"}}\n{}\r\n{}",
        initialized(),
        modern(json!(19), "server/discover", json!({}))
    );
    let reply = without_app(&input);
    assert_eq!(reply.len(), 4);
    assert_eq!(reply[0]["error"]["code"], -32700);
    assert!(reply[0].get("id").is_none());
    assert_eq!(reply[1]["error"]["code"], -32600);
    assert_eq!(reply[2]["error"]["code"], -32600);
    assert_eq!(reply[2]["id"], 15);
    modern_result(&reply[3], json!(19));
}

#[test]
fn invalid_utf8_is_a_parse_error_and_the_response_is_flushed_once() {
    #[derive(Default)]
    struct Output {
        bytes: Vec<u8>,
        flushes: usize,
    }
    impl Write for Output {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.bytes.write(buf)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.flushes += 1;
            Ok(())
        }
    }
    let mut input: &[u8] = b"\xff\n{\"jsonrpc\":\"2.0\",\"id\":null,\"method\":\"ping\"}\n";
    let mut output = Output::default();
    serve(Path::new("unused"), Path::new("unused"), &Surroundings::default(), &mut input, &mut output).unwrap();
    assert_eq!(output.flushes, 2);
    let reply = String::from_utf8(output.bytes).unwrap();
    let lines: Vec<Value> = reply.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    assert_eq!(lines[0]["error"]["code"], -32700);
    assert_eq!(lines[1]["error"]["code"], -32600);
}

#[test]
fn only_the_march_2025_revision_accepts_batches_after_initialize() {
    let modern_batch = json!([modern(json!(9), "tools/list", json!({}))]);
    let rejected = without_app(&transcript(&[initialize("2025-03-26"), initialized(), modern_batch]));
    assert_eq!(rejected[1][0]["error"]["code"], -32600);
    let batch = json!([rpc(json!(8), "ping", json!({})), initialized(), rpc(json!("last"), "tools/list", json!({}))]);
    let requests = [
        batch.clone(),
        initialize("2025-03-26"),
        initialized(),
        batch.clone(),
        json!([initialized()]),
        json!([]),
        initialize("2025-11-25"),
        batch,
    ];
    let reply = without_app(&transcript(&requests));
    assert_eq!(reply.len(), 6);
    assert_eq!(reply[0]["error"]["code"], -32600);
    assert!(reply[0].get("id").is_none());
    assert_eq!(reply[2].as_array().unwrap().len(), 2);
    assert_eq!(reply[2][0]["id"], 8);
    assert_eq!(reply[2][1]["id"], "last");
    assert_eq!(reply[3]["error"]["code"], -32600);
    assert_eq!(reply[3].get("id"), Some(&Value::Null));
    assert_eq!(reply[5]["error"]["code"], -32600);
    assert!(reply[5].get("id").is_none());
}

#[test]
fn connection_is_lazy_reused_and_reopened_after_failure() {
    let app = App::start(echo_reply());
    let surroundings = app.surroundings();
    let mut session = Session::new(&app.run_dir, &app.agents_file, &surroundings);
    let list = modern(json!(1), "tools/list", json!({})).to_string();
    let call = call_tool("files_list", json!({"recursive": true})).to_string();
    modern_result(&session.message(list.as_bytes()).unwrap(), json!(1));
    assert!(session.client.is_none());
    assert_eq!(
        modern_result(&session.message(call.as_bytes()).unwrap(), json!("call"))["structuredContent"],
        json!({"recursive": true})
    );
    assert!(session.client.is_some());

    // Without an endpoint on disk, a second call can only use the open connection.
    let hidden = app.run_dir.with_extension("hidden");
    fs::rename(&app.run_dir, &hidden).unwrap();
    let second = session.message(call.as_bytes()).unwrap();
    fs::rename(hidden, &app.run_dir).unwrap();
    assert_eq!(modern_result(&second, json!("call"))["structuredContent"], json!({"recursive": true}));

    app.server.stop();
    tool_error(&session.message(call.as_bytes()).unwrap(), "io");
    assert!(session.client.is_none());
    tool_error(&session.message(call.as_bytes()).unwrap(), "no_app");

    let new_app = Arc::new(Server::start(app.agents_file.clone(), &app.run_dir, &app.vault).unwrap());
    let answer = {
        let new_app = Arc::clone(&new_app);
        thread::spawn(move || {
            if let Some(Incoming::Call(call)) = new_app.recv() {
                call.reply(Ok(json!(["after restart"])));
            }
        })
    };
    let response = session.message(call.as_bytes()).unwrap();
    new_app.stop();
    answer.join().unwrap();
    let result = modern_result(&response, json!("call"));
    assert_eq!(result["structuredContent"], json!(["after restart"]));
    assert_eq!(text(result), "[\"after restart\"]");
    assert_eq!(app.called(), ["files.list", "files.list"]);
}

#[test]
fn mcp_does_not_accept_positional_arguments() {
    let dir = tempdir().unwrap();
    let outcome = run_cli(
        &["mcp", "extra"],
        &Surroundings::default(),
        &dir.path().join("agents.json"),
        &dir.path().join("run"),
        "",
    );
    assert_eq!(outcome.code, 2);
    assert!(outcome.stdout.is_empty());
    assert!(outcome.stderr.contains("mcp takes no arguments"));
}

#[test]
fn every_legacy_revision_puts_the_instructions_in_the_initialize_result() {
    // Read from `schema/<revision>/schema.json`: all five revisions have `instructions`; the four legacy ones put it
    // in the result of `initialize`, `2026-07-28` in the result of `server/discover`.
    for version in ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"] {
        let reply = without_app(&transcript(&[initialize(version)]));
        assert_eq!(reply.len(), 1);
        assert_eq!(reply[0]["result"]["protocolVersion"], version);
        assert_eq!(reply[0]["result"]["instructions"], INSTRUCTIONS, "{version}");
    }
    assert!(INSTRUCTIONS.contains("needs"));
    assert!(!INSTRUCTIONS.contains("token:"));
}

#[test]
fn only_initialization_results_carry_the_instructions() {
    let app = App::start(echo_reply());
    let call = json!({"name": "files_list", "arguments": {}});
    let reply = with_app(
        &app,
        &[
            modern(json!(1), "server/discover", json!({})),
            modern(json!(2), "tools/list", json!({})),
            modern(json!(3), "tools/call", call.clone()),
            initialize("2025-11-25"),
            rpc(json!(5), "tools/list", json!({})),
            rpc(json!(6), "tools/call", call),
        ],
    );
    assert_eq!(reply.len(), 6);
    assert_eq!(reply[0]["result"]["instructions"], INSTRUCTIONS);
    assert_eq!(reply[3]["result"]["instructions"], INSTRUCTIONS);
    for index in [1, 2, 4, 5] {
        assert!(reply[index]["result"].get("instructions").is_none(), "{}", reply[index]);
    }
}
