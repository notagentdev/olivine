use super::*;
use std::{
    io::{BufRead, BufReader, Read, Write as _},
    net::TcpListener,
    thread,
};

#[gpui::test]
fn password_dialog_cancels_and_rejects_empty_input(cx: &mut gpui::TestAppContext) {
    use crate::{
        root::Launch,
        ui_tests::{Fixture, opening, repaint, start, workspace},
    };
    let f = Fixture::new(&[("a.md", "note")]);
    let (root, cx) = start(cx, &f, Launch { open: vec!["a.md".into()], ..opening(&f) });
    let ws = workspace(cx, &root);
    ws.update(cx, |ws, _| {
        let settings = &mut ws.settings.get_or_insert_with(Default::default).1.task_notes;
        settings.insert("caldav_user".into(), "test".into());
        settings.insert("caldav_url".into(), "https://example.org/tasks/".into());
    });
    for keys in ["x escape", "enter"] {
        cx.update(|window, app| window.dispatch_action(Box::new(super::super::actions::SetCalDavPassword), app));
        repaint(cx);
        cx.read(|app| assert!(ws.read(app).tasks.dialog.is_some()));
        cx.simulate_keystrokes(keys);
        repaint(cx);
        cx.read(|app| assert!(ws.read(app).tasks.dialog.is_none()));
    }
}

#[test]
fn credentials_never_follow_foreign_hrefs() {
    for url in ["http://example.org", "https://user:pw@example.org", "https://example.org/?user=x"] {
        assert!(Account::new(url, "user").is_err());
    }
    let a = Account::new("https://example.org/tasks", "user").unwrap();
    assert!(a.member("item.ics").is_ok());
    for href in ["https://evil.com/tasks/x", "../x", "//elsewhere/x", "/tasks/a%2Fb", "/tasks/"] {
        assert!(a.member(href).is_err());
    }
}

