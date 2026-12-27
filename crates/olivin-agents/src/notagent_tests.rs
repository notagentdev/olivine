use std::collections::HashMap;
use std::path::Path;

use super::*;

const RECORDING: &str = include_str!("notagent-stream.jsonl");

fn options() -> StartOptions {
    StartOptions {
        program: "/bin/notagent-lite".into(),
        folder: "/vault".into(),
        data: std::env::temp_dir(),
        model: None,
        effort: None,
        rights: Rights::AskFirst,
        resume: None,
    }
}

type Files = HashMap<PathBuf, String>;

fn feed(driver: &mut Notagent, line: &str, files: &Files) -> (Vec<Event>, Vec<String>) {
    let value: Value = serde_json::from_str(line).expect("json");
    driver.read(&value, &|path: &Path| files.get(path).cloned())
}

fn commands(source: &str, success: bool) -> String {
    json!({"type": "response", "id": "2", "command": "get_commands", "success": success,
        "data": {"commands": [{"name": "olivine-rights", "description": "x", "source": source}]}})
    .to_string()
}

/// A driver whose extension is confirmed. The lines of the start are returned too.
fn ready(options: Option<StartOptions>) -> (Notagent, Vec<String>) {
    let mut driver = Notagent::new(options);
    assert_eq!(driver.open().len(), 4);
    let (events, writes) = feed(&mut driver, &commands("extension", true), &Files::new());
    assert_eq!(events, vec![Event::Commands(Vec::new())], "ours is not one of them");
    (driver, writes)
}

fn json_of(line: &str) -> Value {
    serde_json::from_str(line).expect("json")
}

fn without_id(line: &str) -> Value {
    let mut value = json_of(line);
    value.as_object_mut().expect("object").remove("id");
    value
}

fn kind(line: &str) -> String {
    json_of(line)["type"].as_str().unwrap_or_default().to_owned()
}

/// Replays the recording: what we write is checked against the "> " lines, the "< " lines give the events.
fn replay() -> Vec<Event> {
    let mut files = Files::new();
    let mut driver = Notagent::new(None);
    let mut events = Vec::new();
    for line in RECORDING.lines() {
        let (direction, body) = line.split_at(2);
        let value = json_of(body);
        let kind = value["type"].as_str().unwrap_or_default();
        if direction == "> " {
            let lines = match kind {
                "get_state" => {
                    // A new process; the first two were recorded before `get_commands` was asked.
                    driver = Notagent::new(Some(options()));
                    files.insert("/vault/note.md".into(), "# Note\n\nOne line.\n".into());
                    assert_eq!(
                        driver.open().iter().map(|line| self::kind(line)).collect::<Vec<_>>(),
                        ["get_state", "get_commands", "get_available_models", "get_available_thinking_levels"]
                    );
                    let (events, writes) = feed(&mut driver, &commands("extension", true), &files);
                    assert_eq!(events, vec![Event::Commands(Vec::new())]);
                    assert_eq!(writes.len(), 1, "the rights, no model");
                    assert_eq!(without_id(&writes[0]), json!({"type": "prompt", "message": "/olivine-rights ask"}));
                    continue;
                }
                "prompt" => {
                    let message = value["message"].as_str().expect("message");
                    match message.strip_prefix("/olivine-rights ") {
                        Some(rights) => {
                            driver.set_rights(if rights == "edit" { Rights::EditFreely } else { Rights::AskFirst })
                        }
                        None => driver.user(message),
                    }
                }
                "abort" => driver.stop(),
                "set_model" => {
                    let model =
                        format!("{}/{}", value["provider"].as_str().unwrap(), value["modelId"].as_str().unwrap());
                    driver.set_model(Some(&model))
                }
                "extension_ui_response" => {
                    let id = value["id"].as_str().expect("id");
                    driver.answer(id, if value["confirmed"] == true { Answer::Allow } else { Answer::Deny })
                }
                _ => continue,
            };
            assert_eq!(lines.len(), 1, "{body}");
            assert_eq!(without_id(&lines[0]), without_id(body), "{body}");
            continue;
        }
        match (kind, value["toolCallId"].as_str().unwrap_or_default()) {
            ("tool_execution_end", "id-41|id-42") => {
                drop(files.insert("/vault/note.md".into(), "# Note\n\nOne line.\nTwo lines.\n".into()))
            }
            ("tool_execution_end", "id-47|id-48") => {
                drop(files.insert("/vault/note.md".into(), "# Note\n\nOne line.\nTwo lines.\nFree.\n".into()))
            }
            ("tool_execution_end", "id-50|id-51") => drop(files.insert("/vault/new.md".into(), "a\nb\n".into())),
            _ => {}
        }
        let (out, writes) = feed(&mut driver, body, &files);
        if kind == "agent_settled" {
            assert_eq!(writes.iter().map(|line| self::kind(line)).collect::<Vec<_>>(), ["get_session_stats"]);
        }
        events.extend(out);
    }
    events
}

#[test]
fn the_recording_gives_the_expected_events() {
    let events = replay();
    let only = |pick: fn(&Event) -> bool| events.iter().filter(|event| pick(event)).cloned().collect::<Vec<_>>();

    let models = only(|event| matches!(event, Event::Models(_)));
    assert_eq!(models.len(), 3);
    let Some(Event::Models(list)) = models.first() else { panic!("models") };
    assert_eq!(list.len(), 16);
    assert_eq!(list[8], Model { id: "openai-codex/gpt-6-astra".into(), name: "GPT-6 Astra".into() });
    assert_eq!(
        only(|event| matches!(event, Event::Started { .. })),
        ["id-38", "id-49", "id-49"].map(|session| Event::Started { session: session.into() }).to_vec()
    );
    use TurnEnd::*;
    assert_eq!(
        only(|event| matches!(event, Event::TurnEnded(_))),
        [Done, Done, Done, Stopped, Done, Done, Done, Done, Done].map(Event::TurnEnded).to_vec()
    );
    assert_eq!(
        only(|event| matches!(event, Event::Context { .. })),
        vec![Event::Context { percent: 1 }, Event::Context { percent: 1 }, Event::Context { percent: 1 }]
    );
    let text: String =
        events.iter().filter_map(|event| if let Event::Text(t) = event { Some(t.as_str()) } else { None }).collect();
    assert!(text.starts_with("done.refused.done."), "{text}");
    assert!(text.contains("five") && text.ends_with("new.md"), "{text}");

    let request = |id: &str| {
        events.iter().find_map(|event| match event {
            Event::Asks(request) if request.id == id => Some(request.clone()),
            _ => None,
        })
    };
    let note = "# Note\n\nOne line.\n";
    assert_eq!(
        request("id-43"),
        Some(Request {
            id: "id-43".into(),
            step: Some("id-41|id-42".into()),
            ask: Ask::Change(Change {
                path: "/vault/note.md".into(),
                before: Some(note.into()),
                after: Some("# Note\n\nOne line.\nTwo lines.\n".into()),
            }),
        })
    );
    assert!(matches!(request("id-46"), Some(Request { ask: Ask::Change(_), .. })));
    assert_eq!(
        request("id-52").map(|request| request.ask),
        Some(Ask::Change(Change { path: "/vault/new.md".into(), before: None, after: Some("a\nb\n".into()) }))
    );
    assert_eq!(
        request("id-55").map(|request| request.ask),
        Some(Ask::Run { command: "ls".into(), note: String::new() })
    );
    assert_eq!(
        request("id-58").map(|request| request.ask),
        Some(Ask::Run { command: "rm old.md".into(), note: String::new() })
    );
    assert_eq!(events.iter().filter(|event| matches!(event, Event::Asks(_))).count(), 5);

    let done = |id: &str| {
        events.iter().find_map(|event| match event {
            Event::StepDone { id: done, ok, change } if done == id => Some((*ok, change.clone())),
            _ => None,
        })
    };
    assert_eq!(done("id-39|id-40"), Some((true, None)), "a read has no change");
    assert_eq!(
        done("id-41|id-42"),
        Some((
            true,
            Some(Change {
                path: "/vault/note.md".into(),
                before: Some(note.into()),
                after: Some("# Note\n\nOne line.\nTwo lines.\n".into()),
            })
        ))
    );
    assert_eq!(done("id-44|id-45"), Some((false, None)), "the refusal");
    assert_eq!(
        done("id-47|id-48"),
        Some((
            true,
            Some(Change {
                path: "/vault/note.md".into(),
                before: Some("# Note\n\nOne line.\nTwo lines.\n".into()),
                after: Some("# Note\n\nOne line.\nTwo lines.\nFree.\n".into()),
            })
        )),
        "edit freely: no request, a change"
    );
    assert_eq!(
        done("id-50|id-51"),
        Some((true, Some(Change { path: "/vault/new.md".into(), before: None, after: Some("a\nb\n".into()) })))
    );
    assert_eq!(done("id-53|id-54"), Some((true, None)), "a command has no change");
    assert_eq!(done("id-56|id-57"), Some((false, None)));
    let step = |id: &str| {
        events.iter().find_map(|event| match event {
            Event::Step { id: found, step } if found == id => Some(step.clone()),
            _ => None,
        })
    };
    assert_eq!(step("id-39|id-40"), Some(StepKind::Read("/vault/note.md".into())));
    assert_eq!(step("id-41|id-42"), Some(StepKind::Edit("/vault/note.md".into())));
    assert_eq!(step("id-50|id-51"), Some(StepKind::Write("/vault/new.md".into())));
    assert_eq!(step("id-53|id-54"), Some(StepKind::Run("ls".into())));
    let outputs = only(|event| matches!(event, Event::Output { .. }));
    let ls = "new.md\nnote.md\nold.md\n";
    let refused = "The user refused this.";
    assert_eq!(
        outputs,
        [("id-44|id-45", refused), ("id-53|id-54", ls), ("id-53|id-54", ls), ("id-56|id-57", refused)]
            .map(|(id, text)| Event::Output { id: id.into(), text: text.into() })
            .to_vec(),
        "the empty first piece gives none, a read or an edit that worked none"
    );
    let index = |pick: &dyn Fn(&Event) -> bool| events.iter().position(pick).expect("event");
    assert!(
        index(&|event| matches!(event, Event::Output { id, .. } if id == "id-53|id-54"))
            < index(&|event| matches!(event, Event::StepDone { id, .. } if id == "id-53|id-54")),
        "the output comes before the end of the step"
    );
    assert_eq!(only(|event| *event == Event::Doing(Doing::Working)).len(), 7, "one per tool call");
    assert!(only(|event| matches!(event, Event::Notice(_))).is_empty());
    assert!(events.iter().all(|event| !matches!(event, Event::Withdrawn { .. })), "every request was answered");
}

