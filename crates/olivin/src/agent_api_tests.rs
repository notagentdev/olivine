//! Headless tests of the agent API host: method dispatch, access rules,
//! current text, exact paths, lifecycle and the real TCP server.

#[cfg(test)]
#[path = "agent_api_methods_tests.rs"]
mod agent_api_methods_tests;

use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use gpui::{Entity, TestAppContext, VisualTestContext};
use olivin_agent_api::{Agents, ApiError, Client, ErrorCode, Otherwise, Profile, local_call, methods, new_token};
use serde_json::{Map, Value, json};

use crate::root::Launch;
use crate::ui_tests::{Fixture, advance, disk, opening, repaint, start, workspace};
use crate::workspace::Workspace;

fn params(pairs: &[(&str, Value)]) -> Map<String, Value> {
    pairs.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect()
}

fn full_profile() -> Profile {
    Profile {
        name: "full".to_owned(),
        token: new_token().expect("token"),
        allow: vec!["*".to_owned()],
        ask: Vec::new(),
        deny: Vec::new(),
        otherwise: Otherwise::Deny,
    }
}

fn call_host(
    cx: &mut VisualTestContext,
    ws: &Entity<Workspace>,
    profile: &Profile,
    method: &str,
    args: Map<String, Value>,
) -> Result<Value, ApiError> {
    let (call, answered) = local_call(profile, method, args)?;
    ws.update_in(cx, |ws, window, cx| ws.handle_agent_call(call, window, cx));
    cx.run_until_parked();
    answered.take().expect("the host must answer")
}

fn setup_settings(cx: &mut VisualTestContext, ws: &Entity<Workspace>, fixture: &Fixture) -> PathBuf {
    let file = fixture.dir.path().join("settings.json");
    ws.update(cx, |ws, cx| ws.set_settings_file(file.clone(), cx));
    file
}

fn wait_for_thread<T: Send + 'static>(
    cx: &mut VisualTestContext,
    handle: thread::JoinHandle<T>,
    timeout: Duration,
) -> T {
    let deadline = Instant::now() + timeout;
    while !handle.is_finished() {
        cx.run_until_parked();
        assert!(Instant::now() < deadline, "timed out waiting for client thread");
        thread::sleep(Duration::from_millis(5));
    }
    cx.run_until_parked();
    handle.join().expect("client thread panicked")
}

#[gpui::test]
fn every_host_method_in_methods_list_has_an_answer(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("a.md", "# Title\n\nhello [[b]]"),
        ("b.md", "world"),
        ("table.base", "views:\n  - type: table\n    name: Table\n    order:\n      - file.name\n"),
    ]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    repaint(cx);

    let mut profile = full_profile();
    profile.allow.push("web.downloads(https://example.com)".to_owned());
    profile.allow.push("web.cancelDownload(https://example.com)".to_owned());
    let mut host_methods = 0usize;
    for def in methods() {
        if matches!(def.name, "app.methods" | "app.access" | "events.subscribe") {
            continue;
        }
        host_methods += 1;
        let mut args = Map::new();
        for p in def.params {
            if !p.required {
                continue;
            }
            let val = match (def.name, p.name) {
                ("commands.run", "id") => json!("workspace:new-tab"),
                ("files.create", "path") => json!("created_check.md"),
                ("files.move", "from") => json!("created_check.md"),
                ("files.move", "to") => json!("moved_check.md"),
                ("files.delete", "path") => json!("moved_check.md"),
                ("folders.create", "path") => json!("folder_check"),
                ("files.patch", "old") => json!("hello"),
                ("files.patch", "new") => json!("hi"),
                ("bases.views" | "bases.query", "path") => json!("table.base"),
                ("properties.set" | "properties.remove", "name") => json!("k"),
                ("properties.set", "value") => json!("v"),
                ("settings.set", "key") => json!("line_numbers"),
                ("settings.set", "value") => json!(true),
                (_, "url") => json!("https://example.com"),
                ("web.select", "values") => json!(["x"]),
                ("web.get", "what") => json!("text"),
                (_, "path") => json!("a.md"),
                (_, "query") => json!("hello"),
                (_, "tag") => json!("tag"),
                (_, "text") => json!("x"),
                _ => json!("x"),
            };
            args.insert(p.name.to_owned(), val);
        }
        let res = call_host(cx, &ws, &profile, def.name, args);
        assert!(
            !matches!(res, Err(ApiError { code: ErrorCode::MethodNotFound, .. })),
            "method {} has no host answer: {:?}",
            def.name,
            res
        );
    }
    assert_eq!(host_methods, 77);
}

