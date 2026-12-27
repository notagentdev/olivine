//! Headless tests of the page preview: a real window on a vault in a temporary folder. The pointer's hit
//! testing is tested in `olivin-editor`; here the editor is told what is under it, as it tells the app.

use std::fs;

use gpui::{
    Entity, Modifiers, ScrollDelta, ScrollWheelEvent, TestAppContext, TouchPhase, VisualTestContext, point, px,
};
use olivin_core::{Link, LinkKind};
use olivin_editor::{Editor, EditorEvent, HoveredLink};
use serde_json::Value;

use crate::root::Launch;
use crate::ui_tests::{Fixture, active_path, advance, bounds, click, opening, path, repaint, start, text, workspace};
use crate::workspace::Workspace;

/// A window on a vault with these files, the notes `open` open (the first one is shown), and a settings file.
fn setup<'a>(
    cx: &'a mut TestAppContext,
    files: &[(&str, &str)],
    open: &[&str],
    settings: &str,
) -> (Fixture, Entity<Workspace>, &'a mut VisualTestContext) {
    let fixture = Fixture::new(files);
    let launch = Launch { open: open.iter().map(|name| (*name).into()).collect(), ..opening(&fixture) };
    let file = fixture.dir.path().join("settings.json");
    fs::write(&file, settings).expect("the settings file");
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    workspace.update(cx, |workspace, cx| workspace.set_settings_file(file, cx));
    repaint(cx);
    (fixture, workspace, cx)
}

const READING: &str = r#"{"editor_mode": "reading"}"#;
const LIVE: &str = "{}";

fn link(target: &str, heading: Option<&str>) -> Link {
    Link {
        kind: LinkKind::Wiki,
        target: target.into(),
        heading: heading.map(Into::into),
        alias: None,
        embed: false,
        range: 0..0,
    }
}

fn note(cx: &VisualTestContext, ws: &Entity<Workspace>) -> Entity<Editor> {
    cx.read(|app| ws.read(app).note_for_test().cloned()).expect("a note is shown")
}

fn tell(cx: &mut VisualTestContext, ws: &Entity<Workspace>, hovered: Option<HoveredLink>) {
    let editor = note(cx, ws);
    cx.update(|_, app| editor.update(app, |_, cx| cx.emit(EditorEvent::LinkHovered(hovered))));
    repaint(cx);
}

fn hover(cx: &mut VisualTestContext, ws: &Entity<Workspace>, target: &str, heading: Option<&str>, secondary: bool) {
    let hovered = HoveredLink { link: link(target, heading), from: None, at: point(px(200.), px(150.)), secondary };
    tell(cx, ws, Some(hovered));
}

fn leave(cx: &mut VisualTestContext, ws: &Entity<Workspace>) {
    tell(cx, ws, None);
}

fn shown(cx: &VisualTestContext, ws: &Entity<Workspace>) -> Option<(String, Option<String>, Option<String>)> {
    cx.read(|app| ws.read(app).preview_for_test(app))
}

fn shown_text(cx: &VisualTestContext, ws: &Entity<Workspace>) -> Option<String> {
    shown(cx, ws).and_then(|(_, _, text)| text)
}

fn saved(fixture: &Fixture) -> Value {
    serde_json::from_slice(&fs::read(fixture.dir.path().join("settings.json")).expect("the file")).expect("json")
}

#[gpui::test]
fn the_pointer_resting_on_a_link_opens_the_popover_after_300_ms(cx: &mut TestAppContext) {
    let (_fixture, ws, cx) = setup(cx, &[("a.md", "see [[b]]"), ("b.md", "the target")], &["a.md"], READING);
    hover(cx, &ws, "b", None, false);
    advance(cx, 299);
    assert_eq!(shown(cx, &ws), None);
    advance(cx, 2);
    assert_eq!(shown(cx, &ws), Some(("b".into(), None, Some("the target".into()))));
    assert!(cx.debug_bounds("page-preview").is_some());
}

#[gpui::test]
fn live_preview_and_source_need_the_secondary_key(cx: &mut TestAppContext) {
    let (_fixture, ws, cx) = setup(cx, &[("a.md", "see [[b]]"), ("b.md", "the target")], &["a.md"], LIVE);
    hover(cx, &ws, "b", None, false);
    advance(cx, 500);
    assert_eq!(shown(cx, &ws), None);
    hover(cx, &ws, "b", None, true);
    advance(cx, 300);
    assert!(shown(cx, &ws).is_some());
    // Letting go of the key takes it away again.
    hover(cx, &ws, "b", None, false);
    advance(cx, 201);
    assert_eq!(shown(cx, &ws), None);
}

