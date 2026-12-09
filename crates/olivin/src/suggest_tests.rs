use std::fs;
use std::path::Path;

use olivin_core::VaultPath;
use olivin_editor::{SuggestKind, SuggestRequest};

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
    write(dir.path(), "one/Same.md", "# Heading\n\n- A block ^abc\n\nNo id\n\n#topic/child\n");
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
    assert_eq!(ask(SuggestKind::Tag, "child")[0].insert, "topic/child");
    assert!(ask(SuggestKind::Command, "toggle").iter().any(|row| row.insert == "editor:toggle-source"));
}

#[test]
fn link_answers_are_capped() {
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
        |_| None,
    );
    assert_eq!(rows.len(), 50);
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
    cache.answer(&session, &from, &request, &[], |_| None);
    println!("first answer including cache build: {:?}", start.elapsed());
    let mut times = Vec::new();
    for _ in 0..15 {
        let start = Instant::now();
        cache.answer(&session, &from, &request, &[], |_| None);
        times.push(start.elapsed());
    }
    times.sort();
    println!("median cached answer: {:?}", times[7]);
}