#[gpui::test]
fn task_methods_reach_the_host_through_the_authorized_dispatcher(cx: &mut TestAppContext) {
    let source = "---\ntitle: Plan\nstatus: open\ntags:\n  - task\n---\nBody\n";
    let fixture = Fixture::new(&[("Plan.md", source)]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    setup_settings(cx, &ws, &fixture);
    ws.update(cx, |ws, cx| ws.tasks_changed(&[], true, cx));
    repaint(cx);

    let reader = Profile { allow: vec!["@read".to_owned()], ..full_profile() };
    let args = params(&[("path", json!("Plan.md"))]);
    let task = call_host(cx, &ws, &reader, "tasks.get", args.clone()).unwrap();
    assert_eq!(task["title"], "Plan");
    assert_eq!(task["details"], "Body\n");
    let denied = call_host(cx, &ws, &reader, "tasks.delete", args).unwrap_err();
    assert_eq!(denied.code, ErrorCode::PermissionDenied);
    assert_eq!(disk(&fixture, "Plan.md"), source);
}

#[gpui::test]
fn every_method_returns_contract_result_on_small_vault(cx: &mut TestAppContext) {
    let base_yaml = "views:\n  - type: table\n    name: All\n    order:\n      - file.name\n      - count\n  - type: cards\n    name: Cards\n    order:\n      - file.name\n";
    let fixture = Fixture::new(&[
        (
            "a.md",
            "---\ntitle: Alpha\ncount: 3\ndone: true\ntags:\n  - work\n  - rust\n---\n# Heading One\n\n## Heading Two\n\nhello world [[b]] [[b#Part]] [[Missing]]\n",
        ),
        ("b.md", "# Part\n\nlinks back to [[a]] #work/sub\n"),
        ("Notes/c.md", "nested body\n"),
        ("board.canvas", "{\"nodes\":[],\"edges\":[]}\n"),
        ("table.base", base_yaml),
        ("raw.txt", "plain text"),
    ]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let settings_file = setup_settings(cx, &ws, &fixture);
    repaint(cx);

    let p = full_profile();

    // 1. app.info
    let info = call_host(cx, &ws, &p, "app.info", Map::new()).unwrap();
    assert_eq!(info["name"], "Olivine");
    assert_eq!(info["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(info["api"], 1);
    assert_eq!(info["vault"]["name"], "vault");
    assert_eq!(info["vault"]["root"], olivin_core::plain_path(&fixture.root).to_string_lossy().as_ref());

    // 2. commands.list
    let cmds = call_host(cx, &ws, &p, "commands.list", Map::new()).unwrap();
    let cmds = cmds.as_array().unwrap();
    let new_note = cmds.iter().find(|c| c["id"] == "file:new-note").expect("file:new-note");
    assert_eq!(new_note["title"], "New note");
    assert_eq!(new_note["key"], "secondary-n");
    let about = cmds.iter().find(|c| c["id"] == "app:about").expect("app:about");
    assert!(about["key"].is_null());

    // 3. commands.run
    assert_eq!(call_host(cx, &ws, &p, "commands.run", params(&[("id", json!("app:about"))])).unwrap(), json!({}));
    cx.run_until_parked();
    repaint(cx);
    assert!(cx.read(|app| ws.read(app).about.is_some()), "commands.run opened about dialog");
    cx.simulate_keystrokes("escape");
    repaint(cx);

    // 4. files.list (root, recursive, folder, ext)
    let root_list = call_host(cx, &ws, &p, "files.list", Map::new()).unwrap();
    assert_eq!(
        root_list,
        json!([
            {"path": "Notes", "kind": "folder"},
            {"path": "a.md", "kind": "note"},
            {"path": "b.md", "kind": "note"},
            {"path": "board.canvas", "kind": "canvas"},
            {"path": "raw.txt", "kind": "file"},
            {"path": "table.base", "kind": "base"},
        ])
    );
    let rec_md =
        call_host(cx, &ws, &p, "files.list", params(&[("recursive", json!(true)), ("ext", json!("md"))])).unwrap();
    assert_eq!(
        rec_md,
        json!([
            {"path": "Notes/c.md", "kind": "note"},
            {"path": "a.md", "kind": "note"},
            {"path": "b.md", "kind": "note"},
        ])
    );
    let folder_list = call_host(cx, &ws, &p, "files.list", params(&[("folder", json!("Notes"))])).unwrap();
    assert_eq!(folder_list, json!([{"path": "Notes/c.md", "kind": "note"}]));

    // 5. files.read
    let read = call_host(cx, &ws, &p, "files.read", params(&[("path", json!("raw.txt"))])).unwrap();
    assert_eq!(read, json!({"path": "raw.txt", "text": "plain text", "unsaved": false}));

    // 6. files.create (with open: true)
    let created = call_host(
        cx,
        &ws,
        &p,
        "files.create",
        params(&[("path", json!("Notes/new.md")), ("text", json!("first")), ("open", json!(true))]),
    )
    .unwrap();
    assert_eq!(created, json!({"path": "Notes/new.md"}));
    assert_eq!(disk(&fixture, "Notes/new.md"), "first");
    repaint(cx);

    // 7. files.write (replaces clean open tab & disk)
    assert_eq!(
        call_host(cx, &ws, &p, "files.write", params(&[("path", json!("Notes/new.md")), ("text", json!("alpha"))]))
            .unwrap(),
        json!({"path": "Notes/new.md"})
    );
    assert_eq!(disk(&fixture, "Notes/new.md"), "alpha");

    // 8. files.append (adds line break when missing, does not double when present)
    call_host(cx, &ws, &p, "files.append", params(&[("path", json!("Notes/new.md")), ("text", json!("beta\n"))]))
        .unwrap();
    assert_eq!(disk(&fixture, "Notes/new.md"), "alpha\nbeta\n");
    call_host(cx, &ws, &p, "files.append", params(&[("path", json!("Notes/new.md")), ("text", json!("gamma"))]))
        .unwrap();
    assert_eq!(disk(&fixture, "Notes/new.md"), "alpha\nbeta\ngamma");

    // 9. files.prepend (plain file at start; note with front matter after front matter)
    call_host(cx, &ws, &p, "files.prepend", params(&[("path", json!("Notes/new.md")), ("text", json!("zero\n"))]))
        .unwrap();
    assert_eq!(disk(&fixture, "Notes/new.md"), "zero\nalpha\nbeta\ngamma");
    call_host(cx, &ws, &p, "files.prepend", params(&[("path", json!("a.md")), ("text", json!("Intro\n"))])).unwrap();
    assert!(disk(&fixture, "a.md").contains("---\nIntro\n# Heading One"));

    // 10. files.patch (single and all)
    let patched = call_host(
        cx,
        &ws,
        &p,
        "files.patch",
        params(&[("path", json!("Notes/new.md")), ("old", json!("beta")), ("new", json!("BETA"))]),
    )
    .unwrap();
    assert_eq!(patched, json!({"path": "Notes/new.md", "replaced": 1}));
    call_host(cx, &ws, &p, "files.write", params(&[("path", json!("Notes/new.md")), ("text", json!("x y x"))]))
        .unwrap();
    let patched_all = call_host(
        cx,
        &ws,
        &p,
        "files.patch",
        params(&[("path", json!("Notes/new.md")), ("old", json!("x")), ("new", json!("z")), ("all", json!(true))]),
    )
    .unwrap();
    assert_eq!(patched_all, json!({"path": "Notes/new.md", "replaced": 2}));
    assert_eq!(disk(&fixture, "Notes/new.md"), "z y z");

    // 11. folders.create
    let folder = call_host(cx, &ws, &p, "folders.create", params(&[("path", json!("Archive"))])).unwrap();
    assert_eq!(folder, json!({"path": "Archive"}));
    assert!(fixture.root.join("Archive").is_dir());

    // 12. files.move (with link rewrite)
    let moved = call_host(
        cx,
        &ws,
        &p,
        "files.move",
        params(&[("from", json!("Notes/new.md")), ("to", json!("Archive/moved.md"))]),
    )
    .unwrap();
    assert_eq!(moved, json!({"path": "Archive/moved.md"}));
    assert!(!fixture.root.join("Notes/new.md").exists());
    assert!(fixture.root.join("Archive/moved.md").exists());

    // 13. files.delete (moves to vault trash)
    assert_eq!(
        call_host(cx, &ws, &p, "files.delete", params(&[("path", json!("Archive/moved.md"))])).unwrap(),
        json!({})
    );
    assert!(!fixture.root.join("Archive/moved.md").exists());
    assert!(fixture.root.join(".trash/moved.md").exists());

    // 14. search.query (lines count from 1)
    let search = call_host(cx, &ws, &p, "search.query", params(&[("query", json!("hello"))])).unwrap();
    let hits = search.as_array().unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0]["path"], "a.md");
    assert_eq!(hits[0]["count"], 1);
    assert_eq!(hits[0]["name_match"], false);
    assert_eq!(hits[0]["lines"][0]["line"], 14);
    let first_line = call_host(cx, &ws, &p, "search.query", params(&[("query", json!("nested"))])).unwrap();
    assert_eq!(first_line[0]["path"], "Notes/c.md");
    assert_eq!(first_line[0]["lines"][0]["line"], 1);

    // 15. search.files
    let found =
        call_host(cx, &ws, &p, "search.files", params(&[("query", json!("board")), ("limit", json!(5))])).unwrap();
    assert_eq!(found, json!([{"path": "board.canvas"}]));

    // 16. links.outgoing
    let outgoing = call_host(cx, &ws, &p, "links.outgoing", params(&[("path", json!("a.md"))])).unwrap();
    assert_eq!(
        outgoing,
        json!([
            {"target": "b", "heading": null, "path": "b.md"},
            {"target": "b", "heading": "Part", "path": "b.md"},
            {"target": "Missing", "heading": null, "path": null},
        ])
    );

    // 17. links.backlinks
    let back = call_host(cx, &ws, &p, "links.backlinks", params(&[("path", json!("a.md"))])).unwrap();
    assert_eq!(back, json!([{"path": "b.md"}]));

    // 18. links.unresolved
    let unresolved = call_host(cx, &ws, &p, "links.unresolved", Map::new()).unwrap();
    assert_eq!(unresolved, json!([{"target": "Missing", "from": ["a.md"]}]));

    // 19. tags.list
    let tags = call_host(cx, &ws, &p, "tags.list", Map::new()).unwrap();
    assert_eq!(
        tags,
        json!([
            {"tag": "rust", "notes": 1},
            {"tag": "work", "notes": 2},
            {"tag": "work/sub", "notes": 1},
        ])
    );

    // 20. tags.files
    let tagged = call_host(cx, &ws, &p, "tags.files", params(&[("tag", json!("work"))])).unwrap();
    assert_eq!(tagged, json!([{"path": "a.md"}, {"path": "b.md"}]));

    // 21. properties.read
    let props = call_host(cx, &ws, &p, "properties.read", params(&[("path", json!("a.md"))])).unwrap();
    assert_eq!(
        props,
        json!([
            {"key": "title", "value": "Alpha"},
            {"key": "count", "value": 3},
            {"key": "done", "value": true},
            {"key": "tags", "value": ["work", "rust"]},
        ])
    );

    // 22. properties.set & 23. properties.remove
    assert_eq!(
        call_host(
            cx,
            &ws,
            &p,
            "properties.set",
            params(&[("path", json!("a.md")), ("name", json!("rating")), ("value", json!(5))]),
        )
        .unwrap(),
        json!({})
    );
    let props = call_host(cx, &ws, &p, "properties.read", params(&[("path", json!("a.md"))])).unwrap();
    assert!(props.as_array().unwrap().iter().any(|item| item == &json!({"key": "rating", "value": 5})));
    assert_eq!(
        call_host(cx, &ws, &p, "properties.remove", params(&[("path", json!("a.md")), ("name", json!("rating"))]))
            .unwrap(),
        json!({})
    );
    let props = call_host(cx, &ws, &p, "properties.read", params(&[("path", json!("a.md"))])).unwrap();
    assert!(!props.as_array().unwrap().iter().any(|item| item["key"] == "rating"));

    // 24. outline.read (1-based line numbers)
    let outline = call_host(cx, &ws, &p, "outline.read", params(&[("path", json!("a.md"))])).unwrap();
    assert_eq!(
        outline,
        json!([
            {"level": 1, "text": "Heading One", "line": 10},
            {"level": 2, "text": "Heading Two", "line": 12},
        ])
    );

    // 25. graph.read
    let graph = call_host(cx, &ws, &p, "graph.read", Map::new()).unwrap();
    let nodes = graph["nodes"].as_array().unwrap();
    assert!(nodes.iter().any(|n| n["id"] == "a.md" && n["kind"] == "note"));
    assert!(nodes.iter().any(|n| n["id"] == "?missing" && n["kind"] == "unresolved"));
    assert!(!graph["edges"].as_array().unwrap().is_empty());

    // 26. bases.views
    let views = call_host(cx, &ws, &p, "bases.views", params(&[("path", json!("table.base"))])).unwrap();
    assert_eq!(views, json!([{"name": "All", "layout": "table"}, {"name": "Cards", "layout": "cards"}]));

    // 27. bases.query (default first view and named view)
    let q = call_host(cx, &ws, &p, "bases.query", params(&[("path", json!("table.base"))])).unwrap();
    assert_eq!(q["view"], "All");
    assert_eq!(q["columns"], json!(["file.name", "count"]));
    let rows = q["rows"].as_array().unwrap();
    let row_a = rows.iter().find(|r| r["path"] == "a.md").expect("a.md row");
    assert_eq!(row_a["values"], json!(["a.md", 3]));
    let q2 = call_host(cx, &ws, &p, "bases.query", params(&[("path", json!("table.base")), ("view", json!("Cards"))]))
        .unwrap();
    assert_eq!(q2["view"], "Cards");

    // 28. workspace.active (null when no tab open)
    assert_eq!(call_host(cx, &ws, &p, "workspace.active", Map::new()).unwrap(), Value::Null);

    // 29. workspace.open (and new_tab)
    assert_eq!(call_host(cx, &ws, &p, "workspace.open", params(&[("path", json!("b.md"))])).unwrap(), json!({}));
    assert_eq!(
        call_host(cx, &ws, &p, "workspace.open", params(&[("path", json!("Notes/c.md")), ("new_tab", json!(true))]),)
            .unwrap(),
        json!({})
    );
    repaint(cx);

    // 30. workspace.tabs
    let tabs = call_host(cx, &ws, &p, "workspace.tabs", Map::new()).unwrap();
    let tabs = tabs.as_array().unwrap();
    assert_eq!(tabs.len(), 2);
    assert_eq!(tabs[0]["path"], "b.md");
    assert_eq!(tabs[0]["active"], false);
    assert_eq!(tabs[1]["path"], "Notes/c.md");
    assert_eq!(tabs[1]["active"], true);
    assert_eq!(tabs[1]["kind"], "note");
    assert_eq!(tabs[1]["group"], 0);
    assert_eq!(tabs[1]["index"], 1);
    assert!(tabs[1]["url"].is_null());

    // 31. editor.insert + workspace.active cursor & selection
    assert_eq!(
        call_host(cx, &ws, &p, "editor.insert", params(&[("text", json!("PREFIX "))])).unwrap(),
        json!({"path": "Notes/c.md"})
    );
    let active = call_host(cx, &ws, &p, "workspace.active", Map::new()).unwrap();
    assert_eq!(active["path"], "Notes/c.md");
    assert_eq!(active["unsaved"], true);
    assert_eq!(active["cursor"], 7);
    assert_eq!(active["selection"], json!({"start": 7, "end": 7, "text": ""}));

    // 32. settings.get & 33. settings.set
    let got = call_host(cx, &ws, &p, "settings.get", Map::new()).unwrap();
    assert_eq!(got["web_viewer_links"], false);
    assert_eq!(
        call_host(cx, &ws, &p, "settings.set", params(&[("key", json!("web_viewer_links")), ("value", json!(true))]),)
            .unwrap(),
        json!({})
    );
    let got = call_host(cx, &ws, &p, "settings.get", Map::new()).unwrap();
    assert_eq!(got["web_viewer_links"], true);
    assert!(crate::settings::load_from(&settings_file).web_viewer_links);

    // The switches of the page Interface and the editor take the same way.
    for (key, value) in [("ribbon", json!(false)), ("fold_headings", json!(false))] {
        call_host(cx, &ws, &p, "settings.set", params(&[("key", json!(key)), ("value", value.clone())])).unwrap();
        let got = call_host(cx, &ws, &p, "settings.get", Map::new()).unwrap();
        assert_eq!(got[key], value);
    }
    let settings = crate::settings::load_from(&settings_file);
    assert!(!settings.ribbon);
    assert!(!settings.fold_headings);

    for (key, value, expected) in [
        ("link_format", json!("relative"), json!("relative")),
        ("link_format", json!("unknown"), json!("shortest")),
        ("update_links", json!(false), json!(false)),
        ("use_wikilinks", json!(false), json!(false)),
        ("font_size", json!(18), json!(18)),
        ("font_size", json!(31), json!(31)),
        ("interface_font", json!("Custom Interface"), json!("Custom Interface")),
        ("text_font", json!("Custom Text"), json!("Custom Text")),
        ("monospace_font", json!("Custom Code"), json!("Custom Code")),
        ("all_file_types", json!(false), json!(false)),
        ("properties_in_document", json!("hidden"), json!("hidden")),
        ("properties_in_document", json!("other"), json!("source")),
        ("strict_line_breaks", json!(true), json!(true)),
        ("convert_pasted_html", json!(false), json!(false)),
        ("vim_keys", json!(true), json!(true)),
        ("indent_visual_width", json!(8), json!(8)),
        ("indent_visual_width", json!(40), json!(40)),
        ("indent_visual_width", json!(-3), json!(1)),
        ("accent", json!("blue"), json!("blue")),
        ("mode_in_status", json!(true), json!(true)),
        ("inline_title", json!(true), json!(true)),
        ("focus_new_tabs", json!(false), json!(false)),
        ("translucent_window", json!(true), json!(true)),
        ("startup_notice", json!(true), json!(true)),
        ("ribbon_hidden", json!(["theme", "switcher"]), json!(["switcher", "theme"])),
        ("window_frame", json!("native"), json!("native")),
        ("window_frame", json!("unknown"), json!("custom")),
    ] {
        call_host(cx, &ws, &p, "settings.set", params(&[("key", json!(key)), ("value", value)])).unwrap();
        let got = call_host(cx, &ws, &p, "settings.get", Map::new()).unwrap();
        let saved: Value = serde_json::from_slice(&fs::read(&settings_file).unwrap()).unwrap();
        assert_eq!(got[key], expected, "live {key}");
        assert_eq!(saved[key], expected, "saved {key}");
    }
    for (key, value) in [
        ("font_size", json!(16.0)),
        ("interface_font", json!(false)),
        ("text_font", json!(42)),
        ("monospace_font", json!([])),
        ("all_file_types", json!("false")),
        ("properties_in_document", json!(true)),
        ("strict_line_breaks", json!("true")),
        ("convert_pasted_html", json!("false")),
        ("vim_keys", json!("true")),
        ("indent_visual_width", json!(4.5)),
        ("indent_visual_width", json!("4")),
        ("mode_in_status", json!("true")),
        ("inline_title", json!("true")),
        ("focus_new_tabs", json!(0)),
        ("ribbon_hidden", json!("switcher")),
        ("ribbon_hidden", json!(["switcher", "other"])),
        ("window_frame", json!(true)),
    ] {
        let error =
            call_host(cx, &ws, &p, "settings.set", params(&[("key", json!(key)), ("value", value)])).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidParams, "{key}");
    }
    let titles = cx.read(|app| ws.read(app).note_inline_titles_for_test());
    assert!(!titles.is_empty());
    assert!(titles.into_iter().all(|show| show));
    // The option reaches every open note: with a reader installed, turning it on and
    // off again shows in the editors of the tabs this test opened.
    let reader: olivin_editor::HtmlSource = std::rc::Rc::new(|| Some("<h1>Title</h1>".to_owned()));
    cx.update(|_, cx| crate::set_html_paste(Some(reader), cx));
    for (on, convert) in [(json!(true), true), (json!(false), false)] {
        call_host(cx, &ws, &p, "settings.set", params(&[("key", json!("convert_pasted_html")), ("value", on.clone())]))
            .unwrap();
        let notes = cx.read(|app| ws.read(app).note_html_paste_for_test(app));
        assert!(!notes.is_empty());
        assert!(notes.into_iter().all(|paste| paste == convert), "{on}");
    }
    call_host(cx, &ws, &p, "settings.set", params(&[("key", json!("ribbon_hidden")), ("value", json!([]))])).unwrap();
    let got = call_host(cx, &ws, &p, "settings.get", Map::new()).unwrap();
    let saved: Value = serde_json::from_slice(&fs::read(&settings_file).unwrap()).unwrap();
    assert!(got.get("ribbon_hidden").is_none());
    assert!(saved.get("ribbon_hidden").is_none());

    // 34. web.open (now that web_viewer_links is true)
    assert_eq!(
        call_host(cx, &ws, &p, "web.open", params(&[("url", json!("https://example.com"))])).unwrap(),
        json!({})
    );
    let active = call_host(cx, &ws, &p, "workspace.active", Map::new()).unwrap();
    assert_eq!(active["kind"], "web");
    assert!(active["path"].is_null());
    assert!(active["url"].as_str().unwrap().starts_with("https://example.com"));
}

#[gpui::test]
fn every_error_named_in_the_contract_table(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("a.md", "dup dup\n"),
        ("b.md", "other\n"),
        ("bad.base", "views: not-a-list\n"),
        ("good.base", "views:\n  - type: table\n    name: Main\n"),
        ("Sub/x.md", "in sub\n"),
    ]);
    fs::write(fixture.root.join("binary.bin"), [0xff, 0xfe, 0x00, 0x80]).expect("write binary");

    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    setup_settings(cx, &ws, &fixture);
    repaint(cx);

    let p = full_profile();

    // commands.run: unknown id -> not_found
    assert_eq!(
        call_host(cx, &ws, &p, "commands.run", params(&[("id", json!("no:such-command"))])).unwrap_err().code,
        ErrorCode::NotFound
    );

    // files.list: missing folder or file as folder -> not_found
    assert_eq!(
        call_host(cx, &ws, &p, "files.list", params(&[("folder", json!("Nope"))])).unwrap_err().code,
        ErrorCode::NotFound
    );
    assert_eq!(
        call_host(cx, &ws, &p, "files.list", params(&[("folder", json!("a.md"))])).unwrap_err().code,
        ErrorCode::NotFound
    );

    // files.read: missing -> not_found; folder -> not_found; binary -> failed
    assert_eq!(
        call_host(cx, &ws, &p, "files.read", params(&[("path", json!("missing.md"))])).unwrap_err().code,
        ErrorCode::NotFound
    );
    assert_eq!(
        call_host(cx, &ws, &p, "files.read", params(&[("path", json!("Sub"))])).unwrap_err().code,
        ErrorCode::NotFound
    );
    assert_eq!(
        call_host(cx, &ws, &p, "files.read", params(&[("path", json!("binary.bin"))])).unwrap_err().code,
        ErrorCode::Failed
    );

    // files.create: existing -> exists
    assert_eq!(
        call_host(cx, &ws, &p, "files.create", params(&[("path", json!("a.md"))])).unwrap_err().code,
        ErrorCode::Exists
    );

    // files.write / append / prepend: missing -> not_found
    assert_eq!(
        call_host(cx, &ws, &p, "files.write", params(&[("path", json!("missing.md")), ("text", json!("x"))]))
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    assert_eq!(
        call_host(cx, &ws, &p, "files.append", params(&[("path", json!("missing.md")), ("text", json!("x"))]))
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    assert_eq!(
        call_host(cx, &ws, &p, "files.prepend", params(&[("path", json!("missing.md")), ("text", json!("x"))]))
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );

    // files.patch: missing target -> not_found; >1 match without all -> failed with count
    assert_eq!(
        call_host(
            cx,
            &ws,
            &p,
            "files.patch",
            params(&[("path", json!("a.md")), ("old", json!("nope")), ("new", json!("y"))]),
        )
        .unwrap_err()
        .code,
        ErrorCode::NotFound
    );
    let err = call_host(
        cx,
        &ws,
        &p,
        "files.patch",
        params(&[("path", json!("a.md")), ("old", json!("dup")), ("new", json!("y"))]),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::Failed);
    assert!(err.message.contains('2'), "error message must include match count: {}", err.message);

    // files.move: missing from -> not_found; existing to -> exists
    assert_eq!(
        call_host(cx, &ws, &p, "files.move", params(&[("from", json!("missing.md")), ("to", json!("c.md"))]))
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    assert_eq!(
        call_host(cx, &ws, &p, "files.move", params(&[("from", json!("a.md")), ("to", json!("b.md"))]))
            .unwrap_err()
            .code,
        ErrorCode::Exists
    );

    // files.delete: missing -> not_found
    assert_eq!(
        call_host(cx, &ws, &p, "files.delete", params(&[("path", json!("missing.md"))])).unwrap_err().code,
        ErrorCode::NotFound
    );

    // folders.create: existing -> exists
    assert_eq!(
        call_host(cx, &ws, &p, "folders.create", params(&[("path", json!("Sub"))])).unwrap_err().code,
        ErrorCode::Exists
    );

    // links.outgoing / backlinks / outline.read: missing -> not_found
    assert_eq!(
        call_host(cx, &ws, &p, "links.outgoing", params(&[("path", json!("missing.md"))])).unwrap_err().code,
        ErrorCode::NotFound
    );
    assert_eq!(
        call_host(cx, &ws, &p, "links.backlinks", params(&[("path", json!("missing.md"))])).unwrap_err().code,
        ErrorCode::NotFound
    );
    assert_eq!(
        call_host(cx, &ws, &p, "outline.read", params(&[("path", json!("missing.md"))])).unwrap_err().code,
        ErrorCode::NotFound
    );

    // properties.set: invalid value -> invalid_params; properties.remove: missing key -> not_found
    for bad in [json!(null), json!({"nested": 1}), json!([1, 2])] {
        assert_eq!(
            call_host(
                cx,
                &ws,
                &p,
                "properties.set",
                params(&[("path", json!("a.md")), ("name", json!("k")), ("value", bad)]),
            )
            .unwrap_err()
            .code,
            ErrorCode::InvalidParams
        );
    }
    assert_eq!(
        call_host(cx, &ws, &p, "properties.remove", params(&[("path", json!("a.md")), ("name", json!("missing"))]))
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );

    // bases.views & bases.query: parse error -> failed; missing view -> not_found
    let parse_err = call_host(cx, &ws, &p, "bases.views", params(&[("path", json!("bad.base"))])).unwrap_err();
    assert_eq!(parse_err.code, ErrorCode::Failed);
    assert!(!parse_err.message.is_empty());
    assert_eq!(
        call_host(cx, &ws, &p, "bases.query", params(&[("path", json!("good.base")), ("view", json!("NoSuchView"))]),)
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );

    // workspace.open: missing -> not_found
    assert_eq!(
        call_host(cx, &ws, &p, "workspace.open", params(&[("path", json!("missing.md"))])).unwrap_err().code,
        ErrorCode::NotFound
    );

    // editor.insert: no active note -> failed
    assert_eq!(
        call_host(cx, &ws, &p, "editor.insert", params(&[("text", json!("hi"))])).unwrap_err().code,
        ErrorCode::Failed
    );

    // web.open: web_viewer_links off -> failed with the setting named; non-http scheme -> failed naming the address
    let err = call_host(cx, &ws, &p, "web.open", params(&[("url", json!("https://example.com"))])).unwrap_err();
    assert_eq!(err.code, ErrorCode::Failed);
    assert_eq!(err.message, "web pages in the app are off (the setting web_viewer_links)");
    call_host(cx, &ws, &p, "settings.set", params(&[("key", json!("web_viewer_links")), ("value", json!(true))]))
        .unwrap();
    let err = call_host(cx, &ws, &p, "web.open", params(&[("url", json!("file:///etc/passwd"))])).unwrap_err();
    assert_eq!(err.code, ErrorCode::Failed);
    assert_eq!(err.message, "not an http or https address: file:///etc/passwd");

    // settings.set: unknown key -> not_found; invalid value -> invalid_params; non-page key -> failed
    assert_eq!(
        call_host(cx, &ws, &p, "settings.set", params(&[("key", json!("no_such_key")), ("value", json!(1))]))
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    assert_eq!(
        call_host(cx, &ws, &p, "settings.set", params(&[("key", json!("editor_mode")), ("value", json!("sideways"))]))
            .unwrap_err()
            .code,
        ErrorCode::InvalidParams
    );
    assert_eq!(
        call_host(cx, &ws, &p, "settings.set", params(&[("key", json!("sidebar_width")), ("value", json!(300))]))
            .unwrap_err()
            .code,
        ErrorCode::Failed
    );
    assert_eq!(
        call_host(cx, &ws, &p, "settings.set", params(&[("key", json!("search_sort")), ("value", json!("relevance"))]))
            .unwrap_err()
            .code,
        ErrorCode::Failed
    );
}

#[gpui::test]
fn deny_on_private_folder_leaks_nothing_across_all_methods(cx: &mut TestAppContext) {
    let base_yaml = "views:\n  - type: table\n    name: All\n    order:\n      - file.name\n";
    let fixture = Fixture::new(&[
        ("Public/pub.md", "# PublicHeading\n\nlinks [[secret]] #shared #pubonly\n"),
        (
            "Private/secret.md",
            "---\nclassified: yes\n---\n# SecretHeading\n\ntopsecretneedle [[pub]] [[PrivMissing]] #shared #privonly\n",
        ),
        ("all.base", base_yaml),
    ]);
    let launch = Launch { open: vec!["Public/pub.md".to_owned(), "Private/secret.md".to_owned()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    repaint(cx);

    let restricted = Profile {
        name: "restricted".to_owned(),
        token: new_token().expect("token"),
        allow: vec!["*".to_owned()],
        ask: Vec::new(),
        deny: vec!["files.*(Private/**)".to_owned()],
        otherwise: Otherwise::Deny,
    };

    // files.list (root & recursive)
    let list = call_host(cx, &ws, &restricted, "files.list", params(&[("recursive", json!(true))])).unwrap();
    let list_str = list.to_string();
    assert!(!list_str.contains("Private") && !list_str.contains("secret"), "files.list leaked: {list_str}");

    // search.query & search.files
    assert_eq!(
        call_host(cx, &ws, &restricted, "search.query", params(&[("query", json!("topsecretneedle"))])).unwrap(),
        json!([])
    );
    assert_eq!(
        call_host(cx, &ws, &restricted, "search.files", params(&[("query", json!("secret"))])).unwrap(),
        json!([])
    );

    // links.outgoing: public link to denied target has path: null; direct call on denied file is denied
    let out = call_host(cx, &ws, &restricted, "links.outgoing", params(&[("path", json!("Public/pub.md"))])).unwrap();
    assert_eq!(out, json!([{"target": "secret", "heading": null, "path": null}]));
    assert_eq!(
        call_host(cx, &ws, &restricted, "links.outgoing", params(&[("path", json!("Private/secret.md"))]))
            .unwrap_err()
            .code,
        ErrorCode::PermissionDenied
    );

    // links.backlinks
    assert_eq!(
        call_host(cx, &ws, &restricted, "links.backlinks", params(&[("path", json!("Public/pub.md"))])).unwrap(),
        json!([])
    );
    let err = call_host(cx, &ws, &restricted, "links.backlinks", params(&[("path", json!("Private/secret.md"))]))
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::PermissionDenied);
    assert_eq!(err.message, "a deny rule of the profile refuses files.read");
    assert_eq!(err.needs, None, "a deny rule needs no rule to be opened");

    // links.unresolved: PrivMissing from Private/secret.md must not appear
    assert_eq!(call_host(cx, &ws, &restricted, "links.unresolved", Map::new()).unwrap(), json!([]));

    // tags.list & tags.files: count excludes Private, privonly omitted
    let tags = call_host(cx, &ws, &restricted, "tags.list", Map::new()).unwrap();
    assert_eq!(tags, json!([{"tag": "pubonly", "notes": 1}, {"tag": "shared", "notes": 1}]));
    assert_eq!(
        call_host(cx, &ws, &restricted, "tags.files", params(&[("tag", json!("shared"))])).unwrap(),
        json!([{"path": "Public/pub.md"}])
    );
    assert_eq!(
        call_host(cx, &ws, &restricted, "tags.files", params(&[("tag", json!("privonly"))])).unwrap(),
        json!([])
    );

    // properties.read / set / remove & outline.read on Private/secret.md -> permission_denied
    assert_eq!(
        call_host(cx, &ws, &restricted, "properties.read", params(&[("path", json!("Private/secret.md"))]))
            .unwrap_err()
            .code,
        ErrorCode::PermissionDenied
    );
    assert_eq!(
        call_host(
            cx,
            &ws,
            &restricted,
            "properties.set",
            params(&[("path", json!("Private/secret.md")), ("name", json!("x")), ("value", json!("y"))]),
        )
        .unwrap_err()
        .code,
        ErrorCode::PermissionDenied
    );
    assert_eq!(
        call_host(
            cx,
            &ws,
            &restricted,
            "properties.remove",
            params(&[("path", json!("Private/secret.md")), ("name", json!("classified"))]),
        )
        .unwrap_err()
        .code,
        ErrorCode::PermissionDenied
    );
    assert_eq!(
        call_host(cx, &ws, &restricted, "outline.read", params(&[("path", json!("Private/secret.md"))]))
            .unwrap_err()
            .code,
        ErrorCode::PermissionDenied
    );

    // graph.read: no Private node, no PrivMissing unresolved node, no edge, Public/pub.md degree is 0
    let graph = call_host(cx, &ws, &restricted, "graph.read", Map::new()).unwrap();
    let graph_str = graph.to_string();
    assert!(!graph_str.contains("Private") && !graph_str.contains("privmissing"), "graph leaked: {graph_str}");
    let pub_node = graph["nodes"].as_array().unwrap().iter().find(|n| n["id"] == "Public/pub.md").unwrap();
    assert_eq!(pub_node["degree"], 0);
    assert_eq!(graph["edges"], json!([]));

    // bases.query: no row for Private/secret.md
    let base_res = call_host(cx, &ws, &restricted, "bases.query", params(&[("path", json!("all.base"))])).unwrap();
    assert!(!base_res.to_string().contains("Private"), "bases.query leaked: {base_res}");

    // workspace.tabs: Private tab omitted
    let tabs = call_host(cx, &ws, &restricted, "workspace.tabs", Map::new()).unwrap();
    assert_eq!(tabs.as_array().unwrap().len(), 1);
    assert_eq!(tabs[0]["path"], "Public/pub.md");

    // workspace.active (Private/secret.md is active): only `kind`
    let active = call_host(cx, &ws, &restricted, "workspace.active", Map::new()).unwrap();
    assert_eq!(active, json!({"kind": "note"}));

    // editor.insert on active hidden note -> permission_denied with no needs and no hidden path in message
    let err = call_host(cx, &ws, &restricted, "editor.insert", params(&[("text", json!("hack"))])).unwrap_err();
    assert_eq!(err.code, ErrorCode::PermissionDenied);
    assert_eq!(err.needs, None);
    assert_eq!(err.message, "a file is not open to this profile");
    assert!(!err.message.contains("Private"));
    assert!(!disk(&fixture, "Private/secret.md").contains("hack"));

    // editor.insert on active readable note without files.write -> keeps needs
    let read_only_insert = Profile {
        name: "ro-insert".to_owned(),
        token: new_token().expect("token"),
        allow: vec!["@read".to_owned(), "workspace.open".to_owned(), "editor.insert".to_owned()],
        ask: Vec::new(),
        deny: Vec::new(),
        otherwise: Otherwise::Deny,
    };
    call_host(cx, &ws, &read_only_insert, "workspace.open", params(&[("path", json!("Public/pub.md"))])).unwrap();
    let err = call_host(cx, &ws, &read_only_insert, "editor.insert", params(&[("text", json!("x"))])).unwrap_err();
    assert_eq!(err.code, ErrorCode::PermissionDenied);
    assert_eq!(err.needs.as_deref(), Some("files.write(Public/pub.md)"));
}

#[gpui::test]
fn current_text_edits_land_on_unsaved_tab_and_preserve_both(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "base\n")]);
    let launch = Launch { open: vec!["a.md".to_owned()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    repaint(cx);

    // User types unsaved text at start of note.
    cx.simulate_input("user ");
    repaint(cx);
    assert_eq!(disk(&fixture, "a.md"), "base\n", "user edit is not saved yet");

    let p = full_profile();
    let read = call_host(cx, &ws, &p, "files.read", params(&[("path", json!("a.md"))])).unwrap();
    assert_eq!(read, json!({"path": "a.md", "text": "user base\n", "unsaved": true}));

    // Agent appends on top of unsaved text -> tab and disk hold both, tab is now saved.
    call_host(cx, &ws, &p, "files.append", params(&[("path", json!("a.md")), ("text", json!("agent"))])).unwrap();
    assert_eq!(disk(&fixture, "a.md"), "user base\nagent");
    let read = call_host(cx, &ws, &p, "files.read", params(&[("path", json!("a.md"))])).unwrap();
    assert_eq!(read, json!({"path": "a.md", "text": "user base\nagent", "unsaved": false}));

    // Same for properties.set over another unsaved edit.
    cx.simulate_input("more ");
    repaint(cx);
    call_host(
        cx,
        &ws,
        &p,
        "properties.set",
        params(&[("path", json!("a.md")), ("name", json!("k")), ("value", json!("v"))]),
    )
    .unwrap();
    let on_disk = disk(&fixture, "a.md");
    assert!(on_disk.contains("k: v") && on_disk.contains("more ") && on_disk.contains("user base\nagent"));
}

#[gpui::test]
fn files_write_conflict_and_force(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "original")]);
    let launch = Launch { open: vec!["a.md".to_owned()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    repaint(cx);

    cx.simulate_input("unsaved ");
    repaint(cx);

    let p = full_profile();
    let err = call_host(cx, &ws, &p, "files.write", params(&[("path", json!("a.md")), ("text", json!("replaced"))]))
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Conflict);
    assert_eq!(disk(&fixture, "a.md"), "original");

    call_host(
        cx,
        &ws,
        &p,
        "files.write",
        params(&[("path", json!("a.md")), ("text", json!("replaced")), ("force", json!(true))]),
    )
    .unwrap();
    assert_eq!(disk(&fixture, "a.md"), "replaced");
    let read = call_host(cx, &ws, &p, "files.read", params(&[("path", json!("a.md"))])).unwrap();
    assert_eq!(read, json!({"path": "a.md", "text": "replaced", "unsaved": false}));
}

#[gpui::test]
fn failed_agent_write_keeps_the_note_draft_and_undo(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "original")]);
    let launch = Launch { open: vec!["a.md".to_owned()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    repaint(cx);

    cx.simulate_input("unsaved ");
    repaint(cx);
    fs::write(fixture.root.join("a.md"), "outside").unwrap();
    let p = full_profile();
    let error = call_host(
        cx,
        &ws,
        &p,
        "files.write",
        params(&[("path", json!("a.md")), ("text", json!("agent")), ("force", json!(true))]),
    )
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Failed);
    assert_eq!(disk(&fixture, "a.md"), "outside");
    let read = call_host(cx, &ws, &p, "files.read", params(&[("path", json!("a.md"))])).unwrap();
    assert_eq!(read, json!({"path": "a.md", "text": "unsaved original", "unsaved": true}));

    cx.simulate_keystrokes("secondary-z");
    repaint(cx);
    let read = call_host(cx, &ws, &p, "files.read", params(&[("path", json!("a.md"))])).unwrap();
    assert_eq!(read["text"], "original");
}