#[gpui::test]
fn a_link_to_a_heading_shows_that_section_and_a_link_to_nothing_shows_none(cx: &mut TestAppContext) {
    let b = "# One\nfirst\n\n# Two\nsecond\n";
    let (_fixture, ws, cx) = setup(cx, &[("a.md", "x"), ("b.md", b)], &["a.md"], READING);
    hover(cx, &ws, "b", Some("Two"), false);
    advance(cx, 300);
    let (name, part, text) = shown(cx, &ws).expect("a popover");
    assert_eq!((name.as_str(), part.as_deref()), ("b", Some("# Two")));
    let text = text.expect("a text");
    assert!(text.contains("second") && !text.contains("first"), "{text:?}");

    leave(cx, &ws);
    advance(cx, 201);
    hover(cx, &ws, "missing", None, false);
    advance(cx, 500);
    assert_eq!(shown(cx, &ws), None);
}

#[gpui::test]
fn the_popover_closes_200_ms_after_the_pointer_left_and_stays_when_it_went_onto_it(cx: &mut TestAppContext) {
    let (_fixture, ws, cx) = setup(cx, &[("a.md", "x"), ("b.md", "the target")], &["a.md"], READING);
    hover(cx, &ws, "b", None, false);
    advance(cx, 300);
    leave(cx, &ws);
    advance(cx, 190);
    assert!(shown(cx, &ws).is_some());
    advance(cx, 20);
    assert_eq!(shown(cx, &ws), None);

    hover(cx, &ws, "b", None, false);
    advance(cx, 300);
    leave(cx, &ws);
    advance(cx, 100);
    let over = bounds(cx, "page-preview").center();
    cx.simulate_mouse_move(over, None, Modifiers::none());
    advance(cx, 1000);
    assert!(shown(cx, &ws).is_some(), "the pointer is on the popover");
    cx.simulate_mouse_move(point(px(5.), px(5.)), None, Modifiers::none());
    advance(cx, 201);
    assert_eq!(shown(cx, &ws), None);
}

#[gpui::test]
fn a_long_note_scrolls_in_the_popover_to_its_end(cx: &mut TestAppContext) {
    let long: String = (0..200).map(|n| format!("line {n}\n\n")).collect();
    let (_fixture, ws, cx) = setup(cx, &[("a.md", "x"), ("b.md", &long)], &["a.md"], READING);
    hover(cx, &ws, "b", None, false);
    advance(cx, 300);
    let over = bounds(cx, "page-preview").center();
    // It takes the room of the window, not a fixed height.
    assert!(bounds(cx, "page-preview").size.height > px(320.));
    cx.simulate_mouse_move(over, None, Modifiers::none());
    let editor = cx.read(|app| ws.read(app).preview_editor().cloned()).unwrap();
    let before = cx.read(|app| editor.read(app).scroll_top());
    for _ in 0..200 {
        cx.simulate_event(ScrollWheelEvent {
            position: over,
            delta: ScrollDelta::Pixels(point(px(0.), px(-100.))),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
        });
    }
    repaint(cx);
    assert!(shown(cx, &ws).is_some());
    assert!(cx.read(|app| editor.read(app).scroll_top()) != before, "the popover scrolled");
}

#[gpui::test]
fn a_key_closes_it_at_once_and_reaches_the_note(cx: &mut TestAppContext) {
    let (_fixture, ws, cx) = setup(cx, &[("a.md", "see [[b]]"), ("b.md", "the target")], &["a.md"], LIVE);
    hover(cx, &ws, "b", None, true);
    advance(cx, 300);
    assert!(shown(cx, &ws).is_some());
    cx.simulate_keystrokes("x");
    repaint(cx);
    assert_eq!(shown(cx, &ws), None);
    assert!(text(cx, &ws).is_some_and(|text| text.contains('x')), "{:?}", text(cx, &ws));
}