#[test]
fn no_message_leaves_before_the_extension_is_confirmed() {
    let mut driver = Notagent::new(Some(StartOptions {
        model: Some("openai-codex/gpt-6-luna".into()),
        rights: Rights::EditFreely,
        ..options()
    }));
    let start = driver.open();
    assert_eq!(
        start.iter().map(|line| kind(line)).collect::<Vec<_>>(),
        ["get_state", "get_commands", "get_available_models", "get_available_thinking_levels"]
    );
    assert!(driver.user("one").is_empty());
    assert!(driver.set_rights(Rights::EditFreely).is_empty());
    assert!(driver.set_model(Some("openai-codex/gpt-6-luna")).is_empty());
    assert!(driver.user("two").is_empty());
    let (events, writes) = feed(&mut driver, &commands("extension", true), &Files::new());
    assert_eq!(events, vec![Event::Commands(Vec::new())]);
    let sent: Vec<Value> = writes.iter().map(|line| without_id(line)).collect();
    assert_eq!(
        sent,
        vec![
            json!({"type": "set_model", "provider": "openai-codex", "modelId": "gpt-6-luna"}),
            json!({"type": "prompt", "message": "/olivine-rights edit"}),
            json!({"type": "prompt", "message": "one"}),
            json!({"type": "prompt", "message": "two"}),
        ]
    );
    // After the check it goes out at once, and a command of the program cannot be named.
    assert_eq!(without_id(&driver.user("/quit")[0]), json!({"type": "prompt", "message": " /quit"}));
    assert_eq!(without_id(&driver.user("fine")[0]), json!({"type": "prompt", "message": "fine"}));
}

#[test]
fn a_scripted_session_has_the_folder_no_model_and_asks_first() {
    let mut driver = Notagent::new(None);
    assert_eq!(driver.folder, Path::new("/vault"));
    assert_eq!(driver.model, None);
    assert_eq!(driver.rights, Rights::AskFirst);
    assert_eq!(driver.open().len(), 4);
    assert!(driver.user("hi").is_empty(), "the check is the same");
    let (_, writes) = feed(&mut driver, &commands("extension", true), &Files::new());
    let sent: Vec<Value> = writes.iter().map(|line| without_id(line)).collect();
    assert_eq!(
        sent,
        vec![json!({"type": "prompt", "message": "/olivine-rights ask"}), json!({"type": "prompt", "message": "hi"})]
    );
}

#[test]
fn without_the_extension_the_turn_fails_and_nothing_is_sent() {
    let missing =
        json!({"type": "response", "id": "2", "command": "get_commands", "success": true, "data": {"commands": []}})
            .to_string();
    let failed =
        json!({"type": "response", "id": "2", "command": "get_commands", "success": false, "error": "no"}).to_string();
    for answer in [missing, commands("prompt", true), commands("skill", true), failed] {
        let mut driver = Notagent::new(None);
        driver.open();
        assert!(driver.user("hi").is_empty());
        let (events, writes) = feed(&mut driver, &answer, &Files::new());
        let events: Vec<Event> = events.into_iter().filter(|event| !matches!(event, Event::Commands(_))).collect();
        assert_eq!(events, vec![Event::TurnEnded(TurnEnd::Failed(NOT_LOADED.into()))], "{answer}");
        assert!(writes.is_empty(), "no message, no rights: {writes:?}");
        // The next message is refused the same way, and still nothing is sent.
        let lines = driver.user("again");
        assert_eq!(lines.iter().map(|line| kind(line)).collect::<Vec<_>>(), ["get_state"]);
        let id = json_of(&lines[0])["id"].as_str().expect("id").to_owned();
        let state =
            json!({"type": "response", "id": id, "command": "get_state", "success": true, "data": {"sessionId": "s"}});
        let (events, writes) = feed(&mut driver, &state.to_string(), &Files::new());
        assert_eq!(events, vec![Event::TurnEnded(TurnEnd::Failed(NOT_LOADED.into()))]);
        assert!(writes.is_empty());
    }
    // No message was waiting: no turn to end.
    let mut driver = Notagent::new(None);
    driver.open();
    assert_eq!(feed(&mut driver, &commands("prompt", true), &Files::new()).0, vec![Event::Commands(Vec::new())]);
}

#[test]
fn only_an_error_of_our_extension_counts() {
    assert!(ours("/data/notagent-ask.mjs"));
    assert!(ours(""), "an error that names none");
    assert!(!ours("/home/user/.notagent-lite/agent/extensions/other.mjs"));
}