#[gpui::test]
fn agent_write_does_not_replace_a_conflicting_open_base_or_whiteboard(cx: &mut TestAppContext) {
    let original_base = "views: [{type: table, name: Original}]\n";
    let original_board = r#"{"nodes":[],"edges":[]}"#;
    let fixture = Fixture::new(&[("Table.base", original_base), ("Board.canvas", original_board)]);
    let launch = Launch { open: vec!["Table.base".to_owned(), "Board.canvas".to_owned()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    let p = full_profile();
    for (name, outside, agent) in [
        ("Table.base", "views: [{type: table, name: Outside}]\n", "views: [{type: table, name: Agent}]\n"),
        (
            "Board.canvas",
            "{\"nodes\":[], \"edges\":[]}",
            r#"{"nodes":[{"id":"a","x":0,"y":0,"width":80,"height":60,"type":"text","text":"agent"}],"edges":[]}"#,
        ),
    ] {
        let args = || params(&[("path", json!(name))]);
        call_host(cx, &ws, &p, "workspace.open", args()).unwrap();
        repaint(cx);
        let original = call_host(cx, &ws, &p, "files.read", args()).unwrap();
        fs::write(fixture.root.join(name), outside).unwrap();
        let error = call_host(cx, &ws, &p, "files.write", params(&[("path", json!(name)), ("text", json!(agent))]))
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Failed);
        assert_eq!(disk(&fixture, name), outside);
        assert_eq!(call_host(cx, &ws, &p, "files.read", args()).unwrap(), original);
    }
}

#[gpui::test]
fn exact_path_case_mismatch_and_missing_parent_are_not_found(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Notes/alpha.md", "hello")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    repaint(cx);

    let p = full_profile();

    // Case mismatch must be not_found even on case-insensitive file systems.
    for wrong in ["Notes/ALPHA.md", "notes/alpha.md", "NOTES/alpha.md"] {
        assert_eq!(
            call_host(cx, &ws, &p, "files.read", params(&[("path", json!(wrong))])).unwrap_err().code,
            ErrorCode::NotFound,
            "{wrong}"
        );
        assert_eq!(
            call_host(cx, &ws, &p, "files.write", params(&[("path", json!(wrong)), ("text", json!("x"))]))
                .unwrap_err()
                .code,
            ErrorCode::NotFound,
            "{wrong}"
        );
    }
    assert_eq!(
        call_host(cx, &ws, &p, "files.list", params(&[("folder", json!("notes"))])).unwrap_err().code,
        ErrorCode::NotFound
    );

    // Missing parent or wrong-case parent on create/move/folders.create -> not_found, no folders made.
    assert_eq!(
        call_host(cx, &ws, &p, "files.create", params(&[("path", json!("Missing/x.md"))])).unwrap_err().code,
        ErrorCode::NotFound
    );
    assert_eq!(
        call_host(cx, &ws, &p, "files.create", params(&[("path", json!("notes/x.md"))])).unwrap_err().code,
        ErrorCode::NotFound
    );
    assert_eq!(
        call_host(cx, &ws, &p, "folders.create", params(&[("path", json!("Missing/Sub"))])).unwrap_err().code,
        ErrorCode::NotFound
    );
    assert_eq!(
        call_host(
            cx,
            &ws,
            &p,
            "files.move",
            params(&[("from", json!("Notes/alpha.md")), ("to", json!("Missing/alpha.md"))]),
        )
        .unwrap_err()
        .code,
        ErrorCode::NotFound
    );
    assert!(!fixture.root.join("Missing").exists());
}

#[gpui::test]
fn files_create_with_open_requires_workspace_open(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "hello")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    repaint(cx);

    let write_only = Profile {
        name: "write-only".to_owned(),
        token: new_token().expect("token"),
        allow: vec!["@read".to_owned(), "@write".to_owned()],
        ask: Vec::new(),
        deny: Vec::new(),
        otherwise: Otherwise::Deny,
    };

    // With open: true and no workspace.open permission -> permission_denied and no file created.
    let err = call_host(
        cx,
        &ws,
        &write_only,
        "files.create",
        params(&[("path", json!("nope.md")), ("text", json!("x")), ("open", json!(true))]),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::PermissionDenied);
    assert_eq!(err.needs.as_deref(), Some("workspace.open(nope.md)"));
    assert!(!fixture.root.join("nope.md").exists());

    // Without open -> unchanged, creates the file.
    let ok = call_host(cx, &ws, &write_only, "files.create", params(&[("path", json!("ok.md")), ("text", json!("y"))]))
        .unwrap();
    assert_eq!(ok, json!({"path": "ok.md"}));
    assert_eq!(disk(&fixture, "ok.md"), "y");
}

