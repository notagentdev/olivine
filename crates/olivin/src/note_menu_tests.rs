use gpui::{Entity, TestAppContext};

/// The rows of the menu of a note, from the top down, between the lines.
const ROWS: [(&str, &str); 17] = [
    ("workspace:split-right", "Split right"),
    ("workspace:split-down", "Split down"),
    ("file:rename", "Rename file"),
    ("file:move", "Move file to…"),
    ("file:duplicate", "Make a copy"),
    ("bookmarks:bookmark-current-view", "Bookmark"),
    ("composer:merge", "Merge entire file with…"),
    ("editor:copy-block-link", "Copy link to block"),
    ("editor:copy-block-embed", "Copy embed of block"),
    ("editor:insert-template", "Insert template"),
    ("editor:open-search", "Find in note"),
    ("file:copy-path", "Copy path"),
    ("file:copy-full-path", "Copy full path"),
    ("file:open-default-app", "Open in default app"),
    ("file:show-in-system", "Show in system explorer"),
    ("file:reveal-in-navigation", "Reveal file in navigation"),
    ("file:delete", "Delete file"),
];
/// The first row of every part after the first: a line stands above each of them.
const PARTS: [usize; 4] = [2, 7, 11, 16];

use crate::root::Launch;
use crate::ui_tests::{
    Fixture, active_path, bounds, click, disk, opening, repaint, start, status, switcher_shown, text, titles, workspace,
};
use crate::workspace::Workspace;

fn menu_open(cx: &TestAppContext, ws: &Entity<Workspace>) -> bool {
    // GPUI retains old debug bounds, so absence must be checked in the workspace.
    cx.read(|app| ws.read(app).note_menu_open_for_test())
}

