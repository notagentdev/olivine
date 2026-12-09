use gpui::{Entity, TestAppContext};

use crate::root::Launch;
use crate::ui_tests::{Fixture, active_path, bounds, click, opening, repaint, start, switcher_shown, text, workspace};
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
    for id in [
        "note-menu-editor:copy-block-link",
        "note-menu-editor:copy-block-embed",
        "note-menu-editor:insert-template",
        "note-menu-editor:open-search",
        "note-menu-file:rename",
    ] {
        assert!(cx.debug_bounds(id).is_some(), "missing {id}");
    }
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
}

#[gpui::test]
fn the_graph_does_not_show_a_note_menu_button(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let launch = Launch { graph: true, ..opening(&fixture) };
    let (_, cx) = start(cx, &fixture, launch);
    repaint(cx);
    assert!(cx.debug_bounds("note-menu").is_none());
}