#[gpui::test]
fn a_change_of_the_tab_a_scroll_and_a_modal_close_it(cx: &mut TestAppContext) {
    let (_fixture, ws, cx) = setup(cx, &[("a.md", "x"), ("b.md", "the target"), ("c.md", "c")], &["a.md"], READING);
    let open = |cx: &mut VisualTestContext, name: &str| {
        ws.update_in(cx, |ws, window, cx| ws.open_path(&path(name), window, cx));
        repaint(cx);
    };
    hover(cx, &ws, "b", None, false);
    advance(cx, 300);
    open(cx, "c.md");
    assert_eq!(shown(cx, &ws), None, "the tab changed");

    open(cx, "a.md");
    hover(cx, &ws, "b", None, false);
    advance(cx, 300);
    assert!(shown(cx, &ws).is_some());
    cx.simulate_event(ScrollWheelEvent {
        position: point(px(700.), px(500.)),
        delta: ScrollDelta::Pixels(point(px(0.), px(20.))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
    });
    repaint(cx);
    assert_eq!(shown(cx, &ws), None, "the note scrolled");

    hover(cx, &ws, "b", None, false);
    advance(cx, 300);
    assert!(shown(cx, &ws).is_some());
    cx.simulate_keystrokes("secondary-o");
    repaint(cx);
    assert_eq!(shown(cx, &ws), None, "a modal opened");
    hover(cx, &ws, "b", None, false);
    advance(cx, 500);
    assert_eq!(shown(cx, &ws), None, "no popover under a modal");
}

#[gpui::test]
fn a_click_on_a_link_in_the_popover_and_on_the_title_open_notes(cx: &mut TestAppContext) {
    let files = [("a.md", "x"), ("b.md", "go to [[c]]"), ("c.md", "the third")];
    let (_fixture, ws, cx) = setup(cx, &files, &["a.md"], READING);
    hover(cx, &ws, "b", None, false);
    advance(cx, 300);
    let editor = cx.read(|app| ws.read(app).preview_editor_for_test()).expect("a note in the popover");
    cx.update(|_, app| editor.update(app, |_, cx| cx.emit(EditorEvent::OpenLink(link("c", None)))));
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("c.md"));
    assert_eq!(shown(cx, &ws), None);

    ws.update_in(cx, |ws, window, cx| ws.open_path(&path("a.md"), window, cx));
    repaint(cx);
    hover(cx, &ws, "b", None, false);
    advance(cx, 300);
    click(cx, "page-preview-title");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));
    assert_eq!(shown(cx, &ws), None);
}

#[gpui::test]
fn following_a_missing_link_in_a_preview_creates_the_note(cx: &mut TestAppContext) {
    let files = [("a.md", "[[b]]"), ("b.md", "[[Café]]")];
    let (fixture, ws, cx) = setup(cx, &files, &["a.md"], READING);
    hover(cx, &ws, "b", None, false);
    advance(cx, 300);
    let editor = cx.read(|app| ws.read(app).preview_editor_for_test()).unwrap();
    cx.update(|_, app| editor.update(app, |_, cx| cx.emit(EditorEvent::OpenLink(link("Café", None)))));
    repaint(cx);
    assert_eq!(shown(cx, &ws), None);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Café.md"));
    assert!(fixture.root.join("Café.md").is_file());
}

#[gpui::test]
fn an_open_note_with_unsaved_typing_shows_what_was_typed(cx: &mut TestAppContext) {
    let (_fixture, ws, cx) = setup(cx, &[("a.md", "see [[b]]"), ("b.md", "on disk")], &["a.md", "b.md"], LIVE);
    cx.simulate_input("typed ");
    repaint(cx);
    ws.update_in(cx, |ws, window, cx| ws.open_path(&path("a.md"), window, cx));
    repaint(cx);
    hover(cx, &ws, "b", None, true);
    advance(cx, 300);
    let shown = shown_text(cx, &ws).expect("a popover");
    assert!(shown.contains("typed"), "{shown:?}");
}

