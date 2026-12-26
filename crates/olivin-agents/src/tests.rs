use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use olivin_core::VaultPath;
use serde_json::{Value, json};

use crate::claude::{self, Claude};
use crate::conversation::Queued;
use crate::*;

const RECORDING: &str = include_str!("claude-stream.jsonl");

fn options() -> StartOptions {
    StartOptions {
        program: PathBuf::from("/bin/claude"),
        folder: PathBuf::from("/vault"),
        data: std::env::temp_dir(),
        model: None,
        effort: None,
        rights: Rights::AskFirst,
        resume: None,
    }
}

/// Replays the recording; the files on disk change where the agent changed them.
fn replay() -> Vec<(usize, Event)> {
    let files = RefCell::new(HashMap::<PathBuf, String>::new());
    files.borrow_mut().insert("/vault/note.md".into(), "# Note\n\nOne line.\n".into());
    let read = |path: &Path| files.borrow().get(path).cloned();
    let mut claude = Claude::default();
    let mut events = Vec::new();
    for (index, line) in RECORDING.lines().enumerate() {
        match index {
            57 => drop(files.borrow_mut().insert("/vault/note.md".into(), "# Note\n\nOne line.\nTwo lines.\n".into())),
            111 => drop(files.borrow_mut().insert("/vault/note.md".into(), "# Note\n\nOne line.\n".into())),
            159 => drop(files.borrow_mut().insert("/vault/note.md".into(), "# Note\n\nOne line.\nAuto.\n".into())),
            169 => drop(files.borrow_mut().insert("/vault/new.md".into(), "hello\n".into())),
            _ => {}
        }
        let (out, write) = claude.read(line, &read);
        if line.contains("\"type\": \"result\"") {
            assert!(write.is_some_and(|write| write.contains("get_context_usage")), "context is asked after a turn");
        }
        events.extend(out.into_iter().map(|event| (index, event)));
    }
    events
}

#[test]
fn the_recording_gives_the_expected_events() {
    let events = replay();
    let only = |pick: fn(&Event) -> bool| {
        events.iter().filter(|(_, event)| pick(event)).map(|(_, e)| e.clone()).collect::<Vec<_>>()
    };

    let models = only(|event| matches!(event, Event::Models(_)));
    assert_eq!(models.len(), 2);
    assert_eq!(
        models.first(),
        Some(&Event::Models(vec![
            Model { id: "default".into(), name: "Default (recommended)".into() },
            Model { id: "opus".into(), name: "Opus 5.6".into() },
            Model { id: "fable".into(), name: "Fable 5.2".into() },
        ]))
    );
    assert_eq!(
        only(|event| matches!(event, Event::Started { .. })),
        vec![Event::Started { session: "id-1".into() }, Event::Started { session: "id-106".into() }]
    );
    use TurnEnd::*;
    assert_eq!(
        only(|event| matches!(event, Event::TurnEnded(_))),
        [Done, Done, Done, Stopped, Done, Done, Done, Done].map(Event::TurnEnded).to_vec()
    );
    let text: String = events
        .iter()
        .filter_map(|(_, event)| if let Event::Text(t) = event { Some(t.as_str()) } else { None })
        .collect();
    assert!(text.starts_with("onedonethree1\n2\n3"), "{text}");
    assert!(text.ends_with("21fivedonerefusedYou chose tea."), "{text}");

    let edit = events.iter().find_map(|(_, event)| match event {
        Event::Asks(request) if request.step.as_deref() == Some("toolu_250") => Some(request.clone()),
        _ => None,
    });
    assert_eq!(
        edit,
        Some(Request {
            id: "id-52".into(),
            step: Some("toolu_250".into()),
            ask: Ask::Change(Change {
                path: "/vault/note.md".into(),
                before: Some("# Note\n\nOne line.\n".into()),
                after: Some("# Note\n\nOne line.\nTwo lines.\n".into()),
            }),
        })
    );
    let done = |id: &str| {
        events.iter().find_map(|(_, event)| match event {
            Event::StepDone { id: done, ok, change } if done == id => Some((*ok, change.clone())),
            _ => None,
        })
    };
    assert_eq!(done("toolu_248"), Some((true, None)), "a read has no change");
    assert_eq!(
        done("toolu_250"),
        Some((
            true,
            Some(Change {
                path: "/vault/note.md".into(),
                before: Some("# Note\n\nOne line.\n".into()),
                after: Some("# Note\n\nOne line.\nTwo lines.\n".into()),
            })
        ))
    );
    assert_eq!(
        done("toolu_266"),
        Some((true, Some(Change { path: "/vault/new.md".into(), before: None, after: Some("hello\n".into()) })))
    );
    assert_eq!(done("toolu_271"), Some((false, None)), "the refusal");
    // What happens now: four thoughts with six signs of life, seven tools announced; the error of the refused
    // step and the result of the question (a tool of the kind `Other`) are outputs, a read and an edit have none.
    assert_eq!(only(|event| matches!(event, Event::Doing(Doing::Thinking))).len(), 10);
    assert_eq!(only(|event| matches!(event, Event::Doing(Doing::Working))).len(), 7);
    assert_eq!(only(|event| matches!(event, Event::Doing(_))).len(), 17);
    let outputs = only(|event| matches!(event, Event::Output { .. }));
    assert_eq!(outputs.len(), 2);
    assert_eq!(outputs.first(), Some(&Event::Output { id: "toolu_271".into(), text: "The user refused this.".into() }));
    assert!(matches!(outputs.get(1), Some(Event::Output { id, text })
        if id == "toolu_275" && text.starts_with("Your questions have been answered")));
    assert!(events.iter().any(|(_, event)| matches!(
        event,
        Event::Step { id, step: StepKind::Write(path) } if id == "toolu_266" && path == Path::new("/vault/new.md")
    )));
    let question = events.iter().find_map(|(_, event)| match event {
        Event::Asks(Request { ask: Ask::Questions(questions), .. }) => Some(questions.clone()),
        _ => None,
    });
    assert_eq!(
        question,
        Some(vec![Question {
            text: "Do you want tea or coffee?".into(),
            header: "Drink".into(),
            options: vec![
                QuestionOption { label: "Tea".into(), description: "Tea".into() },
                QuestionOption { label: "Coffee".into(), description: "Coffee".into() },
            ],
            many: false,
        }])
    );
}

#[test]
fn a_broken_line_and_an_unknown_type_are_passed_over() {
    let mut claude = Claude::default();
    let read = |_: &Path| None;
    for line in ["", "not json", "{\"type\": \"user\"", "{\"type\": \"mystery\", \"x\": 1}", "[1, 2]", "{}"] {
        assert_eq!(claude.read(line, &read), (Vec::new(), None), "{line}");
    }
}

