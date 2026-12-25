//! Headless tests of the panel "Widgets": the list, the filter, the row, the menu, new, insert, duplicate, delete.

use std::fs;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use olivin_core::VaultPath;
use serde_json::json;

use super::super::panels::PanelKind;
use super::super::widget_agent::tests::{on, open};
use super::super::{TabKind, Target, Workspace};
use super::NO_AGENT;
use crate::settings_view::Section;
use crate::ui_tests::{Fixture, active_path, apply, bounds, click, disk, repaint, right_click, status, titles};

const VAULT: [(&str, &str); 6] = [
    ("a.md", "one\ntwo"),
    ("Widgets/Trip.widget", "<p>trip</p>"),
    ("Widgets/Trip.widget.json", "{\"default\": {\"n\": 1}}"),
    ("Widgets/Habits.widget", "<p>habits</p>"),
    ("Other/Plan.widget", "<p>plan</p>"),
    ("Widgets/notes.txt", "no widget"),
];

fn list(cx: &mut VisualTestContext, ws: &Entity<Workspace>) -> Vec<String> {
    ws.update(cx, |ws, cx| ws.shown_widgets(cx)).iter().map(|path| path.as_str().to_owned()).collect()
}

fn show(cx: &mut VisualTestContext) {
    click(cx, "widgets-toggle");
    repaint(cx);
}

fn text_of_note(cx: &VisualTestContext, ws: &Entity<Workspace>, name: &str) -> String {
    cx.read(|app| {
        ws.read(app)
            .tabs
            .iter()
            .find_map(|tab| match (&tab.target, &tab.kind) {
                (Target::File(path), TabKind::Note(editor)) if path.as_str() == name => {
                    Some(editor.read(app).text().to_owned())
                }
                _ => None,
            })
            .unwrap_or_default()
    })
}

#[gpui::test]
fn the_list_follows_the_vault_and_the_field_filters_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&VAULT);
    let (ws, cx, _) = open(cx, &fixture, json!({}));
    show(cx);
    assert_eq!(list(cx, &ws), ["Widgets/Habits.widget", "Other/Plan.widget", "Widgets/Trip.widget"]);
    bounds(cx, "widget-row-2");
    assert!(cx.debug_bounds("widget-row-3").is_none());

    click(cx, "widgets-field");
    cx.simulate_input("TR");
    repaint(cx);
    assert_eq!(list(cx, &ws), ["Widgets/Trip.widget"], "by name, whatever the case");
    cx.simulate_input("zzz");
    repaint(cx);
    bounds(cx, "widgets-none");

    // A widget that comes into the vault shows without being told.
    fs::write(fixture.root.join("Widgets/Trzzz.widget"), "<p>new</p>").unwrap();
    apply(cx, &ws, vec![olivin_vault::VaultEvent::Changed(VaultPath::new("Widgets/Trzzz.widget").unwrap())]);
    repaint(cx);
    assert_eq!(list(cx, &ws), ["Widgets/Trzzz.widget"]);
}

#[gpui::test]
fn a_click_opens_the_widget_and_the_secondary_key_opens_it_in_a_tab_of_its_own(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&VAULT);
    let (ws, cx, _) = open(cx, &fixture, json!({}));
    show(cx);
    click(cx, "widget-row-0");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Widgets/Habits.widget"));
    let center = bounds(cx, "widget-row-2").center();
    cx.simulate_click(center, Modifiers::secondary_key());
    cx.run_until_parked();
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Widgets/Trip.widget"));
    assert_eq!(titles(cx, &ws), ["a", "Habits", "Trip"]);
}

#[gpui::test]
fn insert_puts_the_link_on_a_line_of_its_own_as_one_undo_step(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&VAULT);
    let (ws, cx, _) = open(cx, &fixture, json!({}));
    show(cx);
    // The caret is in the middle of "one": the link goes onto lines of its own.
    ws.update(cx, |ws, cx| {
        let editor = ws.widget_note().unwrap().1;
        editor.update(cx, |editor, cx| editor.move_to(2, cx));
    });
    click(cx, "widget-insert-2");
    assert_eq!(text_of_note(cx, &ws, "a.md"), "on\n![[Trip.widget]]\ne\ntwo");

    ws.update_in(cx, |ws, window, cx| ws.focus_active(window, cx));
    cx.simulate_keystrokes("secondary-z");
    repaint(cx);
    assert_eq!(text_of_note(cx, &ws, "a.md"), "one\ntwo", "one undo step");
}