#[gpui::test]
fn folder_move_or_delete_with_denied_child_is_permission_denied_and_leaves_all_intact(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Work/ok.md", "ok"), ("Work/Private/secret.md", "secret")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    repaint(cx);

    // Hidden child (may_read is false): no needs and no hidden path in error message.
    let hidden_profile = Profile {
        name: "hidden".to_owned(),
        token: new_token().expect("token"),
        allow: vec!["*".to_owned()],
        ask: Vec::new(),
        deny: vec!["files.*(Work/Private/**)".to_owned()],
        otherwise: Otherwise::Deny,
    };

    let move_err =
        call_host(cx, &ws, &hidden_profile, "files.move", params(&[("from", json!("Work")), ("to", json!("Archive"))]))
            .unwrap_err();
    assert_eq!(move_err.code, ErrorCode::PermissionDenied);
    assert_eq!(move_err.needs, None);
    assert_eq!(move_err.message, "a file is not open to this profile");
    assert!(!move_err.message.contains("Private"));
    assert!(fixture.root.join("Work/ok.md").exists());
    assert!(fixture.root.join("Work/Private/secret.md").exists());
    assert!(!fixture.root.join("Archive").exists());

    let del_err = call_host(cx, &ws, &hidden_profile, "files.delete", params(&[("path", json!("Work"))])).unwrap_err();
    assert_eq!(del_err.code, ErrorCode::PermissionDenied);
    assert_eq!(del_err.needs, None);
    assert_eq!(del_err.message, "a file is not open to this profile");
    assert!(!del_err.message.contains("Private"));
    assert!(fixture.root.join("Work/ok.md").exists());
    assert!(fixture.root.join("Work/Private/secret.md").exists());

    // Readable child (may_read is true, only move/delete denied): the deny rule is named, so no needs.
    let readable_profile = Profile {
        name: "readable".to_owned(),
        token: new_token().expect("token"),
        allow: vec!["*".to_owned()],
        ask: Vec::new(),
        deny: vec!["files.move(Work/ok.md)".to_owned(), "files.delete(Work/ok.md)".to_owned()],
        otherwise: Otherwise::Deny,
    };

    let move_err = call_host(
        cx,
        &ws,
        &readable_profile,
        "files.move",
        params(&[("from", json!("Work")), ("to", json!("Archive"))]),
    )
    .unwrap_err();
    assert_eq!(move_err.code, ErrorCode::PermissionDenied);
    assert_eq!(move_err.message, "a deny rule of the profile refuses files.move");
    assert_eq!(move_err.needs, None);

    let del_err =
        call_host(cx, &ws, &readable_profile, "files.delete", params(&[("path", json!("Work"))])).unwrap_err();
    assert_eq!(del_err.code, ErrorCode::PermissionDenied);
    assert_eq!(del_err.message, "a deny rule of the profile refuses files.delete");
    assert_eq!(del_err.needs, None);
}

