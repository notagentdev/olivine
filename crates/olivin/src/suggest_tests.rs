use std::fs;
use std::path::Path;

use olivin_core::VaultPath;
use olivin_editor::{SuggestKind, SuggestRequest};
use olivin_index::NewLink;

use crate::{Session, suggest::Cache};

fn path(s: &str) -> VaultPath {
    VaultPath::new(s).unwrap()
}
fn write(root: &Path, name: &str, text: &str) {
    let file = path(name).to_fs(root);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

#[test]
fn answers_cover_link_alias_heading_block_tag_and_command() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "from.md", "");
    write(dir.path(), "one/Same.md", "# Heading\n\n- A block ^abc\n\n12. [x] Ordered ^done\n\nNo id\n\n#topic/child\n");
    write(dir.path(), "two/Same.md", "---\ntitle: Special title\naliases: [Alpha alias, Beta alias]\n---\n");
    write(dir.path(), "picture.png", "data");
    write(dir.path(), "paper.pdf", "data");
    let session = Session::load(dir.path()).unwrap().0;
    let from = path("from.md");
    let mut cache = Cache::default();
    let mut ask = |kind, query: &str| {
        cache.answer(
            &session,
            &from,
            &SuggestRequest { kind, query: query.into() },
            &[from.clone(), path("picture.png")],
            NewLink::default(),
            |p| session.read_note(p).ok(),
        )
    };
    let recent = ask(SuggestKind::Link, "");
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].label, "picture.png");
    let names = ask(SuggestKind::Link, "Same");
    assert_eq!(names.len(), 2);
    assert!(names.iter().any(|row| row.insert.contains('/')));
    let alias = ask(SuggestKind::Link, "Alpha alias");
    assert_eq!(alias[0].label, "Alpha alias");
    assert!(alias[0].insert.ends_with("|Alpha alias"));
    assert_eq!(ask(SuggestKind::Embed, "picture")[0].label, "picture.png");
    assert_eq!(ask(SuggestKind::Heading { target: "one/Same".into() }, "Head")[0].detail.as_deref(), Some("H1"));
    assert!(ask(SuggestKind::Heading { target: "missing".into() }, "").is_empty());
    let blocks = ask(SuggestKind::Block { target: "one/Same".into() }, "block");
    assert_eq!(blocks[0].insert, "abc");
    assert_eq!(blocks[0].label, "A block");
    assert!(ask(SuggestKind::Block { target: "missing".into() }, "").is_empty());
    let ordered = ask(SuggestKind::Block { target: "one/Same".into() }, "Ordered");
    assert_eq!(ordered[0].label, "Ordered");
    assert_eq!(ordered[0].insert, "done");
    assert_eq!(ask(SuggestKind::Tag, "child")[0].insert, "topic/child");
    assert!(ask(SuggestKind::Command, "toggle").iter().any(|row| row.insert == "editor:toggle-source"));
}

#[test]
fn a_block_is_offered_with_its_whole_first_line() {
    let dir = tempfile::tempdir().unwrap();
    let line = "a long line of words ".repeat(20);
    write(dir.path(), "Note.md", &line);
    let session = Session::load(dir.path()).unwrap().0;
    let rows = Cache::default().answer(
        &session,
        &path("Note.md"),
        &SuggestRequest { kind: SuggestKind::Block { target: String::new() }, query: String::new() },
        &[],
        NewLink::default(),
        |p| session.read_note(p).ok(),
    );
    assert_eq!(rows[0].label, line.trim());
}

#[test]
fn every_matching_file_is_offered_for_a_link() {
    let dir = tempfile::tempdir().unwrap();
    for i in 0..200 {
        write(dir.path(), &format!("match{i}.md"), "");
    }
    let session = Session::load(dir.path()).unwrap().0;
    let mut cache = Cache::default();
    let rows = cache.answer(
        &session,
        &path("match0.md"),
        &SuggestRequest { kind: SuggestKind::Link, query: "match".into() },
        &[],
        NewLink::default(),
        |_| None,
    );
    assert_eq!(rows.len(), 200);
}

