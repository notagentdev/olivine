//! Headless tests of browser tab chrome, routing, persistence and native visibility requests.

use std::fs;

use gpui::{Entity, Focusable, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px, size};
use olivin_core::{Link, LinkKind};
use olivin_editor::{Editor, EditorEvent, HoveredLink};
use olivin_web_view::{WebView, WebViewEvent};
use serde_json::{Value, json};

use super::{TabKind, Target, Workspace, tab_icon};
use crate::root::Launch;
use crate::ui_tests::{Fixture, advance, bounds, click, disk, opening, repaint, right_click, start, titles, workspace};

const LAST: &str = ".olivin/workspace.json";
const URL: &str = "https://example.com";

fn open<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    files: &[&str],
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let launch = Launch { open: files.iter().map(|name| (*name).into()).collect(), ..opening(fixture) };
    let (root, cx) = start(cx, fixture, launch);
    cx.simulate_resize(size(px(1500.), px(800.)));
    repaint(cx);
    (workspace(cx, &root), cx)
}

fn keys(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

fn input(cx: &mut VisualTestContext, input: &str) {
    cx.simulate_input(input);
    repaint(cx);
}

fn command(cx: &mut VisualTestContext, title: &str) {
    keys(cx, "secondary-p");
    input(cx, title);
    keys(cx, "enter");
}

fn browser(cx: &VisualTestContext, ws: &Entity<Workspace>) -> (Entity<WebView>, Entity<Editor>) {
    cx.read(|app| {
        ws.read(app)
            .tabs
            .iter()
            .find_map(|tab| match &tab.kind {
                TabKind::Web(web) => Some((web.page.clone(), web.input.clone())),
                _ => None,
            })
            .expect("a loaded web tab")
    })
}

fn shown(cx: &VisualTestContext, page: &Entity<WebView>) -> bool {
    cx.read(|app| page.read(app).shown())
}

fn note_event(cx: &mut VisualTestContext, ws: &Entity<Workspace>, event: EditorEvent) {
    let note = cx.read(|app| ws.read(app).note_for_test().cloned()).expect("a note is active");
    cx.update(|_, app| note.update(app, |_, cx| cx.emit(event)));
    repaint(cx);
}

#[gpui::test]
fn open_focuses_the_address_enter_loads_and_escape_restores_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (ws, cx) = open(cx, &fixture, &[]);
    command(cx, "Web viewer: Open");
    let (page, field) = browser(cx, &ws);
    assert!(cx.update(|window, app| field.focus_handle(app).is_focused(window)));
    assert_eq!(titles(cx, &ws), ["Web viewer"]);
    assert_eq!(tab_icon(&Target::Web(String::new())), Some(olivin_ui::IconName::Window));
    assert!(cx.read(|app| page.read(app).address().is_empty()));

    input(cx, "example.com");
    keys(cx, "enter");
    assert_eq!(cx.read(|app| page.read(app).address().to_owned()), URL);
    assert!(!cx.update(|window, app| field.focus_handle(app).is_focused(window)));
    assert_eq!(titles(cx, &ws), ["example.com"]);
    cx.update(|_, app| page.update(app, |_, cx| cx.emit(WebViewEvent::Title("Example Domain".into()))));
    repaint(cx);
    assert_eq!(titles(cx, &ws), ["Example Domain"]);

    click(cx, "web-address");
    keys(cx, "secondary-a");
    input(cx, "some other address");
    keys(cx, "escape");
    assert_eq!(cx.read(|app| field.read(app).text().to_owned()), URL);
    assert_eq!(cx.read(|app| page.read(app).address().to_owned()), URL);

    for suffix in ["Go back", "Go forward", "Reload", "Open in default browser"] {
        command(cx, &format!("Web viewer: {suffix}"));
        assert_eq!(cx.read(|app| page.read(app).address().to_owned()), URL);
    }
    for button in ["web-back", "web-forward", "web-reload", "web-browser"] {
        click(cx, button);
    }
    command(cx, "Web viewer: Focus address");
    assert!(cx.update(|window, app| field.focus_handle(app).is_focused(window)));
    command(cx, "Web viewer: Copy address");
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some(URL));
}

