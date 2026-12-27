//! Headless tests of the menus and the pickers of a board: what a right click
//! offers, what each row does, and what the field of a picker asks for.

use std::collections::HashMap;

use gpui::{Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px, size};
use olivin_canvas::{CanvasDoc, Node, NodeType};
use olivin_core::Vec2;
use olivin_whiteboard::{BoardSettings, LinkDirection, MenuTarget, PickKind, WhiteboardEvent, WhiteboardView};
use serde_json::Value;

use crate::root::Launch;
use crate::ui_tests::{
    Fixture, active_path, bounds, click, disk, opening, repaint, right_click, row_of, start, status, workspace,
};
use crate::workspace::Workspace;

/// A board with nothing on it.
const EMPTY: &str = r#"{"nodes":[],"edges":[]}"#;

/// A board with one card of every kind, and a group around the first three.
const CARDS: &str = r#"{"nodes":[
  {"id":"card-group","x":-40,"y":-40,"width":640,"height":300,"type":"group","label":"Ideas"},
  {"id":"card-a","x":0,"y":0,"width":200,"height":100,"type":"file","file":"notes/a.md"},
  {"id":"card-text","x":220,"y":0,"width":200,"height":100,"type":"text","text":"Hello\nsecond"},
  {"id":"card-web","x":440,"y":0,"width":200,"height":100,"type":"link","url":"https://example.com"}
],"edges":[]}"#;

/// A board with one file card, pointing at a note.
const FILE_CARD: &str = r#"{"nodes":[
  {"id":"card-a","x":0,"y":0,"width":200,"height":100,"type":"file","file":"notes/a.md"}
],"edges":[]}"#;

/// A board with two cards side by side and a labelled link between their ends,
/// so the middle of the board is on the link and on no card.
const LINKED: &str = r#"{"nodes":[
  {"id":"left","x":-400,"y":-50,"width":200,"height":100,"type":"text","text":"one"},
  {"id":"right","x":200,"y":-50,"width":200,"height":100,"type":"text","text":"two"}
],"edges":[
  {"id":"ab","fromNode":"left","fromSide":"right","fromEnd":"none",
   "toNode":"right","toSide":"left","toEnd":"none","label":"calls"}
]}"#;

/// A board with two text cards that cannot become notes: one has no first
/// line, the other is named after a note that is already there.
const CONVERTS: &str = r#"{"nodes":[
  {"id":"card-empty","x":0,"y":0,"width":200,"height":100,"type":"text","text":"\nsecond"},
  {"id":"card-taken","x":220,"y":0,"width":200,"height":100,"type":"text","text":"taken\nbody"}
],"edges":[]}"#;

/// A board with two groups, one of them without a label.
const GROUPS: &str = r#"{"nodes":[
  {"id":"g1","x":0,"y":0,"width":200,"height":100,"type":"group","label":"Ideas"},
  {"id":"g2","x":400,"y":0,"width":200,"height":100,"type":"group","label":""}
],"edges":[]}"#;

/// A board with one file card, pointing at a note at the root of the vault.
const ROOT_CARD: &str = r#"{"nodes":[
  {"id":"card-a","x":0,"y":0,"width":200,"height":100,"type":"file","file":"a.md"}
],"edges":[]}"#;

/// The same board, with its card dragged to where the user left it.
const MOVED_CARD: &str = r#"{"nodes":[
  {"id":"card-a","x":500,"y":300,"width":200,"height":100,"type":"file","file":"a.md"}
],"edges":[]}"#;

/// A launch that opens the board of the fixture.
fn opened(fixture: &Fixture) -> Launch {
    Launch { open: vec!["board.canvas".to_owned()], ..opening(fixture) }
}