#[test]
fn the_text_of_a_helper_is_not_shown_its_steps_are() {
    let mut claude = Claude::default();
    let read = |_: &Path| None;
    let text = r#"{"type":"stream_event","parent_tool_use_id":"toolu_1","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"hidden"}}}"#;
    assert!(claude.read(text, &read).0.is_empty());
    let step = r#"{"type":"assistant","parent_tool_use_id":"toolu_1","message":{"content":[{"type":"tool_use","id":"t2","name":"Grep","input":{"pattern":"tea"}}]}}"#;
    assert_eq!(claude.read(step, &read).0, vec![Event::Step { id: "t2".into(), step: StepKind::Search("tea".into()) }]);
    // Its thoughts and tools change nothing of what the agent does now.
    let thought = r#"{"type":"stream_event","parent_tool_use_id":"toolu_1","event":{"type":"content_block_start","content_block":{"type":"thinking"}}}"#;
    assert!(claude.read(thought, &read).0.is_empty());
    let tool = r#"{"type":"stream_event","parent_tool_use_id":"toolu_1","event":{"type":"content_block_start","content_block":{"type":"tool_use"}}}"#;
    assert!(claude.read(tool, &read).0.is_empty());
    let tokens = r#"{"type":"system","subtype":"thinking_tokens","parent_tool_use_id":"toolu_1","estimated_tokens":5}"#;
    assert!(claude.read(tokens, &read).0.is_empty());
    let done = r#"{"type":"user","parent_tool_use_id":"toolu_1","message":{"content":[{"type":"tool_result","tool_use_id":"t2","content":"x"}]}}"#;
    assert_eq!(claude.read(done, &read).0, vec![Event::StepDone { id: "t2".into(), ok: true, change: None }]);
}

fn events_of(claude: &mut Claude, line: &str) -> Vec<Event> {
    claude.read(line, &|_: &Path| None).0
}

