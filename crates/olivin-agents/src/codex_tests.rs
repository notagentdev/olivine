use std::collections::HashMap;

use super::*;

const RECORDING: &str = include_str!("codex-stream.jsonl");

fn json(line: &str) -> Value {
    serde_json::from_str(line).expect("json")
}

fn values(lines: Vec<String>) -> Vec<Value> {
    lines.iter().map(|line| json(line)).collect()
}

/// A line without what is allowed to differ from the recording: our ids, and the rights and instructions (the
/// recording was made before the rights were fixed; they have their own tests).
fn normal(line: &str) -> Value {
    let mut value = json(line);
    if let Some(object) = value.as_object_mut() {
        if object.contains_key("method") {
            object.remove("id");
        }
        if let Some(params) = object.get_mut("params").and_then(Value::as_object_mut) {
            for key in ["approvalPolicy", "approvalsReviewer", "sandbox", "sandboxPolicy", "developerInstructions"] {
                params.remove(key);
            }
        }
    }
    value
}

/// One line of the program through the driver, the files read as `files` has them.
fn read(codex: &mut Codex, line: &str, files: &HashMap<PathBuf, String>) -> (Vec<Event>, Vec<Value>) {
    let value = json(line);
    let named: Vec<PathBuf> = codex.files(&value);
    let read = |path: &Path| named.contains(&path.to_path_buf()).then(|| files.get(path).cloned()).flatten();
    let (events, lines) = codex.read(&value, &read);
    (events, values(lines))
}

fn feed(codex: &mut Codex, line: &str) -> (Vec<Event>, Vec<Value>) {
    read(codex, line, &HashMap::new())
}