#[gpui::test]
fn typing_a_link_and_accepting_it(cx: &mut gpui::TestAppContext) {
    use crate::root::Launch;
    use crate::ui_tests::{Fixture, opening, repaint, start, text, workspace};
    let fixture = Fixture::new(&[("from.md", ""), ("Abacus.md", "")]);
    let launch = Launch { open: vec!["from.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    for input in ["[", "[", "a", "b"] {
        cx.simulate_input(input);
        repaint(cx);
    }
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(text(cx, &workspace).as_deref(), Some("[[Abacus]]"));
}

#[gpui::test]
fn typing_a_tag_and_accepting_it(cx: &mut gpui::TestAppContext) {
    use crate::root::Launch;
    use crate::ui_tests::{Fixture, opening, repaint, start, text, workspace};
    let fixture = Fixture::new(&[("from.md", ""), ("other.md", "#topic/child")]);
    let launch = Launch { open: vec!["from.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    for input in ["#", "t", "o"] {
        cx.simulate_input(input);
        repaint(cx);
    }
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(text(cx, &workspace).as_deref(), Some("#topic "));
}

#[gpui::test]
fn typing_a_heading_and_accepting_it(cx: &mut gpui::TestAppContext) {
    use crate::root::Launch;
    use crate::ui_tests::{Fixture, opening, repaint, start, text, workspace};
    let fixture = Fixture::new(&[("from.md", ""), ("Note.md", "# The heading")]);
    let launch = Launch { open: vec!["from.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    for input in ["[", "[", "N", "o", "t", "e", "#"] {
        cx.simulate_input(input);
        repaint(cx);
    }
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(text(cx, &workspace).as_deref(), Some("[[Note#The heading]]"));
}

#[gpui::test]
fn typing_a_command_runs_it(cx: &mut gpui::TestAppContext) {
    use crate::root::Launch;
    use crate::ui_tests::{Fixture, opening, repaint, start, text, workspace};
    let fixture = Fixture::new(&[("from.md", "")]);
    let launch = Launch { open: vec!["from.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    let before = workspace.read_with(cx, |w, cx| w.note_modes_for_test(cx));
    // A query only this command matches: other commands start with "Toggle" too.
    for input in ["/", "L", "i", "v", "e"] {
        cx.simulate_input(input);
        repaint(cx);
    }
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_ne!(workspace.read_with(cx, |w, cx| w.note_modes_for_test(cx)), before);
    assert_eq!(text(cx, &workspace).as_deref(), Some(""));
}

#[test]
#[ignore = "benchmark: generates 10,000 notes"]
fn benchmark_link_answers() {
    use std::time::Instant;
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    olivin_vault::generate_vault(&vault, 10_000, 42).unwrap();
    let session = Session::load(&vault).unwrap().0;
    let from = session.entries().iter().find(|e| !e.is_dir).unwrap().path.clone();
    let request = SuggestRequest { kind: SuggestKind::Link, query: "not".into() };
    let mut cache = Cache::default();
    let start = Instant::now();
    cache.answer(&session, &from, &request, &[], NewLink::default(), |_| None);
    println!("first answer including cache build: {:?}", start.elapsed());
    let mut times = Vec::new();
    for _ in 0..15 {
        let start = Instant::now();
        cache.answer(&session, &from, &request, &[], NewLink::default(), |_| None);
        times.push(start.elapsed());
    }
    times.sort();
    println!("median cached answer: {:?}", times[7]);
}

const NOTE: &str = "---\nkey: value\n---\n\n# Title\n\nFirst para\n\n- item ^abc\n\n```\ncode\n```\n";

#[test]
fn blocks_without_an_id_are_listed_in_order_with_an_id_made_for_them() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "from.md", "");
    write(dir.path(), "Note.md", "on disk");
    let session = Session::load(dir.path()).unwrap().0;
    let from = path("from.md");
    let mut cache = Cache::default();
    let request = SuggestRequest { kind: SuggestKind::Block { target: "Note".into() }, query: String::new() };
    // The text of the note as the workspace has it, not the disk.
    let rows = cache.answer(&session, &from, &request, &[], NewLink::default(), |_| Some(NOTE.to_string()));
    let shown: Vec<_> = rows.iter().map(|row| (row.label.as_str(), row.detail.as_deref())).collect();
    assert_eq!(shown, [("First para", None), ("item", Some("^abc")), ("```", None)]);
    assert_eq!(rows[1].insert, "abc");
    for row in [&rows[0], &rows[2]] {
        assert_eq!(row.insert.len(), 6);
        assert!(row.insert.bytes().all(|c| c.is_ascii_digit() || c.is_ascii_lowercase()));
    }
    assert_ne!(rows[0].insert, rows[2].insert);
    // The row knows its block until it is taken, once.
    let id = rows[0].insert.clone();
    assert_eq!(cache.take_block(&path("Note.md"), &id).map(|(_, text)| text), Some("First para\n".into()));
    assert_eq!(cache.take_block(&path("Note.md"), &id), None);
    cache.answer(&session, &from, &request, &[], NewLink::default(), |_| Some(NOTE.to_string()));
    assert_eq!(cache.take_block(&path("Note.md"), "abc"), None);
}

mod blocks_taken {
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use olivin_editor::EditorEvent;
    use olivin_markdown::parse;

    use crate::root::Launch;
    use crate::ui_tests::{Fixture, active_path, advance, disk, opening, repaint, start, status, text, workspace};
    use crate::workspace::Workspace;

    const SOURCE: &str = "First para\n\nLast para\n\n- item ^abc\n";

    /// Opens `open` on a vault of `files` and types `typed` into the active note.
    fn typing<'a>(
        cx: &'a mut TestAppContext,
        files: &[(&str, &str)],
        open: &[&str],
        typed: &str,
    ) -> (Fixture, Entity<Workspace>, &'a mut VisualTestContext) {
        let fixture = Fixture::new(files);
        let launch = Launch { open: open.iter().map(|name| (*name).into()).collect(), ..opening(&fixture) };
        let (root, cx) = start(cx, &fixture, launch);
        let ws = workspace(cx, &root);
        repaint(cx);
        type_keys(cx, typed);
        (fixture, ws, cx)
    }

    fn type_keys(cx: &mut VisualTestContext, typed: &str) {
        for input in typed.chars() {
            cx.simulate_input(&input.to_string());
            repaint(cx);
        }
    }

    fn press(cx: &mut VisualTestContext, keys: &str) {
        cx.simulate_keystrokes(keys);
        repaint(cx);
    }

    fn id_of(written: &str) -> String {
        written.split("#^").nth(1).and_then(|rest| rest.get(..6)).unwrap_or_default().to_string()
    }

    #[gpui::test]
    fn listing_and_escaping_write_nothing(cx: &mut TestAppContext) {
        let (fixture, ws, cx) = typing(cx, &[("from.md", ""), ("Note.md", SOURCE)], &["from.md"], "[[Note#^");
        assert_eq!(text(cx, &ws).as_deref(), Some("[[Note#^]]"));
        press(cx, "escape");
        advance(cx, 2000);
        assert_eq!(disk(&fixture, "Note.md"), SOURCE);
        assert_eq!(text(cx, &ws).as_deref(), Some("[[Note#^]]"));
    }

    #[gpui::test]
    fn a_closed_note_gets_the_id_after_the_delay_and_the_link_opens_at_the_block(cx: &mut TestAppContext) {
        let (fixture, ws, cx) = typing(cx, &[("from.md", ""), ("Note.md", SOURCE)], &["from.md"], "[[Note#^");
        press(cx, "enter");
        let written = text(cx, &ws).unwrap();
        let id = id_of(&written);
        assert_eq!(written, format!("[[Note#^{id}]]"));
        assert_eq!(id.len(), 6);
        assert_eq!(disk(&fixture, "Note.md"), SOURCE);
        advance(cx, 1000);
        assert_eq!(disk(&fixture, "Note.md"), SOURCE.replace("First para", &format!("First para ^{id}")));
        let link = parse(&written).links.remove(0);
        let editor = cx.read(|app| ws.read(app).note_for_test().unwrap().clone());
        cx.update(|_, app| editor.update(app, |_, cx| cx.emit(EditorEvent::OpenLink(link))));
        repaint(cx);
        assert_eq!(active_path(cx, &ws).as_deref(), Some("Note.md"));
        assert_eq!(cx.read(|app| ws.read(app).note_for_test().unwrap().read(app).cursor()), 0);
    }

    #[gpui::test]
    fn an_open_note_gets_the_id_in_its_editor_with_one_undo(cx: &mut TestAppContext) {
        let (fixture, ws, cx) =
            typing(cx, &[("from.md", ""), ("Note.md", SOURCE)], &["Note.md", "from.md"], "[[Note#^");
        press(cx, "down enter");
        let id = id_of(&text(cx, &ws).unwrap());
        ws.update_in(cx, |ws, window, cx| ws.open_path(&super::path("Note.md"), window, cx));
        repaint(cx);
        let expected = SOURCE.replace("Last para", &format!("Last para ^{id}"));
        assert_eq!(text(cx, &ws), Some(expected));
        press(cx, "secondary-z");
        assert_eq!(text(cx, &ws).as_deref(), Some(SOURCE));
        advance(cx, 2000);
        assert_eq!(disk(&fixture, "Note.md"), SOURCE);
    }

    #[gpui::test]
    fn a_block_of_the_same_note_gets_the_id_and_undo_takes_it_away_before_the_link(cx: &mut TestAppContext) {
        let (_fixture, ws, cx) = typing(cx, &[("from.md", "Para one\n\n")], &["from.md"], "");
        press(cx, "secondary-down");
        type_keys(cx, "[[#^");
        press(cx, "enter");
        let written = text(cx, &ws).unwrap();
        let id = id_of(&written);
        assert_eq!(written, format!("Para one ^{id}\n\n[[#^{id}]]"));
        press(cx, "secondary-z");
        assert_eq!(text(cx, &ws), Some(format!("Para one\n\n[[#^{id}]]")));
        press(cx, "secondary-z");
        assert_eq!(text(cx, &ws).as_deref(), Some("Para one\n\n[[#^]]"));
    }

    #[gpui::test]
    fn a_block_that_is_gone_is_not_written(cx: &mut TestAppContext) {
        let (fixture, ws, cx) = typing(cx, &[("from.md", ""), ("Note.md", SOURCE)], &["from.md"], "[[Note#^");
        std::fs::write(fixture.root.join("Note.md"), "Different\n").unwrap();
        press(cx, "enter");
        advance(cx, 2000);
        assert_eq!(disk(&fixture, "Note.md"), "Different\n");
        assert!(status(cx, &ws).is_some_and(|line| line.contains("no block yet")));
    }

    #[gpui::test]
    fn a_block_with_an_id_gets_no_second_one(cx: &mut TestAppContext) {
        let (fixture, ws, cx) = typing(cx, &[("from.md", ""), ("Note.md", SOURCE)], &["from.md"], "[[Note#^");
        press(cx, "down down enter");
        advance(cx, 2000);
        assert_eq!(text(cx, &ws).as_deref(), Some("[[Note#^abc]]"));
        assert_eq!(disk(&fixture, "Note.md"), SOURCE);
    }
}