#[gpui::test]
fn insert_goes_to_the_note_that_was_active_last_and_follows_the_link_settings(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&VAULT);
    let (ws, cx, _) = open(cx, &fixture, json!({}));
    show(cx);
    click(cx, "widget-row-0");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Widgets/Habits.widget"), "no note is active now");
    ws.update(cx, |ws, _| ws.use_wikilinks = false);
    click(cx, "widget-insert-2");
    let text = text_of_note(cx, &ws, "a.md");
    assert!(text.lines().any(|line| line == "![Trip.widget](Trip.widget)"), "{text:?}");
}

#[gpui::test]
fn insert_without_a_note_says_so(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&VAULT);
    let (ws, cx, _) = open(cx, &fixture, json!({}));
    ws.update_in(cx, |ws, window, cx| {
        let index = ws.index_of(&Target::File(VaultPath::new("a.md").unwrap())).unwrap();
        ws.close(index, window, cx);
    });
    show(cx);
    click(cx, "widget-insert-0");
    assert_eq!(status(cx, &ws).as_deref(), Some("Open a note to put the widget into"));
}

#[gpui::test]
fn duplicate_copies_the_widget_without_its_state_and_opens_the_copy(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&VAULT);
    let (ws, cx, _) = open(cx, &fixture, json!({}));
    show(cx);
    click(cx, "widget-more-2");
    click(cx, "library-menu-2");
    assert_eq!(disk(&fixture, "Widgets/Trip 1.widget"), "<p>trip</p>");
    assert!(!fixture.root.join("Widgets/Trip 1.widget.json").exists(), "the state stays with the original");
    assert!(fixture.root.join("Widgets/Trip.widget.json").exists());
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Widgets/Trip 1.widget"));
    assert!(!cx.read(|app| ws.read(app).library.covers_content()), "the menu is closed");
}

#[gpui::test]
fn delete_by_the_menu_removes_the_widget(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&VAULT);
    let (ws, cx, _) = open(cx, &fixture, json!({}));
    show(cx);
    right_click(cx, "widget-row-0");
    assert!(cx.read(|app| ws.read(app).library.covers_content()), "the menu lies over the content");
    for item in 0..4 {
        bounds(cx, &format!("library-menu-{item}"));
    }
    click(cx, "library-menu-3");
    assert!(!fixture.root.join("Widgets/Habits.widget").exists());
    assert_eq!(list(cx, &ws), ["Other/Plan.widget", "Widgets/Trip.widget"]);
}

#[gpui::test]
fn new_widget_starts_a_conversation_with_the_text_and_sends_nothing(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx, script) = open(cx, &fixture, on());
    assert!(cx.read(|app| ws.read(app).panel_available(PanelKind::Widgets)), "an agent is ready: the panel is there");
    show(cx);
    bounds(cx, "widgets-empty");
    click(cx, "widgets-empty-button");
    let (text, caret) = cx.read(|app| {
        let input = ws.read(app).agent_views_for_test()[0].read(app).input().clone();
        (input.read(app).text().to_owned(), input.read(app).cursor())
    });
    assert_eq!((text.as_str(), caret), ("Make a widget: ", 15));
    assert!(script.written().is_empty());

    // The button of the head makes another conversation.
    click(cx, "widgets-add");
    assert_eq!(cx.read(|app| ws.read(app).agent_views_for_test().len()), 2);
}

#[gpui::test]
fn new_widget_without_an_agent_opens_the_settings_and_says_what_is_missing(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&VAULT);
    let (ws, cx, _) = open(cx, &fixture, json!({}));
    show(cx);
    click(cx, "widgets-add");
    assert_eq!(status(cx, &ws).as_deref(), Some(NO_AGENT));
    let section = cx.read(|app| ws.read(app).settings_view.as_ref().map(|view| view.read(app).section_for_test()));
    assert_eq!(section, Some(Section::Agents));
    assert!(cx.read(|app| ws.read(app).agent_views_for_test().is_empty()));
}

#[gpui::test]
fn the_panel_is_there_for_a_widget_or_an_agent_and_nothing_else(cx: &mut TestAppContext) {
    let nothing = Fixture::new(&[("a.md", "one")]);
    let (ws, cx, _) = open(cx, &nothing, json!({}));
    assert!(!cx.read(|app| ws.read(app).panel_available(PanelKind::Widgets)));
    assert!(cx.debug_bounds("widgets-toggle").is_none());
}

#[gpui::test]
fn a_vault_with_a_widget_has_the_panel_without_an_agent(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&VAULT);
    let (ws, cx, _) = open(cx, &fixture, json!({}));
    assert!(cx.read(|app| ws.read(app).panel_available(PanelKind::Widgets)));
    bounds(cx, "widgets-toggle");
    show(cx);
    bounds(cx, "widgets-panel");
    // A widget opens and works without an agent.
    click(cx, "widget-row-1");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Other/Plan.widget"));
}
