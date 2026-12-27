use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant, SystemTime};

use crate::snapshot::Snapshot;
use crate::*;

fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
    let path = dir.join(name);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(&path, text).unwrap();
    path
}

fn change(path: &Path, before: Option<&str>, after: Option<&str>) -> Change {
    Change { path: path.to_owned(), before: before.map(str::to_owned), after: after.map(str::to_owned) }
}

#[test]
fn the_first_look_reports_nothing_later_ones_every_kind_of_change() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let a = write(dir, "a.md", "a\n");
    let gone = write(dir, "Notes/gone.md", "gone\n");
    let old = write(dir, "Notes/old.md", "old\n");
    write(dir, "same.md", "same\n");
    let mut snapshot = Snapshot::look(dir);
    assert_eq!(snapshot.size(), "a\ngone\nold\nsame\n".len());
    assert_eq!(snapshot.look_again(), Vec::new(), "nothing changed");

    write(dir, "a.md", "changed\n");
    let new = write(dir, "Deep/er/new.md", "new\n");
    fs::remove_file(&gone).unwrap();
    let renamed = dir.join("Notes/renamed.md");
    fs::rename(&old, &renamed).unwrap();
    assert_eq!(
        snapshot.look_again(),
        vec![
            change(&new, None, Some("new\n")),
            change(&gone, Some("gone\n"), None),
            change(&old, Some("old\n"), None),
            change(&renamed, None, Some("old\n")),
            change(&a, Some("a\n"), Some("changed\n")),
        ]
    );
    assert_eq!(snapshot.look_again(), Vec::new(), "the look became the state");
}

#[test]
fn the_same_length_with_a_new_time_is_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let a = write(dir.path(), "a.md", "aaaa");
    let mut snapshot = Snapshot::look(dir.path());
    let later = |seconds| SystemTime::now() + Duration::from_secs(seconds);
    fs::write(&a, "bbbb").unwrap();
    fs::File::options().write(true).open(&a).unwrap().set_modified(later(10)).unwrap();
    assert_eq!(snapshot.look_again(), vec![change(&a, Some("aaaa"), Some("bbbb"))]);
    fs::File::options().write(true).open(&a).unwrap().set_modified(later(20)).unwrap();
    assert_eq!(snapshot.look_again(), Vec::new(), "a new time with the same text is no change");
}

#[test]
fn text_files_of_any_size_have_a_change() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let before = "x".repeat(17 * 1024 * 1024);
    let after = "y".repeat(17 * 1024 * 1024);
    let large = write(dir, "large.md", &before);
    let mut snapshot = Snapshot::look(dir);
    fs::write(&large, &after).unwrap();
    assert!(snapshot.look_again() == vec![change(&large, Some(&before), Some(&after))]);
}

#[test]
fn a_folder_with_more_than_256_megabytes_of_text_keeps_every_text() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let part = "x".repeat(1024 * 1024);
    let files: Vec<PathBuf> = (0..260).map(|n| write(dir, &format!("{n:03}.md"), &part)).collect();
    let mut snapshot = Snapshot::look(dir);
    for path in &files {
        fs::write(path, "new").unwrap();
    }
    let changes = snapshot.look_again();
    assert_eq!(changes.len(), files.len());
    assert!(changes.iter().all(|change| change.before.as_ref() == Some(&part)));
}

#[test]
fn binary_and_dot_files_have_no_change() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let binary = dir.join("binary.md");
    fs::write(&binary, [0xff, 0xfe, 0x00]).unwrap();
    write(dir, ".hidden/a.md", "a");
    write(dir, "Notes/.dot.md", "a");
    let mut snapshot = Snapshot::look(dir);
    assert_eq!(snapshot.size(), 0, "no text kept");

    fs::write(&binary, [0xff, 0xfd]).unwrap();
    write(dir, ".hidden/a.md", "b");
    write(dir, ".hidden/new.md", "b");
    write(dir, "Notes/.dot.md", "b");
    assert_eq!(snapshot.look_again(), Vec::new());

    fs::write(&binary, "now text").unwrap();
    assert_eq!(snapshot.look_again(), Vec::new(), "the text before is not known");
    fs::write(&binary, "text again").unwrap();
    assert_eq!(snapshot.look_again(), vec![change(&binary, Some("now text"), Some("text again"))]);
}