fn board(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Entity<WhiteboardView> {
    cx.read(|app| workspace.read(app).whiteboard_for_test().cloned()).expect("a board tab")
}

/// Hands the board the event the view would emit.
fn emit(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, event: WhiteboardEvent) {
    let view = board(cx, workspace);
    cx.update(|_, app| view.update(app, |_, cx| cx.emit(event)));
    repaint(cx);
}

fn cards(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<Node> {
    let view = board(cx, workspace);
    cx.read(|app| view.read(app).doc().nodes.clone())
}

fn card(cx: &TestAppContext, workspace: &Entity<Workspace>, id: &str) -> Node {
    let view = board(cx, workspace);
    cx.read(|app| view.read(app).doc().node(id).cloned()).expect("the card")
}

/// Selects the card `id`, and only it.
fn select(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, id: &str) {
    let view = board(cx, workspace);
    cx.update(|_, app| view.update(app, |view, cx| view.jump_to(id, cx)));
    repaint(cx);
}

/// Right clicks the board for `target`, which is what the view reports.
fn menu(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, target: MenuTarget) {
    emit(cx, workspace, WhiteboardEvent::Menu { target, position: point(px(40.), px(40.)) });
}

fn right_click_at(cx: &mut VisualTestContext, position: Point<Pixels>) {
    cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
    repaint(cx);
}

fn menu_rows(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<&'static str> {
    cx.read(|app| workspace.read(app).board_menu_rows_for_test())
}

fn checked(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<&'static str> {
    cx.read(|app| workspace.read(app).board_menu_checked_for_test())
}

fn picker_rows(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<String> {
    cx.read(|app| workspace.read(app).board_picker_rows_for_test(app)).unwrap_or_default()
}

fn picker_prompt(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<&'static str> {
    cx.read(|app| workspace.read(app).board_picker_prompt_for_test(app))
}

fn picker_text(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<String> {
    cx.read(|app| workspace.read(app).board_picker_text_for_test(app))
}

fn picker_open(cx: &TestAppContext, workspace: &Entity<Workspace>) -> bool {
    cx.read(|app| workspace.read(app).board_picker_open_for_test())
}

fn board_texts(cx: &TestAppContext, workspace: &Entity<Workspace>) -> HashMap<String, String> {
    cx.read(|app| workspace.read(app).board_texts_for_test())
}

fn urls(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<String> {
    cx.read(|app| workspace.read(app).board_urls_for_test())
}

fn selected(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<String> {
    let view = board(cx, workspace);
    cx.read(|app| view.read(app).selected_cards().into_iter().map(|card| card.id).collect())
}

fn direction(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<LinkDirection> {
    let view = board(cx, workspace);
    cx.read(|app| view.read(app).link_direction())
}

fn labels(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Vec<Option<String>> {
    let view = board(cx, workspace);
    cx.read(|app| view.read(app).doc().edges.iter().map(|edge| edge.label.clone()).collect())
}

fn run(cx: &mut VisualTestContext, id: &str) {
    cx.update(|window, app| {
        let command = crate::commands::find(id).expect("a command");
        window.dispatch_action((command.action)(), app);
    });
    repaint(cx);
}

/// Renames the file called `name` to `to` through the menu of its row.
fn rename(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, name: &str, to: &str) {
    right_click(cx, &row_of(cx, workspace, name));
    let items = cx.read(|app| workspace.read(app).sidebar_for_test().read(app).menu_for_test());
    let index = items.iter().position(|label| *label == "Rename").expect("Rename in the row menu");
    click(cx, &format!("menu-item-{index}"));
    cx.simulate_input(to);
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
}

#[gpui::test]
fn the_address_of_a_board_opens_in_the_browser_or_says_why_it_cannot(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", EMPTY)]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    for address in ["http://example.com", "https://example.com", "mailto:someone@example.com"] {
        emit(cx, &workspace, WhiteboardEvent::OpenUrl(address.to_owned()));
        assert_eq!(urls(cx, &workspace).last().map(String::as_str), Some(address));
        assert_eq!(status(cx, &workspace), None, "{address} opened");
    }

    emit(cx, &workspace, WhiteboardEvent::OpenUrl("ftp://example.com".to_owned()));
    assert_eq!(status(cx, &workspace).as_deref(), Some("Cannot open ftp://example.com"));
    assert_eq!(urls(cx, &workspace).len(), 3, "the last address is not opened");
}

#[gpui::test]
fn the_note_picker_offers_the_notes_and_puts_the_card_where_the_click_was(cx: &mut TestAppContext) {
    let fixture =
        Fixture::new(&[("board.canvas", EMPTY), ("notes/a.md", "one"), ("notes/b.md", "two"), ("page.png", "")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    emit(cx, &workspace, WhiteboardEvent::PickFile { kind: PickKind::Note, at: Vec2::new(120., 80.) });
    assert_eq!(picker_prompt(cx, &workspace), Some("Add note to board…"));
    let mut rows = picker_rows(cx, &workspace);
    rows.sort();
    assert_eq!(rows, ["notes/a.md", "notes/b.md"], "a note card takes a note");

    cx.simulate_input("b.md");
    repaint(cx);
    assert_eq!(picker_rows(cx, &workspace), ["notes/b.md"]);

    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert!(!picker_open(cx, &workspace), "the picker closed");
    let cards = cards(cx, &workspace);
    assert_eq!(cards.len(), 1);
    let added = cards.first().expect("a card");
    assert_eq!(added.kind, NodeType::File);
    assert_eq!(added.file.as_deref(), Some("notes/b.md"));
    let middle = added.rect().center();
    assert!((middle.x - 120.).abs() < 0.5, "the card is where the click was");
    assert!((middle.y - 80.).abs() < 0.5, "the card is where the click was");
}

#[gpui::test]
fn the_media_picker_offers_the_files_that_are_neither_notes_nor_boards(cx: &mut TestAppContext) {
    let fixture =
        Fixture::new(&[("board.canvas", EMPTY), ("notes/a.md", "one"), ("image.png", ""), ("other.canvas", EMPTY)]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    emit(cx, &workspace, WhiteboardEvent::PickFile { kind: PickKind::Media, at: Vec2::new(0., 0.) });
    assert_eq!(picker_prompt(cx, &workspace), Some("Add media to board…"));
    assert_eq!(picker_rows(cx, &workspace), ["image.png"], "a media card takes a file");

    cx.simulate_keystrokes("escape");
    repaint(cx);
    assert!(!picker_open(cx, &workspace), "escape closes the picker");
    assert!(cards(cx, &workspace).is_empty(), "escape adds no card");
}

#[gpui::test]
fn a_right_click_on_the_board_offers_what_it_can_make(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", EMPTY)]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    menu(cx, &workspace, MenuTarget::Board(Vec2::new(10., 20.)));
    assert_eq!(
        menu_rows(cx, &workspace),
        [
            "Add card",
            "Add note from vault",
            "Add media from vault",
            "Add web page",
            "Create group",
            "Undo",
            "Redo",
            "Paste",
            "Select all",
            "Shortcuts"
        ]
    );

    click(cx, "board-menu-item-0-0");
    assert!(menu_rows(cx, &workspace).is_empty(), "a row closes the menu");
    let cards = cards(cx, &workspace);
    assert_eq!(cards.len(), 1);
    assert_eq!(cards.first().map(|card| card.kind), Some(NodeType::Text));
}

#[gpui::test]
fn board_menu_pickers_insert_the_clicked_note_or_attachment(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", EMPTY), ("one.md", "note"), ("two.png", "")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let ws = workspace(cx, &root);
    repaint(cx);
    for (row, file) in [(0, "one.md"), (1, "two.png")] {
        menu(cx, &ws, MenuTarget::Board(Vec2::new(10., 20.)));
        click(cx, &format!("board-menu-item-1-{row}"));
        repaint(cx);
        assert_eq!(picker_rows(cx, &ws), [file]);
        click(cx, "board-picker-row-0");
        repaint(cx);
        assert!(cards(cx, &ws).iter().any(|node| node.file.as_deref() == Some(file)));
        assert!(!picker_open(cx, &ws));
    }
}

#[gpui::test]
fn card_menu_escape_preserves_selection_and_remove_only_deletes_the_copy(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", CARDS)]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let ws = workspace(cx, &root);
    repaint(cx);
    let before = cards(cx, &ws).len();
    select(cx, &ws, "card-text");
    menu(cx, &ws, MenuTarget::Cards);
    cx.simulate_keystrokes("escape");
    repaint(cx);
    assert!(menu_rows(cx, &ws).is_empty());
    assert_eq!(selected(cx, &ws), ["card-text"]);
    for (row, count) in [(0, before + 1), (2, before + 1), (3, before)] {
        menu(cx, &ws, MenuTarget::Cards);
        click(cx, &format!("board-menu-item-1-{row}"));
        repaint(cx);
        assert_eq!(cards(cx, &ws).len(), count);
        assert!(cards(cx, &ws).iter().any(|node| node.id == "card-text"));
    }
}

#[gpui::test]
fn the_row_of_a_group_makes_one_where_the_click_was(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", EMPTY)]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    menu(cx, &workspace, MenuTarget::Board(Vec2::new(10., 20.)));
    click(cx, "board-menu-item-2-0");
    let cards = cards(cx, &workspace);
    assert_eq!(cards.len(), 1);
    assert_eq!(cards.first().map(|card| card.kind), Some(NodeType::Group));
}

#[gpui::test]
fn the_row_of_a_web_page_asks_for_its_address(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", EMPTY)]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    menu(cx, &workspace, MenuTarget::Board(Vec2::new(10., 20.)));
    click(cx, "board-menu-item-1-2");
    assert_eq!(picker_prompt(cx, &workspace), Some("Address of the web page…"));
    assert!(picker_rows(cx, &workspace).is_empty(), "an address is typed, not chosen");

    cx.simulate_input("https://example.com");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert!(!picker_open(cx, &workspace));
    let cards = cards(cx, &workspace);
    assert_eq!(cards.len(), 1);
    let added = cards.first().expect("a card");
    assert_eq!(added.kind, NodeType::Link);
    assert_eq!(added.url.as_deref(), Some("https://example.com"));
}

#[gpui::test]
fn the_menu_of_the_cards_lists_the_rows_of_the_card_it_was_opened_for(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", CARDS), ("notes/a.md", "# Top\none")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    select(cx, &workspace, "card-a");
    menu(cx, &workspace, MenuTarget::Cards);
    assert_eq!(
        menu_rows(cx, &workspace),
        ["Open", "Swap file", "Narrow to heading", "Duplicate", "Create group", "Zoom to selection", "Remove"]
    );

    select(cx, &workspace, "card-text");
    menu(cx, &workspace, MenuTarget::Cards);
    assert_eq!(
        menu_rows(cx, &workspace),
        ["Edit", "Convert to file", "Duplicate", "Create group", "Zoom to selection", "Remove"]
    );

    select(cx, &workspace, "card-web");
    menu(cx, &workspace, MenuTarget::Cards);
    assert_eq!(
        menu_rows(cx, &workspace),
        ["Open in browser", "Edit address", "Duplicate", "Create group", "Zoom to selection", "Remove"]
    );

    select(cx, &workspace, "card-group");
    menu(cx, &workspace, MenuTarget::Cards);
    assert_eq!(
        menu_rows(cx, &workspace),
        ["Rename group", "Set background picture…", "Duplicate", "Zoom to selection", "Remove"],
        "a group alone is not grouped again"
    );
}

#[gpui::test]
fn the_rows_of_a_file_card_open_it_and_swap_its_file(cx: &mut TestAppContext) {
    let fixture =
        Fixture::new(&[("board.canvas", FILE_CARD), ("notes/a.md", "one"), ("notes/b.md", "two"), ("page.png", "")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    select(cx, &workspace, "card-a");
    menu(cx, &workspace, MenuTarget::Cards);
    click(cx, "board-menu-item-0-0");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("notes/a.md"), "the row opened the note");

    click(cx, "tab-0-label");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("board.canvas"), "the board is in front again");
    menu(cx, &workspace, MenuTarget::Cards);
    click(cx, "board-menu-item-0-1");
    assert_eq!(picker_prompt(cx, &workspace), Some("Swap file…"));
    let mut rows = picker_rows(cx, &workspace);
    rows.sort();
    assert_eq!(rows, ["notes/a.md", "notes/b.md", "page.png"], "a card swaps for a note or a file");

    cx.simulate_input("b.md");
    repaint(cx);
    assert_eq!(picker_rows(cx, &workspace), ["notes/b.md"]);
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(card(cx, &workspace, "card-a").file.as_deref(), Some("notes/b.md"));
}

#[gpui::test]
fn a_file_card_narrows_to_a_heading_and_shows_the_whole_file_again(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", FILE_CARD), ("notes/a.md", "# Top\none\n# Plan\ntwo")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    select(cx, &workspace, "card-a");
    menu(cx, &workspace, MenuTarget::Cards);
    assert!(!menu_rows(cx, &workspace).contains(&"Show whole file"), "the card is not narrowed yet");
    click(cx, "board-menu-item-0-2");
    assert_eq!(picker_prompt(cx, &workspace), Some("Narrow to heading…"));
    assert_eq!(picker_rows(cx, &workspace), ["Top", "Plan"]);

    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(card(cx, &workspace, "card-a").subpath.as_deref(), Some("#Top"));
    let narrowed = board_texts(cx, &workspace).get("notes/a.md#Top").cloned().unwrap_or_default();
    assert!(narrowed.contains("one"), "the card shows its part: {narrowed}");
    assert!(!narrowed.contains("two"), "the card shows only its part: {narrowed}");

    menu(cx, &workspace, MenuTarget::Cards);
    assert_eq!(menu_rows(cx, &workspace)[3], "Show whole file");
    click(cx, "board-menu-item-0-3");
    assert_eq!(card(cx, &workspace, "card-a").subpath, None, "the card shows the whole file again");
}

#[gpui::test]
fn a_text_card_becomes_a_note_named_after_its_first_line(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", CARDS), ("notes/a.md", "# Top\none")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    select(cx, &workspace, "card-text");
    menu(cx, &workspace, MenuTarget::Cards);
    click(cx, "board-menu-item-0-1");
    assert_eq!(picker_prompt(cx, &workspace), Some("Name of the new note…"));
    assert_eq!(picker_text(cx, &workspace).as_deref(), Some("Hello"), "the first line is offered");

    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(disk(&fixture, "Hello.md"), "Hello\nsecond", "the note has the text of the card");
    let converted = card(cx, &workspace, "card-text");
    assert_eq!(converted.kind, NodeType::File);
    assert_eq!(converted.file.as_deref(), Some("Hello.md"));
    assert_eq!(board_texts(cx, &workspace).get("Hello.md").map(String::as_str), Some("Hello\nsecond"));
}

#[gpui::test]
fn a_card_that_cannot_become_a_note_says_why_and_stays_a_card(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", CONVERTS), ("taken.md", "here")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    // A card whose first line is empty has no name.
    select(cx, &workspace, "card-empty");
    menu(cx, &workspace, MenuTarget::Cards);
    click(cx, "board-menu-item-0-1");
    assert_eq!(picker_text(cx, &workspace).as_deref(), Some(""));
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(status(cx, &workspace).as_deref(), Some("cannot convert the card: the name is empty"));
    assert_eq!(card(cx, &workspace, "card-empty").kind, NodeType::Text);

    for name in ["../escape", "taken.md/nested"] {
        menu(cx, &workspace, MenuTarget::Cards);
        click(cx, "board-menu-item-0-1");
        cx.simulate_input(name);
        cx.simulate_keystrokes("enter");
        repaint(cx);
        let error = status(cx, &workspace).unwrap();
        assert!(error.starts_with("cannot convert the card:"), "{error}");
        assert_ne!(error, "cannot convert the card: the name is empty");
        assert_eq!(card(cx, &workspace, "card-empty").kind, NodeType::Text);
    }

    // The name of a note that is already there is not taken.
    select(cx, &workspace, "card-taken");
    menu(cx, &workspace, MenuTarget::Cards);
    click(cx, "board-menu-item-0-1");
    assert_eq!(picker_text(cx, &workspace).as_deref(), Some("taken"));
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(status(cx, &workspace).as_deref(), Some("cannot convert the card: taken.md already exists"));
    assert_eq!(card(cx, &workspace, "card-taken").kind, NodeType::Text);
    assert_eq!(disk(&fixture, "taken.md"), "here", "the note that is there is left alone");
}

#[gpui::test]
fn the_rows_of_a_web_card_open_it_and_edit_its_address(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", CARDS), ("notes/a.md", "# Top\none")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    select(cx, &workspace, "card-web");
    menu(cx, &workspace, MenuTarget::Cards);
    click(cx, "board-menu-item-0-0");
    assert_eq!(urls(cx, &workspace).last().map(String::as_str), Some("https://example.com"));

    menu(cx, &workspace, MenuTarget::Cards);
    click(cx, "board-menu-item-0-1");
    assert_eq!(picker_prompt(cx, &workspace), Some("Address of the web page…"));
    assert_eq!(picker_text(cx, &workspace).as_deref(), Some("https://example.com"), "the address is offered");
    cx.simulate_input("https://olivin.test/page");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(card(cx, &workspace, "card-web").url.as_deref(), Some("https://olivin.test/page"));
}

#[gpui::test]
fn the_menu_of_a_link_sets_its_direction_and_removes_its_label(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", LINKED)]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    // The middle of the board is on the link between the two cards.
    let middle = bounds(cx, "document").center();
    right_click_at(cx, middle);
    assert_eq!(
        menu_rows(cx, &workspace),
        ["Edit label", "Remove label", "Nondirectional", "Unidirectional", "Bidirectional", "Remove"]
    );
    assert_eq!(checked(cx, &workspace), Some("Nondirectional"), "the link has no end");

    click(cx, "board-menu-item-1-1");
    right_click_at(cx, middle);
    assert_eq!(checked(cx, &workspace), Some("Unidirectional"));
    click(cx, "board-menu-item-1-2");
    assert_eq!(direction(cx, &workspace), Some(LinkDirection::Both));

    right_click_at(cx, middle);
    assert_eq!(checked(cx, &workspace), Some("Bidirectional"), "the check follows the direction");

    click(cx, "board-menu-item-0-1");
    assert_eq!(labels(cx, &workspace), [None], "the label is gone");

    right_click_at(cx, middle);
    assert_eq!(
        menu_rows(cx, &workspace),
        ["Edit label", "Nondirectional", "Unidirectional", "Bidirectional", "Remove"],
        "a link without a label offers no row to remove it"
    );
}

#[gpui::test]
fn a_board_that_is_only_read_offers_only_what_reads(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", CARDS), ("notes/a.md", "# Top\none")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    let board = board(cx, &workspace);
    cx.update(|_, app| {
        board.update(app, |view, cx| {
            let settings = view.settings();
            view.set_settings(BoardSettings { read_only: true, ..settings }, cx);
        });
    });
    repaint(cx);

    menu(cx, &workspace, MenuTarget::Board(Vec2::new(10., 20.)));
    assert_eq!(menu_rows(cx, &workspace), ["Select all", "Shortcuts"], "a board that is only read makes nothing");

    select(cx, &workspace, "card-a");
    menu(cx, &workspace, MenuTarget::Cards);
    assert_eq!(menu_rows(cx, &workspace), ["Open", "Zoom to selection"]);

    select(cx, &workspace, "card-web");
    menu(cx, &workspace, MenuTarget::Cards);
    assert_eq!(menu_rows(cx, &workspace), ["Open in browser", "Zoom to selection"]);
}

#[gpui::test]
fn the_command_jumps_to_the_group_it_names(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", GROUPS)]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    run(cx, "canvas:jump-to-group");
    assert_eq!(picker_prompt(cx, &workspace), Some("Jump to group…"));
    let mut rows = picker_rows(cx, &workspace);
    rows.sort();
    assert_eq!(rows, ["Ideas", "Untitled group"], "a group without a label has a name");

    cx.simulate_input("Ideas");
    repaint(cx);
    assert_eq!(picker_rows(cx, &workspace), ["Ideas"]);
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert!(!picker_open(cx, &workspace));
    assert_eq!(selected(cx, &workspace), ["g1"], "the group is what the board shows");
}

#[gpui::test]
fn the_command_says_when_no_board_is_in_front(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("notes/a.md", "one"), ("board.canvas", GROUPS)]);
    let launch = Launch { open: vec!["notes/a.md".to_owned()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);

    run(cx, "canvas:jump-to-group");
    assert_eq!(status(cx, &workspace).as_deref(), Some("No group here"));
    assert!(!picker_open(cx, &workspace));
}

#[gpui::test]
fn the_command_says_when_the_board_has_no_group(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", EMPTY)]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    run(cx, "canvas:jump-to-group");
    assert_eq!(status(cx, &workspace).as_deref(), Some("No group here"));
    assert!(!picker_open(cx, &workspace));
}

#[gpui::test]
fn a_rename_retargets_the_card_of_an_open_board(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", ROOT_CARD), ("a.md", "one")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    cx.simulate_resize(size(px(1260.), px(800.)));
    repaint(cx);

    rename(cx, &workspace, "a.md", "b");

    let saved: Value = serde_json::from_str(&disk(&fixture, "board.canvas")).expect("a board on disk");
    assert_eq!(saved["nodes"][0]["file"], "b.md", "the board on disk points at the new path");
    assert_eq!(card(cx, &workspace, "card-a").file.as_deref(), Some("b.md"), "the open board shows the new path");
}

#[gpui::test]
fn a_card_moved_before_a_rename_is_still_moved_after_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", ROOT_CARD), ("a.md", "one")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    cx.simulate_resize(size(px(1260.), px(800.)));
    repaint(cx);

    // The user drags the card and does not save.
    let view = board(cx, &workspace);
    let moved = CanvasDoc::from_json(MOVED_CARD).expect("a board");
    cx.update(|_, app| view.update(app, |view, cx| view.set_doc(moved, cx)));
    emit(cx, &workspace, WhiteboardEvent::Changed);

    rename(cx, &workspace, "a.md", "b");
    assert_eq!(disk(&fixture, "b.md"), "one", "the file was renamed");

    let card = card(cx, &workspace, "card-a");
    assert_eq!((card.x, card.y), (500, 300), "the card the user moved is still where they put it");
}

#[gpui::test]
fn text_in_an_open_card_is_saved_when_the_tab_closes(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", CARDS), ("notes/a.md", "a")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);
    select(cx, &workspace, "card-text");
    let view = board(cx, &workspace);
    cx.update(|window, app| view.update(app, |view, cx| view.edit_card(window, cx)));
    repaint(cx);
    cx.simulate_input(" typed");
    repaint(cx);
    assert!(cx.read(|app| workspace.read(app).tabs_for_test().iter().any(|(_, dirty)| *dirty)));
    click(cx, "tab-0-close");
    assert!(disk(&fixture, "board.canvas").contains("second typed"));
}

#[gpui::test]
fn the_rows_of_the_empty_board_undo_redo_paste_select_all_and_show_the_shortcuts(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", EMPTY)]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let ws = workspace(cx, &root);
    repaint(cx);
    let at = Vec2::new(10., 20.);
    menu(cx, &ws, MenuTarget::Board(at));
    click(cx, "board-menu-item-0-0");
    assert_eq!(cards(cx, &ws).len(), 1, "Add card");
    menu(cx, &ws, MenuTarget::Board(at));
    click(cx, "board-menu-item-3-0");
    assert!(cards(cx, &ws).is_empty(), "Undo");
    menu(cx, &ws, MenuTarget::Board(at));
    click(cx, "board-menu-item-3-1");
    assert_eq!(cards(cx, &ws).len(), 1, "Redo");
    cx.update(|_, app| app.write_to_clipboard(gpui::ClipboardItem::new_string("from the clipboard".into())));
    menu(cx, &ws, MenuTarget::Board(at));
    click(cx, "board-menu-item-3-2");
    let pasted = cards(cx, &ws);
    assert_eq!(pasted.last().and_then(|card| card.text.as_deref()), Some("from the clipboard"), "Paste");
    menu(cx, &ws, MenuTarget::Board(at));
    click(cx, "board-menu-item-4-0");
    assert_eq!(selected(cx, &ws).len(), 2, "Select all");
    menu(cx, &ws, MenuTarget::Board(at));
    click(cx, "board-menu-item-4-1");
    let view = board(cx, &ws);
    assert!(cx.read(|app| view.read(app).shortcuts_shown()), "Shortcuts");
}

#[gpui::test]
fn a_group_takes_a_background_picture_its_style_and_gives_it_back(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", GROUPS), ("pictures/sky.png", ""), ("notes/a.md", "a")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let ws = workspace(cx, &root);
    repaint(cx);
    select(cx, &ws, "g1");
    menu(cx, &ws, MenuTarget::Cards);
    click(cx, "board-menu-item-0-1");
    assert_eq!(picker_prompt(cx, &ws), Some("Set background picture…"));
    assert_eq!(picker_rows(cx, &ws), ["pictures/sky.png"], "pictures only");
    click(cx, "board-picker-row-0");
    assert_eq!(card(cx, &ws, "g1").background.as_deref(), Some("pictures/sky.png"));

    select(cx, &ws, "g1");
    menu(cx, &ws, MenuTarget::Cards);
    assert_eq!(
        menu_rows(cx, &ws),
        [
            "Rename group",
            "Set background picture…",
            "Background style",
            "Remove background picture",
            "Duplicate",
            "Zoom to selection",
            "Remove"
        ]
    );
    for (row, style, label) in [(1, "ratio", "Keep ratio"), (2, "repeat", "Repeat"), (0, "cover", "Cover")] {
        select(cx, &ws, "g1");
        menu(cx, &ws, MenuTarget::Cards);
        click(cx, "board-menu-item-0-2");
        assert_eq!(menu_rows(cx, &ws), ["Cover", "Keep ratio", "Repeat"]);
        assert!(checked(cx, &ws).is_some_and(|checked| checked != label), "the style in use is checked");
        click(cx, &format!("board-menu-item-0-{row}"));
        assert_eq!(card(cx, &ws, "g1").background_style.as_deref(), Some(style));
    }
    select(cx, &ws, "g1");
    menu(cx, &ws, MenuTarget::Cards);
    click(cx, "board-menu-item-0-3");
    let group = card(cx, &ws, "g1");
    assert_eq!((group.background, group.background_style), (None, None), "Remove background picture");
}