#[test]
fn an_extension_error_fails_the_turn() {
    let error =
        r#"{"type":"extension_error","extensionPath":"/data/notagent-ask.mjs","event":"tool_call","error":"boom"}"#;
    // Before the check, with a message waiting.
    let mut driver = Notagent::new(None);
    driver.open();
    driver.user("hi");
    let (events, writes) = feed(&mut driver, error, &Files::new());
    assert_eq!(events, vec![Event::TurnEnded(TurnEnd::Failed(NOT_LOADED.into()))]);
    assert!(writes.is_empty());
    assert!(
        feed(&mut driver, &commands("extension", true), &Files::new()).1.is_empty(),
        "a late answer changes nothing"
    );
    // During a turn: the program is told to stop, and its end of turn is not ours.
    let (mut driver, _) = ready(None);
    driver.user("hi");
    let (events, writes) = feed(&mut driver, error, &Files::new());
    assert_eq!(events, vec![Event::TurnEnded(TurnEnd::Failed(NOT_LOADED.into()))]);
    assert_eq!(writes.iter().map(|line| kind(line)).collect::<Vec<_>>(), ["abort"]);
    assert_eq!(
        feed(&mut driver, r#"{"type":"agent_settled","aborted":true}"#, &Files::new()),
        (Vec::new(), Vec::new())
    );
    assert_eq!(driver.user("again").iter().map(|line| kind(line)).collect::<Vec<_>>(), ["get_state"]);
}

#[test]
fn every_kind_of_extension_ui_request() {
    let (mut driver, _) = ready(None);
    let files = Files::new();
    let ask = |driver: &mut Notagent, request: Value| feed(driver, &request.to_string(), &files);

    // confirm of ours: tested in the recording; here a call that is neither a change nor a command.
    let message = json!({"id": "t1", "tool": "mcp_tool", "input": {"a": 1}}).to_string();
    let (events, _) = ask(
        &mut driver,
        json!({"type": "extension_ui_request", "id": "u1", "method": "confirm", "title": APPROVAL, "message": message}),
    );
    assert_eq!(
        events,
        vec![Event::Asks(Request {
            id: "u1".into(),
            step: Some("t1".into()),
            ask: Ask::Other { name: "mcp_tool".into(), detail: "{\n  \"a\": 1\n}".into() },
        })]
    );
    assert_eq!(
        without_id(&driver.answer("u1", Answer::Allow)[0]),
        json!({"type": "extension_ui_response", "confirmed": true})
    );
    assert!(driver.answer("u1", Answer::Allow).is_empty(), "answered once");

    // A command, with the note.
    let message = json!({"id": "t2", "tool": "bash", "input": {"command": "ls", "description": "List"}}).to_string();
    let (events, _) = ask(
        &mut driver,
        json!({"type": "extension_ui_request", "id": "u2", "method": "confirm", "title": APPROVAL, "message": message}),
    );
    assert_eq!(
        events,
        vec![Event::Asks(Request {
            id: "u2".into(),
            step: Some("t2".into()),
            ask: Ask::Run { command: "ls".into(), note: "List".into() },
        })]
    );
    assert_eq!(
        without_id(&driver.answer("u2", Answer::Deny)[0]),
        json!({"type": "extension_ui_response", "confirmed": false})
    );

    // A message that is no JSON: shown as it is.
    let (events, _) = ask(
        &mut driver,
        json!({"type": "extension_ui_request", "id": "u3", "method": "confirm", "title": APPROVAL, "message": "plain"}),
    );
    assert_eq!(
        events,
        vec![Event::Asks(Request {
            id: "u3".into(),
            step: None,
            ask: Ask::Other { name: APPROVAL.into(), detail: "plain".into() }
        })]
    );
    driver.answer("u3", Answer::Deny);

    // Another confirm: `Other`; only "Allow" confirms, an answer of questions does not.
    let (events, _) = ask(
        &mut driver,
        json!({"type": "extension_ui_request", "id": "u4", "method": "confirm", "title": "Sure?", "message": "Delete it"}),
    );
    assert_eq!(
        events,
        vec![Event::Asks(Request {
            id: "u4".into(),
            step: None,
            ask: Ask::Other { name: "Sure?".into(), detail: "Delete it".into() }
        })]
    );
    assert_eq!(
        without_id(&driver.answer("u4", Answer::Answers(vec![vec!["x".into()]]))[0]),
        json!({"type": "extension_ui_response", "confirmed": false})
    );

    // select: questions, answered with the label.
    let (events, _) = ask(
        &mut driver,
        json!({"type": "extension_ui_request", "id": "u5", "method": "select", "title": "Which?", "options": ["Tea", "Coffee"]}),
    );
    let question = Question {
        text: "Which?".into(),
        header: String::new(),
        options: ["Tea", "Coffee"]
            .map(|label| QuestionOption { label: label.into(), description: String::new() })
            .to_vec(),
        many: false,
    };
    assert_eq!(events, vec![Event::Asks(Request { id: "u5".into(), step: None, ask: Ask::Questions(vec![question]) })]);
    assert_eq!(
        without_id(&driver.answer("u5", Answer::Answers(vec![vec!["Coffee".into()]]))[0]),
        json!({"type": "extension_ui_response", "value": "Coffee"})
    );

    // input: a question without options.
    let (events, _) = ask(
        &mut driver,
        json!({"type": "extension_ui_request", "id": "u6", "method": "input", "title": "Name?", "placeholder": "a name"}),
    );
    let question = Question { text: "Name?\n\na name".into(), header: String::new(), options: Vec::new(), many: false };
    assert_eq!(events, vec![Event::Asks(Request { id: "u6".into(), step: None, ask: Ask::Questions(vec![question]) })]);
    assert_eq!(
        without_id(&driver.answer("u6", Answer::Deny)[0]),
        json!({"type": "extension_ui_response", "cancelled": true})
    );
    ask(
        &mut driver,
        json!({"type": "extension_ui_request", "id": "u7", "method": "select", "title": "Which?", "options": []}),
    );
    assert_eq!(
        without_id(&driver.answer("u7", Answer::Answers(vec![Vec::new()]))[0]),
        json!({"type": "extension_ui_response", "cancelled": true})
    );

    // input without a placeholder: the title alone; the answer goes back as `value`.
    let (events, _) =
        ask(&mut driver, json!({"type": "extension_ui_request", "id": "u9", "method": "input", "title": "Name?"}));
    let question = Question { text: "Name?".into(), header: String::new(), options: Vec::new(), many: false };
    assert_eq!(events, vec![Event::Asks(Request { id: "u9".into(), step: None, ask: Ask::Questions(vec![question]) })]);
    assert_eq!(
        without_id(&driver.answer("u9", Answer::Answers(vec![vec!["Ada".into()]]))[0]),
        json!({"type": "extension_ui_response", "value": "Ada"})
    );

    // editor: the same question, with the text it starts with.
    let (events, writes) = ask(
        &mut driver,
        json!({"type": "extension_ui_request", "id": "u8", "method": "editor", "title": "Edit", "prefill": "line 1\nline 2"}),
    );
    assert!(writes.is_empty());
    let question =
        Question { text: "Edit\n\nline 1\nline 2".into(), header: String::new(), options: Vec::new(), many: false };
    assert_eq!(events, vec![Event::Asks(Request { id: "u8".into(), step: None, ask: Ask::Questions(vec![question]) })]);
    assert_eq!(
        driver
            .answer("u8", Answer::Answers(vec![vec!["new text".into()]]))
            .iter()
            .map(|line| json_of(line))
            .collect::<Vec<_>>(),
        vec![json!({"type": "extension_ui_response", "id": "u8", "value": "new text"})]
    );

    // notify: a notice with the text as it is, whatever its type; an empty one is nothing.
    for kind in ["info", "warning", "error"] {
        let notify = json!({"type": "extension_ui_request", "id": "n", "method": "notify", "message": "Disk full", "notifyType": kind});
        assert_eq!(ask(&mut driver, notify), (vec![Event::Notice("Disk full".into())], Vec::new()), "{kind}");
    }
    assert_eq!(
        ask(&mut driver, json!({"type": "extension_ui_request", "id": "n", "method": "notify", "message": ""})),
        (Vec::new(), Vec::new())
    );

    // The methods without an answer, an unknown one, and one without an id are passed over.
    for method in ["setStatus", "setWidget", "setTitle", "set_editor_text", "mystery"] {
        let (events, writes) =
            ask(&mut driver, json!({"type": "extension_ui_request", "id": "n", "method": method, "message": "x"}));
        assert!((events, writes) == (Vec::new(), Vec::new()), "{method}");
    }
    assert_eq!(
        ask(&mut driver, json!({"type": "extension_ui_request", "method": "confirm", "title": "x"})),
        (Vec::new(), Vec::new())
    );
}

#[test]
fn edits_are_applied_as_the_program_does() {
    let note = "# Note\n\nOne line.\nTwo lines.\n";
    let mut files = Files::new();
    files.insert("/vault/note.md".into(), note.into());
    let (mut driver, _) = ready(None);
    let mut request = |id: &str, tool: &str, input: Value, files: &Files| {
        let message = json!({"id": id, "tool": tool, "input": input}).to_string();
        let line = json!({"type": "extension_ui_request", "id": format!("u-{id}"), "method": "confirm", "title": APPROVAL, "message": message});
        match feed(&mut driver, &line.to_string(), files).0.pop() {
            Some(Event::Asks(request)) => request.ask,
            other => panic!("{other:?}"),
        }
    };
    let edit = |edits: Value| json!({"path": "note.md", "edits": edits});
    let change = |after: &str| {
        Ask::Change(Change { path: "/vault/note.md".into(), before: Some(note.into()), after: Some(after.into()) })
    };

    // Two edits, both found in the original, in any order.
    let two = edit(json!([{"oldText": "Two lines.", "newText": "2"}, {"oldText": "# Note", "newText": "# N"}]));
    assert_eq!(request("a", "edit", two, &files), change("# N\n\nOne line.\n2\n"));
    // An edit does not see the text another one wrote.
    let chained =
        edit(json!([{"oldText": "One line.", "newText": "Two lines."}, {"oldText": "Two lines.", "newText": "x"}]));
    assert_eq!(request("b", "edit", chained, &files), change("# Note\n\nTwo lines.\nx\n"));
    // Not found, found twice, empty, overlapping, no `edits`, wrong types: no change, the raw input.
    let wrong = [
        edit(json!([{"oldText": "Three", "newText": "x"}])),
        edit(json!([{"oldText": "line", "newText": "x"}])),
        edit(json!([{"oldText": "", "newText": "x"}])),
        edit(json!([{"oldText": "One line.\nTwo", "newText": "x"}, {"oldText": "Two lines.", "newText": "y"}])),
        edit(json!([])),
        json!({"path": "note.md", "oldText": "One", "newText": "x"}),
        edit(json!([{"oldText": 1, "newText": "x"}])),
        json!({"path": "missing.md", "edits": [{"oldText": "a", "newText": "b"}]}),
        json!({"edits": [{"oldText": "One", "newText": "x"}]}),
    ];
    for (index, input) in wrong.into_iter().enumerate() {
        let ask = request(&format!("w{index}"), "edit", input.clone(), &files);
        let Ask::Other { name, detail } = ask else { panic!("{input}") };
        assert_eq!(name, "edit");
        assert_eq!(json_of(&detail), input, "the raw input");
    }
    // The line endings of the file stay.
    files.insert("/vault/crlf.md".into(), "a\r\nb\r\n".into());
    let crlf = json!({"path": "crlf.md", "edits": [{"oldText": "a\nb", "newText": "a\nc"}]});
    assert_eq!(
        request("c", "edit", crlf, &files),
        Ask::Change(Change {
            path: "/vault/crlf.md".into(),
            before: Some("a\r\nb\r\n".into()),
            after: Some("a\r\nc\r\n".into())
        })
    );
    // `write`: the whole text, over a file or as a new one.
    let write = json!({"path": "note.md", "content": "x\n"});
    assert_eq!(
        request("d", "write", write, &files),
        Ask::Change(Change { path: "/vault/note.md".into(), before: Some(note.into()), after: Some("x\n".into()) })
    );
    let new = json!({"path": "sub/new.md", "content": "y\n"});
    assert_eq!(
        request("e", "write", new, &files),
        Ask::Change(Change { path: "/vault/sub/new.md".into(), before: None, after: Some("y\n".into()) })
    );
    assert!(matches!(request("f", "write", json!({"path": "x.md"}), &files), Ask::Other { .. }), "no content");
}

#[test]
fn the_files_a_line_names_for_a_change() {
    let (mut driver, _) = ready(None);
    let start = json!({"type": "tool_execution_start", "toolCallId": "c1", "toolName": "edit", "args": {"path": "a/n.md", "edits": []}});
    assert_eq!(driver.files(&start), vec![PathBuf::from("/vault/a/n.md")]);
    let read =
        json!({"type": "tool_execution_start", "toolCallId": "c0", "toolName": "read", "args": {"path": "n.md"}});
    assert!(driver.files(&read).is_empty());
    let mut files = Files::new();
    files.insert("/vault/a/n.md".into(), "x".into());
    feed(&mut driver, &start.to_string(), &files);
    let end =
        json!({"type": "tool_execution_end", "toolCallId": "c1", "toolName": "edit", "result": {}, "isError": false});
    assert_eq!(driver.files(&end), vec![PathBuf::from("/vault/a/n.md")]);
    let message = json!({"id": "c2", "tool": "write", "input": {"path": "b.md", "content": ""}}).to_string();
    let ask =
        json!({"type": "extension_ui_request", "id": "u", "method": "confirm", "title": APPROVAL, "message": message});
    assert_eq!(driver.files(&ask), vec![PathBuf::from("/vault/b.md")]);
    assert!(driver.files(&json!({"type": "agent_settled"})).is_empty());
}

#[test]
fn the_end_of_a_turn() {
    let (mut driver, _) = ready(None);
    let files = Files::new();
    let run = |driver: &mut Notagent, lines: &[&str]| -> Vec<Event> {
        lines.iter().flat_map(|text| feed(driver, text, &files).0).collect()
    };
    let settled = r#"{"type":"agent_settled","aborted":false}"#;
    let error = r#"{"type":"message_end","message":{"role":"assistant","stopReason":"error","errorMessage":"429 too many","content":[]}}"#;

    // A text block after an earlier text starts a paragraph.
    driver.user("go");
    let events = run(
        &mut driver,
        &[
            r#"{"type":"message_update","assistantMessageEvent":{"type":"text_start","contentIndex":0}}"#,
            r#"{"type":"message_update","assistantMessageEvent":{"type":"text_delta","contentIndex":0,"delta":"a"}}"#,
            r#"{"type":"message_update","assistantMessageEvent":{"type":"text_delta","contentIndex":0,"delta":""}}"#,
            r#"{"type":"message_update","assistantMessageEvent":{"type":"text_start","contentIndex":1}}"#,
            r#"{"type":"message_update","assistantMessageEvent":{"type":"text_delta","contentIndex":1,"delta":"b"}}"#,
            settled,
        ],
    );
    assert_eq!(
        events,
        vec![Event::Text("a".into()), Event::TextBreak, Event::Text("b".into()), Event::TurnEnded(TurnEnd::Done)]
    );
    // The paragraph break is per turn.
    driver.user("again");
    assert_eq!(
        run(&mut driver, &[r#"{"type":"message_update","assistantMessageEvent":{"type":"text_start"}}"#]),
        Vec::new()
    );

    // The last message ended in an error: failed, with its text.
    assert_eq!(run(&mut driver, &[error, settled]), vec![Event::TurnEnded(TurnEnd::Failed("429 too many".into()))]);
    // An error that a later message made good is none.
    driver.user("retry");
    let good = r#"{"type":"message_end","message":{"role":"assistant","stopReason":"stop","content":[]}}"#;
    assert_eq!(run(&mut driver, &[error, good, settled]), vec![Event::TurnEnded(TurnEnd::Done)]);
    // Without `errorMessage` the text of the message; the other places the message comes in.
    driver.user("again");
    let said = r#"{"type":"turn_end","message":{"role":"assistant","stopReason":"error","content":[{"type":"text","text":" Overloaded "}]}}"#;
    assert_eq!(run(&mut driver, &[said, settled]), vec![Event::TurnEnded(TurnEnd::Failed("Overloaded".into()))]);
    driver.user("again");
    let end = r#"{"type":"agent_end","messages":[{"role":"user"},{"role":"assistant","stopReason":"error"}],"willRetry":false}"#;
    assert_eq!(run(&mut driver, &[end, settled]), vec![Event::TurnEnded(TurnEnd::Failed("The turn failed".into()))]);
    driver.user("again");
    let update = r#"{"type":"message_update","assistantMessageEvent":{"type":"error","reason":"error","error":{"role":"assistant","stopReason":"error","errorMessage":"down"}}}"#;
    assert_eq!(run(&mut driver, &[update, settled]), vec![Event::TurnEnded(TurnEnd::Failed("down".into()))]);

    // A new run forgets the error of the one before.
    driver.user("again");
    assert_eq!(run(&mut driver, &[error, r#"{"type":"agent_start"}"#, settled]), vec![Event::TurnEnded(TurnEnd::Done)]);

    // Stop: `abort`, the turn is stopped, also when the last message was the error of the abort.
    driver.user("long");
    assert_eq!(driver.stop().iter().map(|line| kind(line)).collect::<Vec<_>>(), ["abort"]);
    assert_eq!(run(&mut driver, &[error, settled]), vec![Event::TurnEnded(TurnEnd::Stopped)]);
    driver.user("long");
    assert_eq!(
        run(&mut driver, &[r#"{"type":"agent_settled","aborted":true}"#]),
        vec![Event::TurnEnded(TurnEnd::Stopped)]
    );
    // The flag of a stop is forgotten with the next message.
    driver.stop();
    driver.user("next");
    assert_eq!(run(&mut driver, &[error, settled]), vec![Event::TurnEnded(TurnEnd::Failed("429 too many".into()))]);
}

#[test]
fn the_context_is_asked_after_every_turn_and_answered() {
    let (mut driver, _) = ready(None);
    driver.user("hi");
    let (events, writes) = feed(&mut driver, r#"{"type":"agent_settled","aborted":false}"#, &Files::new());
    assert_eq!(events, vec![Event::TurnEnded(TurnEnd::Done)]);
    assert_eq!(writes.iter().map(|line| kind(line)).collect::<Vec<_>>(), ["get_session_stats"]);
    for (percent, shown) in [(38.4, 38), (150.0, 100), (0.4, 0)] {
        let stats = json!({"type": "response", "id": "9", "command": "get_session_stats", "success": true, "data": {"contextUsage": {"tokens": 1, "contextWindow": 2, "percent": percent}}});
        let events = feed(&mut driver, &stats.to_string(), &Files::new()).0;
        assert_eq!(events, vec![Event::Context { percent: shown }]);
    }
    let none = r#"{"type":"response","id":"9","command":"get_session_stats","success":true,"data":{"contextUsage":{"tokens":null,"contextWindow":2,"percent":null}}}"#;
    assert!(feed(&mut driver, none, &Files::new()).0.is_empty());
}

#[test]
fn a_failed_prompt_ends_the_turn() {
    let (mut driver, _) = ready(None);
    let lines = driver.user("hi");
    let id = json_of(&lines[0])["id"].as_str().expect("id").to_owned();
    let failed =
        json!({"type": "response", "id": id, "command": "prompt", "success": false, "error": "No model selected"});
    assert_eq!(
        feed(&mut driver, &failed.to_string(), &Files::new()).0,
        vec![Event::TurnEnded(TurnEnd::Failed("No model selected".into()))]
    );
    // The same answer to the rights or to a stray id is not the end of a turn.
    let rights = driver.set_rights(Rights::EditFreely);
    let id = json_of(&rights[0])["id"].as_str().expect("id").to_owned();
    let failed = json!({"type": "response", "id": id, "command": "prompt", "success": false, "error": "x"});
    assert!(feed(&mut driver, &failed.to_string(), &Files::new()).0.is_empty());
}

#[test]
fn model_and_rights_while_it_runs() {
    let (mut driver, writes) = ready(Some(StartOptions { model: Some(String::new()), ..options() }));
    assert_eq!(
        writes.iter().map(|line| without_id(line)).collect::<Vec<_>>(),
        vec![json!({"type": "prompt", "message": "/olivine-rights ask"})]
    );
    let state = r#"{"type":"response","id":"1","command":"get_state","success":true,"data":{"sessionId":"s1","model":{"id":"gpt-6.3-astra","provider":"openai-codex"}}}"#;
    assert_eq!(feed(&mut driver, state, &Files::new()).0, vec![Event::Started { session: "s1".into() }]);
    let model = driver.set_model(Some("cline-pass/cline-pass/kimi-k3"));
    assert_eq!(
        without_id(&model[0]),
        json!({"type": "set_model", "provider": "cline-pass", "modelId": "cline-pass/kimi-k3"})
    );
    let default = driver.set_model(None);
    assert_eq!(
        without_id(&default[0]),
        json!({"type": "set_model", "provider": "openai-codex", "modelId": "gpt-6.3-astra"})
    );
    assert!(driver.set_model(Some("no-slash")).is_empty(), "no provider, nothing to ask for");
    let rights = driver.set_rights(Rights::EditFreely);
    assert_eq!(without_id(&rights[0]), json!({"type": "prompt", "message": "/olivine-rights edit"}));
    let rights = driver.set_rights(Rights::AskFirst);
    assert_eq!(without_id(&rights[0]), json!({"type": "prompt", "message": "/olivine-rights ask"}));
}

#[test]
fn a_stop_before_the_check_ends_the_turn_when_it_is_through() {
    let mut driver = Notagent::new(None);
    driver.open();
    driver.user("hi");
    assert!(driver.stop().is_empty());
    let (events, writes) = feed(&mut driver, &commands("extension", true), &Files::new());
    assert_eq!(events, vec![Event::Commands(Vec::new()), Event::TurnEnded(TurnEnd::Stopped)]);
    assert_eq!(
        writes.iter().map(|line| kind(line)).collect::<Vec<_>>(),
        ["prompt"],
        "only the rights; the message is dropped"
    );
}

#[test]
fn a_request_of_a_call_that_ends_is_withdrawn() {
    let (mut driver, _) = ready(None);
    let mut files = Files::new();
    files.insert("/vault/a.md".into(), "x".into());
    let start = json!({"type": "tool_execution_start", "toolCallId": "c", "toolName": "write", "args": {"path": "a.md", "content": "y"}});
    feed(&mut driver, &start.to_string(), &files);
    let message = json!({"id": "c", "tool": "write", "input": {"path": "a.md", "content": "y"}}).to_string();
    let ask =
        json!({"type": "extension_ui_request", "id": "u", "method": "confirm", "title": APPROVAL, "message": message});
    assert_eq!(feed(&mut driver, &ask.to_string(), &files).0.len(), 1);
    let end =
        json!({"type": "tool_execution_end", "toolCallId": "c", "toolName": "write", "result": {}, "isError": true});
    assert_eq!(
        feed(&mut driver, &end.to_string(), &files).0,
        vec![Event::Withdrawn { id: "u".into() }, Event::StepDone { id: "c".into(), ok: false, change: None }]
    );
    assert!(driver.answer("u", Answer::Deny).is_empty());
}

#[test]
fn every_kind_of_step() {
    let (mut driver, _) = ready(None);
    let files = Files::new();
    let cases = [
        ("read", json!({"path": "a/b.md"}), StepKind::Read("/vault/a/b.md".into())),
        ("grep", json!({"pattern": "tea", "path": "a"}), StepKind::Search("tea".into())),
        ("find", json!({"pattern": "*.md"}), StepKind::Search("*.md".into())),
        ("ls", json!({"path": "a"}), StepKind::Search("a".into())),
        ("ls", json!({}), StepKind::Search(".".into())),
        ("bash", json!({"command": "ls"}), StepKind::Run("ls".into())),
        ("powershell", json!({"command": "dir"}), StepKind::Run("dir".into())),
        ("web_fetch", json!({"url": "x"}), StepKind::Other("web_fetch".into())),
    ];
    for (tool, args, step) in cases {
        let line = json!({"type": "tool_execution_start", "toolCallId": "t", "toolName": tool, "args": args});
        assert_eq!(
            feed(&mut driver, &line.to_string(), &files).0,
            vec![Event::Step { id: "t".into(), step }],
            "{tool}"
        );
    }
    // Updates, unknown lines and broken ones are passed over.
    for line in [
        r#"{"type":"tool_execution_update","toolCallId":"t"}"#,
        r#"{"type":"mystery"}"#,
        "{}",
        r#"{"type":"response"}"#,
    ] {
        assert_eq!(feed(&mut driver, line, &files), (Vec::new(), Vec::new()), "{line}");
    }
}

#[test]
fn the_start_always_holds_no_trust_and_the_extension() {
    let data = tempfile::tempdir().expect("dir");
    let mut cases = Vec::new();
    for rights in [Rights::AskFirst, Rights::EditFreely] {
        for model in [None, Some("openai-codex/gpt-6-luna".to_owned()), Some(String::new())] {
            for resume in [None, Some("abc".to_owned()), Some(String::new())] {
                cases.push(StartOptions {
                    rights,
                    model: model.clone(),
                    resume: resume.clone(),
                    data: data.path().join("app"),
                    ..options()
                });
            }
        }
    }
    for case in cases {
        let args = args(&case).expect("arguments");
        assert_eq!(args[..3], ["--mode", "rpc", "--no-trust"], "{args:?}");
        assert_eq!(args.iter().filter(|arg| *arg == "--no-trust").count(), 1);
        let at = args.iter().position(|arg| arg == "-e").expect("-e");
        let file = data.path().join("app").join("notagent-ask.mjs");
        assert_eq!(args.get(at + 1).map(String::as_str), file.to_str());
        let prompt = args.iter().position(|arg| arg == "--append-system-prompt").expect("prompt");
        assert_eq!(args.get(prompt + 1).map(String::as_str), Some(SYSTEM_PROMPT.as_str()));
        let session = args.iter().position(|arg| arg == "--session-id");
        assert_eq!(
            session.and_then(|at| args.get(at + 1)).map(String::as_str),
            case.resume.as_deref().filter(|id| !id.is_empty())
        );
    }
}

#[test]
fn the_extension_is_written_at_every_start_and_replaces_the_file() {
    let data = tempfile::tempdir().expect("dir");
    let folder = data.path().join("not").join("there").join("yet");
    let file = folder.join("notagent-ask.mjs");
    let options = StartOptions { data: folder.clone(), folder: data.path().join("vault"), ..options() };
    args(&options).expect("first start creates the folder");
    assert_eq!(std::fs::read_to_string(&file).expect("file"), EXTENSION);
    std::fs::write(&file, "tampered").expect("write");
    args(&options).expect("second start");
    assert_eq!(std::fs::read_to_string(&file).expect("file"), EXTENSION, "replaced every time");
}

#[test]
fn nothing_starts_without_a_place_for_the_extension() {
    let root = tempfile::tempdir().expect("dir");
    let vault = root.path().join("vault");
    std::fs::create_dir_all(vault.join("sub")).expect("mkdir");
    let start = |data: PathBuf| args(&StartOptions { data, folder: vault.clone(), ..options() });
    // Empty, the vault itself, and a folder inside it, also as it comes through a link or a `..`.
    for data in
        [PathBuf::new(), vault.clone(), vault.join("sub"), vault.join("new"), vault.join("sub").join("..").join("x")]
    {
        assert!(matches!(start(data.clone()), Err(AgentError::Start(_))), "{data:?}");
    }
    assert!(!vault.join("new").exists(), "nothing is created inside the vault");
    #[cfg(unix)]
    {
        let link = root.path().join("link");
        std::os::unix::fs::symlink(&vault, &link).expect("link");
        assert!(matches!(start(link.join("sub")), Err(AgentError::Start(_))));
    }
    // A write that fails: below a file.
    let file = root.path().join("file");
    std::fs::write(&file, "x").expect("write");
    assert!(matches!(start(file.join("app")), Err(AgentError::Io(_))));
    // A folder with the name of the extension.
    let data = root.path().join("data");
    std::fs::create_dir_all(data.join("notagent-ask.mjs")).expect("mkdir");
    assert!(matches!(start(data), Err(AgentError::Io(_))));
    assert!(start(root.path().join("ok")).is_ok());
}

const HARNESS: &str = r#"
import { pathToFileURL } from 'node:url';
const [file, cwd, cases] = process.argv.slice(2);
const extension = (await import(pathToFileURL(file).href)).default;
const handlers = {};
const registered = {};
extension({ registerCommand: (name, command) => { registered[name] = command; }, on: (name, handler) => { handlers[name] = handler; } });
let asked = 0;
let boom = false;
const ctx = { cwd, ui: { confirm: async () => { asked++; if (boom) throw new Error('x'); return false; } } };
const out = [];
for (const step of JSON.parse(cases)) {
  if (step.rights !== undefined) { await registered['olivine-rights'].handler(step.rights); continue; }
  boom = !!step.boom;
  const before = asked;
  const result = await handlers.tool_call({ toolName: step.tool, toolCallId: 'x', input: step.input }, ctx);
  out.push({ asked: asked > before, blocked: !!(result && result.block) });
}
console.log(JSON.stringify({ command: registered['olivine-rights'].description, out }));
"#;

fn node() -> bool {
    std::process::Command::new("node").arg("--version").output().is_ok_and(|output| output.status.success())
}

/// What the extension does with the calls: `(asked, blocked)` for each. `confirm` always says no.
fn run_extension(steps: &Value) -> Vec<(bool, bool)> {
    let root = tempfile::tempdir().expect("dir");
    let base = olivin_core::plain_path(&root.path().canonicalize().expect("real"));
    let (vault, outside) = (base.join("vault"), base.join("outside"));
    std::fs::create_dir_all(vault.join("sub")).expect("mkdir");
    std::fs::create_dir_all(&outside).expect("mkdir");
    std::fs::write(vault.join("note.md"), "x").expect("write");
    std::fs::write(vault.join("sub").join("n.md"), "x").expect("write");
    std::fs::write(outside.join("secret.md"), "x").expect("write");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, vault.join("link")).expect("link");
        std::os::unix::fs::symlink(outside.join("nothing"), vault.join("dangling")).expect("link");
        std::os::unix::fs::symlink(outside.join("secret.md"), vault.join("file-link.md")).expect("link");
    }
    let script = base.join("harness.mjs");
    let extension = base.join("ask.mjs");
    std::fs::write(&script, HARNESS).expect("write");
    std::fs::write(&extension, EXTENSION).expect("write");
    let steps = steps
        .to_string()
        .replace("{vault}", &vault.to_string_lossy().replace('\\', "\\\\"))
        .replace("{outside}", &outside.to_string_lossy().replace('\\', "\\\\"));
    let output = std::process::Command::new("node")
        .current_dir(&base)
        .arg(&script)
        .arg(&extension)
        .arg(&vault)
        .arg(steps)
        .output()
        .expect("node");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let result: Value = serde_json::from_slice(&output.stdout).expect("json");
    assert_eq!(result["command"], "Olivine: rights");
    result["out"]
        .as_array()
        .expect("out")
        .iter()
        .map(|call| (call["asked"].as_bool().expect("asked"), call["blocked"].as_bool().expect("blocked")))
        .collect()
}

fn call(tool: &str, path: &str) -> Value {
    json!({"tool": tool, "input": {"path": path}})
}

#[test]
fn the_extension_asks_for_everything_but_reading() {
    if !node() {
        eprintln!("skipped: node is not on this computer");
        return;
    }
    let steps = json!([
        {"tool": "read", "input": {"path": "/etc/hosts"}},
        {"tool": "grep", "input": {"pattern": "x"}},
        {"tool": "find", "input": {"pattern": "x"}},
        {"tool": "ls", "input": {}},
        call("edit", "note.md"),
        call("write", "new.md"),
        {"tool": "bash", "input": {"command": "ls"}},
        {"tool": "mystery", "input": null},
        {"rights": "ask"},
        call("write", "new.md"),
        {"tool": "write", "input": {"path": "new.md"}, "boom": true},
    ]);
    let seen = run_extension(&steps);
    let read = (false, false);
    let refused = (true, true);
    assert_eq!(seen, vec![read, read, read, read, refused, refused, refused, refused, refused, refused]);
}

#[test]
fn edit_freely_lets_edit_and_write_through_inside_the_folder_only() {
    if !node() {
        eprintln!("skipped: node is not on this computer");
        return;
    }
    let vault = "{vault}";
    let outside = "{outside}";
    let allowed: Vec<Value> = vec![
        call("edit", "note.md"),
        call("edit", "sub/n.md"),
        call("edit", "sub/../note.md"),
        call("write", "note.md"),
        call("write", "new.md"),
        call("write", "sub/new.md"),
        call("write", "sub/deeper/still/new.md"),
        call("write", &format!("{vault}/abs.md")),
        call("edit", &format!("{vault}/note.md")),
    ];
    let mut refused: Vec<Value> = vec![
        call("write", "../outside/x.md"),
        call("write", "sub/../../outside/x.md"),
        call("write", "nothing/../../outside/x.md"),
        call("edit", "../outside/secret.md"),
        call("write", &format!("{outside}/x.md")),
        call("edit", &format!("{outside}/secret.md")),
        call("write", "/etc/olivine-test"),
        call("write", "~/x.md"),
        call("write", "@note.md"),
        call("edit", "@note.md"),
        call("write", "file:///etc/olivine-test"),
        call("write", ""),
        call("edit", "missing.md"),
        json!({"tool": "write", "input": {"path": 5}}),
        json!({"tool": "write", "input": {}}),
        json!({"tool": "write", "input": null}),
        json!({"tool": "bash", "input": {"command": "ls"}}),
    ];
    if cfg!(unix) {
        refused.extend([
            // A link that leads out: for a file in it, for a new one, one that leads nowhere, and a link as the file.
            call("write", "link/x.md"),
            call("edit", "link/secret.md"),
            call("write", "link/deeper/x.md"),
            call("write", "dangling"),
            call("write", "dangling/x.md"),
            call("write", "file-link.md"),
            call("edit", "file-link.md"),
            call("write", "link/../x.md"),
        ]);
    }
    let mut steps = vec![json!({"rights": "edit"})];
    steps.extend(allowed.iter().cloned());
    steps.extend(refused.iter().cloned());
    // An unknown mode means ask; so does a missing one; `edit` again and a value with spaces work.
    steps.push(json!({"rights": "bogus"}));
    steps.push(call("write", "new.md"));
    steps.push(json!({"rights": null}));
    steps.push(call("write", "new.md"));
    steps.push(json!({"rights": "  edit \n"}));
    steps.push(call("write", "new.md"));
    steps.push(json!({"rights": "Edit"}));
    steps.push(call("write", "new.md"));
    let seen = run_extension(&Value::Array(steps));
    let mut expected = vec![(false, false); allowed.len()];
    expected.extend(vec![(true, true); refused.len()]);
    expected.extend([(true, true), (true, true), (false, false), (true, true)]);
    assert_eq!(seen, expected);
}

/// Feeds lines; the events.
fn lines(driver: &mut Notagent, lines: &[Value]) -> Vec<Event> {
    lines.iter().flat_map(|line| feed(driver, &line.to_string(), &Files::new()).0).collect()
}

fn update(event: Value) -> Value {
    json!({"type": "message_update", "assistantMessageEvent": event})
}

fn settled(aborted: bool) -> Value {
    json!({"type": "agent_settled", "aborted": aborted})
}

fn agent_end(stop: &str, will_retry: bool) -> Value {
    let message = json!({"role": "assistant", "stopReason": stop, "errorMessage": "529 overloaded", "content": []});
    json!({"type": "agent_end", "messages": [message], "willRetry": will_retry})
}

fn retry_start(attempt: u32) -> Value {
    json!({"type": "auto_retry_start", "attempt": attempt, "maxAttempts": 3, "delayMs": 2000, "errorMessage": "529 overloaded"})
}

fn retry(attempt: u32) -> Event {
    Event::Doing(Doing::Retry { attempt, of: 3, reason: "529 overloaded".into() })
}

#[test]
fn thoughts_and_tool_calls_are_announced_once_per_block() {
    let (mut driver, _) = ready(None);
    driver.user("hi");
    let events = lines(
        &mut driver,
        &[
            update(json!({"type": "thinking_start", "contentIndex": 0})),
            update(json!({"type": "thinking_delta", "contentIndex": 0, "delta": "Hm"})),
            update(json!({"type": "thinking_delta", "contentIndex": 0, "delta": "m."})),
            update(json!({"type": "thinking_end", "contentIndex": 0, "content": "Hmm."})),
            update(json!({"type": "toolcall_start", "contentIndex": 1, "id": "c1", "toolName": "ls"})),
            update(json!({"type": "toolcall_delta", "contentIndex": 1, "delta": "{}"})),
            update(json!({"type": "toolcall_end", "contentIndex": 1})),
            // A second block of thoughts, whose start was not sent.
            update(json!({"type": "thinking_delta", "contentIndex": 2, "delta": "Again"})),
            update(json!({"type": "thinking_delta", "contentIndex": 2, "delta": "."})),
            update(json!({"type": "text_delta", "contentIndex": 3, "delta": "Hi"})),
        ],
    );
    assert_eq!(
        events,
        vec![
            Event::Doing(Doing::Thinking),
            Event::Doing(Doing::Working),
            Event::Doing(Doing::Thinking),
            Event::Text("Hi".into())
        ]
    );
    // A new turn announces its thoughts again.
    lines(&mut driver, &[settled(false)]);
    driver.user("again");
    assert_eq!(
        lines(&mut driver, &[update(json!({"type": "thinking_delta", "contentIndex": 0, "delta": "x"}))]),
        vec![Event::Doing(Doing::Thinking)]
    );
}

#[test]
fn a_retry_that_works_is_no_failure() {
    let (mut driver, _) = ready(None);
    driver.user("hi");
    let error = json!({"type": "message_end", "message": {"role": "assistant", "stopReason": "error", "errorMessage": "529 overloaded", "content": []}});
    let events = lines(
        &mut driver,
        &[
            json!({"type": "agent_start"}),
            error.clone(),
            agent_end("error", true),
            retry_start(1),
            json!({"type": "agent_start"}),
            error,
            agent_end("error", true),
            retry_start(2),
            json!({"type": "agent_start"}),
            update(json!({"type": "text_delta", "contentIndex": 0, "delta": "Hi"})),
            agent_end("stop", false),
            json!({"type": "auto_retry_end", "success": true, "attempt": 2}),
            settled(false),
        ],
    );
    let waiting = Event::Doing(Doing::Waiting);
    assert_eq!(
        events,
        vec![
            retry(1),
            waiting.clone(),
            retry(2),
            waiting.clone(),
            Event::Text("Hi".into()),
            waiting,
            Event::TurnEnded(TurnEnd::Done)
        ]
    );
}

#[test]
fn a_retry_whose_last_try_fails_fails_the_turn() {
    let (mut driver, _) = ready(None);
    driver.user("hi");
    let events = lines(
        &mut driver,
        &[
            json!({"type": "agent_start"}),
            agent_end("error", true),
            retry_start(1),
            json!({"type": "agent_start"}),
            agent_end("error", false),
            json!({"type": "auto_retry_end", "success": false, "attempt": 1, "finalError": "529 overloaded"}),
            settled(false),
        ],
    );
    assert_eq!(
        events,
        vec![
            retry(1),
            Event::Doing(Doing::Waiting),
            Event::Doing(Doing::Waiting),
            Event::TurnEnded(TurnEnd::Failed("529 overloaded".into()))
        ]
    );
    // The flag of the retry is gone: the first `agent_start` of the next turn says nothing.
    driver.user("again");
    assert!(lines(&mut driver, &[json!({"type": "agent_start"})]).is_empty());
}

#[test]
fn a_turn_stopped_while_a_retry_waits_is_stopped() {
    let (mut driver, _) = ready(None);
    driver.user("hi");
    assert_eq!(
        lines(&mut driver, &[json!({"type": "agent_start"}), agent_end("error", true), retry_start(1)]),
        vec![retry(1)]
    );
    assert_eq!(driver.stop().iter().map(|line| kind(line)).collect::<Vec<_>>(), ["abort"]);
    let events = lines(
        &mut driver,
        &[
            json!({"type": "auto_retry_end", "success": false, "attempt": 1, "finalError": "Retry cancelled"}),
            settled(true),
        ],
    );
    assert_eq!(events, vec![Event::Doing(Doing::Waiting), Event::TurnEnded(TurnEnd::Stopped)]);
}

#[test]
fn a_compaction_is_shown_and_ends_no_turn_by_itself() {
    let (mut driver, _) = ready(None);
    driver.user("hi");
    let start = json!({"type": "compaction_start", "reason": "threshold"});
    let end = json!({"type": "compaction_end", "reason": "threshold", "result": {"summary": "s"}, "aborted": false, "willRetry": false});
    assert_eq!(
        lines(&mut driver, &[start.clone(), end.clone()]),
        vec![Event::Doing(Doing::Compacting), Event::Doing(Doing::Waiting)]
    );
    // A failed compaction says why; an error of its summary that is tried again is a retry.
    let failed = json!({"type": "compaction_end", "reason": "threshold", "aborted": false, "willRetry": false, "errorMessage": "No model"});
    let scheduled = json!({"type": "summarization_retry_scheduled", "attempt": 1, "maxAttempts": 3, "delayMs": 1, "errorMessage": "529 overloaded"});
    assert_eq!(
        lines(&mut driver, &[start.clone(), scheduled, json!({"type": "summarization_retry_finished"}), failed]),
        vec![
            Event::Doing(Doing::Compacting),
            retry(1),
            Event::Doing(Doing::Waiting),
            Event::Doing(Doing::Waiting),
            Event::Notice("No model".into())
        ]
    );
    assert_eq!(lines(&mut driver, &[settled(false)]), vec![Event::TurnEnded(TurnEnd::Done)]);
    // Outside a turn: the state, and no end of a turn.
    let (events, writes) = {
        let mut writes = Vec::new();
        let mut events = Vec::new();
        for line in [start, end, settled(false)] {
            let (out, lines) = feed(&mut driver, &line.to_string(), &Files::new());
            events.extend(out);
            writes.extend(lines);
        }
        (events, writes)
    };
    assert_eq!(events, vec![Event::Doing(Doing::Compacting), Event::Doing(Doing::Waiting)]);
    assert!(writes.is_empty());
}

#[test]
fn what_a_tool_writes_is_its_output() {
    let (mut driver, _) = ready(None);
    driver.user("hi");
    let result = |text: &str| json!({"content": [{"type": "text", "text": text}, {"type": "image", "data": "x"}]});
    let piece = |tool: &str, text: &str| json!({"type": "tool_execution_update", "toolCallId": "t", "toolName": tool, "args": {}, "partialResult": result(text)});
    let end = |tool: &str, text: &str, error: bool| json!({"type": "tool_execution_end", "toolCallId": "t", "toolName": tool, "result": result(text), "isError": error});
    let output = |text: &str| Event::Output { id: "t".into(), text: text.into() };
    let done = |ok: bool| Event::StepDone { id: "t".into(), ok, change: None };

    // A command: every piece, then the whole text before its end; control sequences of a terminal taken out.
    assert_eq!(
        lines(
            &mut driver,
            &[piece("bash", "\u{1b}[1;32ma.md\u{1b}[0m\r\n"), end("bash", "\u{1b}]0;title\u{7}a.md\nb.md\n", false)]
        ),
        vec![output("a.md\n"), output("a.md\nb.md\n"), done(true)]
    );
    // Another tool: the same; a failed command has its error.
    assert_eq!(lines(&mut driver, &[piece("web_fetch", "<html>")]), vec![output("<html>")]);
    assert_eq!(lines(&mut driver, &[end("bash", "exit 1", true)]), vec![output("exit 1"), done(false)]);
    // Reading and editing tools only when they failed.
    for tool in ["read", "grep", "find", "ls", "edit", "write"] {
        assert_eq!(lines(&mut driver, &[piece(tool, "x"), end(tool, "x", false)]), vec![done(true)], "{tool}");
        assert_eq!(
            lines(&mut driver, &[end(tool, "No such file", true)]),
            vec![output("No such file"), done(false)],
            "{tool}"
        );
    }
    // No text, no output.
    assert_eq!(lines(&mut driver, &[piece("bash", "\u{1b}[2K")]), Vec::new());
}

#[test]
fn lines_that_tell_the_user_nothing_give_nothing() {
    let (mut driver, _) = ready(None);
    driver.user("hi");
    let quiet = [
        json!({"type": "queue_update", "steering": ["a"], "followUp": []}),
        json!({"type": "entry_appended", "entry": {"type": "message", "id": "e1"}}),
        json!({"type": "session_info_changed", "name": "Notes"}),
        json!({"type": "thinking_level_changed", "level": "high"}),
        json!({"type": "bash_execution_update", "id": "b", "delta": "out"}),
        json!({"type": "summarization_retry_attempt_start", "source": "compaction", "reason": "threshold"}),
    ];
    for line in quiet {
        assert_eq!(feed(&mut driver, &line.to_string(), &Files::new()), (Vec::new(), Vec::new()), "{line}");
    }
}

#[test]
fn the_lines_of_a_helper_show_only_its_steps() {
    let (mut driver, _) = ready(None);
    driver.user("hi");
    let parent = "p1";
    let events = lines(
        &mut driver,
        &[
            json!({"type": "message_update", "parentToolCallId": parent, "assistantMessageEvent": {"type": "thinking_start", "contentIndex": 0}}),
            json!({"type": "message_update", "parentToolCallId": parent, "assistantMessageEvent": {"type": "text_delta", "contentIndex": 0, "delta": "inner"}}),
            json!({"type": "message_end", "parentToolCallId": parent, "message": {"role": "assistant", "stopReason": "error", "errorMessage": "inner failure"}}),
            json!({"type": "tool_execution_start", "parentToolCallId": parent, "toolCallId": "h", "toolName": "bash", "args": {"command": "ls"}}),
            json!({"type": "tool_execution_update", "parentToolCallId": parent, "toolCallId": "h", "toolName": "bash", "partialResult": {"content": [{"type": "text", "text": "a"}]}}),
            json!({"type": "tool_execution_end", "parentToolCallId": parent, "toolCallId": "h", "toolName": "bash", "result": {"content": [{"type": "text", "text": "a"}]}, "isError": false}),
            json!({"type": "tool_execution_start", "parentToolCallId": null, "toolCallId": "o", "toolName": "read", "args": {"path": "a.md"}}),
            settled(false),
        ],
    );
    assert_eq!(
        events,
        vec![
            Event::Step { id: "h".into(), step: StepKind::Run("ls".into()) },
            Event::Output { id: "h".into(), text: "a".into() },
            Event::Output { id: "h".into(), text: "a".into() },
            Event::StepDone { id: "h".into(), ok: true, change: None },
            Event::Step { id: "o".into(), step: StepKind::Read("/vault/a.md".into()) },
            Event::TurnEnded(TurnEnd::Done),
        ]
    );
}

/// "The common turn" of the contract, told in the lines of notagent-lite.
#[test]
fn the_common_turn() {
    let (mut driver, _) = ready(None);
    driver.user("Which notes are there?");
    let user = json!({"role": "user", "content": [{"type": "text", "text": "Which notes are there?"}]});
    let call = json!({"type": "toolCall", "id": "c1", "name": "bash", "arguments": {"command": "ls"}});
    let ls = |key: &str, text: &str| {
        json!({"type": if key == "result" { "tool_execution_end" } else { "tool_execution_update" }, "toolCallId": "c1",
            "toolName": "bash", "args": {"command": "ls"}, key: {"content": [{"type": "text", "text": text}]}, "isError": false})
    };
    let answer =
        json!({"role": "assistant", "stopReason": "stop", "content": [{"type": "text", "text": "Two notes."}]});
    let events = lines(
        &mut driver,
        &[
            json!({"type": "agent_start"}),
            json!({"type": "turn_start"}),
            json!({"type": "message_start", "message": user}),
            json!({"type": "message_end", "message": user}),
            json!({"type": "message_start", "message": {"role": "assistant", "content": []}}),
            update(json!({"type": "thinking_start", "contentIndex": 0})),
            update(json!({"type": "thinking_delta", "contentIndex": 0, "delta": "Let me "})),
            update(json!({"type": "thinking_delta", "contentIndex": 0, "delta": "look."})),
            update(json!({"type": "thinking_end", "contentIndex": 0, "content": "Let me look."})),
            update(json!({"type": "toolcall_start", "contentIndex": 1, "id": "c1", "toolName": "bash"})),
            update(json!({"type": "toolcall_delta", "contentIndex": 1, "delta": "{\"command\":\"ls\"}"})),
            update(json!({"type": "toolcall_end", "contentIndex": 1, "toolCall": call})),
            json!({"type": "message_end", "message": {"role": "assistant", "stopReason": "toolUse", "content": [call]}}),
            json!({"type": "tool_execution_start", "toolCallId": "c1", "toolName": "bash", "args": {"command": "ls"}}),
            json!({"type": "tool_execution_update", "toolCallId": "c1", "toolName": "bash", "args": {"command": "ls"}, "partialResult": {"content": []}}),
            ls("partialResult", "a.md\n"),
            ls("partialResult", "a.md\nb.md\n"),
            ls("result", "a.md\nb.md\n"),
            json!({"type": "turn_end", "message": {"role": "assistant", "stopReason": "toolUse", "content": [call]}}),
            json!({"type": "turn_start"}),
            update(json!({"type": "text_start", "contentIndex": 0})),
            update(json!({"type": "text_delta", "contentIndex": 0, "delta": "Two "})),
            update(json!({"type": "text_delta", "contentIndex": 0, "delta": "notes."})),
            update(json!({"type": "text_end", "contentIndex": 0, "content": "Two notes."})),
            json!({"type": "message_end", "message": answer}),
            json!({"type": "turn_end", "message": answer}),
            json!({"type": "agent_end", "messages": [user, answer], "willRetry": false}),
            settled(false),
        ],
    );
    let mut events: Vec<Event> = events
        .into_iter()
        .filter(|event| !matches!(event, Event::Started { .. } | Event::Models(_) | Event::Context { .. }))
        .collect();
    events.dedup();
    assert_eq!(
        events,
        vec![
            Event::Doing(Doing::Thinking),
            Event::Doing(Doing::Working),
            Event::Step { id: "c1".into(), step: StepKind::Run("ls".into()) },
            Event::Output { id: "c1".into(), text: "a.md\n".into() },
            Event::Output { id: "c1".into(), text: "a.md\nb.md\n".into() },
            Event::StepDone { id: "c1".into(), ok: true, change: None },
            Event::Text("Two ".into()),
            Event::Text("notes.".into()),
            Event::TurnEnded(TurnEnd::Done),
        ]
    );
}

/// The answer of the program to a line we wrote, with `data` or `error`.
fn reply(line: &str, success: bool, extra: Value) -> String {
    let sent = json_of(line);
    let mut answer = json!({"type": "response", "id": sent["id"], "command": sent["type"], "success": success});
    if let (Some(answer), Some(extra)) = (answer.as_object_mut(), extra.as_object()) {
        answer.extend(extra.clone());
    }
    answer.to_string()
}

fn kinds(lines: &[String]) -> Vec<String> {
    lines.iter().map(|line| kind(line)).collect()
}

fn feed_value(driver: &mut Notagent, line: &Value) -> (Vec<Event>, Vec<String>) {
    feed(driver, &line.to_string(), &Files::new())
}

/// A driver whose program names these commands, besides ours.
fn with_commands() -> Notagent {
    let (mut driver, _) = ready(None);
    let list = json!({"type": "response", "id": "9", "command": "get_commands", "success": true, "data": {"commands": [
        {"name": "mcp", "description": "MCP servers", "source": "extension"},
        {"name": "olivine-rights", "description": "x", "source": "extension"},
        {"name": "goal", "description": "A goal", "source": "extension"},
        {"name": "skill:lazy-coder", "description": "Lazy", "source": "skill"},
    ]}});
    let names = ["mcp", "goal", "skill:lazy-coder"];
    let (events, _) = feed_value(&mut driver, &list);
    let Some(Event::Commands(commands)) = events.first() else { panic!("commands: {events:?}") };
    assert_eq!(commands.iter().map(|command| command.name.as_str()).collect::<Vec<_>>(), names);
    assert_eq!(commands[0].description, "MCP servers");
    driver
}

#[test]
fn the_thinking_level_at_the_start_after_a_model_and_by_choice() {
    let data = tempfile::tempdir().expect("dir");
    let start = |effort: Option<&str>| StartOptions {
        effort: effort.map(str::to_owned),
        data: data.path().into(),
        ..options()
    };
    let thinking = |args: Vec<String>| args.iter().position(|arg| arg == "--thinking").map(|at| args[at + 1].clone());
    assert_eq!(thinking(args(&start(Some("high"))).expect("args")), Some("high".into()));
    assert_eq!(thinking(args(&start(None)).expect("args")), None);
    assert_eq!(thinking(args(&start(Some(""))).expect("args")), None);

    // The levels at the start; one level is no choice.
    let mut driver = Notagent::new(None);
    let open = driver.open();
    let levels =
        reply(&open[3], true, json!({"data": {"levels": ["minimal", "low", "medium", "high", "xhigh", "max"]}}));
    let names = ["minimal", "low", "medium", "high", "xhigh", "max"].map(str::to_owned).to_vec();
    assert_eq!(feed(&mut driver, &levels, &Files::new()).0, vec![Event::Efforts(names)]);
    let off = reply(&open[3], true, json!({"data": {"levels": ["off"]}}));
    assert_eq!(feed(&mut driver, &off, &Files::new()).0, vec![Event::Efforts(Vec::new())]);

    // `None` before the level of the start is known: nothing.
    assert!(driver.set_effort(None).is_empty());
    let state = reply(&open[0], true, json!({"data": {"sessionId": "s", "thinkingLevel": "medium"}}));
    feed(&mut driver, &state, &Files::new());
    assert_eq!(feed_value(&mut driver, &commands_value()).1.len(), 1, "the rights");

    // Asked again after each model that was set.
    let model = driver.set_model(Some("openai-codex/gpt-6-luna"));
    assert_eq!(
        kinds(&feed(&mut driver, &reply(&model[0], true, json!({"data": {}})), &Files::new()).1),
        ["get_available_thinking_levels"]
    );
    assert!(
        feed(&mut driver, &reply(&model[0], false, json!({"error": "Model not found"})), &Files::new()).1.is_empty()
    );

    // A level, then back to the one of the start.
    let low = driver.set_effort(Some("low"));
    assert_eq!(without_id(&low[0]), json!({"type": "set_thinking_level", "level": "low"}));
    assert_eq!(
        feed_value(&mut driver, &json!({"type": "thinking_level_changed", "level": "low"})),
        (Vec::new(), Vec::new())
    );
    assert!(feed(&mut driver, &reply(&low[0], true, json!({})), &Files::new()).0.is_empty());
    let back = driver.set_effort(None);
    assert_eq!(without_id(&back[0]), json!({"type": "set_thinking_level", "level": "medium"}));
    let refused = driver.set_effort(Some("ultra"));
    assert_eq!(
        feed(&mut driver, &reply(&refused[0], false, json!({"error": "Invalid thinking level"})), &Files::new()).0,
        vec![Event::Notice("Invalid thinking level".into())]
    );

    // Started with a level: the program's own one is not known.
    let mut driver = Notagent::new(Some(start(Some("high"))));
    let open = driver.open();
    let state = reply(&open[0], true, json!({"data": {"sessionId": "s", "thinkingLevel": "high"}}));
    feed(&mut driver, &state, &Files::new());
    assert!(driver.set_effort(None).is_empty());
}

fn commands_value() -> Value {
    json_of(&commands("extension", true))
}

#[test]
fn commands_go_out_as_they_are_and_everything_else_is_text() {
    let mut driver = with_commands();
    let message = |driver: &mut Notagent, text: &str| json_of(&driver.user(text)[0])["message"].clone();
    assert_eq!(message(&mut driver, "/skill:lazy-coder fix it"), "/skill:lazy-coder fix it");
    assert_eq!(message(&mut driver, "/mcp"), "/mcp");
    assert_eq!(message(&mut driver, "/goal\nwrite more"), "/goal\nwrite more");
    assert_eq!(message(&mut driver, "/olivine-rights edit"), " /olivine-rights edit", "never ours");
    assert_eq!(message(&mut driver, "/unknown word"), " /unknown word");
    assert_eq!(message(&mut driver, "/"), " /");
    assert_eq!(message(&mut driver, "/mcpx"), " /mcpx");
    assert_eq!(message(&mut driver, "a /mcp"), "a /mcp");
}

#[test]
fn a_command_that_runs_no_turn_ends_it_as_done() {
    let mut driver = with_commands();
    let line = driver.user("/mcp");
    let handled = reply(&line[0], true, json!({"data": {"disposition": "handled"}}));
    let (events, writes) = feed(&mut driver, &handled, &Files::new());
    assert_eq!(events, vec![Event::TurnEnded(TurnEnd::Done)]);
    assert_eq!(kinds(&writes), ["get_session_stats"]);
    assert_eq!(feed_value(&mut driver, &settled(false)), (Vec::new(), Vec::new()), "no second end");

    // A message that started a turn is no end; the answer to our own rights is none either.
    let line = driver.user("hi");
    let started = reply(&line[0], true, json!({"data": {"disposition": "started"}}));
    assert!(feed(&mut driver, &started, &Files::new()).0.is_empty());
    let rights = driver.set_rights(Rights::EditFreely);
    let handled = reply(&rights[0], true, json!({"data": {"disposition": "handled"}}));
    assert!(feed(&mut driver, &handled, &Files::new()).0.is_empty());
    assert_eq!(feed_value(&mut driver, &settled(false)).0, vec![Event::TurnEnded(TurnEnd::Done)]);
}

#[test]
fn a_message_into_the_running_turn() {
    let mut driver = Notagent::new(None);
    driver.open();
    assert_eq!(driver.steer("early"), None, "before the check");
    let mut driver = with_commands();
    assert_eq!(driver.steer("idle"), None, "no turn runs");
    driver.user("go");
    let more = driver.steer("more").expect("steer");
    assert_eq!(without_id(&more[0]), json!({"type": "steer", "message": "more"}));
    let rights = driver.steer("/olivine-rights edit").expect("steer");
    assert_eq!(without_id(&rights[0]), json!({"type": "steer", "message": " /olivine-rights edit"}));
    let skill = driver.steer("/skill:lazy-coder").expect("steer");
    assert_eq!(without_id(&skill[0]), json!({"type": "steer", "message": "/skill:lazy-coder"}));
    let queue = json!({"type": "queue_update", "steering": ["more"], "followUp": []});
    assert_eq!(feed_value(&mut driver, &queue), (Vec::new(), Vec::new()));
    assert!(
        feed(&mut driver, &reply(&more[0], true, json!({"data": {"disposition": "queued"}})), &Files::new())
            .0
            .is_empty()
    );
    assert!(
        feed(&mut driver, &reply(&skill[0], true, json!({"data": {"disposition": "queued"}})), &Files::new())
            .0
            .is_empty()
    );
    let refused = reply(&rights[0], false, json!({"error": "Extension commands cannot be queued"}));
    assert_eq!(
        feed(&mut driver, &refused, &Files::new()).0,
        vec![Event::Notice("Not delivered (Extension commands cannot be queued): /olivine-rights edit".into())]
    );
    assert_eq!(feed_value(&mut driver, &settled(false)).0, vec![Event::TurnEnded(TurnEnd::Done)]);
    assert_eq!(driver.steer("late"), None, "the turn ended");
}

#[test]
fn a_turn_that_ends_before_the_steered_message_was_taken_goes_on_in_its_run() {
    // The program ran the message as a new run: the turn ends with that run.
    let mut driver = with_commands();
    driver.user("go");
    let more = driver.steer("more").expect("steer");
    assert_eq!(feed_value(&mut driver, &settled(false)), (Vec::new(), Vec::new()), "held");
    let (events, writes) =
        feed(&mut driver, &reply(&more[0], true, json!({"data": {"disposition": "queued"}})), &Files::new());
    assert!(events.is_empty());
    assert_eq!(kinds(&writes), ["get_state"]);
    let streaming = reply(&writes[0], true, json!({"data": {"isStreaming": true, "sessionId": "s"}}));
    assert_eq!(feed(&mut driver, &streaming, &Files::new()), (Vec::new(), Vec::new()), "no `Started` again");
    assert_eq!(feed_value(&mut driver, &json!({"type": "agent_start"})), (Vec::new(), Vec::new()));
    let (events, writes) = feed_value(&mut driver, &settled(false));
    assert_eq!(events, vec![Event::TurnEnded(TurnEnd::Done)]);
    assert_eq!(kinds(&writes), ["get_session_stats"]);

    // The new run started before the answer: no question needed.
    driver.user("go");
    let more = driver.steer("more").expect("steer");
    feed_value(&mut driver, &settled(false));
    feed_value(&mut driver, &json!({"type": "agent_start"}));
    assert!(feed(&mut driver, &reply(&more[0], true, json!({})), &Files::new()).1.is_empty());
    assert_eq!(feed_value(&mut driver, &settled(false)).0, vec![Event::TurnEnded(TurnEnd::Done)]);

    // No new run: the held end comes with the answer to the question.
    driver.user("go");
    let more = driver.steer("more").expect("steer");
    feed_value(&mut driver, &settled(false));
    let ask = feed(&mut driver, &reply(&more[0], true, json!({})), &Files::new()).1;
    let idle = reply(&ask[0], true, json!({"data": {"isStreaming": false}}));
    assert_eq!(feed(&mut driver, &idle, &Files::new()).0, vec![Event::TurnEnded(TurnEnd::Done)]);

    // Stopped, and the program ran the message after all: that run is stopped too.
    driver.user("go");
    let more = driver.steer("more").expect("steer");
    driver.stop();
    feed_value(&mut driver, &settled(true));
    feed(&mut driver, &reply(&more[0], true, json!({})), &Files::new());
    assert_eq!(kinds(&feed_value(&mut driver, &json!({"type": "agent_start"})).1), ["abort"]);
    assert_eq!(feed_value(&mut driver, &settled(true)).0, vec![Event::TurnEnded(TurnEnd::Stopped)]);
}

#[test]
fn compact_is_a_turn_of_its_own() {
    let mut driver = Notagent::new(None);
    driver.open();
    assert!(driver.compact().is_empty(), "not before the check");
    let mut driver = with_commands();
    driver.user("go");
    assert!(driver.compact().is_empty(), "not while a turn runs");
    feed_value(&mut driver, &settled(false));

    // Two, one after the other.
    for _ in 0..2 {
        let line = driver.compact();
        assert_eq!(without_id(&line[0]), json!({"type": "compact"}));
        assert!(driver.compact().is_empty(), "one at a time");
        assert_eq!(driver.steer("more"), None, "nothing goes into a summary");
        let events = lines(
            &mut driver,
            &[
                json!({"type": "compaction_start", "reason": "manual"}),
                json!({"type": "compaction_end", "reason": "manual", "result": {"summary": "s"}, "aborted": false, "willRetry": false}),
                settled(false),
            ],
        );
        assert_eq!(events, vec![Event::Doing(Doing::Compacting), Event::Doing(Doing::Waiting)]);
        let (events, writes) =
            feed(&mut driver, &reply(&line[0], true, json!({"data": {"summary": "s"}})), &Files::new());
        assert_eq!(events, vec![Event::TurnEnded(TurnEnd::Done)]);
        assert_eq!(kinds(&writes), ["get_session_stats"]);
    }

    // Refused before it began: the turn is there all the same, and fails with the reason.
    let line = driver.compact();
    let refused = reply(&line[0], false, json!({"error": "Nothing to compact (session too small)"}));
    assert_eq!(
        feed(&mut driver, &refused, &Files::new()).0,
        vec![
            Event::Doing(Doing::Compacting),
            Event::TurnEnded(TurnEnd::Failed("Nothing to compact (session too small)".into()))
        ]
    );

    // A summary that fails says it once, as the end of its turn.
    let line = driver.compact();
    let failed = json!({"type": "compaction_end", "reason": "manual", "aborted": false, "willRetry": false, "errorMessage": "No model"});
    let events = lines(&mut driver, &[json!({"type": "compaction_start", "reason": "manual"}), failed]);
    assert_eq!(events, vec![Event::Doing(Doing::Compacting), Event::Doing(Doing::Waiting)]);
    assert_eq!(
        feed(&mut driver, &reply(&line[0], false, json!({"error": "No model"})), &Files::new()).0,
        vec![Event::TurnEnded(TurnEnd::Failed("No model".into()))]
    );

    // A stop is `abort`, and the turn is stopped.
    let line = driver.compact();
    feed_value(&mut driver, &json!({"type": "compaction_start", "reason": "manual"}));
    assert_eq!(kinds(&driver.stop()), ["abort"]);
    feed_value(
        &mut driver,
        &json!({"type": "compaction_end", "reason": "manual", "aborted": true, "willRetry": false}),
    );
    assert_eq!(
        feed(&mut driver, &reply(&line[0], false, json!({"error": "Compaction cancelled"})), &Files::new()).0,
        vec![Event::TurnEnded(TurnEnd::Stopped)]
    );
    // Then a message runs as always.
    driver.user("hi");
    assert_eq!(feed_value(&mut driver, &settled(false)).0, vec![Event::TurnEnded(TurnEnd::Done)]);
}

#[test]
fn pictures_go_with_the_message_also_when_it_waits() {
    let picture = Image { path: "/tmp/a.png".into(), mime: "image/png", bytes: b"abc".to_vec() };
    let sent = json!([{"type": "image", "data": "YWJj", "mimeType": "image/png"}]);
    let mut driver = Notagent::new(None);
    driver.open();
    assert!(driver.user_with("look", std::slice::from_ref(&picture)).is_empty());
    let (_, writes) = feed(&mut driver, &commands("extension", true), &Files::new());
    assert_eq!(writes.len(), 2);
    assert_eq!(without_id(&writes[1]), json!({"type": "prompt", "message": "look", "images": sent}));
    feed_value(&mut driver, &settled(false));
    let line = driver.user_with("/skill:x again", &[picture]);
    assert_eq!(without_id(&line[0]), json!({"type": "prompt", "message": " /skill:x again", "images": sent}));
}

#[test]
fn a_stop_takes_back_a_steered_message_the_model_has_not_read() {
    let (mut driver, _) = ready(None);
    driver.user("Go");
    assert_eq!(driver.stop().iter().map(|line| kind(line)).collect::<Vec<_>>(), ["abort"], "nothing was steered");
    driver.user("Go");
    driver.steer("Also this").expect("a turn runs");
    let lines = driver.stop();
    assert_eq!(lines.iter().map(|line| kind(line)).collect::<Vec<_>>(), ["clear_queue", "abort"]);
    let answer = json!({"type": "response", "id": json_of(&lines[0])["id"], "command": "clear_queue", "success": true,
        "data": {"steering": ["Also this"], "followUp": []}});
    let (events, _) = feed(&mut driver, &answer.to_string(), &Files::new());
    assert_eq!(events, [Event::Notice("Not delivered (stopped): Also this".into())]);
}

#[test]
fn a_compact_before_the_check_waits_for_it() {
    let mut driver = Notagent::new(None);
    driver.open();
    assert!(driver.compact().is_empty());
    let (_, writes) = feed(&mut driver, &commands("extension", true), &Files::new());
    assert_eq!(writes.last().map(|line| kind(line)).as_deref(), Some("compact"));

    let mut driver = Notagent::new(None);
    driver.open();
    driver.compact();
    let (events, _) = feed(&mut driver, &commands("skill", true), &Files::new());
    assert_eq!(events.last(), Some(&Event::TurnEnded(TurnEnd::Failed(NOT_LOADED.into()))));
}

#[test]
fn auto_lets_every_tool_through_and_the_way_back_asks_again() {
    if !node() {
        return;
    }
    let steps = json!([
        {"rights": "auto"},
        {"tool": "bash", "input": {"command": "ls"}},
        {"tool": "write", "input": {"path": "{outside}/new.md"}},
        {"rights": "edit"},
        {"tool": "bash", "input": {"command": "ls"}},
        {"rights": "anything"},
        {"tool": "write", "input": {"path": "note.md"}},
    ]);
    assert_eq!(run_extension(&steps), [(false, false), (false, false), (true, true), (true, true)]);
}

#[test]
fn pictures_of_a_tool_come_before_the_step_is_done() {
    use base64::Engine;
    let (mut driver, _) = ready(None);
    let png = base64::engine::general_purpose::STANDARD.encode(crate::picture::TEST_PNG);
    let end = |content: Value| {
        json!({"type": "tool_execution_end", "toolCallId": "c1", "toolName": "screenshot", "isError": false,
            "result": {"content": content}})
    };
    let bytes = crate::picture::TEST_PNG.to_vec();
    let events = lines(
        &mut driver,
        &[end(json!([{"type": "text", "text": "seen"}, {"type": "image", "data": png, "mimeType": "image/jpeg"}]))],
    );
    assert_eq!(
        events,
        vec![
            Event::Output { id: "c1".into(), text: "seen".into() },
            Event::Picture { id: "c1".into(), picture: crate::Picture::Bytes { mime: "image/png".into(), bytes } },
            Event::StepDone { id: "c1".into(), ok: true, change: None },
        ]
    );
    let done = vec![Event::StepDone { id: "c1".into(), ok: true, change: None }];
    let bad = [json!({"type": "image", "data": "no base64!"}), json!({"type": "image", "data": "aGVsbG8="})];
    assert_eq!(lines(&mut driver, &[end(json!(bad))]), done, "no picture, wrong base64");
    let many = vec![json!({"type": "image", "data": png}); 11];
    assert_eq!(lines(&mut driver, &[end(Value::Array(many))]).len(), 12, "every picture and the end");
    let mut big = crate::picture::TEST_PNG.to_vec();
    big.resize(10 * 1024 * 1024 + 1, 0);
    let big = base64::engine::general_purpose::STANDARD.encode(&big);
    assert_eq!(lines(&mut driver, &[end(json!([{"type": "image", "data": big}]))]).len(), 2, "also one over 10 MB");
}
