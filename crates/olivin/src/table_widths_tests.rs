//! Headless tests of the widths of table columns that are kept with the vault.

use std::fs;

use gpui::{
    Entity, Focusable as _, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px,
};
use olivin_core::{Link, LinkKind};
use olivin_editor::{Editor, EditorEvent, HoveredLink, PassageSource, TableWidths};
use serde_json::{Value, json};

use crate::root::Launch;
use crate::sidebar::SidebarEvent;
use crate::ui_tests::{Fixture, advance, disk, opening, path, repaint, start, workspace};
use crate::workspace::Workspace;

const NOTE: &str = "| a | b |\n| --- | --- |\n| 1 | 2 |\n";

fn launch(fixture: &Fixture) -> Launch {
    Launch { open: vec!["a.md".into()], ..opening(fixture) }
}

fn notes(fixture: &Fixture) -> Value {
    let bytes = fs::read(fixture.root.join(".olivin/tables.json")).unwrap_or_default();
    serde_json::from_slice::<Value>(&bytes).map(|json| json["notes"].clone()).unwrap_or_default()
}

/// What the editor tells after a drag of the line between two columns.
fn size(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, widths: Vec<TableWidths>) {
    let editor = cx.read(|app| workspace.read(app).note_for_test().cloned()).expect("a note");
    editor.update(cx, |editor, cx| {
        editor.set_table_widths(widths.clone(), cx);
        cx.emit(EditorEvent::TableWidths(widths));
    });
    repaint(cx);
}

fn shown(cx: &VisualTestContext, workspace: &Entity<Workspace>) -> Vec<TableWidths> {
    cx.read(|app| workspace.read(app).note_for_test().map(|editor| editor.read(app).table_widths()).unwrap_or_default())
}

fn reopen(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, name: &str) {
    cx.simulate_keystrokes("secondary-w");
    repaint(cx);
    cx.update(|window, app| workspace.update(app, |workspace, cx| workspace.open_path(&path(name), window, cx)));
    repaint(cx);
}

#[gpui::test]
fn the_width_of_a_column_is_kept_beside_the_note_and_follows_a_rename(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", NOTE)]);
    let (root, cx) = start(cx, &fixture, launch(&fixture));
    let workspace = workspace(cx, &root);
    let wide = vec![TableWidths { header: vec!["a".into(), "b".into()], widths: vec![Some(180.), None] }];
    size(cx, &workspace, wide.clone());
    advance(cx, 1200);
    let kept = json!([{"header": ["a", "b"], "widths": [180.0, null]}]);
    assert_eq!(notes(&fixture), json!({ "a.md": kept }));
    assert_eq!(disk(&fixture, "a.md"), NOTE, "the note does not change");
    reopen(cx, &workspace, "a.md");
    assert_eq!(shown(cx, &workspace), wide);

    // A change of the file from outside reads the note again: the widths stay.
    let editor = cx.read(|app| workspace.read(app).note_for_test().cloned()).expect("a note");
    editor.update(cx, |editor, cx| editor.set_text(format!("new\n\n{NOTE}"), cx));
    assert_eq!(shown(cx, &workspace), wide);

    let sidebar = cx.read(|app| workspace.read(app).sidebar_for_test().clone());
    sidebar.update(cx, |_, cx| cx.emit(SidebarEvent::Rename { from: path("a.md"), name: "b".into() }));
    advance(cx, 1200);
    assert_eq!(notes(&fixture), json!({ "b.md": kept }));

    // The width of the content again: nothing is kept.
    size(cx, &workspace, Vec::new());
    advance(cx, 1200);
    assert_eq!(notes(&fixture), json!({}));
}

#[gpui::test]
fn d1fix_a_width_from_an_embedded_note_is_kept_for_that_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "![[b]]\n"), ("b.md", NOTE)]);
    let (root, cx) = start(cx, &fixture, launch(&fixture));
    let workspace = workspace(cx, &root);
    let editor = cx.read(|app| workspace.read(app).note_for_test().cloned()).expect("a note");
    let link = cx.read(|app| editor.read(app).embeds().remove(0));
    let wide = vec![TableWidths { header: vec!["a".into(), "b".into()], widths: vec![Some(180.), None] }];
    let from = PassageSource::Embed(link);
    editor.update(cx, |_, cx| cx.emit(EditorEvent::TableWidthsFrom { widths: wide.clone(), from }));
    repaint(cx);
    advance(cx, 1200);
    assert_eq!(notes(&fixture), json!({ "b.md": [{"header": ["a", "b"], "widths": [180.0, null]}] }));
    cx.update(|window, app| workspace.update(app, |workspace, cx| workspace.open_path(&path("b.md"), window, cx)));
    repaint(cx);
    assert_eq!(shown(cx, &workspace), wide);
}

#[gpui::test]
fn d1fix_the_preview_of_a_note_has_its_widths(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "[[b]]\n"), ("b.md", NOTE), (".olivin/tables.json", KEPT)]);
    let (root, cx) = start(cx, &fixture, launch(&fixture));
    let workspace = workspace(cx, &root);
    let editor = cx.read(|app| workspace.read(app).note_for_test().cloned()).expect("a note");
    let link = Link { kind: LinkKind::Wiki, target: "b".into(), heading: None, alias: None, embed: false, range: 0..0 };
    let hovered = HoveredLink { link, from: None, at: point(px(200.), px(150.)), secondary: true };
    editor.update(cx, |_, cx| cx.emit(EditorEvent::LinkHovered(Some(hovered))));
    repaint(cx);
    advance(cx, 1200);
    let widths = cx.read(|app| workspace.read(app).preview_widths_for_test(app));
    assert_eq!(
        widths,
        Some(vec![TableWidths { header: vec!["a".into(), "b".into()], widths: vec![Some(180.), None] }])
    );
}

const KEPT: &str = r#"{"notes": {"b.md": [{"header": ["a", "b"], "widths": [180.0, null]}]}}"#;

/// Where the text behind the byte `at` of the note starts on screen, taken from a selection of one character there.
fn right_of(cx: &mut VisualTestContext, editor: &Entity<Editor>, at: usize) -> Point<Pixels> {
    cx.update(|window, app| {
        editor.update(app, |editor, cx| {
            window.focus(&editor.focus_handle(cx));
            editor.move_to(at, cx);
        })
    });
    repaint(cx);
    cx.simulate_keystrokes("shift-right");
    repaint(cx);
    let bounds = cx.read(|app| editor.read(app).selection_bounds()).expect("a selection");
    point(bounds.right(), bounds.center().y)
}

fn right_click(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
    repaint(cx);
}

#[gpui::test]
fn d1fix_a_right_click_on_a_cell_opens_the_menu_of_the_table_alone(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", NOTE)]);
    let (root, cx) = start(cx, &fixture, launch(&fixture));
    let workspace = workspace(cx, &root);
    let editor = cx.read(|app| workspace.read(app).note_for_test().cloned()).expect("a note");
    let at = right_of(cx, &editor, NOTE.find("1 |").unwrap());
    right_click(cx, at);
    assert!(cx.debug_bounds("table-menu").is_some());
    assert!(cx.debug_bounds("toolbar-menu").is_none());
}