#[cfg(unix)]
#[test]
fn links_pipes_and_unreadable_folders_are_passed_over() {
    use std::os::unix::fs::PermissionsExt;
    let outside = tempfile::tempdir().unwrap();
    let target = write(outside.path(), "secret.md", "secret");
    write(outside.path(), "Folder/inner.md", "inner");
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    std::os::unix::fs::symlink(&target, dir.join("link.md")).unwrap();
    std::os::unix::fs::symlink(outside.path().join("Folder"), dir.join("Folder")).unwrap();
    let status = std::process::Command::new("mkfifo").arg(dir.join("pipe.md")).status().unwrap();
    assert!(status.success());
    write(dir, "Closed/kept.md", "kept");
    let mut snapshot = Snapshot::look(dir);
    assert_eq!(snapshot.size(), "kept".len(), "only the file of the vault");

    fs::write(&target, "changed").unwrap();
    write(outside.path(), "Folder/inner.md", "changed");
    write(outside.path(), "Folder/new.md", "new");
    fs::set_permissions(dir.join("Closed"), fs::Permissions::from_mode(0o000)).unwrap();
    let changes = snapshot.look_again();
    fs::set_permissions(dir.join("Closed"), fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(changes, Vec::new(), "a folder that cannot be read is not gone");
}

#[test]
fn saved_before_during_and_after_a_look_is_no_change() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let a = write(dir, "a.md", "a");
    let b = write(dir, "b.md", "b");
    let c = write(dir, "c.md", "c");
    let mut snapshot = Snapshot::look(dir);

    write(dir, "a.md", "typed");
    snapshot.saved(&a, "typed".into());
    assert_eq!(snapshot.look_again(), Vec::new(), "before");

    write(dir, "c.md", "by a command");
    let scan = snapshot.scan(&AtomicBool::new(false)).unwrap();
    write(dir, "b.md", "typed");
    snapshot.saved(&b, "typed".into());
    assert_eq!(snapshot.take(scan), vec![change(&c, Some("c"), Some("by a command"))], "during");
    assert_eq!(snapshot.look_again(), Vec::new());

    let scan = snapshot.scan(&AtomicBool::new(false)).unwrap();
    write(dir, "a.md", "typed again");
    assert_eq!(snapshot.take(scan), Vec::new());
    snapshot.saved(&a, "typed again".into());
    assert_eq!(snapshot.look_again(), Vec::new(), "after: the file is read again and is what was saved");

    snapshot.saved(&dir.join(".hidden/x.md"), "x".into());
    snapshot.saved(Path::new("/elsewhere/x.md"), "x".into());
    assert_eq!(snapshot.look_again(), Vec::new(), "files a look does not see are not taken");
}

#[test]
fn a_change_of_a_tool_is_taken_over_and_a_command_after_it_compares_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let a = write(dir.path(), "a.md", "a");
    let mut snapshot = Snapshot::look(dir.path());
    write(dir.path(), "a.md", "tool");
    let new = write(dir.path(), "new.md", "new");
    snapshot.taken(&change(&a, Some("a"), Some("tool")));
    snapshot.taken(&change(&new, None, Some("new")));
    write(dir.path(), "a.md", "tool and command");
    assert_eq!(snapshot.look_again(), vec![change(&a, Some("tool"), Some("tool and command"))]);
    fs::remove_file(&new).unwrap();
    snapshot.taken(&change(&new, Some("new"), None));
    assert_eq!(snapshot.look_again(), Vec::new(), "a deletion by a tool");
}

#[test]
fn a_stopped_look_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "a.md", "a");
    let snapshot = Snapshot::new(dir.path().to_owned());
    assert!(snapshot.scan(&AtomicBool::new(true)).is_none());
}

#[test]
fn a_scripted_session_has_no_looks() {
    let (session, _lines) = Session::script(AgentKind::ClaudeCode);
    session.saved(Path::new("/vault/a.md"), "a");
    let mut events = session.read_line(&step("t1"));
    events.extend(session.read_line(&done("t1")));
    events.extend(session.read_line(END));
    assert!(!events.iter().any(|event| matches!(event, Event::Changed(_))), "{events:?}");
}

/// Measures a real vault: `OLIVIN_SNAPSHOT_FOLDER=… cargo test -p olivin-agents --lib -- --ignored --nocapture`.
#[test]
#[ignore]
fn speed_of_a_real_vault() {
    let Some(folder) = std::env::var_os("OLIVIN_SNAPSHOT_FOLDER") else { return };
    let start = Instant::now();
    let mut snapshot = Snapshot::look(Path::new(&folder));
    let first = start.elapsed();
    let start = Instant::now();
    let changes = snapshot.look_again();
    let again = start.elapsed();
    println!("first look {first:?}, look again {again:?}, text kept {} bytes", snapshot.size());
    assert_eq!(changes, Vec::new());
}

const END: &str = r#"{"type":"result","subtype":"success","is_error":false}"#;

fn step(id: &str) -> String {
    format!(
        r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","id":"{id}","name":"Bash","input":{{"command":"x"}}}}]}}}}"#
    )
}