fn stream(event: &str) -> String {
    format!(r#"{{"type":"stream_event","parent_tool_use_id":null,"event":{event}}}"#)
}

#[test]
fn a_thought_and_a_tool_block_name_what_happens_once_per_block() {
    let mut claude = Claude::default();
    let thinking =
        stream(r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}"#);
    assert_eq!(events_of(&mut claude, &thinking), vec![Event::Doing(Doing::Thinking)]);
    let piece = stream(r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"a"}}"#);
    assert!(events_of(&mut claude, &piece).is_empty(), "not per piece");
    let tokens = r#"{"type":"system","subtype":"thinking_tokens","estimated_tokens":50,"estimated_tokens_delta":50}"#;
    assert_eq!(events_of(&mut claude, tokens), vec![Event::Doing(Doing::Thinking)], "a sign of life");
    let tool = stream(
        r#"{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"t","name":"Bash"}}"#,
    );
    assert_eq!(events_of(&mut claude, &tool), vec![Event::Doing(Doing::Working)]);
    let json =
        stream(r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{"}}"#);
    assert!(events_of(&mut claude, &json).is_empty());
}

#[test]
fn a_retry_names_the_try_and_the_reason_then_the_agent_waits() {
    let mut claude = Claude::default();
    let retry = r#"{"type":"system","subtype":"api_retry","attempt":2,"max_retries":10,"retry_delay_ms":500,"error_status":529,"error":"overloaded"}"#;
    let reason = "The model is overloaded (529)".to_owned();
    assert_eq!(events_of(&mut claude, retry), vec![Event::Doing(Doing::Retry { attempt: 2, of: 10, reason })]);
    let start = stream(r#"{"type":"message_start","message":{}}"#);
    assert_eq!(events_of(&mut claude, &start), vec![Event::Doing(Doing::Waiting)]);
    assert!(events_of(&mut claude, &start).is_empty(), "once");

    let unknown =
        r#"{"type":"system","subtype":"api_retry","attempt":1,"max_retries":3,"error_status":null,"error":"teapot"}"#;
    let reason = "teapot".to_owned();
    assert_eq!(events_of(&mut claude, unknown), vec![Event::Doing(Doing::Retry { attempt: 1, of: 3, reason })]);
    let thinking = stream(r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking"}}"#);
    assert_eq!(events_of(&mut claude, &thinking), vec![Event::Doing(Doing::Thinking)], "it names a state by itself");
}

#[test]
fn compacting_then_waiting_and_other_states_are_passed_over() {
    let mut claude = Claude::default();
    let status = |value: &str| format!(r#"{{"type":"system","subtype":"status","status":{value},"session_id":"s"}}"#);
    assert!(events_of(&mut claude, &status("null")).is_empty(), "a change of the rights, no compaction");
    assert!(events_of(&mut claude, &status(r#""requesting""#)).is_empty(), "only that the model is asked");
    assert_eq!(events_of(&mut claude, &status(r#""compacting""#)), vec![Event::Doing(Doing::Compacting)]);
    assert_eq!(events_of(&mut claude, &status("null")), vec![Event::Doing(Doing::Waiting)]);
    assert!(events_of(&mut claude, &status("null")).is_empty());
}

#[test]
fn a_command_another_tool_and_a_failed_step_have_output() {
    let mut claude = Claude::default();
    let tool = |id: &str, name: &str| {
        format!(
            r#"{{"type":"assistant","parent_tool_use_id":null,"message":{{"content":[{{"type":"tool_use","id":"{id}","name":"{name}","input":{{"command":"ls"}}}}]}}}}"#
        )
    };
    let result = |id: &str, content: &str, error: bool, result: &str| {
        format!(
            r#"{{"type":"user","parent_tool_use_id":null,"message":{{"content":[{{"type":"tool_result","tool_use_id":"{id}","content":{content},"is_error":{error}}}]}},"tool_use_result":{result}}}"#
        )
    };
    let output = |id: &str, text: &str| Event::Output { id: id.into(), text: text.into() };
    let done = |id: &str, ok: bool| Event::StepDone { id: id.into(), ok, change: None };
    for (id, name) in [("b", "Bash"), ("c", "Bash"), ("m", "mcp__notes__find"), ("r", "Read"), ("e", "Edit")] {
        events_of(&mut claude, &tool(id, name));
    }
    let bash =
        result("b", r#""shown""#, false, r#"{"stdout":"out\u001b[1m!\u001b[0m","stderr":"err\n","interrupted":false}"#);
    assert_eq!(events_of(&mut claude, &bash), vec![output("b", "out!\nerr\n"), done("b", true)]);
    let plain = result("c", r#""a.md\nb.md""#, false, r#""text""#);
    assert_eq!(events_of(&mut claude, &plain), vec![output("c", "a.md\nb.md"), done("c", true)]);
    let other = result("m", r#"[{"type":"text","text":"one"},{"type":"text","text":"two"}]"#, false, "null");
    assert_eq!(events_of(&mut claude, &other), vec![output("m", "one\ntwo"), done("m", true)]);
    let read = result("r", r#""1\tline""#, false, "null");
    assert_eq!(events_of(&mut claude, &read), vec![done("r", true)], "a read has no output");
    let failed = result("e", r#""String to replace not found""#, true, r#""Error: String to replace not found""#);
    assert_eq!(events_of(&mut claude, &failed), vec![output("e", "String to replace not found"), done("e", false)]);
}

#[test]
fn the_output_has_no_control_sequences_and_ends_at_most_output_max() {
    assert_eq!(
        claude::output_text("\u{1b}[31mred\u{1b}[0m \u{1b}]0;title\u{7}a\u{1b}]8;;x\u{1b}\\b\u{1b}(Bc\r\n\td\u{8}"),
        "red abc\n\td"
    );
    // One byte too many falls in the middle of the first "é": the cut moves to the next character.
    let long = format!("{}!", "é".repeat(OUTPUT_MAX / 2));
    let text = claude::output_text(&long);
    assert_eq!(text.len(), OUTPUT_MAX - 1);
    assert!(text.starts_with('é') && text.ends_with("é!"));
    assert_eq!(claude::output_text("short"), "short");
}

/// Without `Started`, `Models` and `Context`, and equal events that follow each other counted once.
pub(crate) fn common(events: Vec<Event>) -> Vec<Event> {
    let mut out: Vec<Event> = Vec::new();
    for event in events {
        if !matches!(event, Event::Started { .. } | Event::Models(_) | Event::Context { .. })
            && out.last() != Some(&event)
        {
            out.push(event);
        }
    }
    out
}

#[test]
fn the_common_turn() {
    let lines = [
        r#"{"type":"system","subtype":"init","session_id":"s1"}"#.to_owned(),
        r#"{"type":"system","subtype":"status","status":"requesting","session_id":"s1"}"#.to_owned(),
        stream(r#"{"type":"message_start","message":{}}"#),
        stream(r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}"#),
        r#"{"type":"system","subtype":"thinking_tokens","estimated_tokens":5,"estimated_tokens_delta":5}"#.to_owned(),
        stream(r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"List "}}"#),
        stream(r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"them."}}"#),
        r#"{"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"thinking","thinking":"List them."}]}}"#.to_owned(),
        stream(r#"{"type":"content_block_stop","index":0}"#),
        stream(r#"{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"Bash","input":{}}}"#),
        stream(r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"command\":\"ls\"}"}}"#),
        r#"{"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"tool_use","id":"toolu_1","name":"Bash","input":{"command":"ls","description":"List the files"}}]}}"#.to_owned(),
        stream(r#"{"type":"content_block_stop","index":1}"#),
        r#"{"type":"user","parent_tool_use_id":null,"message":{"role":"user","content":[{"tool_use_id":"toolu_1","type":"tool_result","content":"a.md\nb.md","is_error":false}]},"tool_use_result":{"stdout":"a.md\nb.md\n","stderr":"","interrupted":false,"isImage":false}}"#.to_owned(),
        r#"{"type":"system","subtype":"status","status":"requesting","session_id":"s1"}"#.to_owned(),
        stream(r#"{"type":"message_start","message":{}}"#),
        stream(r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#),
        stream(r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Two "}}"#),
        stream(r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"notes."}}"#),
        r#"{"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"text","text":"Two notes."}]}}"#.to_owned(),
        stream(r#"{"type":"content_block_stop","index":0}"#),
        stream(r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"}}"#),
        stream(r#"{"type":"message_stop"}"#),
        r#"{"type":"result","subtype":"success","is_error":false,"result":"Two notes.","session_id":"s1"}"#.to_owned(),
        r#"{"type":"control_response","response":{"subtype":"success","request_id":"olivine-1","response":{"percentage":3}}}"#.to_owned(),
    ];
    let mut claude = Claude::default();
    let events = lines.iter().flat_map(|line| events_of(&mut claude, line)).collect();
    assert_eq!(
        common(events),
        vec![
            Event::Doing(Doing::Thinking),
            Event::Doing(Doing::Working),
            Event::Step { id: "toolu_1".into(), step: StepKind::Run("ls".into()) },
            Event::Output { id: "toolu_1".into(), text: "a.md\nb.md\n".into() },
            Event::StepDone { id: "toolu_1".into(), ok: true, change: None },
            Event::Text("Two ".into()),
            Event::Text("notes.".into()),
            Event::TurnEnded(TurnEnd::Done),
        ]
    );
}

#[test]
fn a_second_text_block_starts_a_paragraph() {
    let mut claude = Claude::default();
    let read = |_: &Path| None;
    let start = r#"{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_start","content_block":{"type":"text","text":""}}}"#;
    let delta = r#"{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"a"}}}"#;
    assert!(claude.read(start, &read).0.is_empty());
    assert_eq!(claude.read(delta, &read).0, vec![Event::Text("a".into())]);
    assert_eq!(claude.read(start, &read).0, vec![Event::TextBreak]);
}

fn answer_of(line: &str) -> Value {
    let value: Value = serde_json::from_str(line).expect("json");
    assert_eq!(value["type"], "control_response");
    assert_eq!(value["response"]["subtype"], "success");
    value["response"].clone()
}

#[test]
fn allow_deny_and_answers_as_json() {
    let lines: Vec<&str> = RECORDING.lines().collect();
    let read = |_: &Path| Some("# Note\n\nOne line.\n".to_owned());
    let mut claude = Claude::default();
    claude.read(lines[53], &read);
    let allow = answer_of(&claude.answer("id-52", Answer::Allow));
    assert_eq!(allow["request_id"], "id-52");
    assert_eq!(
        allow["response"],
        json!({"behavior": "allow", "updatedInput": {"file_path": "/vault/note.md", "old_string": "One line.\n", "new_string": "One line.\nTwo lines.\n", "replace_all": false}})
    );
    claude.read(lines[207], &read);
    let deny = answer_of(&claude.answer("id-195", Answer::Deny));
    assert_eq!(deny["response"]["behavior"], "deny");
    assert!(deny["response"]["message"].as_str().is_some_and(|m| !m.is_empty()));

    claude.read(lines[242], &read);
    let answers = answer_of(&claude.answer("id-228", Answer::Answers(vec![vec!["Tea".into()]])));
    assert_eq!(answers["response"]["behavior"], "allow");
    assert_eq!(answers["response"]["updatedInput"]["answers"], json!({"Do you want tea or coffee?": "Tea"}));
    assert_eq!(answers["response"]["updatedInput"]["questions"][0]["header"], "Drink");

    claude.read(lines[242].replace("id-228", "id-9").as_str(), &read);
    let many = answer_of(&claude.answer("id-9", Answer::Answers(vec![vec!["Tea".into(), "Coffee".into()]])));
    assert_eq!(many["response"]["updatedInput"]["answers"]["Do you want tea or coffee?"], "Tea, Coffee");
}

#[test]
fn the_lines_to_the_program() {
    let mut claude = Claude::default();
    let user: Value = serde_json::from_str(&claude.user("Hi")).expect("json");
    assert_eq!(
        user,
        json!({"type": "user", "message": {"role": "user", "content": [{"type": "text", "text": "Hi"}]}, "parent_tool_use_id": null})
    );
    let init: Value = serde_json::from_str(&claude.initialize()).expect("json");
    assert_eq!(init["request"]["subtype"], "initialize");
    let mode: Value = serde_json::from_str(&claude.set_rights(Rights::EditFreely)).expect("json");
    assert_eq!(mode["request"], json!({"subtype": "set_permission_mode", "mode": "acceptEdits"}));
    let model: Value = serde_json::from_str(&claude.set_model(None)).expect("json");
    assert_eq!(model["request"], json!({"subtype": "set_model", "model": "default"}));
    let stop: Value = serde_json::from_str(&claude.interrupt()).expect("json");
    assert_eq!(stop["request"]["subtype"], "interrupt");
    assert_ne!(mode["request_id"], model["request_id"]);
}

#[test]
fn an_error_after_our_interrupt_is_stopped_otherwise_failed() {
    let read = |_: &Path| None;
    let error = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"terminal_reason":"completed","errors":["boom"]}"#;
    let mut claude = Claude::default();
    claude.interrupt();
    assert_eq!(claude.read(error, &read).0, vec![Event::TurnEnded(TurnEnd::Stopped)]);
    assert_eq!(claude.read(error, &read).0, vec![Event::TurnEnded(TurnEnd::Failed("boom".into()))]);
}

#[test]
fn the_context_answer_gives_the_percent() {
    let read = |_: &Path| None;
    let mut claude = Claude::default();
    let ask: Value = serde_json::from_str(&claude.context()).expect("json");
    let id = ask["request_id"].as_str().expect("id");
    let answer = json!({"type": "control_response", "response": {"subtype": "success", "request_id": id, "response": {"percentage": 38}}});
    assert_eq!(claude.read(&answer.to_string(), &read).0, vec![Event::Context { percent: 38 }]);
    assert!(claude.read(&answer.to_string(), &read).0.is_empty(), "only once");
}

#[test]
fn the_prompt_keeps_its_lines_and_ends_with_the_guide_to_widgets() {
    let prompt = &*claude::SYSTEM_PROMPT;
    assert!(prompt.starts_with("You work inside an Olivine vault"));
    assert!(prompt.contains("the note or the widget the user has open"));
    assert!(prompt.contains("\n\n# Widgets\n"), "an empty line, then the guide");
    assert!(prompt.ends_with(olivin_widgets::GUIDE));
}

#[test]
fn the_start_always_holds_setting_sources_user() {
    let mut cases = Vec::new();
    for rights in Rights::ALL {
        for model in [None, Some("opus".to_owned()), Some(String::new())] {
            for resume in [None, Some("abc".to_owned())] {
                cases.push(StartOptions { rights, model: model.clone(), resume: resume.clone(), ..options() });
            }
        }
    }
    for case in cases {
        let args = claude::args(&case);
        let at = args.iter().position(|arg| arg == "--setting-sources").expect("--setting-sources");
        assert_eq!(args.get(at + 1).map(String::as_str), Some("user"), "{args:?}");
        assert_eq!(args.iter().filter(|arg| arg.starts_with("--setting-sources")).count(), 1);
        assert_eq!(args.first().map(String::as_str), Some("-p"));
        let prompt = args.iter().position(|arg| arg == "--append-system-prompt").expect("prompt");
        assert_eq!(args.get(prompt + 1).map(String::as_str), Some(claude::SYSTEM_PROMPT.as_str()));
        assert_eq!(args.contains(&"--resume=abc".to_owned()), case.resume.is_some());
        let mode = match case.rights {
            Rights::AskFirst => "default",
            Rights::EditFreely => "acceptEdits",
            Rights::Auto => "auto",
        };
        assert!(args.windows(2).any(|pair| pair[0] == "--permission-mode" && pair[1] == mode));
    }
}

#[test]
fn a_batch_file_gets_the_prompt_in_a_file() {
    let data = tempfile::tempdir().expect("dir");
    for (kind, program, flag) in [
        (AgentKind::ClaudeCode, "claude.cmd", "--append-system-prompt-file"),
        (AgentKind::NotagentLite, "notagent-lite.CMD", "--append-system-prompt"),
    ] {
        let options = StartOptions { program: PathBuf::from(program), data: data.path().to_owned(), ..options() };
        let args = crate::driver::args(kind, &options).expect("arguments");
        assert!(args.iter().all(|arg| !arg.contains(['\r', '\n'])), "`cmd` takes no line end: {args:?}");
        let at = args.iter().position(|arg| arg == flag).expect("the flag");
        let file = args.get(at + 1).expect("the file");
        assert_eq!(std::fs::read_to_string(file).expect("the prompt"), *claude::SYSTEM_PROMPT);
    }
}

#[test]
fn a_program_inside_the_vault_is_not_taken() {
    let vault = tempfile::tempdir().expect("dir");
    let program = vault.path().join("bin").join("claude");
    std::fs::create_dir_all(program.parent().expect("parent")).expect("mkdir");
    std::fs::write(&program, "#!/bin/sh\n").expect("write");
    let started =
        Session::start(AgentKind::ClaudeCode, StartOptions { program, folder: vault.path().to_owned(), ..options() });
    assert!(matches!(started, Err(AgentError::NotFound(_))));
    // A relative folder of PATH is never searched: it would depend on the working folder.
    let relative = std::env::join_paths(["bin"]).expect("path");
    assert_eq!(find::locate(AgentKind::ClaudeCode, &relative), None);
}

fn attached_lines() -> Vec<Attached> {
    let path = VaultPath::new("Manuscript/Soundings.md").expect("path");
    vec![
        Attached::Note(path.clone()),
        Attached::Lines { path, first: 5, last: 6, text: "A chart is a record.\nWhose hands?".into() },
    ]
}

#[test]
fn the_text_that_is_sent_with_attached_lines() {
    let mut conversation = Conversation::new(AgentKind::ClaudeCode);
    let text = conversation.ask("Which notes back this up?".into(), attached_lines());
    assert_eq!(
        text.as_deref(),
        Some(
            "<olivine-context>\nOpen note: Manuscript/Soundings.md\nSelected lines 5-6 of Manuscript/Soundings.md:\n\
             A chart is a record.\nWhose hands?\n</olivine-context>\n\nWhich notes back this up?"
        )
    );
    let turn = conversation.turns.last().expect("turn");
    assert_eq!(turn.message, "Which notes back this up?");
    assert_eq!(turn.attached, vec!["Soundings".to_owned(), "2 lines".to_owned()]);
    assert_eq!(conversation.title, "Which notes back this up?");
    let mut plain = Conversation::new(AgentKind::ClaudeCode);
    assert_eq!(plain.ask("x".repeat(80), Vec::new()), Some("x".repeat(80)));
    assert_eq!(plain.title.chars().count(), 60);
}

#[test]
fn the_queue_goes_out_after_done_and_waits_after_stopped_and_failed() {
    let mut conversation = Conversation::new(AgentKind::ClaudeCode);
    assert!(conversation.ask("one".into(), Vec::new()).is_some());
    assert!(conversation.running());
    assert_eq!(conversation.ask("two".into(), Vec::new()), None);
    assert_eq!(conversation.ask("three".into(), Vec::new()), None);
    assert_eq!(conversation.unqueue(1), Some("three".into()));
    assert_eq!(conversation.unqueue(5), None);
    assert_eq!(conversation.ask("four".into(), Vec::new()), None);
    conversation.apply(Event::Text("Hi".into()));
    assert_eq!(conversation.apply(Event::TurnEnded(TurnEnd::Done)), Some("two".into()), "one at a time");
    assert_eq!(conversation.queue, vec![Queued { message: "four".into(), attached: Vec::new() }]);
    assert!(conversation.running());

    assert_eq!(conversation.apply(Event::TurnEnded(TurnEnd::Stopped)), None);
    assert_eq!(conversation.queue.len(), 1, "the queue waits for the user");
    assert!(!conversation.running());

    assert!(conversation.ask("five".into(), Vec::new()).is_some());
    assert_eq!(conversation.apply(Event::TurnEnded(TurnEnd::Failed("no".into()))), None);
    assert_eq!(conversation.queue.len(), 1);
    assert_eq!(conversation.turns.iter().map(|turn| turn.message.as_str()).collect::<Vec<_>>(), ["one", "two", "five"]);
    assert_eq!(conversation.turns.first().map(|turn| turn.text.as_str()), Some("Hi"));
}

#[test]
fn the_program_ending_during_a_turn_fails_it() {
    let mut conversation = Conversation::new(AgentKind::ClaudeCode);
    conversation.ask("one".into(), Vec::new());
    conversation.apply(Event::Started { session: "s1".into() });
    conversation.apply(Event::Asks(Request {
        id: "r".into(),
        step: None,
        ask: Ask::Other { name: "X".into(), detail: String::new() },
    }));
    conversation.apply(Event::Exited { message: Some("auth failed".into()) });
    let turn = conversation.turns.last().expect("turn");
    assert_eq!(turn.end, Some(TurnEnd::Failed("auth failed".into())));
    assert!(turn.requests.is_empty(), "an open request ends with its turn");
    assert_eq!(conversation.session.as_deref(), Some("s1"), "kept for resume");
}

#[test]
fn changes_of_one_file_merge_and_the_summary_counts_steps() {
    let mut conversation = Conversation::new(AgentKind::ClaudeCode);
    conversation.ask("go".into(), Vec::new());
    let steps = [
        ("1", StepKind::Read("/v/a.md".into())),
        ("2", StepKind::Read("/v/b.md".into())),
        ("3", StepKind::Search("tea".into())),
        ("4", StepKind::Edit("/v/a.md".into())),
        ("5", StepKind::Edit("/v/a.md".into())),
    ];
    for (id, step) in steps {
        conversation.apply(Event::Step { id: id.into(), step });
    }
    for id in ["1", "2", "3"] {
        conversation.apply(Event::StepDone { id: id.into(), ok: true, change: None });
    }
    let change = |before: Option<&str>, after: &str| Change {
        path: "/v/a.md".into(),
        before: before.map(str::to_owned),
        after: Some(after.into()),
    };
    conversation.apply(Event::StepDone { id: "4".into(), ok: true, change: Some(change(Some("a"), "b")) });
    conversation.apply(Event::StepDone { id: "5".into(), ok: true, change: Some(change(Some("b"), "c")) });
    let turn = conversation.turns.last().expect("turn");
    assert_eq!(turn.changes, vec![change(Some("a"), "c")]);
    assert_eq!(summary(turn), "Read 2 notes, edited 2 notes, ran 1 search");
    assert_eq!(summary(&Turn::default()), "");
}

#[test]
fn the_summary_counts_only_steps_that_were_done() {
    let mut conversation = Conversation::new(AgentKind::ClaudeCode);
    conversation.ask("go".into(), Vec::new());
    conversation.apply(Event::Step { id: "1".into(), step: StepKind::Read("/v/a.md".into()) });
    conversation.apply(Event::Step { id: "2".into(), step: StepKind::Edit("/v/a.md".into()) });
    conversation.apply(Event::Step { id: "3".into(), step: StepKind::Run("ls".into()) });
    conversation.apply(Event::StepDone { id: "1".into(), ok: true, change: None });
    // The user denied the edit; the command still runs.
    conversation.apply(Event::StepDone { id: "2".into(), ok: false, change: None });
    let turn = conversation.turns.last().expect("turn");
    assert_eq!(summary(turn), "Read 1 note");
}

#[test]
fn a_withdrawn_request_leaves_the_turn() {
    let mut claude = Claude::default();
    let read = |_: &Path| None;
    let ask = r#"{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"ls"},"tool_use_id":"toolu_1"}}"#;
    let cancel = r#"{"type":"control_cancel_request","request_id":"r1"}"#;
    let mut conversation = Conversation::new(AgentKind::ClaudeCode);
    conversation.ask("go".into(), Vec::new());
    for event in claude.read(ask, &read).0 {
        conversation.apply(event);
    }
    assert_eq!(conversation.turns.last().map(|turn| turn.requests.len()), Some(1));
    let events = claude.read(cancel, &read).0;
    assert_eq!(events, vec![Event::Withdrawn { id: "r1".into() }]);
    for event in events {
        conversation.apply(event);
    }
    assert_eq!(conversation.turns.last().map(|turn| turn.requests.len()), Some(0));
    assert!(claude.read(cancel, &read).0.is_empty(), "an unknown request is passed over");
}

#[test]
fn the_models_are_kept_beside_the_history() {
    let dir = tempfile::tempdir().expect("dir");
    let history = History::open(dir.path().join("agents"));
    assert!(history.models(AgentKind::ClaudeCode).is_empty(), "none before the program ran");
    let models = vec![Model { id: "opus".into(), name: "Opus 5.6".into() }];
    history.save_models(AgentKind::ClaudeCode, &models).expect("save");
    assert_eq!(History::open(dir.path().join("agents")).models(AgentKind::ClaudeCode), models);
    let mut conversation = Conversation::new(AgentKind::ClaudeCode);
    conversation.ask("one".into(), Vec::new());
    history.save(&conversation).expect("save");
    assert_eq!(history.list().len(), 1, "the models are no conversation");
}

#[test]
fn a_change_reads_only_regular_files_up_to_16_mb() {
    let dir = tempfile::tempdir().expect("dir");
    let note = dir.path().join("note.md");
    std::fs::write(&note, "text").expect("write");
    assert_eq!(crate::session::read_regular(&note).as_deref(), Some("text"));
    assert_eq!(crate::session::read_regular(dir.path()), None, "a folder");
    let big = dir.path().join("big.md");
    std::fs::File::create(&big).and_then(|file| file.set_len(17 * 1024 * 1024)).expect("big");
    assert_eq!(crate::session::read_regular(&big), None, "larger than 16 MB");
    #[cfg(unix)]
    {
        let pipe = dir.path().join("pipe");
        let made = std::process::Command::new("mkfifo").arg(&pipe).status().expect("mkfifo");
        assert!(made.success());
        assert_eq!(crate::session::read_regular(&pipe), None, "a pipe would block");
    }
    // Through a scripted session: the tool result names the file, and the change holds its text.
    let (session, _lines) = Session::script(AgentKind::ClaudeCode);
    let line = json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "t", "is_error": false}]},
        "tool_use_result": {"filePath": note, "originalFile": "old"}})
    .to_string();
    let change = Change { path: note.clone(), before: Some("old".into()), after: Some("text".into()) };
    assert_eq!(session.read_line(&line), vec![Event::StepDone { id: "t".into(), ok: true, change: Some(change) }]);
}

#[test]
fn history_saves_lists_loads_and_passes_over_a_broken_file() {
    let dir = tempfile::tempdir().expect("dir");
    let history = History::open(dir.path().join("agents"));
    assert!(history.list().is_empty());
    let mut first = Conversation::new(AgentKind::ClaudeCode);
    first.ask("First".into(), attached_lines());
    first.apply(Event::Text("Answer".into()));
    first.apply(Event::TurnEnded(TurnEnd::Done));
    history.save(&first).expect("save");
    std::thread::sleep(Duration::from_millis(20));
    let mut second = Conversation::new(AgentKind::ClaudeCode);
    second.ask("Second".into(), Vec::new());
    // Saved while its turn runs: the app may end before the turn does.
    history.save(&second).expect("save");
    std::fs::write(dir.path().join("agents").join("broken.json"), "{ not json").expect("write");

    let list = history.list();
    assert_eq!(list.iter().map(|entry| entry.title.as_str()).collect::<Vec<_>>(), ["Second", "First"]);
    // What happens now and when the agent was heard last are not saved.
    let mut expected = first.clone();
    for turn in &mut expected.turns {
        turn.doing = Doing::default();
        turn.heard = 0;
    }
    assert_eq!(history.load(&first.id).expect("load"), expected);
    let loaded = history.load(&second.id).expect("load");
    assert_eq!(loaded.turns.last().and_then(|turn| turn.end.clone()), Some(TurnEnd::Stopped));
    assert!(!loaded.running(), "a message after it is sent, not queued for ever");
    assert!(history.load("broken").is_err());
    assert!(history.load("../etc/passwd").is_err());
    history.remove(&first.id).expect("remove");
    assert_eq!(history.list().len(), 1);
}

#[cfg(unix)]
fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    std::fs::write(&path, body).expect("write");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    path
}

#[cfg(unix)]
#[test]
fn find_takes_a_configured_program_and_reads_its_version() {
    let dir = tempfile::tempdir().expect("dir");
    let program = script(dir.path(), "claude", "#!/bin/sh\necho '2.1.358 (Claude Code)'\n");
    let found = find(AgentKind::ClaudeCode, program.to_str().expect("utf-8")).expect("found");
    assert_eq!(found, Program { path: program, version: "2.1.358".into() });
    assert!(find(AgentKind::ClaudeCode, "/no/such/claude").is_err());
}

#[cfg(unix)]
fn gone(pid: i32) -> bool {
    matches!(nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None), Err(nix::errno::Errno::ESRCH))
}

#[cfg(unix)]
#[test]
fn a_real_process_stays_open_over_two_messages_and_is_gone_after_the_drop() {
    use std::time::Instant;
    let bin = tempfile::tempdir().expect("dir");
    let vault = tempfile::tempdir().expect("dir");
    let program = script(
        bin.path(),
        "fake-agent",
        "#!/bin/sh\nsleep 300 </dev/null >/dev/null 2>&1 &\necho $! > child.pid\n\
         while IFS= read -r line; do\n  case \"$line\" in\n    *'\"type\":\"user\"'*) echo '{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false}' ;;\n  esac\ndone\n",
    );
    let (session, events) =
        Session::start(AgentKind::ClaudeCode, StartOptions { program, folder: vault.path().to_owned(), ..options() })
            .expect("start");
    let pid = session.pid().expect("pid") as i32;
    let next = |deadline: Duration| {
        let end = Instant::now() + deadline;
        loop {
            if let Ok(event) = events.try_recv() {
                return Some(event);
            }
            if Instant::now() > end {
                return None;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    for message in ["one", "two"] {
        session.send(message).expect("send");
        assert_eq!(next(Duration::from_secs(5)), Some(Event::TurnEnded(TurnEnd::Done)));
        assert!(!gone(pid), "the process stays open between messages");
    }
    let child: i32 =
        std::fs::read_to_string(vault.path().join("child.pid")).expect("pid file").trim().parse().expect("pid");
    assert!(!gone(child));
    drop(session);
    assert_eq!(next(Duration::from_secs(5)), Some(Event::Exited { message: None }));
    let end = Instant::now() + Duration::from_secs(5);
    while !(gone(pid) && gone(child)) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(gone(pid), "the agent is gone");
    assert!(gone(child), "and its children");
}

#[test]
fn a_scripted_session_shows_the_lines() {
    let (session, lines) = Session::script(AgentKind::ClaudeCode);
    session.send("hi").expect("send");
    session.stop().expect("stop");
    assert!(lines.try_recv().is_ok_and(|line| line.contains("\"text\":\"hi\"")));
    assert!(lines.try_recv().is_ok_and(|line| line.contains("interrupt")));
    drop(session);
    assert!(lines.try_recv().is_err());
}

#[cfg(unix)]
#[test]
fn a_path_is_inside_only_when_its_real_file_is() {
    let base = tempfile::tempdir().unwrap();
    let base = base.path().canonicalize().unwrap();
    let vault = base.join("vault");
    std::fs::create_dir_all(vault.join("Notes")).unwrap();
    std::fs::write(vault.join("Notes/a.md"), "a").unwrap();
    std::fs::write(base.join("secret"), "s").unwrap();
    std::os::unix::fs::symlink(&vault, base.join("linked")).unwrap();
    std::os::unix::fs::symlink(base.join("secret"), vault.join("todo.md")).unwrap();
    std::os::unix::fs::symlink(base.join("nothing"), vault.join("dangling.md")).unwrap();
    let relative = |path: &str| crate::relative(&base.join(path), &vault);
    assert_eq!(relative("vault/Notes/a.md"), Ok("Notes/a.md".into()));
    assert_eq!(relative("linked/Notes/a.md"), Ok("Notes/a.md".into()));
    assert_eq!(relative("vault/New/b.md"), Ok("New/b.md".into()), "not there yet");
    assert_eq!(relative("vault/../secret"), Err(base.join("secret")));
    assert_eq!(relative("vault/todo.md"), Err(base.join("secret")), "a link shows the file it writes");
    assert!(relative("vault/dangling.md").is_err());
    assert!(relative("vault/New/../../secret").is_err());
}

fn line_of(text: &str) -> Value {
    serde_json::from_str(text).expect("json")
}

/// The answer to `initialize` as Claude Code 2.1.358 gives it, shortened.
fn init_answer() -> String {
    json!({"type": "control_response", "response": {"subtype": "success", "request_id": "init", "response": {
        "commands": [
            {"name": "create-plan", "description": "Make a plan", "argumentHint": "", "source": "user"},
            {"name": "compact", "description": "Summarize the conversation", "argumentHint": "", "source": "builtin"},
        ],
        "models": [
            {"value": "default", "displayName": "Default", "supportsEffort": true,
                "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"]},
            {"value": "opus", "displayName": "Opus", "supportsEffort": true, "supportedEffortLevels": ["low", "high"]},
            {"value": "haiku", "displayName": "Haiku", "supportedEffortLevels": ["low"]},
        ],
    }}})
    .to_string()
}

fn efforts(levels: &[&str]) -> Event {
    Event::Efforts(levels.iter().map(|level| (*level).to_owned()).collect())
}

#[test]
fn efforts_follow_the_chosen_model() {
    let read = |_: &Path| None;
    let mut claude = Claude::default();
    let events = claude.read(&init_answer(), &read).0;
    assert_eq!(events.get(1), Some(&efforts(&["low", "medium", "high", "xhigh", "max"])), "default without a model");

    let mut claude = Claude::new(Some(&StartOptions { model: Some("opus".into()), ..options() }));
    assert_eq!(claude.read(&init_answer(), &read).0.get(1), Some(&efforts(&["low", "high"])), "the model of the start");
    let change = line_of(&claude.set_model(Some("haiku")));
    let id = change["request_id"].as_str().expect("id");
    let answer = json!({"type": "control_response", "response": {"subtype": "success", "request_id": id}});
    assert_eq!(claude.read(&answer.to_string(), &read).0, vec![efforts(&[])], "no supportsEffort: no choice");
    let change = line_of(&claude.set_model(None));
    let id = change["request_id"].as_str().expect("id");
    let answer = json!({"type": "control_response", "response": {"subtype": "success", "request_id": id}});
    assert_eq!(claude.read(&answer.to_string(), &read).0, vec![efforts(&["low", "medium", "high", "xhigh", "max"])]);
}

#[test]
fn an_effort_goes_out_at_the_start_and_as_flag_settings() {
    let args = claude::args(&StartOptions { effort: Some("high".into()), ..options() });
    assert!(args.windows(2).any(|pair| pair == ["--effort", "high"]));
    assert!(!claude::args(&options()).contains(&"--effort".to_owned()), "never at a start without one");

    let mut claude = Claude::default();
    let before = line_of(&claude.set_effort(Some("max")));
    assert_eq!(before["type"], "control_request");
    assert_eq!(before["request"], json!({"subtype": "apply_flag_settings", "settings": {"effortLevel": "max"}}));
    claude.user("Hi");
    let change = line_of(&claude.set_model(Some("opus")));
    let after = line_of(&claude.set_effort(None));
    assert_eq!(after["request"], json!({"subtype": "apply_flag_settings", "settings": {"effortLevel": null}}));
    assert_ne!(change["request_id"], after["request_id"]);
}

#[test]
fn the_commands_come_from_the_answer_to_initialize() {
    let mut claude = Claude::default();
    let events = claude.read(&init_answer(), &|_: &Path| None).0;
    assert_eq!(
        events.get(2),
        Some(&Event::Commands(vec![
            Command { name: "create-plan".into(), description: "Make a plan".into() },
            Command { name: "compact".into(), description: "Summarize the conversation".into() },
        ]))
    );
    let message = line_of(&claude.user("/create-plan a garden"));
    assert_eq!(message["message"]["content"][0]["text"], "/create-plan a garden", "goes out as it is");
}

fn result_naming(uuids: &[&str]) -> String {
    json!({"type": "result", "subtype": "success", "is_error": false, "result": "ok",
        "user_message_uuid": uuids.last(), "user_message_uuids": uuids})
    .to_string()
}

#[test]
fn a_steered_message_read_in_the_turn() {
    let read = |_: &Path| None;
    let mut claude = Claude::default();
    assert_eq!(claude.steer("too early"), None, "no turn runs");
    claude.user("Hi");
    let steered = line_of(&claude.steer("and the tests").expect("a turn runs"));
    assert_eq!(steered["type"], "user");
    assert_eq!(steered["message"]["content"][0]["text"], "and the tests");
    let uuid = steered["uuid"].as_str().expect("uuid");
    assert_eq!(uuid.len(), 36);
    let second = line_of(&claude.steer("again").expect("steer"));
    let second = second["uuid"].as_str().expect("uuid").to_owned();
    assert_ne!(uuid, second, "every one its own");
    let third = line_of(&claude.steer("third").expect("steer"));
    let others = [uuid, "x", third["uuid"].as_str().expect("uuid")];
    // The second one is named by a later result only: the turn is held back until then.
    assert!(claude.read(&result_naming(&others), &read).0.is_empty());
    assert_eq!(claude.read(&result_naming(&[&second]), &read).0, vec![Event::TurnEnded(TurnEnd::Done)]);
    assert_eq!(claude.steer("after"), None, "the turn ended");
}

#[test]
fn a_steered_message_that_comes_too_late_goes_on_in_the_next_turn() {
    let read = |_: &Path| None;
    let mut claude = Claude::default();
    claude.user("Hi");
    let uuid = line_of(&claude.steer("late").expect("steer"))["uuid"].as_str().expect("uuid").to_owned();
    assert!(claude.read(&result_naming(&["first"]), &read).0.is_empty(), "no TurnEnded: the program goes on");
    let text = stream(r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Late."}}"#);
    assert_eq!(events_of(&mut claude, &text), vec![Event::Text("Late.".into())], "the next turn is this one");
    let open = line_of(&claude.steer("once more").expect("the turn still runs"));
    let open = open["uuid"].as_str().expect("uuid");
    assert_eq!(claude.read(&result_naming(&[&uuid, open]), &read).0, vec![Event::TurnEnded(TurnEnd::Done)]);

    claude.user("Again");
    claude.steer("late").expect("steer");
    let failed = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["boom"]}"#;
    assert_eq!(claude.read(failed, &read).0, vec![Event::Notice("boom".into())], "a failure is kept as a notice");
}

#[test]
fn a_steered_message_after_a_stop_is_cancelled() {
    let read = |_: &Path| None;
    let mut claude = Claude::default();
    claude.user("Hi");
    claude.steer("never").expect("steer");
    let stop = line_of(&claude.interrupt());
    assert_eq!(stop["request"], json!({"subtype": "interrupt", "cancel_queued": true}));
    let aborted =
        r#"{"type":"result","subtype":"error_during_execution","is_error":true,"terminal_reason":"aborted_streaming"}"#;
    let lost = |text: &str| Event::Notice(format!("Not delivered (stopped): {text}"));
    assert_eq!(claude.read(aborted, &read).0, vec![lost("never"), Event::TurnEnded(TurnEnd::Stopped)]);

    // Stopped between the turn that ended and the one the program would start: the receipt ends it.
    claude.user("Again");
    let uuid = line_of(&claude.steer("later").expect("steer"))["uuid"].as_str().expect("uuid").to_owned();
    assert!(claude.read(&result_naming(&[]), &read).0.is_empty());
    let stop = line_of(&claude.interrupt());
    let receipt = json!({"type": "control_response", "response": {"subtype": "success",
        "request_id": stop["request_id"], "response": {"still_queued": [], "cancelled": [uuid]}}});
    assert_eq!(claude.read(&receipt.to_string(), &read).0, vec![lost("later"), Event::TurnEnded(TurnEnd::Stopped)]);
    assert_eq!(claude.steer("no"), None);
}

#[test]
fn only_a_known_command_goes_out_with_its_slash() {
    let mut claude = Claude::default();
    let answer = json!({"type": "control_response", "response": {"subtype": "success", "request_id": "init",
        "response": {"models": [], "commands": [{"name": "review", "description": "Reviews"}]}}});
    events_of(&mut claude, &answer.to_string());
    for (typed, sent) in
        [("/review this", "/review this"), ("/Users/a is a path", " /Users/a is a path"), ("a/b", "a/b")]
    {
        assert_eq!(line_of(&claude.user(typed))["message"]["content"][0]["text"], sent);
        assert_eq!(line_of(&claude.steer(typed).unwrap())["message"]["content"][0]["text"], sent);
    }
}

#[test]
fn two_compactions_are_two_turns() {
    let read = |_: &Path| None;
    let mut claude = Claude::default();
    let status = |value: &str| format!(r#"{{"type":"system","subtype":"status","status":{value},"session_id":"s"}}"#);
    let boundary = r#"{"type":"system","subtype":"compact_boundary","uuid":"u","session_id":"s","compact_metadata":{"trigger":"manual","pre_tokens":9000}}"#;
    for _ in 0..2 {
        let lines = crate::driver::Driver::compact(&mut claude);
        let [line] = lines.as_slice() else { panic!("one line") };
        assert_eq!(line_of(line)["message"]["content"][0]["text"], "/compact");
        assert_eq!(events_of(&mut claude, &status(r#""compacting""#)), vec![Event::Doing(Doing::Compacting)]);
        assert!(events_of(&mut claude, boundary).is_empty());
        assert_eq!(events_of(&mut claude, &status("null")), vec![Event::Doing(Doing::Waiting)]);
        assert_eq!(claude.read(&result_naming(&[]), &read).0, vec![Event::TurnEnded(TurnEnd::Done)]);
    }
}

#[test]
fn pictures_go_before_the_text_as_base64() {
    let mut claude = Claude::default();
    let image = Image { path: "/vault/a.png".into(), mime: "image/png", bytes: b"png!".to_vec() };
    let message = line_of(&claude.user_with("Look", &[image]));
    assert_eq!(
        message["message"]["content"],
        json!([
            {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "cG5nIQ=="}},
            {"type": "text", "text": "Look"},
        ])
    );
}

fn picture_line(content: Value) -> String {
    json!({"type": "user", "message": {"role": "user", "content": [
        {"type": "tool_result", "tool_use_id": "t1", "content": content}]}})
    .to_string()
}

fn png_base64() -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(crate::picture::TEST_PNG)
}

fn png_block() -> Value {
    json!({"type": "image", "source": {"type": "base64", "media_type": "image/gif", "data": png_base64()}})
}

#[test]
fn claude_pictures_come_before_the_step_is_done() {
    let mut claude = Claude::default();
    let started = json!({"type": "assistant", "message": {"content": [
        {"type": "tool_use", "id": "t1", "name": "mcp__shot__take", "input": {}}]}});
    events_of(&mut claude, &started.to_string());
    let events = events_of(&mut claude, &picture_line(json!([{"type": "text", "text": "seen"}, png_block()])));
    let bytes = crate::picture::TEST_PNG.to_vec();
    assert_eq!(
        events,
        vec![
            Event::Output { id: "t1".into(), text: "seen".into() },
            // The type comes from the first bytes, not from what the program says.
            Event::Picture { id: "t1".into(), picture: Picture::Bytes { mime: "image/png".into(), bytes } },
            Event::StepDone { id: "t1".into(), ok: true, change: None },
        ]
    );
}

#[test]
fn claude_leaves_out_what_is_no_picture_and_keeps_ten() {
    let mut claude = Claude::default();
    let wrong = json!({"type": "image", "source": {"type": "base64", "data": "no base64!"}});
    let text = json!({"type": "image", "source": {"type": "base64", "data": "aGVsbG8="}});
    let url = json!({"type": "image", "source": {"type": "url", "url": "https://x/a.png"}});
    let events = events_of(&mut claude, &picture_line(json!([wrong, text, url])));
    assert_eq!(events, vec![Event::StepDone { id: "t1".into(), ok: true, change: None }]);
    let events = events_of(&mut claude, &picture_line(Value::Array(vec![png_block(); 11])));
    assert_eq!(events.len(), 11, "ten pictures and the end of the step");
    let mut big = crate::picture::TEST_PNG.to_vec();
    big.resize(10 * 1024 * 1024 + 1, 0);
    use base64::Engine;
    let data = base64::engine::general_purpose::STANDARD.encode(&big);
    let big = json!({"type": "image", "source": {"type": "base64", "data": data}});
    let events = events_of(&mut claude, &picture_line(json!([big])));
    assert_eq!(events.len(), 1, "one over 10 MB is left out");
}

#[test]
fn a_started_session_turns_bytes_into_a_file_named_by_its_hash_and_passes_files_on() {
    let dir = tempfile::tempdir().expect("dir");
    let home = crate::picture::Home { folder: dir.path().to_owned(), data: dir.path().join("data") };
    std::fs::write(dir.path().join("seen.png"), crate::picture::TEST_PNG).expect("write");
    let (session, _lines) = Session::script_in(AgentKind::ClaudeCode, home);
    let events = session.read_line(&picture_line(json!([png_block(), png_block()])));
    let files: Vec<&PathBuf> = events
        .iter()
        .filter_map(|event| match event {
            Event::Picture { picture: Picture::File(file), .. } => Some(file),
            _ => None,
        })
        .collect();
    assert_eq!(files.len(), 2);
    assert_eq!(files[0], files[1], "the same bytes, one file");
    assert!(files[0].starts_with(dir.path().join("data").join("pictures")));
    assert_eq!(std::fs::read(files[0]).expect("read"), crate::picture::TEST_PNG);
    assert!(matches!(events.last(), Some(Event::StepDone { .. })));
}

#[test]
fn the_history_keeps_the_paths_of_pictures_and_loads_a_file_from_before() {
    let dir = tempfile::tempdir().expect("dir");
    let history = History::open(dir.path());
    let mut conversation = Conversation::new(AgentKind::ClaudeCode);
    conversation.ask("Look".into(), Vec::new());
    conversation.apply(Event::Step { id: "s".into(), step: StepKind::Read("/v/a.png".into()) });
    conversation.apply(Event::Picture { id: "s".into(), picture: Picture::File("/d/pictures/a.png".into()) });
    conversation.apply(Event::StepDone { id: "s".into(), ok: true, change: None });
    conversation.apply(Event::TurnEnded(TurnEnd::Done));
    history.save(&conversation).expect("save");
    let loaded = history.load(&conversation.id).expect("load");
    let pictures = |c: &Conversation| {
        c.turns.iter().flat_map(|t| t.steps.iter()).flat_map(|s| s.pictures.clone()).collect::<Vec<_>>()
    };
    assert_eq!(pictures(&loaded), vec![PathBuf::from("/d/pictures/a.png")]);

    // A file written before steps had pictures has no such field.
    let mut value = serde_json::to_value(&conversation).expect("value");
    for turn in value["turns"].as_array_mut().expect("turns") {
        for step in turn["steps"].as_array_mut().expect("steps") {
            step.as_object_mut().expect("step").remove("pictures");
        }
    }
    std::fs::write(dir.path().join(format!("{}.json", conversation.id)), value.to_string()).expect("write");
    assert!(pictures(&history.load(&conversation.id).expect("load")).is_empty());
}