#[gpui::test]
fn server_lifecycle_no_file_disabled_enabled_and_close_vault(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "hello")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    repaint(cx);

    // 1. Never told an agents file -> no server.
    assert!(cx.read(|app| ws.read(app).agent_port_for_test()).is_none());

    let agents_file = fixture.dir.path().join("agents.json");
    let run = fixture.dir.path().join("run");
    let files = || std::fs::read_dir(&run).map_or(0, Iterator::count);

    // 2. Missing agents file -> no server.
    ws.update(cx, |ws, cx| ws.set_agents_file(agents_file.clone(), cx));
    assert!(cx.read(|app| ws.read(app).agent_port_for_test()).is_none());
    assert_eq!(files(), 0);

    // 3. Agents file with enabled: false -> no server.
    let disabled = Agents { enabled: false, profiles: vec![full_profile()] };
    disabled.save_to(&agents_file).expect("save disabled agents");
    ws.update(cx, |ws, cx| ws.set_agents_file(agents_file.clone(), cx));
    assert!(cx.read(|app| ws.read(app).agent_port_for_test()).is_none());
    assert_eq!(files(), 0);

    // 4. Agents file with enabled: true -> server runs and endpoint file exists.
    let enabled = Agents { enabled: true, profiles: vec![full_profile()] };
    enabled.save_to(&agents_file).expect("save enabled agents");
    ws.update(cx, |ws, cx| ws.set_agents_file(agents_file, cx));
    assert!(cx.read(|app| ws.read(app).agent_port_for_test()).is_some());
    assert_eq!(files(), 1, "endpoint file must exist while enabled");

    // 5. Vault closes -> endpoint file is gone.
    cx.update(|window, app| {
        let cmd = crate::commands::find("app:close-vault").expect("close-vault command");
        window.dispatch_action((cmd.action)(), app);
    });
    cx.run_until_parked();
    repaint(cx);
    assert_eq!(files(), 0, "endpoint file must be deleted when vault closes");
}