#[gpui::test]
fn the_setting_turns_the_popover_off_and_the_switch_writes_it(cx: &mut TestAppContext) {
    let off = r#"{"editor_mode": "reading", "page_preview": false}"#;
    let (_fixture, ws, cx) = setup(cx, &[("a.md", "x"), ("b.md", "the target")], &["a.md"], off);
    hover(cx, &ws, "b", None, false);
    advance(cx, 500);
    assert_eq!(shown(cx, &ws), None);

    cx.simulate_keystrokes("secondary-,");
    repaint(cx);
    click(cx, "settings-section-editor");
    repaint(cx);
    click(cx, "settings-page-preview");
    repaint(cx);
    assert_eq!(saved(&_fixture)["page_preview"], true);
    cx.simulate_keystrokes("escape");
    repaint(cx);
    hover(cx, &ws, "b", None, false);
    advance(cx, 300);
    assert!(shown(cx, &ws).is_some());

    cx.simulate_keystrokes("secondary-,");
    repaint(cx);
    click(cx, "settings-section-editor");
    repaint(cx);
    click(cx, "settings-page-preview");
    repaint(cx);
    assert_eq!(saved(&_fixture)["page_preview"], false);
    assert_eq!(shown(cx, &ws), None);
}

#[gpui::test]
fn a_note_on_disk_is_read_in_the_background_and_a_late_reply_opens_nothing(cx: &mut TestAppContext) {
    let (_fixture, ws, cx) = setup(cx, &[("a.md", "x"), ("b.md", "the target")], &["a.md"], READING);
    ws.update(cx, |ws, _| ws.preview_read_delay_for_test(std::time::Duration::from_millis(1000)));

    hover(cx, &ws, "b", None, false);
    advance(cx, 300);
    assert_eq!(shown(cx, &ws), None, "the read is under way");
    advance(cx, 1000);
    assert!(shown(cx, &ws).is_some(), "the read came back while the link was hovered");

    leave(cx, &ws);
    advance(cx, 201);
    hover(cx, &ws, "b", None, false);
    advance(cx, 300);
    leave(cx, &ws);
    advance(cx, 2000);
    assert_eq!(shown(cx, &ws), None, "the reply for a link that is no longer hovered is dropped");
}

#[gpui::test]
fn a_picture_is_shown_as_a_picture(cx: &mut TestAppContext) {
    let (_fixture, ws, cx) = setup(cx, &[("a.md", "x"), ("pic.png", "not really a picture")], &["a.md"], READING);
    hover(cx, &ws, "pic.png", None, false);
    advance(cx, 300);
    assert_eq!(shown(cx, &ws), Some(("pic".into(), None, None)));
}

fn rest_on_row(cx: &mut VisualTestContext, id: &str) {
    let at = bounds(cx, id).center();
    cx.simulate_mouse_move(at, None, Modifiers::none());
    advance(cx, 310);
}

#[gpui::test]
fn file_rows_preview_their_exact_paths_without_switching_tabs(cx: &mut TestAppContext) {
    let (_fixture, ws, cx) = setup(cx, &[("a.md", "[[b]]"), ("b.md", "visible phrase")], &["a.md"], LIVE);
    let id = crate::ui_tests::row_of(cx, &ws, "b.md");
    rest_on_row(cx, &id);
    assert_eq!(shown_text(cx, &ws).as_deref(), Some("visible phrase"));
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
    cx.simulate_mouse_move(point(px(5.), px(5.)), None, Modifiers::none());
    advance(cx, 210);
    assert_eq!(shown(cx, &ws), None);
    rest_on_row(cx, "links-0");
    assert_eq!(shown_text(cx, &ws).as_deref(), Some("visible phrase"));
    cx.simulate_mouse_move(point(px(5.), px(5.)), None, Modifiers::none());
    advance(cx, 210);
    cx.simulate_keystrokes("secondary-shift-f");
    repaint(cx);
    cx.simulate_input("phrase");
    repaint(cx);
    rest_on_row(cx, "search-row-1");
    assert_eq!(shown_text(cx, &ws).as_deref(), Some("visible phrase"));
    click(cx, "page-preview-title");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));
}

#[gpui::test]
fn file_rows_respect_the_preview_switch_and_work_without_a_note(cx: &mut TestAppContext) {
    let (_fixture, ws, cx) = setup(cx, &[("b.md", "visible phrase")], &[], LIVE);
    let id = crate::ui_tests::row_of(cx, &ws, "b.md");
    rest_on_row(cx, &id);
    assert_eq!(shown_text(cx, &ws).as_deref(), Some("visible phrase"));
    let (_fixture, ws, cx) = setup(cx, &[("b.md", "hidden")], &["b.md"], r#"{"page_preview": false}"#);
    let id = crate::ui_tests::row_of(cx, &ws, "b.md");
    rest_on_row(cx, &id);
    assert_eq!(shown(cx, &ws), None);
}