#[gpui::test]
fn a_note_menu_opens_below_its_button_and_copies_a_block_link(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Note.md", "A paragraph ^id")]);
    let launch = Launch { open: vec!["Note.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    repaint(cx);
    let button = bounds(cx, "note-menu");
    assert!(button.right() <= bounds(cx, "editor-mode").left());

    click(cx, "note-menu");
    repaint(cx);
    assert!(bounds(cx, "note-menu-popup").top() >= button.bottom());
    click(cx, "note-menu-editor:copy-block-link");
    repaint(cx);
    assert!(!menu_open(cx, &ws));
    let clipboard = cx.update(|_, app| app.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(clipboard.as_deref(), Some("[[Note#^id]]"));
    assert_eq!(text(cx, &ws).as_deref(), Some("A paragraph ^id"));

    click(cx, "note-menu");
    repaint(cx);
    click(cx, "note-menu-editor:copy-block-embed");
    repaint(cx);
    assert!(!menu_open(cx, &ws));
    let clipboard = cx.update(|_, app| app.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(clipboard.as_deref(), Some("![[Note#^id]]"));
}

#[gpui::test]
fn the_note_menu_lists_its_rows_in_parts_between_lines(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Note.md", "A paragraph")]);
    let launch = Launch { open: vec!["Note.md".into()], ..opening(&fixture) };
    let (_, cx) = start(cx, &fixture, launch);
    repaint(cx);

    click(cx, "note-menu");
    repaint(cx);
    let rows: Vec<_> = ROWS
        .iter()
        .map(|(id, _)| {
            let id = format!("note-menu-{id}");
            let row = bounds(cx, &id);
            (f32::from(row.top()) as u32, row)
        })
        .collect();
    let mut order: Vec<u32> = rows.iter().map(|(top, _)| *top).collect();
    let sorted = {
        let mut sorted = order.clone();
        sorted.sort_unstable();
        sorted
    };
    order.sort_unstable();
    assert_eq!(order, sorted, "the rows are not in the order of the menu");

    // A line of 1, with 4 above and below it, between every two parts.
    for start in PARTS {
        let index = PARTS.iter().position(|part| *part == start).unwrap_or(0) + 1;
        let line = bounds(cx, &format!("note-menu-line-{index}"));
        assert_eq!(f32::from(line.size.height), 1.);
        let above = rows.get(start - 1).map(|(_, row)| row);
        let below = rows.get(start).map(|(_, row)| row);
        if let (Some(above), Some(below)) = (above, below) {
            assert_eq!(f32::from(line.top() - above.bottom()), 4.);
            assert_eq!(f32::from(below.top() - line.bottom()), 4.);
        }
    }
}

#[gpui::test]
fn the_note_menu_opens_the_template_picker_find_bar_and_rename_field(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Note.md", ""), ("Templates/Example.md", "Hello {{title}}")]);
    let vault = olivin_vault::Vault::open(&fixture.root).unwrap();
    let mut config = olivin_vault::VaultConfig::default();
    config.templates.folder = Some(olivin_core::VaultPath::new("Templates").unwrap());
    config.save(&vault).unwrap();
    let launch = Launch { open: vec!["Note.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    repaint(cx);

    click(cx, "note-menu");
    repaint(cx);
    click(cx, "note-menu-editor:insert-template");
    repaint(cx);
    assert!(!menu_open(cx, &ws));
    assert!(switcher_shown(cx, &ws));
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(text(cx, &ws).as_deref(), Some("Hello Note"));

    click(cx, "note-menu");
    repaint(cx);
    click(cx, "note-menu-editor:open-search");
    repaint(cx);
    assert!(!menu_open(cx, &ws));
    assert!(cx.debug_bounds("find-bar").is_some());
    cx.simulate_keystrokes("escape");
    repaint(cx);

    click(cx, "note-menu");
    repaint(cx);
    click(cx, "note-menu-file:rename");
    repaint(cx);
    assert!(!menu_open(cx, &ws));
    cx.simulate_input("Renamed");
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Renamed.md"));
}

#[gpui::test]
fn delete_file_in_the_note_menu_deletes_the_file_of_the_tab(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Note.md", "A paragraph"), ("Other.md", "Another")]);
    let launch = Launch { open: vec!["Note.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    repaint(cx);

    click(cx, "note-menu");
    repaint(cx);
    click(cx, "note-menu-file:delete");
    repaint(cx);
    assert!(!menu_open(cx, &ws));
    assert!(!fixture.root.join("Note.md").exists());
    assert!(fixture.root.join(".trash").join("Note.md").exists());
    assert_eq!(titles(cx, &ws), Vec::<String>::new());
    assert_eq!(status(cx, &ws).as_deref(), Some("Moved Note.md to the trash"));
    assert_eq!(disk(&fixture, "Other.md"), "Another");
}

#[gpui::test]
fn the_note_menu_dismisses_on_escape_or_an_outside_click(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Note.md", "A paragraph")]);
    let launch = Launch { open: vec!["Note.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    repaint(cx);

    click(cx, "note-menu");
    repaint(cx);
    assert!(menu_open(cx, &ws));
    cx.simulate_keystrokes("escape");
    repaint(cx);
    assert!(!menu_open(cx, &ws));
    cx.simulate_input("X");
    repaint(cx);
    assert_eq!(text(cx, &ws).as_deref(), Some("XA paragraph"));

    click(cx, "note-menu");
    repaint(cx);
    assert!(menu_open(cx, &ws));
    click(cx, "document");
    repaint(cx);
    assert!(!menu_open(cx, &ws));

    cx.simulate_input("Y");
    repaint(cx);
    assert!(text(cx, &ws).unwrap().contains('Y'));

    click(cx, "note-menu");
    repaint(cx);
    assert!(menu_open(cx, &ws));
    cx.update(|window, _| window.blur());
    repaint(cx);
    assert!(!menu_open(cx, &ws));
}

#[gpui::test]
fn the_graph_does_not_show_a_note_menu_button(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let launch = Launch { graph: true, ..opening(&fixture) };
    let (_, cx) = start(cx, &fixture, launch);
    repaint(cx);
    assert!(cx.debug_bounds("note-menu").is_none());
}