fn serve(listener: TcpListener, responses: Vec<(String, String)>) -> thread::JoinHandle<Vec<String>> {
    thread::spawn(move || {
        responses
            .into_iter()
            .map(|(status, body)| {
                let (mut socket, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(&socket);
                let mut request = String::new();
                while !request.ends_with("\r\n\r\n") {
                    assert_ne!(reader.read_line(&mut request).unwrap(), 0);
                }
                let length =
                    request.lines().find_map(|s| s.strip_prefix("content-length: ")?.parse().ok()).unwrap_or(0);
                let mut data = vec![0; length];
                reader.read_exact(&mut data).unwrap();
                request.push_str(&String::from_utf8(data).unwrap());
                write!(
                    socket,
                    "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
                request
            })
            .collect()
    })
}

fn listing(etag: &str, title: &str) -> (String, String) {
    let item = if title.is_empty() {
        String::new()
    } else {
        format!(
            r#"<response><href>/tasks/item.ics</href><propstat><prop><getetag>"{etag}"</getetag><calendar-data xmlns="urn:ietf:params:xml:ns:caldav">BEGIN:VCALENDAR
BEGIN:VTODO
UID:original
SUMMARY:{title}
END:VTODO
END:VCALENDAR</calendar-data></prop><status>HTTP/1.1 200 OK</status></propstat></response>"#
        )
    };
    ("207 Multi-Status".into(), format!(r#"<multistatus xmlns="DAV:">{item}</multistatus>"#))
}

fn fixture(dir: &tempfile::TempDir, listener: &TcpListener) -> Sync {
    Sync {
        vault: Vault::open(dir.path()).unwrap(),
        account: Account::new(&format!("http://localhost:{}/tasks/", listener.local_addr().unwrap().port()), "tester")
            .unwrap(),
        notes: BTreeMap::new(),
        identifier: notes::Identifier::default(),
        fields: notes::FieldMap::default(),
        folder: VaultPath::new("Tasks"),
        zone: chrono_tz::UTC,
    }
}

fn requests(sync: &Sync) -> Result<Synced, String> {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(sync.run("dummy"))
}

/// One sync as the app runs it; the lines of the skipped items.
fn run(sync: &Sync) -> Result<Vec<String>, String> {
    let synced = requests(sync)?;
    synced.finish(&sync.vault, None)?;
    Ok(synced.skipped)
}

fn load(sync: &mut Sync, path: &VaultPath) -> String {
    let text = sync.vault.read(path).unwrap();
    let mut t = notes::read(text.get(index::front(&text).unwrap()).unwrap(), &sync.fields);
    if t.title.is_empty() {
        t.title = path.stem().into();
    }
    sync.notes.insert(path.clone(), t);
    text
}

#[test]
fn fake_server_conflict_preserves_body_then_archives() {
    let dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut sync = fixture(&dir, &listener);
    let server = serve(listener, vec![listing("a", "Original"), listing("b", "Server"), listing("", "")]);
    run(&sync).unwrap();
    let path = VaultPath::new("Tasks/Original.md").unwrap();
    sync.vault.write(&path, "---\ntags: [task]\ntitle: Local\n---\nprivate").unwrap();
    load(&mut sync, &path);
    run(&sync).unwrap();
    assert!(load(&mut sync, &path).ends_with("private"));
    assert_eq!(sync.notes.get(&path).unwrap().title, "Server");
    let copy = VaultPath::new("Tasks/Local (conflict).md").unwrap();
    assert!(sync.vault.read(&copy).unwrap().ends_with("private"));
    run(&sync).unwrap();
    load(&mut sync, &path);
    assert!(sync.notes.get(&path).unwrap().archived);
    assert!(server.join().unwrap().iter().all(|r| r.starts_with("REPORT /tasks/") && r.contains("VTODO")));
}

#[test]
fn fake_server_conditional_put_delete_and_failure_leave_local_intact() {
    let dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut sync = fixture(&dir, &listener);
    let server = serve(
        listener,
        vec![
            listing("a", "Original"),
            listing("a", "Original"),
            ("412 Precondition Failed".into(), String::new()),
            listing("a", "Original"),
            ("204 No Content\r\nETag: \"b\"".into(), String::new()),
            listing("b", "Edited"),
            ("204 No Content".into(), String::new()),
        ],
    );
    run(&sync).unwrap();
    let path = VaultPath::new("Tasks/Original.md").unwrap();
    let state = VaultPath::new(".olivin/caldav.json").unwrap();
    let before = sync.vault.read(&state).unwrap();
    sync.vault.write(&path, "---\ntags: [task]\ntitle: Edited\n---\nprivate").unwrap();
    let text = load(&mut sync, &path);
    assert_eq!(run(&sync).unwrap(), ["Tasks/Original.md: CalDAV HTTP 412 Precondition Failed"]);
    assert_eq!(sync.vault.read(&state).unwrap(), before);
    assert_eq!(sync.vault.read(&path).unwrap(), text);
    run(&sync).unwrap();
    sync.vault.delete(&path).unwrap();
    sync.notes.clear();
    run(&sync).unwrap();
    let requests = server.join().unwrap();
    let put = requests.iter().find(|r| r.starts_with("PUT ")).unwrap();
    assert!(put.contains("if-match: \"a\"") && put.contains("SUMMARY:Edited") && put.contains("UID:original"));
    assert!(!put.contains("private"));
    assert!(requests.iter().any(|r| r.starts_with("DELETE /tasks/item.ics") && r.contains("if-match: \"b\"")));
}

fn offline(dir: &tempfile::TempDir) -> Sync {
    Sync {
        vault: Vault::open(dir.path()).unwrap(),
        account: Account::new("https://example.org/tasks/", "tester").unwrap(),
        notes: BTreeMap::new(),
        identifier: notes::Identifier::Property { key: "kind".into(), value: "todo".into() },
        fields: notes::FieldMap::default(),
        folder: None,
        zone: chrono_tz::UTC,
    }
}

#[test]
fn sync_rejects_stale_or_invalid_state_before_contacting_the_server() {
    let dir = tempfile::tempdir().unwrap();
    let sync = offline(&dir);
    let state = VaultPath::new(".olivin/caldav.json").unwrap();
    let note = VaultPath::new("task.md").unwrap();
    sync.vault.write(&note, "not a task").unwrap();
    let mut file = File { collection: sync.account.url.to_string(), user: "other".into(), notes: State::new() };
    let check = |file: &File, message: &str| {
        sync.vault.write(&state, &serde_json::to_string(file).unwrap()).unwrap();
        assert_eq!(run(&sync).unwrap_err(), message);
    };
    check(&file, "CalDAV state belongs to another account or collection");
    file.user.clone_from(&sync.account.user);
    let link = |href: &str| Link { href: href.into(), etag: "1".into(), hash: String::new() };
    file.notes.insert(note.clone(), link("item.ics"));
    check(&file, "Invalid CalDAV link");
    file.notes.insert(note.clone(), link("/tasks/item.ics"));
    check(&file, "Synced file is no longer a task; check Task notes settings");
    std::fs::write(note.to_fs(dir.path()), [0xff]).unwrap();
    check(&file, "Cannot read task.md");
}

#[test]
fn staging_checks_identity_and_reserves_unique_names_before_writing() {
    let dir = tempfile::tempdir().unwrap();
    let sync = offline(&dir);
    let mut task = TaskNote { title: "京都".into(), ..Default::default() };
    let mut writes = vec![];
    assert_eq!(sync.stage(&mut writes, None, &task, None).unwrap_err(), "Cannot encode task note");
    sync.identify(&mut task);
    let first = sync.stage(&mut writes, None, &task, None).unwrap();
    assert_eq!(first.as_str(), "京都.md");
    assert_eq!(sync.stage(&mut writes, None, &task, None).unwrap().as_str(), "京都 1.md");
    sync.vault.write(&first, "---\nkind: todo\n---\nchanged").unwrap();
    assert_eq!(sync.stage(&mut writes, Some(&first), &task, None).unwrap_err(), "Task note changed; retry sync");
    assert_eq!(writes.len(), 2);
    assert!(commit(&sync.vault, &writes).is_err());
    assert!(sync.vault.read(&first).unwrap().ends_with("changed"));
}

#[test]
fn failed_state_save_rolls_back_notes() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path()).unwrap();
    let path = VaultPath::new("note.md").unwrap();
    vault.write(&path, "original").unwrap();
    let created = VaultPath::new("copy.md").unwrap();
    let writes = [
        Write { path: created.clone(), before: None, after: "new".into() },
        Write { path: path.clone(), before: Some("original".into()), after: "edited".into() },
        Write { path: path.clone(), before: None, after: "collision".into() },
    ];
    assert!(commit(&vault, &writes).is_err());
    assert_eq!(vault.read(&path).unwrap(), "original");
    assert_eq!(existing(&vault, &created).unwrap(), None);
}

fn task(sync: &mut Sync, path: &str) -> VaultPath {
    let path = VaultPath::new(path).unwrap();
    let title = path.stem().to_owned();
    sync.vault.write(&path, &format!("---\ntags: [task]\ntitle: {title}\n---\n")).unwrap();
    load(sync, &path);
    path
}

fn summaries(requests: &[String], method: &str) -> Vec<String> {
    requests
        .iter()
        .filter(|r| r.starts_with(method))
        .map(|r| r.lines().find(|l| l.starts_with("SUMMARY")).unwrap_or_default().to_owned())
        .collect()
}

#[test]
fn an_interrupted_sync_does_not_upload_a_task_twice() {
    let dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut sync = fixture(&dir, &listener);
    let created = || ("201 Created\r\nETag: \"a\"".to_string(), String::new());
    let server = serve(
        listener,
        vec![listing("", ""), created(), ("503 Service Unavailable".into(), String::new()), listing("", ""), created()],
    );
    task(&mut sync, "Tasks/a.md");
    task(&mut sync, "Tasks/b.md");
    assert!(run(&sync).unwrap_err().contains("503"));
    let state = sync.vault.read(&VaultPath::new(".olivin/caldav.json").unwrap()).unwrap();
    assert!(state.contains("Tasks/a.md") && !state.contains("Tasks/b.md"));
    assert!(run(&sync).unwrap().is_empty());
    assert_eq!(summaries(&server.join().unwrap(), "PUT "), ["SUMMARY:a", "SUMMARY:b", "SUMMARY:b"]);
}

#[test]
fn refused_local_writes_keep_what_the_server_accepted_but_no_pulled_link() {
    let dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut sync = fixture(&dir, &listener);
    let server = serve(listener, vec![listing("a", "Original"), ("201 Created\r\nETag: \"b\"".into(), String::new())]);
    task(&mut sync, "Tasks/b.md");
    let synced = requests(&sync).unwrap();
    assert_eq!(synced.finish(&sync.vault, Some("Tasks changed".into())).unwrap_err(), "Tasks changed");
    let state = sync.vault.read(&VaultPath::new(".olivin/caldav.json").unwrap()).unwrap();
    assert!(state.contains("Tasks/b.md") && !state.contains("item.ics"));
    assert_eq!(existing(&sync.vault, &VaultPath::new("Tasks/Original.md").unwrap()).unwrap(), None);
    server.join().unwrap();
}

#[test]
fn an_unreadable_or_refused_item_is_skipped_and_the_others_sync() {
    let dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut sync = fixture(&dir, &listener);
    let bad = r#"<response><href>/tasks/bad.ics</href><propstat><prop><getetag>"x"</getetag><calendar-data xmlns="urn:ietf:params:xml:ns:caldav">BEGIN:VCALENDAR
BEGIN:VTODO
UID:x
END:VTODO
BEGIN:VTODO
UID:x
RECURRENCE-ID:20260101
END:VTODO
END:VCALENDAR</calendar-data></prop><status>HTTP/1.1 200 OK</status></propstat></response>"#;
    let (status, body) = listing("a", "Original");
    let body = body.replacen("<response>", &format!("{bad}<response>"), 1);
    let server = serve(listener, vec![(status, body), ("412 Precondition Failed".into(), String::new())]);
    task(&mut sync, "Tasks/a.md");
    assert_eq!(
        run(&sync).unwrap(),
        ["Tasks/a.md: CalDAV HTTP 412 Precondition Failed", "/tasks/bad.ics: Expected one VTODO per resource"]
    );
    let state = sync.vault.read(&VaultPath::new(".olivin/caldav.json").unwrap()).unwrap();
    assert!(state.contains("Tasks/Original.md") && !state.contains("bad.ics") && !state.contains("Tasks/a.md"));
    server.join().unwrap();
}

#[test]
fn a_renamed_note_keeps_its_link_unless_two_notes_could_be_it() {
    let dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut sync = fixture(&dir, &listener);
    let created = || ("201 Created\r\nETag: \"c\"".to_string(), String::new());
    let server = serve(
        listener,
        vec![
            listing("a", "Original"),
            listing("a", "Original"),
            ("204 No Content\r\nETag: \"b\"".into(), String::new()),
            listing("b", "Renamed"),
            ("204 No Content".into(), String::new()),
            created(),
            created(),
        ],
    );
    run(&sync).unwrap();
    let original = VaultPath::new("Tasks/Original.md").unwrap();
    let renamed = VaultPath::new("Tasks/Renamed.md").unwrap();
    load(&mut sync, &original);
    sync.vault.rename(&original, &renamed).unwrap();
    sync.notes.clear();
    load(&mut sync, &renamed);
    run(&sync).unwrap();
    let state = VaultPath::new(".olivin/caldav.json").unwrap();
    assert!(sync.vault.read(&state).unwrap().contains("Tasks/Renamed.md"));
    // Two notes that could both be the renamed one: as before, delete and upload.
    let moved = VaultPath::new("Tasks/Moved/Renamed.md").unwrap();
    let text = sync.vault.read(&renamed).unwrap();
    sync.vault.rename(&renamed, &moved).unwrap();
    sync.vault.write(&VaultPath::new("Tasks/Other/Renamed.md").unwrap(), &text).unwrap();
    sync.notes.clear();
    load(&mut sync, &moved);
    load(&mut sync, &VaultPath::new("Tasks/Other/Renamed.md").unwrap());
    run(&sync).unwrap();
    let requests = server.join().unwrap();
    let methods: Vec<&str> = requests.iter().map(|r| r.split(' ').next().unwrap()).collect();
    assert_eq!(methods, ["REPORT", "REPORT", "PUT", "REPORT", "DELETE", "PUT", "PUT"]);
    let put = &requests[2];
    assert!(
        put.starts_with("PUT /tasks/item.ics") && put.contains("if-match: \"a\"") && put.contains("SUMMARY:Renamed")
    );
}

#[test]
fn a_listing_of_more_than_16_mb_syncs() {
    let dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let sync = fixture(&dir, &listener);
    let (status, body) = listing("one", "Original");
    let long = body.replace("</multistatus>", &format!("{}</multistatus>", " ".repeat(17 * 1024 * 1024)));
    let server = serve(listener, vec![(status, long)]);
    assert_eq!(run(&sync), Ok(vec![]));
    assert!(sync.vault.read(&VaultPath::new("Tasks/Original.md").unwrap()).is_ok());
    server.join().unwrap();
}
