use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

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
fn the_start_always_holds_setting_sources_user() {
    let mut cases = Vec::new();
    for rights in [Rights::AskFirst, Rights::EditFreely] {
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
        assert_eq!(args.get(prompt + 1).map(String::as_str), Some(claude::SYSTEM_PROMPT));
        assert_eq!(args.contains(&"--resume=abc".to_owned()), case.resume.is_some());
        let mode = if case.rights == Rights::AskFirst { "default" } else { "acceptEdits" };
        assert!(args.windows(2).any(|pair| pair[0] == "--permission-mode" && pair[1] == mode));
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
    assert_eq!(history.load(&first.id).expect("load"), first);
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
