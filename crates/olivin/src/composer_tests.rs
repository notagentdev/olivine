use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};
use olivin_markdown::{PropertyValue, properties};

use crate::root::Launch;
use crate::ui_tests::{
    Fixture, active_path, bounds, click, disk, opening, repaint, start, status, text, titles, workspace,
};
use crate::workspace::Workspace;

fn start_with<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    open: &[&str],
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let launch = Launch { open: open.iter().map(|name| (*name).into()).collect(), ..opening(fixture) };
    let (root, cx) = start(cx, fixture, launch);
    repaint(cx);
    (workspace(cx, &root), cx)
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

fn type_text(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
    repaint(cx);
}

fn command(cx: &mut VisualTestContext, name: &str) {
    press(cx, "secondary-p");
    type_text(cx, name);
    press(cx, "enter");
}

fn picker(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<(String, usize)> {
    cx.read(|app| {
        let switcher = workspace.read(app).switcher_for_test()?.read(app);
        Some((switcher.query(app), switcher.count_for_test()))
    })
}

#[gpui::test]
fn merge_rewrites_links_unions_properties_and_shows_target(cx: &mut TestAppContext) {
    let a = "---\ntags: [x, y]\naliases: [aye, shared]\nauthor: me\nkeep: source\n---\n# Heading\nA body\n";
    let b = "---\n# keep this comment\ntags: [y]\naliases: [bee, shared]\nkeep: target\n---\nB body\n";
    let fixture = Fixture::new(&[("A.md", a), ("B.md", b), ("Links.md", "[[A]] [[A|alias]] [[A#Heading]] [A](A.md)")]);
    let (workspace, cx) = start_with(cx, &fixture, &["A.md"]);

    command(cx, "merge current file");
    assert_eq!(picker(cx, &workspace), Some((String::new(), 2)), "the source is not offered");
    type_text(cx, "B");
    press(cx, "enter");
    assert!(cx.debug_bounds("switcher-question").is_some());
    assert_eq!(disk(&fixture, "A.md"), a);
    press(cx, "enter");

    let merged = disk(&fixture, "B.md");
    assert!(merged.ends_with("---\nB body\n\n# Heading\nA body\n"), "{merged}");
    assert!(merged.contains("# keep this comment\n") && merged.contains("keep: target\n"));
    let values: Vec<_> = properties(&merged).into_iter().map(|p| (p.key, p.value)).collect();
    assert!(values.contains(&("tags".into(), PropertyValue::List(vec!["y".into(), "x".into()]))));
    assert!(
        values.contains(&("aliases".into(), PropertyValue::List(vec!["bee".into(), "shared".into(), "aye".into()])))
    );
    assert!(values.contains(&("author".into(), PropertyValue::Text("me".into()))));
    assert_eq!(disk(&fixture, "Links.md"), "[[B]] [[B|alias]] [[B#Heading]] [A](B.md)");
    assert!(!fixture.root.join("A.md").exists());
    assert_eq!(disk(&fixture, ".trash/A.md"), a);
    assert_eq!(titles(cx, &workspace), ["B"]);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("B.md"));
}

#[gpui::test]
fn merge_at_start_can_be_cancelled_and_keeps_unsaved_target_typing_on_undo(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("A.md", "A body"), ("B.md", "---\nauthor: b\n---\nB [[A]]")]);
    let (workspace, cx) = start_with(cx, &fixture, &["A.md", "B.md"]);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("B.md"));
    press(cx, "secondary-end");
    type_text(cx, " typed");
    let typed = text(cx, &workspace).unwrap();
    assert_ne!(typed, disk(&fixture, "B.md"));
    click(cx, "tab-0");
    command(cx, "merge current file");
    press(cx, "shift-enter");
    assert!(cx.debug_bounds("switcher-question").is_some());
    press(cx, "escape");
    assert!(cx.debug_bounds("switcher-row-0").is_some());
    assert_eq!(disk(&fixture, "A.md"), "A body");
    assert_eq!(disk(&fixture, "B.md"), "---\nauthor: b\n---\nB [[A]]");

    press(cx, "shift-enter enter");
    let combined = typed.replacen("---\nB", "---\nA body\n\nB", 1).replace("[[A]]", "[[B]]");
    assert_eq!(text(cx, &workspace).unwrap(), combined);
    assert_eq!(disk(&fixture, "B.md"), combined);
    press(cx, "secondary-z");
    assert_eq!(text(cx, &workspace).unwrap(), typed);
}