#[gpui::test]
fn real_server_client_calls_app_info_and_files_read(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "from vault")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    repaint(cx);

    let token = new_token().expect("token");
    let agents_file = fixture.dir.path().join("agents.json");
    let agents = Agents {
        enabled: true,
        profiles: vec![Profile {
            name: "client".to_owned(),
            token: token.clone(),
            allow: vec!["@read".to_owned()],
            ask: vec!["files.delete".to_owned()],
            deny: Vec::new(),
            otherwise: Otherwise::Deny,
        }],
    };
    agents.save_to(&agents_file).expect("save agents");
    ws.update(cx, |ws, cx| ws.set_agents_file(agents_file, cx));
    let port = cx.read(|app| ws.read(app).agent_port_for_test()).expect("server running");

    let handle = thread::spawn(move || {
        let mut client = Client::connect(port, &token, "test-cli").expect("connect");
        let info = client.call("app.info", Map::new()).expect("app.info");
        let read = client.call("files.read", params(&[("path", json!("a.md"))])).expect("files.read");
        let ask_err = client.call("files.delete", params(&[("path", json!("a.md"))])).unwrap_err();
        (info, read, ask_err)
    });

    super::agent_ask::agent_ask_tests::await_condition(cx, |cx| {
        cx.read(|app| ws.read(app).agent_asks.dialog().is_some())
    });
    advance(cx, 500);
    cx.simulate_keystrokes("escape");
    repaint(cx);
    let (info, read, ask_err) = wait_for_thread(cx, handle, Duration::from_secs(5));
    assert_eq!(info["name"], "Olivine");
    assert_eq!(info["api"], 1);
    assert_eq!(read, json!({"path": "a.md", "text": "from vault", "unsaved": false}));
    assert!(matches!(ask_err, olivin_agent_api::ClientError::Api(ApiError { code: ErrorCode::PermissionDenied, .. })));

    ws.update(cx, |ws, _| ws.stop_agent_server());
}