#[gpui::test]
fn the_ribbon_button_opens_a_web_viewer_with_its_address_focused(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (ws, cx) = open(cx, &fixture, &[]);
    click(cx, "ribbon-web-viewer");
    repaint(cx);
    let (page, field) = browser(cx, &ws);
    assert!(cx.update(|window, app| field.focus_handle(app).is_focused(window)));
    assert_eq!(titles(cx, &ws), ["Web viewer"]);
    assert!(cx.read(|app| page.read(app).address().is_empty()));
}

#[gpui::test]
fn navigation_follows_the_page_without_interrupting_an_address_edit(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (ws, cx) = open(cx, &fixture, &[]);
    command(cx, "Web viewer: Open");
    let (page, field) = browser(cx, &ws);
    input(cx, "a draft");
    cx.update(|_, app| {
        page.update(app, |page, cx| {
            page.load(URL, cx);
            cx.emit(WebViewEvent::Address(URL.into()));
        });
    });
    repaint(cx);
    assert_eq!(cx.read(|app| field.read(app).text().to_owned()), "a draft");
    click(cx, "ribbon-graph");
    assert_eq!(cx.read(|app| field.read(app).text().to_owned()), URL);
    click(cx, "tab-0-label");
    let redirect = "https://next.example";
    cx.update(|_, app| {
        page.update(app, |page, cx| {
            cx.emit(WebViewEvent::Loading(true));
            page.load(redirect, cx);
            cx.emit(WebViewEvent::Address(redirect.into()));
        });
    });
    repaint(cx);
    assert_eq!(cx.read(|app| field.read(app).text().to_owned()), redirect);
    assert_eq!(titles(cx, &ws), ["next.example", "Graph"]);
}

#[gpui::test]
fn distinct_web_tabs_can_share_an_address_and_be_pinned_closed_and_restored(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (ws, cx) = open(cx, &fixture, &[]);
    for _ in 0..2 {
        command(cx, "Web viewer: Open");
        input(cx, "example.com");
        keys(cx, "enter");
    }
    let (first, _) = browser(cx, &ws);
    assert_eq!(titles(cx, &ws), ["example.com", "example.com"]);
    right_click(cx, "tab-1-label");
    let pin = ws.read_with(cx, |ws, _| ws.tab_menu_labels_for_test()).iter().position(|label| *label == "Pin").unwrap();
    click(cx, &format!("tab-menu-item-{pin}"));
    assert_eq!(ws.read_with(cx, |ws, _| ws.pinned_for_test()), [["example.com"]]);
    assert_ne!(browser(cx, &ws).0, first, "the menu pinned the second tab, not the first one");
    command(cx, "Close all tabs");
    assert_eq!(titles(cx, &ws), ["example.com"]);
    assert_ne!(browser(cx, &ws).0, first);
    command(cx, "Reopen closed tab");
    assert_eq!(titles(cx, &ws), ["example.com", "example.com"]);
    advance(cx, 1000);
    let (ws, cx) = open(cx, &fixture, &[]);
    assert_eq!(titles(cx, &ws), ["example.com", "example.com"]);
    assert_eq!(ws.read_with(cx, |ws, _| ws.pinned_for_test()), [["example.com"]]);
}

#[gpui::test]
fn a_layout_round_trips_web_tabs_with_old_tabs_and_loads_them_only_when_shown(cx: &mut TestAppContext) {
    let old = json!({
        "groups": [{"tabs": ["a.md", "graph"], "active": 0, "share": 1.}],
        "focused": 0, "sidebar_width": 260., "links_width": 240., "links_shown": true, "right_tab": "links"
    });
    let fixture = Fixture::new(&[("a.md", "a note"), (LAST, &old.to_string())]);
    let (ws, view) = open(cx, &fixture, &[]);
    assert_eq!(titles(view, &ws), ["a", "Graph"]);
    command(view, "Web viewer: Open");
    input(view, "example.com");
    keys(view, "enter");
    click(view, "tab-1-label");
    advance(view, 1000);
    let saved: Value = serde_json::from_str(&disk(&fixture, LAST)).unwrap();
    assert_eq!(saved["groups"][0]["tabs"], json!(["a.md", "graph", {"web": URL}]));
    assert_eq!(saved["groups"][0]["active"], 1);

    let (restored, view) = open(cx, &fixture, &[]);
    assert_eq!(titles(view, &restored), ["a", "Graph", "example.com"]);
    assert_eq!(restored.read_with(view, |ws, _| ws.view_titles_for_test()), ["Graph"]);
    click(view, "tab-2-label");
    let (page, _) = browser(view, &restored);
    assert_eq!(view.read(|app| page.read(app).address().to_owned()), URL);
    assert!(shown(view, &page));
    click(view, "tab-0-label");
    assert!(!shown(view, &page));
}