#[gpui::test]
fn failed_merge_keeps_the_source_and_the_completed_link_rewrites(cx: &mut TestAppContext) {
    let source = "---\ntags: {unexpected: x}\n---\nA body";
    let fixture = Fixture::new(&[("A.md", source), ("B.md", "B [[A]]"), ("Links.md", "[[A]]")]);
    let (workspace, cx) = start_with(cx, &fixture, &["A.md"]);
    command(cx, "merge current file");
    type_text(cx, "B");
    press(cx, "enter enter");

    assert_eq!(disk(&fixture, "A.md"), source);
    assert_eq!(disk(&fixture, "B.md"), "B [[B]]");
    assert_eq!(disk(&fixture, "Links.md"), "[[B]]");
    assert!(!fixture.root.join(".trash/A.md").exists());
    let message = status(cx, &workspace).unwrap();
    assert!(message.contains("adding text and properties") && message.contains("A.md is still there"));
}

#[gpui::test]
fn tree_can_merge_a_closed_note_by_clicking_a_target(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("A.md", "A body"), ("B.md", "B body")]);
    let (workspace, cx) = start_with(cx, &fixture, &["B.md"]);
    let row = bounds(cx, "row-0").center();
    cx.simulate_mouse_down(row, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(row, MouseButton::Right, Modifiers::none());
    repaint(cx);
    click(cx, "menu-item-5");
    repaint(cx);
    assert_eq!(picker(cx, &workspace), Some((String::new(), 1)));
    click(cx, "switcher-row-0");
    repaint(cx);
    assert!(cx.debug_bounds("switcher-question").is_some());
    press(cx, "enter");
    assert_eq!(disk(&fixture, "B.md"), "B body\n\nA body");
    assert_eq!(disk(&fixture, ".trash/A.md"), "A body");
}

#[gpui::test]
fn selection_creates_a_note_and_can_be_undone(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("A.md", "take this")]);
    let (workspace, cx) = start_with(cx, &fixture, &["A.md"]);
    press(cx, "secondary-a");
    command(cx, "extract current selection");
    type_text(cx, "New note");
    press(cx, "secondary-enter");
    assert_eq!(disk(&fixture, "New note.md"), "take this");
    assert_eq!(text(cx, &workspace).as_deref(), Some("[[New note]]"));
    press(cx, "secondary-z");
    assert_eq!(text(cx, &workspace).as_deref(), Some("take this"));
}

fn into_existing(cx: &mut TestAppContext, key: &str, expected: &str) {
    let fixture = Fixture::new(&[("A.md", "take this"), ("B.md", "---\ntags: [b]\n---\nB body")]);
    let (workspace, cx) = start_with(cx, &fixture, &["A.md"]);
    press(cx, "secondary-a");
    command(cx, "extract current selection");
    type_text(cx, "B");
    press(cx, key);
    assert_eq!(disk(&fixture, "B.md"), expected);
    assert_eq!(text(cx, &workspace).as_deref(), Some("[[B]]"));
}

#[gpui::test]
fn selection_goes_at_the_end(cx: &mut TestAppContext) {
    into_existing(cx, "enter", "---\ntags: [b]\n---\nB body\n\ntake this");
}

#[gpui::test]
fn selection_goes_at_the_start(cx: &mut TestAppContext) {
    into_existing(cx, "shift-enter", "---\ntags: [b]\n---\ntake this\n\nB body");
}

#[gpui::test]
fn heading_seeds_the_picker_and_the_create_row_moves_its_section(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("A.md", "# Note\nIntro\n## Part\nFirst\nSecond\n\n## Next\nLeave this")]);
    let (workspace, cx) = start_with(cx, &fixture, &["A.md"]);
    press(cx, "secondary-e secondary-home");
    for _ in 0..4 {
        press(cx, "down");
    }
    command(cx, "extract this heading");
    assert_eq!(picker(cx, &workspace), Some(("Part".into(), 1)));
    click(cx, "switcher-row-0");
    repaint(cx);
    assert_eq!(disk(&fixture, "Part.md"), "## Part\nFirst\nSecond\n\n");
    assert_eq!(text(cx, &workspace).as_deref(), Some("# Note\nIntro\n[[Part]]\n\n## Next\nLeave this"));
}

#[gpui::test]
fn create_collision_keeps_both_notes_unchanged(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("A.md", "take this"), ("B.md", "keep this")]);
    let (workspace, cx) = start_with(cx, &fixture, &["A.md"]);
    press(cx, "secondary-a");
    command(cx, "extract current selection");
    type_text(cx, "B");
    click(cx, "switcher-row-1");
    repaint(cx);
    assert_eq!(disk(&fixture, "B.md"), "keep this");
    assert_eq!(text(cx, &workspace).as_deref(), Some("take this"));
    assert!(status(cx, &workspace).unwrap().contains("already exists"));
}