#[gpui::test]
fn real_server_client_receives_file_changed_event_after_save(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "before")]);
    let launch = Launch { open: vec!["a.md".to_owned()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    repaint(cx);

    let token = new_token().expect("token");
    let agents_file = fixture.dir.path().join("agents.json");
    let agents = Agents {
        enabled: true,
        profiles: vec![Profile {
            name: "watcher".to_owned(),
            token: token.clone(),
            allow: vec!["@read".to_owned()],
            ask: Vec::new(),
            deny: Vec::new(),
            otherwise: Otherwise::Deny,
        }],
    };
    agents.save_to(&agents_file).expect("save agents");
    ws.update(cx, |ws, cx| ws.set_agents_file(agents_file, cx));
    let port = cx.read(|app| ws.read(app).agent_port_for_test()).expect("server running");

    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<()>();
    let handle = thread::spawn(move || {
        let mut client = Client::connect(port, &token, "events-cli").expect("connect");
        client.call("events.subscribe", params(&[("kinds", json!(["file.changed"]))])).expect("subscribe");
        let _ = ready_tx.send(());
        client.next_event().expect("next_event")
    });

    ready_rx.recv_timeout(Duration::from_secs(5)).expect("client subscribed");

    // Edit the open note and save it -> server emits file.changed.
    cx.simulate_input("after ");
    repaint(cx);
    ws.update(cx, |ws, cx| ws.save_all(cx));

    let event = wait_for_thread(cx, handle, Duration::from_secs(5));
    assert_eq!(event["kind"], "file.changed");
    assert_eq!(event["paths"], json!(["a.md"]));

    ws.update(cx, |ws, _| ws.stop_agent_server());
}

#[gpui::test]
fn real_server_emits_created_renamed_deleted_and_tab_active_events(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "hello"), ("Private/secret.md", "shh")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    repaint(cx);

    let token = new_token().expect("token");
    let agents_file = fixture.dir.path().join("agents.json");
    let agents = Agents {
        enabled: true,
        profiles: vec![Profile {
            name: "events".to_owned(),
            token: token.clone(),
            allow: vec!["*".to_owned()],
            ask: Vec::new(),
            deny: vec!["files.*(Private/**)".to_owned()],
            otherwise: Otherwise::Deny,
        }],
    };
    agents.save_to(&agents_file).expect("save agents");
    ws.update(cx, |ws, cx| ws.set_agents_file(agents_file, cx));
    let port = cx.read(|app| ws.read(app).agent_port_for_test()).expect("server running");

    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<()>();
    let handle = thread::spawn(move || {
        let mut client = Client::connect(port, &token, "events-all").expect("connect");
        client.call("events.subscribe", Map::new()).expect("subscribe all");
        let _ = ready_tx.send(());
        let mut events = Vec::new();
        for _ in 0..4 {
            events.push(client.next_event().expect("event"));
        }
        events
    });

    ready_rx.recv_timeout(Duration::from_secs(5)).expect("client subscribed");

    let p = full_profile();
    // 1. file.created
    call_host(cx, &ws, &p, "files.create", params(&[("path", json!("new.md")), ("text", json!("x"))])).unwrap();
    // 2. file.renamed
    call_host(cx, &ws, &p, "files.move", params(&[("from", json!("new.md")), ("to", json!("moved.md"))])).unwrap();
    // 3. file.deleted
    call_host(cx, &ws, &p, "files.delete", params(&[("path", json!("moved.md"))])).unwrap();
    // 4. Denied file tab opened -> must NOT be delivered; then allowed tab opened -> tab.active delivered.
    call_host(cx, &ws, &p, "workspace.open", params(&[("path", json!("Private/secret.md"))])).unwrap();
    call_host(cx, &ws, &p, "workspace.open", params(&[("path", json!("a.md"))])).unwrap();

    let events = wait_for_thread(cx, handle, Duration::from_secs(5));
    assert_eq!(events[0]["kind"], "file.created");
    assert_eq!(events[0]["paths"], json!(["new.md"]));
    assert_eq!(events[1]["kind"], "file.renamed");
    assert_eq!(events[1]["paths"], json!(["new.md", "moved.md"]));
    assert_eq!(events[1]["from"], "new.md");
    assert_eq!(events[1]["to"], "moved.md");
    assert_eq!(events[2]["kind"], "file.deleted");
    assert_eq!(events[2]["paths"], json!(["moved.md"]));
    assert_eq!(events[3]["kind"], "tab.active");
    assert_eq!(events[3]["paths"], json!(["a.md"]));
    assert_eq!(events[3]["tab"], "note");
    ws.update(cx, |ws, _| ws.stop_agent_server());
}