fn done(id: &str) -> String {
    format!(r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"{id}"}}]}}}}"#)
}

/// A program that does `body` for every message, in the vault folder. `STEP id`, `DONE id` and `END` print lines.
#[cfg(unix)]
fn agent(bin: &Path, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = bin.join("fake-agent");
    let script = format!(
        "#!/bin/sh\nSTEP() {{ printf '%s\\n' \"{{\\\"type\\\":\\\"assistant\\\",\\\"message\\\":{{\\\"content\\\":[{{\\\"type\\\":\\\"tool_use\\\",\\\"id\\\":\\\"$1\\\",\\\"name\\\":\\\"Bash\\\",\\\"input\\\":{{\\\"command\\\":\\\"x\\\"}}}}]}}}}\"; }}\n\
         DONE() {{ printf '%s\\n' \"{{\\\"type\\\":\\\"user\\\",\\\"message\\\":{{\\\"content\\\":[{{\\\"type\\\":\\\"tool_result\\\",\\\"tool_use_id\\\":\\\"$1\\\"}}]}}}}\"; }}\n\
         END() {{ printf '%s\\n' '{END}'; }}\n\
         while IFS= read -r line; do\n  case \"$line\" in\n    *'\"type\":\"user\"'*)\n{body}\n    ;;\n  esac\ndone\n"
    );
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[cfg(unix)]
struct Run {
    session: Session,
    events: async_channel::Receiver<Event>,
    vault: tempfile::TempDir,
    _bin: tempfile::TempDir,
}

#[cfg(unix)]
impl Run {
    fn new(files: &[(&str, &str)], body: impl FnOnce(&Path) -> String) -> Run {
        let bin = tempfile::tempdir().unwrap();
        let vault = tempfile::tempdir().unwrap();
        for (name, text) in files {
            write(vault.path(), name, text);
        }
        let program = agent(bin.path(), &body(vault.path()));
        let options = StartOptions {
            program,
            folder: vault.path().to_owned(),
            data: std::env::temp_dir(),
            model: None,
            effort: None,
            rights: Rights::AskFirst,
            resume: None,
        };
        let (session, events) = Session::start(AgentKind::ClaudeCode, options).unwrap();
        Run { session, events, vault, _bin: bin }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.vault.path().join(name)
    }

    /// The events of the steps until the next `TurnEnded`, that one too.
    fn next(&self) -> Event {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            match self.events.try_recv() {
                Ok(event @ (Event::Step { .. } | Event::StepDone { .. } | Event::Changed(_) | Event::Asks(_))) => {
                    return event;
                }
                Ok(event @ Event::TurnEnded(_)) => return event,
                Ok(_) => {}
                Err(_) => {
                    assert!(Instant::now() < end, "no event");
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        }
    }

    fn turn(&self) -> Vec<Event> {
        let mut events = Vec::new();
        loop {
            let event = self.next();
            let ended = matches!(event, Event::TurnEnded(_));
            events.push(event);
            if ended {
                return events;
            }
        }
    }
}

#[cfg(unix)]
fn run_step(id: &str) -> Event {
    Event::Step { id: id.into(), step: StepKind::Run("x".into()) }
}

#[cfg(unix)]
fn step_done(id: &str) -> Event {
    Event::StepDone { id: id.into(), ok: true, change: None }
}

#[cfg(unix)]
#[test]
fn a_command_shows_what_it_changed_right_after_its_step() {
    let run = Run::new(&[("a.md", "a\n"), ("c.md", "c\n"), ("d.md", "d\n")], |_| {
        "sleep 0.3; STEP t1; echo changed > a.md; echo new > b.md; rm c.md; mv d.md e.md; DONE t1; END".into()
    });
    run.session.send("go").unwrap();
    assert_eq!(
        run.turn(),
        vec![
            run_step("t1"),
            step_done("t1"),
            Event::Changed(vec![
                change(&run.path("a.md"), Some("a\n"), Some("changed\n")),
                change(&run.path("b.md"), None, Some("new\n")),
                change(&run.path("c.md"), Some("c\n"), None),
                change(&run.path("d.md"), Some("d\n"), None),
                change(&run.path("e.md"), None, Some("d\n")),
            ]),
            Event::TurnEnded(TurnEnd::Done),
        ]
    );
}

#[cfg(unix)]
#[test]
fn a_command_that_goes_on_after_its_step_is_seen_at_the_end_of_the_turn() {
    let run = Run::new(&[("a.md", "a\n")], |_| {
        "sleep 0.3; STEP t1; (sleep 0.3; echo late > a.md) >/dev/null 2>&1 & DONE t1; sleep 0.8; END".into()
    });
    run.session.send("go").unwrap();
    assert_eq!(
        run.turn(),
        vec![
            run_step("t1"),
            step_done("t1"),
            Event::Changed(vec![change(&run.path("a.md"), Some("a\n"), Some("late\n"))]),
            Event::TurnEnded(TurnEnd::Done),
        ]
    );
}

#[cfg(unix)]
#[test]
fn two_commands_at_once_report_a_change_once() {
    let run = Run::new(&[("a.md", "a\n")], |_| {
        "sleep 0.3; STEP t1; STEP t2; echo x > a.md; echo y > b.md; DONE t1; echo z > b.md; DONE t2; END".into()
    });
    run.session.send("go").unwrap();
    let events = run.turn();
    let changed: Vec<_> = events.iter().filter(|event| matches!(event, Event::Changed(_))).collect();
    let all: Vec<Change> = changed
        .iter()
        .flat_map(|event| match event {
            Event::Changed(changes) => changes.clone(),
            _ => Vec::new(),
        })
        .collect();
    assert_eq!(all.iter().filter(|change| change.path == run.path("a.md")).count(), 1, "{events:?}");
    assert!(changed.iter().all(|event| !matches!(event, Event::Changed(changes) if changes.is_empty())));
    assert_eq!(events.first(), Some(&run_step("t1")));
    assert_eq!(events.get(2), Some(&step_done("t1")));
    assert!(matches!(events.get(3), Some(Event::Changed(_))), "{events:?}");
}

#[cfg(unix)]
#[test]
fn an_edit_of_a_tool_and_then_a_command_on_the_same_file() {
    let run = Run::new(&[("a.md", "a\n")], |vault| {
        let path = vault.join("a.md");
        let write = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Write","input":{"file_path":"PATH"}}]}}"#
            .replace("PATH", &path.display().to_string());
        let result = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1"}]},"tool_use_result":{"filePath":"PATH","originalFile":"a\n"}}"#
            .replace("PATH", &path.display().to_string());
        format!(
            "sleep 0.3; printf '%s\\n' '{write}'; echo tool > a.md; printf '%s\\n' '{result}'; \
             sleep 0.3; STEP t2; echo command >> a.md; DONE t2; END"
        )
    });
    run.session.send("go").unwrap();
    let a = run.path("a.md");
    assert_eq!(
        run.turn(),
        vec![
            Event::Step { id: "t1".into(), step: StepKind::Write(a.clone()) },
            Event::StepDone { id: "t1".into(), ok: true, change: Some(change(&a, Some("a\n"), Some("tool\n"))) },
            run_step("t2"),
            step_done("t2"),
            Event::Changed(vec![change(&a, Some("tool\n"), Some("tool\ncommand\n"))]),
            Event::TurnEnded(TurnEnd::Done),
        ]
    );
}

#[cfg(unix)]
#[test]
fn what_olivine_saved_during_a_command_and_after_it_is_no_change() {
    let run = Run::new(&[("a.md", "a\n"), ("b.md", "b\n")], |_| {
        "sleep 0.3; STEP t1; sleep 0.5; echo command > b.md; DONE t1; END".into()
    });
    run.session.send("go").unwrap();
    assert_eq!(run.next(), run_step("t1"));
    fs::write(run.path("a.md"), "typed\n").unwrap();
    run.session.saved(&run.path("a.md"), "typed\n");
    assert_eq!(
        run.turn(),
        vec![
            step_done("t1"),
            Event::Changed(vec![change(&run.path("b.md"), Some("b\n"), Some("command\n"))]),
            Event::TurnEnded(TurnEnd::Done),
        ]
    );
    fs::write(run.path("a.md"), "typed again\n").unwrap();
    run.session.saved(&run.path("a.md"), "typed again\n");
    run.session.send("again").unwrap();
    assert_eq!(run.turn(), vec![run_step("t1"), step_done("t1"), Event::TurnEnded(TurnEnd::Done)]);
}

#[cfg(unix)]
#[test]
fn a_command_that_asks_first_is_compared_with_the_vault_at_its_request() {
    let run = Run::new(&[("a.md", "a\n")], |_| {
        let ask = r#"{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Bash","tool_use_id":"t1","input":{"command":"x"}}}"#;
        format!(
            "echo before > a.md; printf '%s\\n' '{ask}'; IFS= read -r answer; echo command > a.md; STEP t1; DONE t1; END"
        )
    });
    run.session.send("go").unwrap();
    assert!(matches!(run.next(), Event::Asks(_)));
    run.session.answer("r1", Answer::Allow).unwrap();
    assert_eq!(
        run.turn(),
        vec![
            run_step("t1"),
            step_done("t1"),
            Event::Changed(vec![change(&run.path("a.md"), Some("before\n"), Some("command\n"))]),
            Event::TurnEnded(TurnEnd::Done),
        ]
    );
}