#[gpui::test]
fn missing_selection_and_heading_are_reported(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("A.md", "plain text")]);
    let (workspace, cx) = start_with(cx, &fixture, &["A.md"]);
    command(cx, "extract current selection");
    assert_eq!(status(cx, &workspace).as_deref(), Some("Nothing is selected"));
    command(cx, "extract this heading");
    assert_eq!(status(cx, &workspace).as_deref(), Some("No heading here"));
}

#[gpui::test]
fn merge_points_whiteboards_at_the_target(cx: &mut TestAppContext) {
    let board = r#"{"nodes":[{"id":"1","type":"file","file":"A.md","x":0,"y":0,"width":100,"height":100}],"edges":[]}"#;
    let fixture = Fixture::new(&[("A.md", "A body"), ("B.md", "B body"), ("board.canvas", board)]);
    let (_, cx) = start_with(cx, &fixture, &["A.md"]);
    command(cx, "merge current file");
    type_text(cx, "B");
    press(cx, "enter enter");
    assert_eq!(disk(&fixture, ".trash/A.md"), "A body");
    let saved = olivin_canvas::CanvasDoc::from_json(&disk(&fixture, "board.canvas")).unwrap();
    assert_eq!(saved.nodes[0].file.as_deref(), Some("B.md"));
}

#[gpui::test]
fn extract_with_a_template_leaves_an_embed_and_undo_restores_the_original(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("A.md", "café [[Other]] {{title}} literally"),
        ("Templates/Quote.md", "# {{title}}\n\n> {{content}}"),
        (".olivin/config.json", r#"{"templates":{"folder":"Templates"}}"#),
    ]);
    let (workspace, cx) = start_with(cx, &fixture, &["A.md"]);
    press(cx, "secondary-a");
    command(cx, "extract current selection");
    type_text(cx, "Quote note");
    click(cx, "extract-templates");
    repaint(cx);
    click(cx, "extract-template-1");
    repaint(cx);
    click(cx, "extract-embed");
    press(cx, "secondary-enter");
    assert_eq!(disk(&fixture, "Quote note.md"), "# Quote note\n\n> café [[Other]] {{title}} literally");
    assert_eq!(text(cx, &workspace).as_deref(), Some("![[Quote note]]"));
    press(cx, "secondary-z");
    assert_eq!(text(cx, &workspace).as_deref(), Some("café [[Other]] {{title}} literally"));
}

#[gpui::test]
fn extraction_aborts_when_source_changes_while_choosing_destination(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("A.md", "café [[Other]]")]);
    let (workspace, cx) = start_with(cx, &fixture, &["A.md"]);
    press(cx, "secondary-a");
    command(cx, "extract current selection");
    type_text(cx, "New note");
    let editor = workspace.read_with(cx, |workspace, _| workspace.note_for_test().unwrap().clone());
    editor.update(cx, |editor, cx| {
        let end = editor.text().len();
        assert!(editor.edit(&olivin_core::Edit { range: end..end, text: " changed".into() }, cx));
    });
    press(cx, "secondary-enter");
    assert!(!fixture.root.join("New note.md").exists());
    assert_eq!(text(cx, &workspace).as_deref(), Some("café [[Other]] changed"));
    assert_eq!(status(cx, &workspace).as_deref(), Some("Cannot extract: the source changed"));
}

#[gpui::test]
fn extract_with_nothing_leaves_no_link_and_a_plain_template_keeps_the_selection(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("A.md", "section"),
        ("B.md", "start"),
        ("Templates/Header.md", "# {{title}}"),
        (".olivin/config.json", r#"{"templates":{"folder":"Templates"}}"#),
    ]);
    let (workspace, cx) = start_with(cx, &fixture, &["A.md"]);
    press(cx, "secondary-a");
    command(cx, "extract current selection");
    type_text(cx, "B");
    click(cx, "extract-templates");
    press(cx, "escape");
    click(cx, "extract-templates");
    repaint(cx);
    click(cx, "extract-template-1");
    click(cx, "extract-nothing");
    press(cx, "enter");
    assert_eq!(disk(&fixture, "B.md"), "start\n\n# B\n\nsection");
    assert_eq!(text(cx, &workspace).as_deref(), Some(""));
    press(cx, "secondary-z");
    assert_eq!(text(cx, &workspace).as_deref(), Some("section"));
}