#[gpui::test]
fn the_setting_routes_only_web_links_and_reuses_the_tab(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "a note")]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    let settings = fixture.dir.path().join("settings.json");
    ws.update(cx, |ws, cx| ws.set_settings_file(settings.clone(), cx));
    note_event(cx, &ws, EditorEvent::OpenUrl(URL.into()));
    assert_eq!(titles(cx, &ws), ["a"]);

    keys(cx, "secondary-,");
    click(cx, "settings-section-files");
    crate::settings_view_tests::reveal(cx, "settings-web-viewer-links");
    click(cx, "settings-web-viewer-links");
    click(cx, "settings-close");
    let file: Value = serde_json::from_str(&fs::read_to_string(settings).unwrap()).unwrap();
    assert_eq!(file["web_viewer_links"], true);

    note_event(cx, &ws, EditorEvent::OpenUrl(URL.into()));
    let (page, _) = browser(cx, &ws);
    assert!(shown(cx, &page));
    click(cx, "tab-0-label");
    note_event(cx, &ws, EditorEvent::OpenUrl("mailto:contact@example.com".into()));
    assert!(!shown(cx, &page));
    let canonical = format!("{URL}/");
    cx.update(|_, app| {
        page.update(app, |page, cx| {
            page.load(&canonical, cx);
            cx.emit(WebViewEvent::Address(canonical));
        });
    });
    note_event(cx, &ws, EditorEvent::OpenUrl(URL.into()));
    assert!(shown(cx, &page));
    assert_eq!(titles(cx, &ws), ["a", "example.com"]);
}

#[gpui::test]
fn workspace_overlays_and_drags_hide_the_page_until_they_close(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "[[b]]"), ("b.md", "the target")]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    command(cx, "Web viewer: Open");
    let (page, _) = browser(cx, &ws);
    assert!(shown(cx, &page));

    for shortcut in ["secondary-p", "secondary-o", "secondary-,"] {
        keys(cx, shortcut);
        assert!(!shown(cx, &page), "{shortcut}");
        keys(cx, "escape");
        assert!(shown(cx, &page), "{shortcut}");
    }
    right_click(cx, "tab-1-label");
    assert!(!shown(cx, &page));
    click(cx, "ribbon-theme");
    assert!(shown(cx, &page));
    click(cx, "ribbon-graph");
    assert!(!shown(cx, &page), "the web tab is now in the background");
    click(cx, "tab-1-label");
    assert!(shown(cx, &page));
    command(cx, "Move tab to the group on the right");
    assert!(shown(cx, &page));
    click(cx, "group-0-tab-0-label");

    click(cx, "note-menu");
    assert!(!shown(cx, &page));
    keys(cx, "escape");
    assert!(shown(cx, &page));

    let link = Link { kind: LinkKind::Wiki, target: "b".into(), heading: None, alias: None, embed: false, range: 0..5 };
    let hover = HoveredLink { link, from: None, at: point(px(380.), px(170.)), secondary: true };
    note_event(cx, &ws, EditorEvent::LinkHovered(Some(hover)));
    advance(cx, 300);
    assert!(!shown(cx, &page));
    note_event(cx, &ws, EditorEvent::LinkHovered(None));
    advance(cx, 200);
    assert!(shown(cx, &page));

    let start = bounds(cx, "group-0-tab-0-label").center();
    let end = bounds(cx, "group-1-document").center();
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    repaint(cx);
    assert!(!shown(cx, &page), "hide before the mouse can enter the native child");
    cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::default());
    repaint(cx);
    assert!(!shown(cx, &page));
    keys(cx, "escape");
    assert!(shown(cx, &page));
}

#[gpui::test]
fn the_six_browser_commands_do_nothing_on_a_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "a note")]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    for suffix in ["Go back", "Go forward", "Reload", "Focus address", "Copy address", "Open in default browser"] {
        command(cx, &format!("Web viewer: {suffix}"));
        assert_eq!(titles(cx, &ws), ["a"]);
        assert_eq!(cx.read(|app| ws.read(app).text_for_test(app)).as_deref(), Some("a note"));
    }
    assert!(cx.read_from_clipboard().is_none());
}