/// A driver after `initialize` and the thread `t1` (model `m1`), the next request id is 4.
fn ready() -> Codex {
    let mut codex = Codex::new(None);
    codex.open();
    feed(&mut codex, r#"{"id":1,"result":{}}"#);
    feed(&mut codex, r#"{"id":3,"result":{"thread":{"id":"t1"},"model":"m1"}}"#);
    codex
}

fn replay() -> Vec<(usize, Event)> {
    let files: HashMap<PathBuf, String> = [("/vault/note.md", "# Note\n\nOne line.\n"), ("/vault/old.md", "gone\n")]
        .into_iter()
        .map(|(path, text)| (PathBuf::from(path), text.to_owned()))
        .collect();
    let mut events = Vec::new();
    let mut codex = Codex::new(None);
    let mut written: VecDeque<String> = VecDeque::new();
    // Lines 112 and 113 are `thread/resume`, which has its own test.
    for (index, line) in RECORDING.lines().enumerate().filter(|(index, _)| !(111..113).contains(index)) {
        let (direction, body) = line.split_at(2);
        if direction == "< " {
            let (out, lines) = read(&mut codex, body, &files);
            written.extend(lines.iter().map(Value::to_string));
            events.extend(out.into_iter().map(|event| (index + 1, event)));
            continue;
        }
        let value = json(body);
        let method = value.get("method").and_then(Value::as_str).unwrap_or_default();
        let params = value.get("params").unwrap_or(&Value::Null);
        if method == "initialize" {
            codex = Codex::new(None);
            written = codex.open().into();
        } else if method == "turn/start" {
            // Not `set_model`: the recorded program was not asked for its models again.
            if let Some(model) = params.get("model").and_then(Value::as_str) {
                codex.model = Some(model.to_owned());
            }
            let text = params.pointer("/input/0/text").and_then(Value::as_str).expect("text");
            written.extend(codex.user(text));
        } else if method == "turn/interrupt" {
            written.extend(codex.stop());
        } else if method.is_empty() {
            let allow = value.pointer("/result/decision").and_then(Value::as_str) == Some("accept");
            let id = id_text(value.get("id").expect("id"));
            written.extend(codex.answer(&id, if allow { Answer::Allow } else { Answer::Deny }));
        }
        let expected = written.pop_front().unwrap_or_default();
        assert_eq!(normal(&expected), normal(body), "line {}", index + 1);
    }
    assert!(written.is_empty(), "{written:?}");
    events
}

#[test]
fn it_starts_the_app_server() {
    assert_eq!(args(), ["app-server"]);
}

#[test]
fn the_recording_gives_the_expected_events() {
    let events = replay();
    let only = |pick: fn(&Event) -> bool| {
        events.iter().filter(|(_, event)| pick(event)).map(|(_, e)| e.clone()).collect::<Vec<_>>()
    };

    let models = only(|event| matches!(event, Event::Models(_)));
    assert_eq!(models.len(), 2);
    assert!(matches!(models.first(), Some(Event::Models(list)) if list.len() == 9
        && list.first() == Some(&Model { id: "gpt-6.3-astra".into(), name: "GPT-6.3-Astra".into() })));
    assert_eq!(
        only(|event| matches!(event, Event::Started { .. })),
        vec![Event::Started { session: "id-1".into() }, Event::Started { session: "id-16".into() }]
    );
    use TurnEnd::*;
    assert_eq!(
        only(|event| matches!(event, Event::TurnEnded(_))),
        [Done, Done, Done, Done, Stopped, Done].map(Event::TurnEnded).to_vec()
    );
    assert_eq!(only(|event| matches!(event, Event::TextBreak)).len(), 4);
    assert!(only(|event| matches!(event, Event::Withdrawn { .. })).is_empty(), "every request was answered");
    assert_eq!(only(|event| matches!(event, Event::Context { .. })).first(), Some(&Event::Context { percent: 6 }));
    let text: String = events
        .iter()
        .filter_map(|(_, event)| if let Event::Text(t) = event { Some(t.as_str()) } else { None })
        .collect();
    assert!(
        text.starts_with("I’ll check the files, make all three changes in one patch, and verify the result.done"),
        "{text}"
    );
    assert!(text.contains("1\n2\n3\n4\n") && text.ends_with("five"), "{text}");

    let step = |id: &str| {
        events.iter().find_map(|(_, event)| match event {
            Event::Step { id: found, step } if found == id => Some(step.clone()),
            _ => None,
        })
    };
    let done = |id: &str| {
        events.iter().find_map(|(_, event)| match event {
            Event::StepDone { id: found, ok, change } if found == id => Some((*ok, change.clone())),
            _ => None,
        })
    };
    let ask = |step: &str| {
        events.iter().find_map(|(_, event)| match event {
            Event::Asks(request) if request.step.as_deref() == Some(step) => Some(request.clone()),
            _ => None,
        })
    };
    // A command: the shell is taken off only when the rest is one plain quoted word.
    assert_eq!(step("exec-id-5"), Some(StepKind::Run("cat note.md old.md".into())));
    assert!(
        matches!(step("exec-id-7"), Some(StepKind::Run(command)) if command.starts_with("/bin/zsh -lc 'test ! -e old.md"))
    );
    assert_eq!(step("exec-id-20"), Some(StepKind::Read("/vault/note.md".into())));
    assert_eq!(step("exec-id-13"), Some(StepKind::Run("echo hi > made.txt".into())));
    assert_eq!(done("exec-id-13"), Some((false, None)), "declined");
    assert_eq!(done("exec-id-5"), Some((true, None)));

    // Three files, one request: every path with its diff; each file is a step with its own change.
    assert_eq!(step("exec-id-6"), Some(StepKind::Write("/vault/new.md".into())));
    assert_eq!(step("exec-id-6#1"), Some(StepKind::Edit("/vault/note.md".into())));
    assert_eq!(step("exec-id-6#2"), Some(StepKind::Edit("/vault/old.md".into())));
    assert_eq!(
        ask("exec-id-6"),
        Some(Request {
            id: "0".into(),
            step: Some("exec-id-6".into()),
            ask: Ask::Other {
                name: "Change files".into(),
                detail: "add /vault/new.md\na\nb\n\nupdate /vault/note.md\n@@ -2,2 +2,2 @@\n \n-One line.\n+1 line.\n\ndelete /vault/old.md\ngone"
                    .into()
            },
        })
    );
    assert_eq!(
        done("exec-id-6"),
        Some((true, Some(Change { path: "/vault/new.md".into(), before: None, after: Some("a\nb\n".into()) })))
    );
    assert_eq!(
        done("exec-id-6#1"),
        Some((
            true,
            Some(Change {
                path: "/vault/note.md".into(),
                before: Some("# Note\n\nOne line.\n".into()),
                after: Some("# Note\n\n1 line.\n".into()),
            })
        ))
    );
    assert_eq!(
        done("exec-id-6#2"),
        Some((true, Some(Change { path: "/vault/old.md".into(), before: Some("gone\n".into()), after: None })))
    );

    // One file: the request shows its change.
    let change = Change {
        path: "/vault/note.md".into(),
        before: Some("# Note\n\nOne line.\n".into()),
        after: Some("# Note\n\nOne line.\nTwo lines.\n".into()),
    };
    assert_eq!(
        ask("exec-id-21"),
        Some(Request { id: "1".into(), step: Some("exec-id-21".into()), ask: Ask::Change(change.clone()) })
    );
    assert_eq!(done("exec-id-21"), Some((true, Some(change))));
    assert_eq!(
        ask("exec-id-27"),
        Some(Request {
            id: "3".into(),
            step: Some("exec-id-27".into()),
            ask: Ask::Run { command: "tail -n 3 note.md".into(), note: String::new() }
        })
    );

    // What happens now: five reasoning items; the commands that ended with an output give it.
    assert_eq!(only(|event| matches!(event, Event::Doing(_))), vec![Event::Doing(Doing::Thinking); 5]);
    let output = |id: &str| Event::Output { id: id.into(), text: "…".into() };
    assert_eq!(
        only(|event| matches!(event, Event::Output { .. })),
        vec![output("exec-id-5"), output("exec-id-20"), output("exec-id-22")]
    );
}

#[test]
fn the_thread_is_resumed_with_its_id() {
    let mut codex =
        Codex::new(Some(StartOptions { resume: Some("id-1".into()), folder: "/vault".into(), ..options() }));
    codex.open();
    let (_, lines) = feed(&mut codex, r#"{"id":1,"result":{}}"#);
    let recorded = RECORDING.lines().nth(111).expect("line").trim_start_matches("> ");
    assert_eq!(lines.get(2).map(|line| normal(&line.to_string())), Some(normal(recorded)));
    let (events, _) = feed(&mut codex, r#"{"id":3,"result":{"thread":{"id":"id-1"},"model":"gpt-6-luna"}}"#);
    assert_eq!(events, vec![Event::Started { session: "id-1".into() }]);
}

fn options() -> StartOptions {
    StartOptions {
        program: PathBuf::from("/bin/codex"),
        folder: PathBuf::from("/work"),
        data: std::env::temp_dir(),
        model: None,
        effort: None,
        rights: Rights::AskFirst,
        resume: None,
    }
}

fn sandbox(rights: Rights) -> (&'static str, Value) {
    match rights {
        Rights::AskFirst => ("read-only", json!({"type": "readOnly", "networkAccess": false})),
        Rights::EditFreely | Rights::Auto => {
            ("workspace-write", json!({"type": "workspaceWrite", "networkAccess": false}))
        }
    }
}

#[test]
fn every_thread_and_every_turn_names_policy_and_sandbox() {
    let reviewer = |rights| if rights == Rights::Auto { "auto_review" } else { "user" };
    for rights in Rights::ALL {
        for resume in [None, Some("t0".to_owned())] {
            for model in [None, Some("m".to_owned())] {
                let other = if rights == Rights::AskFirst { Rights::EditFreely } else { Rights::AskFirst };
                let mut codex = Codex::new(Some(StartOptions {
                    rights,
                    resume: resume.clone(),
                    model: model.clone(),
                    ..options()
                }));
                codex.open();
                let (_, lines) = feed(&mut codex, r#"{"id":1,"result":{}}"#);
                let thread = lines.last().expect("thread request");
                assert_eq!(thread["method"], if resume.is_some() { "thread/resume" } else { "thread/start" });
                assert_eq!(thread["params"]["approvalPolicy"], "on-request");
                assert_eq!(thread["params"]["sandbox"], sandbox(rights).0);
                assert_eq!(thread["params"]["approvalsReviewer"], reviewer(rights));
                assert_eq!(thread["params"]["cwd"], "/work");
                assert_eq!(thread["params"]["developerInstructions"], crate::claude::SYSTEM_PROMPT.as_str());
                assert_eq!(thread["params"].get("model").and_then(Value::as_str), model.as_deref());
                assert_eq!(thread["params"].get("threadId").and_then(Value::as_str), resume.as_deref());

                feed(&mut codex, r#"{"id":3,"result":{"thread":{"id":"t1"},"model":"m"}}"#);
                let turn = values(codex.user("one")).remove(0);
                assert_eq!(turn["method"], "turn/start");
                assert_eq!(turn["params"]["approvalPolicy"], "on-request");
                assert_eq!(turn["params"]["sandboxPolicy"], sandbox(rights).1);
                assert_eq!(turn["params"]["approvalsReviewer"], reviewer(rights));
                assert_eq!(turn["params"]["threadId"], "t1");

                // A change of rights goes out with the next turn.
                codex.user("two");
                assert!(codex.set_rights(other).is_empty());
                let (_, next) = feed(
                    &mut codex,
                    r#"{"method":"turn/completed","params":{"threadId":"t1","turn":{"status":"completed"}}}"#,
                );
                assert_eq!(next.len(), 1);
                assert_eq!(next[0]["params"]["approvalPolicy"], "on-request");
                assert_eq!(next[0]["params"]["sandboxPolicy"], sandbox(other).1);
                assert_eq!(next[0]["params"]["approvalsReviewer"], "user");
            }
        }
    }
}

#[test]
fn a_scripted_session_has_the_vault_no_model_and_ask_first() {
    let mut codex = Codex::new(None);
    codex.open();
    let (_, lines) = feed(&mut codex, r#"{"id":1,"result":{}}"#);
    assert_eq!(lines[0], json!({"method": "initialized"}));
    assert_eq!(lines[1]["method"], "model/list");
    assert_eq!(lines[2]["params"]["cwd"], "/vault");
    assert_eq!(lines[2]["params"]["sandbox"], "read-only");
    assert!(lines[2]["params"].get("model").is_none());
}

#[test]
fn the_model_is_named_only_when_it_changes() {
    let mut codex = ready();
    let turn = |codex: &mut Codex, text: &str| {
        let line = values(codex.user(text)).remove(0);
        feed(codex, r#"{"method":"turn/completed","params":{"threadId":"t1","turn":{"status":"completed"}}}"#);
        line["params"].get("model").and_then(Value::as_str).map(str::to_owned)
    };
    assert_eq!(turn(&mut codex, "a"), None);
    codex.set_model(Some("m2"));
    assert_eq!(turn(&mut codex, "b"), Some("m2".into()));
    assert_eq!(turn(&mut codex, "c"), None, "it stays");
    codex.set_model(None);
    assert_eq!(turn(&mut codex, "d"), Some("m1".into()), "Default is the model the thread started with");
}

#[test]
fn a_message_waits_until_the_thread_is_there() {
    let mut codex = Codex::new(None);
    codex.open();
    assert!(codex.user("hello").is_empty(), "no initialize answer yet");
    let (_, lines) = feed(&mut codex, r#"{"id":1,"result":{}}"#);
    assert_eq!(lines.len(), 3);
    assert!(codex.user("again").is_empty(), "the thread was asked for already");
    let (events, lines) = feed(&mut codex, r#"{"id":3,"result":{"thread":{"id":"t1"},"model":"m1"}}"#);
    assert_eq!(events, vec![Event::Started { session: "t1".into() }]);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["method"], "turn/start");
    assert_eq!(lines[0]["params"]["input"], json!([{"type": "text", "text": "hello"}]));
    // One running turn: the next message goes out when it ended.
    let (events, lines) =
        feed(&mut codex, r#"{"method":"turn/completed","params":{"threadId":"t1","turn":{"status":"completed"}}}"#);
    assert_eq!(events, vec![Event::TurnEnded(TurnEnd::Done)]);
    assert_eq!(lines[0]["params"]["input"], json!([{"type": "text", "text": "again"}]));
}

#[test]
fn an_error_answer_ends_the_turn_as_failed() {
    for (method, id) in [("thread/start", 3), ("turn/start", 4)] {
        let mut codex = Codex::new(None);
        codex.open();
        feed(&mut codex, r#"{"id":1,"result":{}}"#);
        if method == "turn/start" {
            feed(&mut codex, r#"{"id":3,"result":{"thread":{"id":"t1"},"model":"m1"}}"#);
        }
        codex.user("x");
        let (events, _) = feed(&mut codex, &format!(r#"{{"id":{id},"error":{{"code":-1,"message":"boom"}}}}"#));
        assert_eq!(events, vec![Event::TurnEnded(TurnEnd::Failed("boom".into()))], "{method}");
        // The next message tries again.
        let lines = values(codex.user("y"));
        assert_eq!(lines.first().map(|line| line["method"].clone()), Some(json!(method)), "{method}");
    }
}

#[test]
fn stop_interrupts_the_turn_even_before_its_id_is_known() {
    let mut codex = ready();
    assert!(codex.stop().is_empty(), "nothing runs");
    codex.user("go");
    assert!(codex.stop().is_empty(), "the turn has no id yet");
    let (_, lines) = feed(&mut codex, r#"{"id":4,"result":{"turn":{"id":"u1"}}}"#);
    assert_eq!(lines, vec![json!({"id": 5, "method": "turn/interrupt", "params": {"threadId": "t1", "turnId": "u1"}})]);
    let (events, _) =
        feed(&mut codex, r#"{"method":"turn/completed","params":{"threadId":"t1","turn":{"status":"interrupted"}}}"#);
    assert_eq!(events, vec![Event::TurnEnded(TurnEnd::Stopped)]);

    codex.user("again");
    feed(&mut codex, r#"{"id":6,"result":{"turn":{"id":"u2"}}}"#);
    assert_eq!(values(codex.stop())[0]["params"]["turnId"], "u2");
}

#[test]
fn a_turn_ends_done_stopped_or_failed() {
    let end = |turn: &str| {
        let mut codex = ready();
        feed(&mut codex, &format!(r#"{{"method":"turn/completed","params":{{"threadId":"t1","turn":{turn}}}}}"#)).0
    };
    assert_eq!(
        end(r#"{"status":"failed","error":{"message":"no way"}}"#),
        vec![Event::TurnEnded(TurnEnd::Failed("no way".into()))]
    );
    assert_eq!(
        end(r#"{"status":"failed","error":null}"#),
        vec![Event::TurnEnded(TurnEnd::Failed("The turn failed".into()))]
    );
    assert_eq!(end(r#"{"status":"interrupted"}"#), vec![Event::TurnEnded(TurnEnd::Stopped)]);
    assert!(end(r#"{"status":"inProgress"}"#).is_empty());
}

#[test]
fn unknown_notifications_and_other_threads_are_passed_over() {
    let mut codex = ready();
    for line in [
        r#"{"method":"mystery/happened","params":{"x":1}}"#,
        r#"{"method":"thread/started","params":{"thread":{"id":"t1"}}}"#,
        r#"{"method":"item/agentMessage/delta","params":{"threadId":"other","delta":"hidden"}}"#,
        r#"{"method":"item/completed","params":{"threadId":"t1","item":{"type":"userMessage","id":"u"}}}"#,
        r#"{"id":99,"result":{}}"#,
        "{}",
    ] {
        assert_eq!(feed(&mut codex, line), (Vec::new(), Vec::new()), "{line}");
    }
}

#[test]
fn every_other_request_is_refused_at_once() {
    let mut codex = ready();
    for method in [
        "item/permissions/requestApproval",
        "item/tool/call",
        "account/chatgptAuthTokens/refresh",
        "attestation/generate",
        "applyPatchApproval",
        "execCommandApproval",
        "something/new",
    ] {
        let (events, lines) = feed(&mut codex, &format!(r#"{{"method":"{method}","id":"x7","params":{{}}}}"#));
        assert!(events.is_empty(), "{method}");
        assert_eq!(lines.len(), 1, "{method}");
        assert_eq!(lines[0]["id"], "x7");
        assert!(lines[0]["error"]["message"].as_str().is_some_and(|message| !message.is_empty()), "{method}");
        assert!(lines[0].get("result").is_none());
    }
    let (events, lines) = feed(&mut codex, r#"{"method":"mcpServer/elicitation/request","id":12,"params":{}}"#);
    assert!(events.is_empty());
    assert_eq!(lines, vec![json!({"id": 12, "result": {"action": "decline"}})]);
}

#[test]
fn a_request_that_asks_for_more_than_it_shows_is_refused() {
    let mut codex = ready();
    for ask in [
        r#"{"method":"item/fileChange/requestApproval","id":4,"params":{"itemId":"f","grantRoot":"/"}}"#,
        r#"{"method":"item/commandExecution/requestApproval","id":4,"params":{"itemId":"c","command":null}}"#,
    ] {
        let (events, lines) = feed(&mut codex, ask);
        assert!(events.is_empty(), "{ask}");
        assert_eq!(lines, vec![json!({"id": 4, "result": {"decision": "decline"}})]);
    }
    let network = r#"{"method":"item/commandExecution/requestApproval","id":4,"params":{"itemId":"c","command":"curl x",
        "networkApprovalContext":{"host":"example.com","protocol":"https"}}}"#;
    let (events, _) = feed(&mut codex, network);
    let ask = Ask::Other { name: "the network".into(), detail: "example.com\ncurl x".into() };
    assert_eq!(events, vec![Event::Asks(Request { id: "4".into(), step: Some("c".into()), ask })]);
}

#[test]
fn a_command_is_allowed_or_declined_and_only_allow_accepts() {
    let ask = r#"{"method":"item/commandExecution/requestApproval","id":5,"params":{"itemId":"c1","reason":"why","command":"/bin/bash -c 'ls -l'"}}"#;
    let mut codex = ready();
    let (events, _) = feed(&mut codex, ask);
    assert_eq!(
        events,
        vec![Event::Asks(Request {
            id: "5".into(),
            step: Some("c1".into()),
            ask: Ask::Run { command: "ls -l".into(), note: "why".into() }
        })]
    );
    assert_eq!(values(codex.answer("5", Answer::Allow)), vec![json!({"id": 5, "result": {"decision": "accept"}})]);
    assert!(codex.answer("5", Answer::Allow).is_empty(), "once");
    for answer in [Answer::Deny, Answer::Answers(vec![vec!["x".into()]])] {
        feed(&mut codex, ask);
        assert_eq!(values(codex.answer("5", answer)), vec![json!({"id": 5, "result": {"decision": "decline"}})]);
    }
    assert!(codex.answer("unknown", Answer::Allow).is_empty());
}

#[test]
fn a_question_with_two_answers() {
    let mut codex = ready();
    let (events, lines) = feed(
        &mut codex,
        r#"{"method":"item/tool/requestUserInput","id":"q9","params":{"threadId":"t1","turnId":"u","itemId":"i","isBlocking":true,"questions":[
            {"id":"drink","header":"Drink","question":"Tea or coffee?","options":[{"label":"Tea","description":"hot"},{"label":"Coffee","description":"black"}]},
            {"id":"name","header":"Name","question":"Your name?","options":null}]}}"#,
    );
    assert!(lines.is_empty());
    assert_eq!(
        events,
        vec![Event::Asks(Request {
            id: "q9".into(),
            step: Some("i".into()),
            ask: Ask::Questions(vec![
                Question {
                    text: "Tea or coffee?".into(),
                    header: "Drink".into(),
                    options: vec![
                        QuestionOption { label: "Tea".into(), description: "hot".into() },
                        QuestionOption { label: "Coffee".into(), description: "black".into() },
                    ],
                    many: false,
                },
                Question { text: "Your name?".into(), header: "Name".into(), options: Vec::new(), many: false },
            ]),
        })]
    );
    let answer =
        values(codex.answer("q9", Answer::Answers(vec![vec!["Tea".into(), "Coffee".into()], vec!["Ann".into()]])));
    assert_eq!(
        answer,
        vec![
            json!({"id": "q9", "result": {"answers": {"drink": {"answers": ["Tea", "Coffee"]}, "name": {"answers": ["Ann"]}}}})
        ]
    );
}

#[test]
fn a_request_the_program_took_back_is_withdrawn() {
    let mut codex = ready();
    feed(
        &mut codex,
        r#"{"method":"item/commandExecution/requestApproval","id":2,"params":{"itemId":"c","command":"ls"}}"#,
    );
    let (events, _) =
        feed(&mut codex, r#"{"method":"serverRequest/resolved","params":{"threadId":"t1","requestId":2}}"#);
    assert_eq!(events, vec![Event::Withdrawn { id: "2".into() }]);
    assert!(codex.answer("2", Answer::Allow).is_empty());
    // An open request ends with its turn, without an event of its own.
    feed(
        &mut codex,
        r#"{"method":"item/commandExecution/requestApproval","id":3,"params":{"itemId":"c","command":"ls"}}"#,
    );
    feed(&mut codex, r#"{"method":"turn/completed","params":{"threadId":"t1","turn":{"status":"interrupted"}}}"#);
    assert!(codex.answer("3", Answer::Allow).is_empty());
}

#[test]
fn the_text_before_a_change_is_the_file_at_the_start_of_the_item() {
    let mut codex = ready();
    let started = r#"{"method":"item/started","params":{"threadId":"t1","item":{"type":"fileChange","id":"f","status":"inProgress","changes":[
        {"path":"/v/a.md","kind":{"type":"update","move_path":null},"diff":"@@ -1 +1 @@\n-old\n+new\n"}]}}}"#;
    let files = HashMap::from([(PathBuf::from("/v/a.md"), "old\n".to_owned())]);
    assert_eq!(codex.files(&json(started)), vec![PathBuf::from("/v/a.md")]);
    assert!(
        codex
            .files(&json(r#"{"method":"item/completed","params":{"item":{"type":"fileChange","changes":[]}}}"#))
            .is_empty()
    );
    let (events, _) = read(&mut codex, started, &files);
    assert_eq!(events, vec![Event::Step { id: "f".into(), step: StepKind::Edit("/v/a.md".into()) }]);
    // The program has written the file: the text before is kept all the same.
    let finished = started.replace("item/started", "item/completed").replace("inProgress", "completed");
    let written = HashMap::from([(PathBuf::from("/v/a.md"), "new\n".to_owned())]);
    let (events, _) = read(&mut codex, &finished, &written);
    assert_eq!(
        events,
        vec![Event::StepDone {
            id: "f".into(),
            ok: true,
            change: Some(Change { path: "/v/a.md".into(), before: Some("old\n".into()), after: Some("new\n".into()) }),
        }]
    );
    // A declined change has none.
    read(&mut codex, started, &files);
    let (events, _) = feed(&mut codex, &finished.replace(r#""status":"completed""#, r#""status":"declined""#));
    assert_eq!(events, vec![Event::StepDone { id: "f".into(), ok: false, change: None }]);
}

#[test]
fn a_change_that_does_not_fit_asks_with_the_path() {
    let mut codex = ready();
    let started = r#"{"method":"item/started","params":{"threadId":"t1","item":{"type":"fileChange","id":"f","changes":[
        {"path":"/v/a.md","kind":{"type":"update","move_path":null},"diff":"@@ -1 +1 @@\n-old\n+new\n"}]}}}"#;
    read(&mut codex, started, &HashMap::from([(PathBuf::from("/v/a.md"), "different\n".to_owned())]));
    let (events, _) =
        feed(&mut codex, r#"{"method":"item/fileChange/requestApproval","id":1,"params":{"itemId":"f"}}"#);
    assert_eq!(
        events,
        vec![Event::Asks(Request {
            id: "1".into(),
            step: Some("f".into()),
            ask: Ask::Other { name: "Change files".into(), detail: "update /v/a.md\n@@ -1 +1 @@\n-old\n+new".into() }
        })]
    );
}

#[test]
fn steps_of_every_kind_of_item() {
    let mut codex = ready();
    let mut item = |item: &str| {
        let (events, _) =
            feed(&mut codex, &format!(r#"{{"method":"item/started","params":{{"threadId":"t1","item":{item}}}}}"#));
        events
    };
    let step = |kind: StepKind| vec![Event::Step { id: "i".into(), step: kind }];
    assert_eq!(item(r#"{"type":"webSearch","id":"i","query":"rust"}"#), step(StepKind::Web("rust".into())));
    assert_eq!(item(r#"{"type":"mcpToolCall","id":"i","server":"s","tool":"t"}"#), step(StepKind::Other("t".into())));
    let working = vec![Event::Doing(Doing::Working)];
    assert_eq!(item(r#"{"type":"plan","id":"i"}"#), working, "no step and no message");
    assert_eq!(item(r#"{"type":"userMessage","id":"i"}"#), vec![], "a message");
    let read = r#"{"type":"commandExecution","id":"i","command":"cat a","commandActions":[{"type":"read","command":"cat a","name":"a","path":"/v/a"}]}"#;
    assert_eq!(item(read), step(StepKind::Read("/v/a".into())));
    let search = r#"{"type":"commandExecution","id":"i","command":"rg x","commandActions":[{"type":"search","command":"rg x","query":"x"},{"type":"read","command":"cat a","name":"a","path":"/v/a"}]}"#;
    assert_eq!(item(search), step(StepKind::Search("x".into())));
    let mixed = r#"{"type":"commandExecution","id":"i","command":"ls","commandActions":[{"type":"read","name":"a","path":"/v/a"},{"type":"unknown","command":"ls"}]}"#;
    assert_eq!(item(mixed), step(StepKind::Run("ls".into())));
    let (events, _) = feed(
        &mut codex,
        r#"{"method":"item/completed","params":{"threadId":"t1","item":{"type":"commandExecution","id":"i","status":"failed"}}}"#,
    );
    assert_eq!(events, vec![Event::StepDone { id: "i".into(), ok: false, change: None }]);
    let (events, _) = feed(
        &mut codex,
        r#"{"method":"item/completed","params":{"threadId":"t1","item":{"type":"webSearch","id":"i"}}}"#,
    );
    assert_eq!(events, vec![Event::StepDone { id: "i".into(), ok: true, change: None }]);
}

#[test]
fn the_shell_is_taken_off_only_when_it_is_certain() {
    for (command, shown) in [
        ("/bin/zsh -lc 'tail -n 8 note.md'", "tail -n 8 note.md"),
        ("bash -c 'echo hi > a.txt'", "echo hi > a.txt"),
        ("/bin/sh -c 'a && b | c'", "a && b | c"),
        ("/bin/zsh -lc 'echo \"hi\"'", "/bin/zsh -lc 'echo \"hi\"'"),
        ("/bin/zsh -lc 'printf '\"'a'\"''", "/bin/zsh -lc 'printf '\"'a'\"''"),
        ("/bin/zsh -lc ''", "/bin/zsh -lc ''"),
        ("/bin/zsh -lc 'ls' extra", "/bin/zsh -lc 'ls' extra"),
        ("/bin/zsh -lc ls", "/bin/zsh -lc ls"),
        ("/bin/zsh -l 'ls'", "/bin/zsh -l 'ls'"),
        ("/usr/bin/python -c 'print(1)'", "/usr/bin/python -c 'print(1)'"),
        ("rm -rf x", "rm -rf x"),
        ("", ""),
    ] {
        assert_eq!(unwrapped(command), shown, "{command}");
    }
}

#[test]
fn hunks_apply_by_their_line_numbers() {
    let before = "1\n2\n3\n4\n5\n6\n7\n8\n";
    assert_eq!(
        apply_hunks(before, "@@ -1,2 +1,2 @@\n-1\n+one\n 2\n@@ -7,2 +7,3 @@ section\n 7\n+7.5\n 8\n"),
        Some("one\n2\n3\n4\n5\n6\n7\n7.5\n8\n".into())
    );
    assert_eq!(
        apply_hunks(before, "--- a/x\n+++ b/x\n@@ -4 +4 @@\n-4\n+four\n"),
        Some("1\n2\n3\nfour\n5\n6\n7\n8\n".into())
    );
    assert_eq!(apply_hunks("a\nb\n", "@@ -0,0 +1 @@\n+x\n"), Some("x\na\nb\n".into()));
    assert_eq!(apply_hunks("a\nb\n", "@@ -1,0 +2 @@\n+x\n"), Some("a\nx\nb\n".into()));
    assert_eq!(apply_hunks("a\nb\n", "@@ -2,0 +3 @@\n+x\n"), Some("a\nb\nx\n".into()));
    assert_eq!(apply_hunks("", "@@ -0,0 +1,2 @@\n+a\n+b\n"), Some("a\nb\n".into()));
    assert_eq!(apply_hunks("a\n", ""), Some("a\n".into()), "no hunk, no change");
}

#[test]
fn a_new_file_and_a_deleted_one_are_whole_texts() {
    let file = |kind: &str, before: Option<&str>| File {
        path: "/v/n.md".into(),
        kind: kind.into(),
        moved: None,
        diff: "a\nb\n".into(),
        before: before.map(str::to_owned),
    };
    assert_eq!(
        change(&file("add", None)),
        Some(Change { path: "/v/n.md".into(), before: None, after: Some("a\nb\n".into()) })
    );
    assert_eq!(
        change(&file("delete", Some("old\n"))),
        Some(Change { path: "/v/n.md".into(), before: Some("old\n".into()), after: None })
    );
    assert_eq!(change(&file("update", None)), None, "no text before");
    let moved = File { moved: Some("/v/m.md".into()), ..file("update", Some("a\nb\n")) };
    assert_eq!(change(&moved), None);
}

#[test]
fn the_end_of_the_file_without_a_newline_is_respected() {
    assert_eq!(
        apply_hunks(
            "a\nb",
            "@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+c\n\\ No newline at end of file\n"
        ),
        Some("a\nc".into())
    );
    assert_eq!(
        apply_hunks("a\nb", "@@ -2 +2 @@\n-b\n\\ No newline at end of file\n+b\n"),
        Some("a\nb\n".into()),
        "the newline is added"
    );
    assert_eq!(apply_hunks("a\nb\n", "@@ -2 +2 @@\n-b\n+b\n\\ No newline at end of file\n"), Some("a\nb".into()));
    assert_eq!(apply_hunks("a\nb", "@@ -1,2 +1,2 @@\n a\n b\n\\ No newline at end of file\n"), Some("a\nb".into()));
    assert_eq!(apply_hunks("a\nb\n", "@@ -2 +2 @@\n-b\n\\ No newline at end of file\n+c\n"), None, "the file has one");
    assert_eq!(apply_hunks("a\nb", "@@ -2 +2,2 @@\n b\n+c\n"), None, "text after a last line without a newline");
}

#[test]
fn line_endings_of_the_file_are_kept() {
    assert_eq!(apply_hunks("a\r\nb\r\nc\r\n", "@@ -2 +2,2 @@\n-b\n+x\n+y\n"), Some("a\r\nx\r\ny\r\nc\r\n".into()));
    assert_eq!(
        apply_hunks("a\r\nb\r\nc\r\n", "@@ -1,3 +1,3 @@\n a\r\n-b\r\n+B\r\n c\r\n"),
        Some("a\r\nB\r\nc\r\n".into())
    );
    assert_eq!(
        apply_hunks("a\nb\r\nc\n", "@@ -3 +3 @@\n-c\n+C\n"),
        Some("a\nb\r\nC\r\n".into()),
        "added lines take the file's ending"
    );
}

#[test]
fn a_hunk_that_does_not_fit_gives_nothing() {
    let before = "a\nb\nc\n";
    for diff in [
        "@@ -2 +2 @@\n-x\n+y\n",                          // removed line differs
        "@@ -2 +2 @@\n x\n",                              // context differs
        "@@ -9 +9 @@\n-b\n+y\n",                          // beyond the end
        "@@ -0,1 +1 @@\n-a\n+y\n",                        // line 0 with lines
        "@@ -2,2 +2,2 @@\n-b\n+y\n",                      // counts do not match
        "@@ -2 +2,2 @@\n-b\n+y\n",                        // new count does not match
        "@@ -2 +2 @@\n-b\n+y\n@@ -1 +1 @@\n-a\n+z\n",     // out of order
        "@@ -1,2 +0,0 @@\n-a\n-b\n@@ -2 +2 @@\n-b\n+y\n", // overlap
        "@@ -1 +1 @@\n-a\n?b\n",                          // unknown row
        "@@ nonsense @@\n-a\n",
        "@@ -a +1 @@\n-a\n",
    ] {
        assert_eq!(apply_hunks(before, diff), None, "{diff}");
    }
}

/// A notification of the thread `t1`.
fn note(codex: &mut Codex, method: &str, params: &str) -> Vec<Event> {
    let params = format!(r#"{{"threadId":"t1","turnId":"turn1",{}"#, params.trim_start_matches('{'));
    feed(codex, &format!(r#"{{"method":"{method}","params":{params}}}"#)).0
}

#[test]
fn reasoning_is_thinking_once_and_an_item_of_the_program_is_working() {
    let mut codex = ready();
    let thinking = vec![Event::Doing(Doing::Thinking)];
    assert_eq!(
        note(&mut codex, "item/started", r#"{"item":{"type":"reasoning","id":"r","summary":[],"content":[]}}"#),
        thinking
    );
    let delta = r#"{"itemId":"r","delta":"a","summaryIndex":0}"#;
    assert!(note(&mut codex, "item/reasoning/summaryTextDelta", delta).is_empty(), "once, not per piece");
    assert!(note(&mut codex, "item/reasoning/textDelta", r#"{"itemId":"r","delta":"b","contentIndex":0}"#).is_empty());
    assert!(note(&mut codex, "item/completed", r#"{"item":{"type":"reasoning","id":"r"}}"#).is_empty());
    assert_eq!(note(&mut codex, "item/reasoning/summaryTextDelta", delta), thinking, "a new thought without its item");
    assert_eq!(
        note(&mut codex, "item/started", r#"{"item":{"type":"sleep","id":"s"}}"#),
        vec![Event::Doing(Doing::Working)]
    );
}

#[test]
fn a_retry_counts_the_tries_and_then_the_agent_waits() {
    let mut codex = ready();
    let error = |message: &str, details: &str, retry: bool| {
        format!(
            r#"{{"error":{{"message":"{message}","codexErrorInfo":null,"additionalDetails":{details}}},"willRetry":{retry}}}"#
        )
    };
    let retry =
        |attempt: u32, of: u32, reason: &str| vec![Event::Doing(Doing::Retry { attempt, of, reason: reason.into() })];
    let named = error("Reconnecting... 2/5", r#""stream disconnected before completion""#, true);
    assert_eq!(note(&mut codex, "error", &named), retry(2, 5, "stream disconnected before completion"));
    let message = r#"{"item":{"type":"agentMessage","id":"a","text":""}}"#;
    assert_eq!(note(&mut codex, "item/started", message), vec![Event::Doing(Doing::Waiting)]);
    assert!(note(&mut codex, "item/completed", message).is_empty(), "once");

    let plain = error("Server is busy", "null", true);
    // The named try was the first of this turn.
    assert_eq!(note(&mut codex, "error", &plain), retry(2, 0, "Server is busy"));
    assert_eq!(note(&mut codex, "error", &plain), retry(3, 0, "Server is busy"), "counted in this turn");
    let reasoning = r#"{"item":{"type":"reasoning","id":"r"}}"#;
    assert_eq!(note(&mut codex, "item/started", reasoning), vec![Event::Doing(Doing::Thinking)], "a state by itself");
    assert!(note(&mut codex, "error", &error("It failed", "null", false)).is_empty(), "the end of the turn says it");

    note(&mut codex, "turn/completed", r#"{"turn":{"id":"turn1","status":"failed","error":{"message":"It failed"}}}"#);
    assert_eq!(note(&mut codex, "error", &plain), retry(1, 0, "Server is busy"), "a new turn counts anew");
}

#[test]
fn a_command_gives_its_output_while_it_runs_and_the_whole_at_the_end() {
    let mut codex = ready();
    let output = |id: &str, text: &str| Event::Output { id: id.into(), text: text.into() };
    let command =
        r#"{"item":{"type":"commandExecution","id":"c","command":"make","commandActions":[],"status":"inProgress"}}"#;
    note(&mut codex, "item/started", command);
    let delta = |text: &str| format!(r#"{{"itemId":"c","delta":"{text}"}}"#);
    assert_eq!(note(&mut codex, "item/commandExecution/outputDelta", &delta("one\\n")), vec![output("c", "one\n")]);
    assert_eq!(
        note(&mut codex, "item/commandExecution/outputDelta", &delta("\\u001b[32mtwo\\u001b[0m\\n")),
        vec![output("c", "one\ntwo\n")]
    );
    let completed = r#"{"item":{"type":"commandExecution","id":"c","command":"make","status":"failed","aggregatedOutput":"one\ntwo\nerror\n"}}"#;
    assert_eq!(
        note(&mut codex, "item/completed", completed),
        vec![output("c", "one\ntwo\nerror\n"), Event::StepDone { id: "c".into(), ok: false, change: None }]
    );

    let mcp = |id: &str, end: &str| {
        format!(
            r#"{{"item":{{"type":"mcpToolCall","id":"{id}","server":"s","tool":"find","status":"completed",{end}}}}}"#
        )
    };
    let result =
        mcp("m", r#""result":{"content":[{"type":"text","text":"one"},{"type":"text","text":"two"}]},"error":null"#);
    assert_eq!(
        note(&mut codex, "item/completed", &result),
        vec![output("m", "one\ntwo"), Event::StepDone { id: "m".into(), ok: true, change: None }]
    );
    let error = mcp("n", r#""result":null,"error":{"message":"no such note"}"#);
    assert_eq!(note(&mut codex, "item/completed", &error).first(), Some(&output("n", "no such note")));
}

#[test]
fn a_long_output_is_whole_also_without_the_whole_at_the_end() {
    let mut codex = ready();
    let command =
        r#"{"item":{"type":"commandExecution","id":"c","command":"make","commandActions":[],"status":"inProgress"}}"#;
    note(&mut codex, "item/started", command);
    let mut whole = String::new();
    let mut last = None;
    let mut sent = 0;
    let mut keep = |events: Vec<Event>| {
        for event in events {
            if let Event::Output { text, .. } = event {
                sent += text.len();
                last = Some(text);
            }
        }
    };
    for n in 0..3_000 {
        let line = format!("line {n} {}", "x".repeat(100));
        whole.push_str(&line);
        whole.push('\n');
        keep(note(&mut codex, "item/commandExecution/outputDelta", &format!(r#"{{"itemId":"c","delta":"{line}\n"}}"#)));
    }
    let completed = r#"{"item":{"type":"commandExecution","id":"c","command":"make","status":"completed"}}"#;
    keep(note(&mut codex, "item/completed", completed));
    assert_eq!(last, Some(whole.clone()));
    assert!(sent < 100 * whole.len(), "the work grows with the output, not with its square: {sent}");
}

#[test]
fn compaction_and_warnings() {
    let mut codex = ready();
    let item = r#"{"item":{"type":"contextCompaction","id":"k"}}"#;
    assert_eq!(note(&mut codex, "item/started", item), vec![Event::Doing(Doing::Compacting)]);
    assert_eq!(note(&mut codex, "item/completed", item), vec![Event::Doing(Doing::Waiting)]);
    assert_eq!(note(&mut codex, "thread/compacted", r#"{"turnId":"turn1"}"#), vec![Event::Doing(Doing::Waiting)]);
    assert_eq!(
        note(&mut codex, "warning", r#"{"message":"The model was changed"}"#),
        vec![Event::Notice("The model was changed".into())]
    );
    let config =
        r#"{"method":"configWarning","params":{"summary":"Bad key","details":null,"path":"/home/config.toml"}}"#;
    assert_eq!(feed(&mut codex, config), (Vec::new(), Vec::new()), "about the computer, not the conversation");
}

#[test]
fn the_common_turn() {
    let mut codex = ready();
    let mut events = Vec::new();
    codex.user("Which notes are there?");
    events.extend(feed(&mut codex, r#"{"id":4,"result":{"turn":{"id":"turn1","status":"inProgress"}}}"#).0);
    for (method, params) in [
        ("turn/started", r#"{"turn":{"id":"turn1","status":"inProgress"}}"#),
        ("item/started", r#"{"item":{"type":"userMessage","id":"u","content":[]}}"#),
        ("item/completed", r#"{"item":{"type":"userMessage","id":"u","content":[]}}"#),
        ("item/started", r#"{"item":{"type":"reasoning","id":"r","summary":[],"content":[]}}"#),
        ("item/reasoning/summaryTextDelta", r#"{"itemId":"r","delta":"List ","summaryIndex":0}"#),
        ("item/reasoning/summaryTextDelta", r#"{"itemId":"r","delta":"them.","summaryIndex":0}"#),
        ("item/completed", r#"{"item":{"type":"reasoning","id":"r","summary":["List them."],"content":[]}}"#),
        (
            "item/started",
            r#"{"item":{"type":"commandExecution","id":"c","command":"/bin/zsh -lc 'ls'","cwd":"/vault","status":"inProgress","commandActions":[{"type":"listFiles","command":"ls","path":null}],"aggregatedOutput":null}}"#,
        ),
        ("item/commandExecution/outputDelta", r#"{"itemId":"c","delta":"a.md\n"}"#),
        ("item/commandExecution/outputDelta", r#"{"itemId":"c","delta":"b.md\n"}"#),
        (
            "item/completed",
            r#"{"item":{"type":"commandExecution","id":"c","command":"/bin/zsh -lc 'ls'","cwd":"/vault","status":"completed","commandActions":[{"type":"listFiles","command":"ls","path":null}],"aggregatedOutput":"a.md\nb.md\n","exitCode":0}}"#,
        ),
        ("thread/tokenUsage/updated", r#"{"tokenUsage":{"last":{"totalTokens":1000},"modelContextWindow":100000}}"#),
        ("item/started", r#"{"item":{"type":"agentMessage","id":"a","text":""}}"#),
        ("item/agentMessage/delta", r#"{"itemId":"a","delta":"Two "}"#),
        ("item/agentMessage/delta", r#"{"itemId":"a","delta":"notes."}"#),
        ("item/completed", r#"{"item":{"type":"agentMessage","id":"a","text":"Two notes."}}"#),
        ("turn/completed", r#"{"turn":{"id":"turn1","status":"completed","error":null}}"#),
    ] {
        events.extend(note(&mut codex, method, params));
    }
    let output = |text: &str| Event::Output { id: "c".into(), text: text.into() };
    assert_eq!(
        crate::tests::common(events),
        vec![
            Event::Doing(Doing::Thinking),
            Event::Step { id: "c".into(), step: StepKind::Run("ls".into()) },
            output("a.md\n"),
            output("a.md\nb.md\n"),
            Event::StepDone { id: "c".into(), ok: true, change: None },
            Event::Text("Two ".into()),
            Event::Text("notes.".into()),
            Event::TurnEnded(TurnEnd::Done),
        ]
    );
}

/// The answer to `model/list` with the request id `id`: `m1` is the default one.
fn model_list(id: u64) -> String {
    let option = |level: &str| json!({"reasoningEffort": level, "description": ""});
    json!({"id": id, "result": {"data": [
        {"id": "m1", "displayName": "M1", "isDefault": true, "defaultReasoningEffort": "medium",
            "supportedReasoningEfforts": [option("low"), option("medium"), option("ultra"), option("persistent")]},
        {"id": "m2", "displayName": "M2", "isDefault": false, "defaultReasoningEffort": "high",
            "supportedReasoningEfforts": [option("high")]},
    ]}})
    .to_string()
}

fn levels(levels: &[&str]) -> Event {
    Event::Efforts(levels.iter().map(|level| (*level).to_owned()).collect())
}

fn complete(codex: &mut Codex) -> Vec<Event> {
    feed(codex, r#"{"method":"turn/completed","params":{"threadId":"t1","turn":{"status":"completed"}}}"#).0
}

#[test]
fn efforts_follow_the_model_without_persistent() {
    let mut codex = ready();
    let (events, _) = feed(&mut codex, &model_list(2));
    assert_eq!(events.last(), Some(&levels(&["low", "medium", "ultra"])), "the default model when none is chosen");
    let lines = values(codex.set_model(Some("m2")));
    assert_eq!(lines, vec![json!({"id": 4, "method": "model/list", "params": {}})], "asked again");
    assert_eq!(feed(&mut codex, &model_list(4)).0.last(), Some(&levels(&["high"])));
    assert!(Codex::new(None).set_model(Some("m2")).is_empty(), "before initialize the list comes anyway");
}

#[test]
fn an_effort_goes_into_every_turn_and_the_models_own_once_after_none() {
    let effort = |codex: &mut Codex, text: &str| {
        let line = values(codex.user(text)).remove(0);
        complete(codex);
        line["params"].get("effort").and_then(Value::as_str).map(str::to_owned)
    };
    // Chosen before the first message.
    let mut codex = Codex::new(Some(StartOptions { effort: Some("ultra".into()), ..options() }));
    codex.open();
    feed(&mut codex, r#"{"id":1,"result":{}}"#);
    feed(&mut codex, &model_list(2));
    feed(&mut codex, r#"{"id":3,"result":{"thread":{"id":"t1"},"model":"m1"}}"#);
    assert_eq!(effort(&mut codex, "a"), Some("ultra".into()));
    assert_eq!(effort(&mut codex, "b"), Some("ultra".into()), "every turn");
    codex.set_effort(None);
    assert_eq!(effort(&mut codex, "c"), Some("medium".into()), "the model's own, once");
    assert_eq!(effort(&mut codex, "d"), None);

    // After a change of the model: its own effort.
    let mut codex = ready();
    feed(&mut codex, &model_list(2));
    assert_eq!(effort(&mut codex, "a"), None, "never sent without a choice");
    codex.set_effort(Some("low"));
    codex.set_model(Some("m2"));
    assert_eq!(effort(&mut codex, "b"), Some("low".into()));
    codex.set_effort(None);
    assert_eq!(effort(&mut codex, "c"), Some("high".into()), "the own effort of m2");
}

#[test]
fn a_message_is_steered_into_the_running_turn() {
    let mut codex = ready();
    assert!(codex.steer("no turn").is_none());
    codex.user("go");
    assert!(codex.steer("no id yet").is_none());
    feed(&mut codex, r#"{"id":4,"result":{"turn":{"id":"u1"}}}"#);
    let lines = values(codex.steer("and the tests").expect("steered"));
    let input = json!([{"type": "text", "text": "and the tests"}]);
    assert_eq!(
        lines,
        vec![
            json!({"id": 5, "method": "turn/steer", "params": {"threadId": "t1", "input": input, "expectedTurnId": "u1"}})
        ]
    );
    assert!(feed(&mut codex, r#"{"id":5,"result":{"turnId":"u1"}}"#).0.is_empty());

    codex.steer("too late").expect("steered");
    let (events, _) = feed(&mut codex, r#"{"id":6,"error":{"code":-1,"message":"No active turn"}}"#);
    assert_eq!(
        events,
        vec![Event::Notice("The message did not reach the running turn: No active turn\n\ntoo late".into())]
    );
    assert_eq!(complete(&mut codex), vec![Event::TurnEnded(TurnEnd::Done)]);
    assert!(codex.steer("after").is_none(), "after the turn");
}

#[test]
fn two_compactions_and_one_that_fails_end_exactly_once() {
    let mut codex = ready();
    for (id, turn) in [(4, "c1"), (5, "c2")] {
        let lines = values(codex.compact());
        assert_eq!(lines, vec![json!({"id": id, "method": "thread/compact/start", "params": {"threadId": "t1"}})]);
        assert!(feed(&mut codex, &format!(r#"{{"id":{id},"result":{{}}}}"#)).0.is_empty());
        let started = format!(r#"{{"turn":{{"id":"{turn}"}}}}"#);
        assert!(note(&mut codex, "turn/started", &started).is_empty());
        let item = r#"{"item":{"type":"contextCompaction","id":"k"}}"#;
        assert_eq!(note(&mut codex, "item/started", item), vec![Event::Doing(Doing::Compacting)]);
        assert_eq!(note(&mut codex, "item/completed", item), vec![Event::Doing(Doing::Waiting)]);
        assert_eq!(complete(&mut codex), vec![Event::TurnEnded(TurnEnd::Done)]);
    }
    codex.compact();
    let (events, _) = feed(&mut codex, r#"{"id":6,"error":{"code":-1,"message":"busy"}}"#);
    assert_eq!(events, vec![Event::TurnEnded(TurnEnd::Failed("busy".into()))]);
    assert_eq!(values(codex.user("next"))[0]["method"], "turn/start", "the thread goes on");
}

#[test]
fn a_compaction_before_the_thread_waits_for_it() {
    let mut codex = Codex::new(None);
    codex.open();
    assert!(codex.compact().is_empty(), "no process ready");
    feed(&mut codex, r#"{"id":1,"result":{}}"#);
    let (_, lines) = feed(&mut codex, r#"{"id":3,"result":{"thread":{"id":"t1"},"model":"m1"}}"#);
    assert_eq!(lines, vec![json!({"id": 4, "method": "thread/compact/start", "params": {"threadId": "t1"}})]);

    let mut codex = Codex::new(None);
    codex.open();
    codex.compact();
    feed(&mut codex, r#"{"id":1,"result":{}}"#);
    let (events, _) = feed(&mut codex, r#"{"id":3,"error":{"code":-1,"message":"no thread"}}"#);
    assert_eq!(events, vec![Event::TurnEnded(TurnEnd::Failed("no thread".into()))], "ended once");
}

#[test]
fn pictures_are_local_images_with_the_absolute_path() {
    let mut codex = ready();
    let image = |path: &str| Image { path: path.into(), mime: "image/png", bytes: Vec::new() };
    let lines = values(codex.user_with("Look", &[image("/pictures/a.png"), image("b.png")]));
    assert_eq!(
        lines[0]["params"]["input"],
        json!([
            {"type": "localImage", "path": "/pictures/a.png"},
            {"type": "localImage", "path": Path::new("/vault").join("b.png").to_string_lossy()},
            {"type": "text", "text": "Look"},
        ])
    );
}

fn picture_bytes(id: &str) -> Event {
    let bytes = crate::picture::TEST_PNG.to_vec();
    Event::Picture { id: id.into(), picture: crate::Picture::Bytes { mime: "image/png".into(), bytes } }
}

fn png_base64() -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(crate::picture::TEST_PNG)
}

fn completed(item: &Value) -> Vec<Event> {
    let mut codex = ready();
    let line = json!({"method": "item/completed", "params": {"threadId": "t1", "item": item}});
    feed(&mut codex, &line.to_string()).0
}

#[test]
fn pictures_of_items_come_before_the_step_is_done() {
    let done = |id: &str| Event::StepDone { id: id.into(), ok: true, change: None };
    let file = |id: &str, path: &str| Event::Picture { id: id.into(), picture: crate::Picture::File(path.into()) };
    assert_eq!(
        completed(&json!({"type": "imageView", "id": "v", "path": "/v/a.png"})),
        vec![file("v", "/v/a.png"), done("v")]
    );
    assert_eq!(
        completed(
            &json!({"type": "imageGeneration", "id": "g", "status": "completed", "savedPath": "/d/g.png", "result": "x"})
        ),
        vec![file("g", "/d/g.png"), done("g")]
    );
    assert_eq!(
        completed(
            &json!({"type": "imageGeneration", "id": "g", "status": "completed", "savedPath": null, "result": png_base64()})
        ),
        vec![picture_bytes("g"), done("g")]
    );
    let mcp = json!({"type": "mcpToolCall", "id": "m", "tool": "shot", "status": "completed", "result": {"content": [
        {"type": "text", "text": "seen"}, {"type": "image", "data": png_base64(), "mimeType": "image/png"},
        {"type": "image", "data": "no base64!"}]}});
    assert_eq!(
        completed(&mcp),
        vec![Event::Output { id: "m".into(), text: "seen".into() }, picture_bytes("m"), done("m")],
        "a text beside a picture still gives its output; a wrong one is left out"
    );
    let dynamic = json!({"type": "dynamicToolCall", "id": "d", "tool": "shot", "status": "completed", "contentItems": [
        {"type": "inputText", "text": "seen"}, {"type": "inputImage", "imageUrl": format!("data:image/png;base64,{}", png_base64())}]});
    assert_eq!(completed(&dynamic), vec![picture_bytes("d"), done("d")]);
    let many: Vec<Value> = (0..11).map(|_| json!({"type": "image", "data": png_base64()})).collect();
    let events = completed(&json!({"type": "mcpToolCall", "id": "m", "result": {"content": many}}));
    assert_eq!(events.len(), 12, "every picture and the end of the step");
    let text = json!([{"type": "image", "data": "aGVsbG8="}]);
    assert_eq!(completed(&json!({"type": "mcpToolCall", "id": "m", "result": {"content": text}})), vec![done("m")]);
}
