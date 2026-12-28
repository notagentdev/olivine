//! Headless tests of browser tab chrome, routing, persistence and native visibility requests.

use std::fs;

use gpui::{Entity, Focusable, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px, size};
use olivin_core::{Link, LinkKind};
use olivin_editor::{Editor, EditorEvent, HoveredLink};
use olivin_web_view::{WebView, WebViewEvent};
use serde_json::{Value, json};

use super::{TabKind, Target, Workspace, tab_icon};
use crate::root::Launch;
use crate::ui_tests::{
    Fixture, advance, bounds, click, disk, opening, repaint, right_click, start, status, titles, workspace,
};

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
fn the_browser_commands_do_nothing_on_a_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "a note")]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    for suffix in [
        "Go back",
        "Go forward",
        "Reload",
        "Focus address",
        "Copy address",
        "Open in default browser",
        "Reader view",
        "Save page to vault",
        "Save selection to vault",
    ] {
        command(cx, &format!("Web viewer: {suffix}"));
        assert_eq!(titles(cx, &ws), ["a"]);
        assert_eq!(cx.read(|app| ws.read(app).text_for_test(app)).as_deref(), Some("a note"));
    }
    assert!(cx.read_from_clipboard().is_none());
}

/// A page whose article is long enough to be read as one.
const ARTICLE: &str = "<html><head><title>A Day in the Hills | Example</title>\
<meta property=\"og:site_name\" content=\"Example\">\
<meta name=\"author\" content=\"Ada\"></head><body><nav>Home About</nav><article>\
<h1>A Day in the Hills</h1>\
<p>We walked the ridge at dawn, the fog still in the valley below and the grass wet to the knees. \
It took four hours to the summit, and the view opened on every side.</p>\
<p>The way down was faster, and the light stayed with us until the last field.</p>\
</article><footer>Copyright</footer></body></html>";

/// Gives the tab's page an address and a stand-in that answers `html` as its source and `words` as its selection.
fn page_with(cx: &mut VisualTestContext, page: &Entity<WebView>, html: &str, words: &str) {
    cx.update(|_, app| {
        page.update(app, |page, cx| {
            page.load(URL, cx);
            cx.emit(WebViewEvent::Address(URL.into()));
            page.stand_in_for_test(html, words, cx);
        });
    });
    repaint(cx);
}

fn reader_text(cx: &VisualTestContext, ws: &Entity<Workspace>) -> Option<String> {
    cx.read(|app| {
        ws.read(app).tabs.iter().find_map(|tab| match &tab.kind {
            TabKind::Web(web) => web.reader.as_ref().map(|reader| reader.editor.read(app).text().to_owned()),
            _ => None,
        })
    })
}

#[gpui::test]
fn dragging_the_web_selection_into_a_note_keeps_formatting_and_undo(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "")]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    let note = cx.read(|app| ws.read(app).note_for_test().cloned()).unwrap();
    command(cx, "Split right");
    command(cx, "Web viewer: Open");
    let (page, _) = browser(cx, &ws);
    let fragment = "<strong>chosen</strong><script>hidden()</script>";
    page_with(cx, &page, fragment, "chosen");
    let from = bounds(cx, "web-drag-selection").center();
    let to = bounds(cx, "group-0-pane").center();
    crate::ui_tests::drag(cx, from, to);
    advance(cx, 200);
    assert_eq!(note.read_with(cx, |editor, _| editor.text().to_owned()), "**chosen**");
    cx.simulate_click(to, Modifiers::default());
    keys(cx, "secondary-z");
    assert_eq!(note.read_with(cx, |editor, _| editor.text().to_owned()), "");

    page_with(cx, &page, fragment, "");
    let from = bounds(cx, "web-drag-selection").center();
    crate::ui_tests::drag(cx, from, to);
    advance(cx, 200);
    assert_eq!(note.read_with(cx, |editor, _| editor.text().to_owned()), "");
}

#[gpui::test]
fn the_reader_view_shows_the_article_as_a_note_and_the_page_again(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (ws, cx) = open(cx, &fixture, &[]);
    command(cx, "Web viewer: Open");
    let (page, _) = browser(cx, &ws);
    page_with(cx, &page, ARTICLE, "");
    assert!(shown(cx, &page));

    click(cx, "web-reader");
    advance(cx, 500);
    let text = reader_text(cx, &ws).expect("the article is shown");
    assert!(text.starts_with("# A Day in the Hills\n"), "{text}");
    assert!(text.contains("We walked the ridge at dawn"), "{text}");
    assert!(!shown(cx, &page), "the page gives way to its article");

    command(cx, "Web viewer: Reader view");
    advance(cx, 500);
    assert!(reader_text(cx, &ws).is_none(), "the page is back");
    assert!(shown(cx, &page));
}

#[gpui::test]
fn a_page_without_an_article_says_so(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (ws, cx) = open(cx, &fixture, &[]);
    command(cx, "Web viewer: Open");
    let (page, _) = browser(cx, &ws);
    page_with(cx, &page, "<html><body><p>Just two words.</p></body></html>", "");
    click(cx, "web-reader");
    advance(cx, 500);
    assert!(reader_text(cx, &ws).is_none());
    assert_eq!(status(cx, &ws).as_deref(), Some("This page has no article to read."));
    assert!(shown(cx, &page));
}

#[gpui::test]
fn saving_a_page_writes_a_note_with_its_properties_and_never_over_a_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (ws, cx) = open(cx, &fixture, &[]);
    command(cx, "Web viewer: Open");
    let (page, _) = browser(cx, &ws);
    page_with(cx, &page, ARTICLE, "");
    command(cx, "Web viewer: Save page to vault");
    advance(cx, 1000);
    let note = disk(&fixture, "A Day in the Hills.md");
    assert!(note.starts_with("---\n"), "{note}");
    assert!(note.contains("source: https://example.com"), "{note}");
    assert!(note.contains("author: Ada"), "{note}");
    assert!(note.contains("created: "), "{note}");
    assert!(note.contains("We walked the ridge at dawn"), "{note}");
    assert_eq!(status(cx, &ws).as_deref(), Some("Saved A Day in the Hills.md"));

    command(cx, "Web viewer: Save page to vault");
    advance(cx, 1000);
    assert_eq!(disk(&fixture, "A Day in the Hills 1.md"), disk(&fixture, "A Day in the Hills.md"));
}

#[gpui::test]
fn saving_a_selection_quotes_the_words_the_user_picked(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (ws, cx) = open(cx, &fixture, &[]);
    command(cx, "Web viewer: Open");
    let (page, _) = browser(cx, &ws);
    page_with(cx, &page, ARTICLE, "the two green fields");
    command(cx, "Web viewer: Save selection to vault");
    advance(cx, 1000);
    let note = disk(&fixture, "A Day in the Hills.md");
    assert!(note.contains("> the two green fields"), "{note}");
    assert!(note.contains("source: https://example.com"), "{note}");

    page_with(cx, &page, ARTICLE, "  ");
    command(cx, "Web viewer: Save selection to vault");
    advance(cx, 1000);
    assert_eq!(status(cx, &ws).as_deref(), Some("Select the words of the page to save first."));
}

#[gpui::test]
fn the_history_keeps_every_page_shown_and_lists_it_by_day(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (ws, cx) = open(cx, &fixture, &[]);
    let settings = fixture.dir.path().join("settings.json");
    ws.update(cx, |ws, cx| ws.set_settings_file(settings.clone(), cx));
    command(cx, "Web viewer: Open");
    let (page, _) = browser(cx, &ws);
    cx.update(|_, app| {
        page.update(app, |page, cx| {
            page.load(URL, cx);
            cx.emit(WebViewEvent::Address(URL.into()));
            cx.emit(WebViewEvent::Title("Example Domain".into()));
        });
    });
    repaint(cx);
    advance(cx, 200);
    let file = fixture.dir.path().join("olivin/web-history.json");
    let history = fs::read_to_string(&file).expect("the history is on disk");
    assert!(history.contains(URL), "{history}");
    assert!(history.contains("Example Domain"), "{history}");

    command(cx, "Web viewer: History");
    assert!(bounds(cx, "web-history").size.width > px(0.));
    assert!(!shown(cx, &page), "the list covers the page");
    keys(cx, "escape");
    assert!(shown(cx, &page));
}

/// A window with a settings file, so that the history is kept, and a web tab whose page is a stand-in on `URL`.
fn state(cx: &VisualTestContext, ws: &Entity<Workspace>) -> (bool, bool, usize, usize) {
    cx.read(|app| ws.read(app).web_state_for_test())
}

fn viewer<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
) -> (Entity<Workspace>, Entity<WebView>, &'a mut VisualTestContext) {
    let (ws, cx) = open(cx, fixture, &[]);
    let settings = fixture.dir.path().join("settings.json");
    ws.update(cx, |ws, cx| ws.set_settings_file(settings, cx));
    command(cx, "Web viewer: Open");
    let (page, _) = browser(cx, &ws);
    page_with(cx, &page, ARTICLE, "");
    (ws, page, cx)
}

fn visit(cx: &mut VisualTestContext, page: &Entity<WebView>, address: &str, title: &str) {
    cx.update(|_, app| {
        page.update(app, |page, cx| {
            page.load(address, cx);
            cx.emit(WebViewEvent::Address(address.into()));
            cx.emit(WebViewEvent::Title(title.into()));
        });
    });
    repaint(cx);
}

fn exists(cx: &mut VisualTestContext, key: &str) -> bool {
    cx.debug_bounds(Box::leak(key.to_owned().into_boxed_str())).is_some()
}

fn address(cx: &VisualTestContext, page: &Entity<WebView>) -> String {
    cx.read(|app| page.read(app).address().to_owned())
}

#[gpui::test]
fn a_right_click_or_a_long_press_lists_the_pages_of_the_tab_and_a_click_goes_there(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (ws, page, cx) = viewer(cx, &fixture);
    visit(cx, &page, "https://one.test/", "One");
    visit(cx, &page, "https://two.test/", "Two");

    let check_trail = |cx: &VisualTestContext, expected: &[&str]| {
        cx.read(|app| assert_eq!(ws.read(app).trail_menu_for_test(), expected));
    };
    right_click(cx, "web-back");
    assert!(exists(cx, "web-menu"));
    assert!(!shown(cx, &page), "the list covers the page");
    assert!(exists(cx, "web-menu-item-1"));
    check_trail(cx, &["https://one.test/", URL]);
    keys(cx, "escape");
    assert!(!state(cx, &ws).0, "escape closes the menu");

    let at = bounds(cx, "web-back").center();
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    advance(cx, 600);
    check_trail(cx, &["https://one.test/", URL]);
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
    repaint(cx);
    click(cx, "web-menu-item-1");
    repaint(cx);
    assert!(!state(cx, &ws).0);

    // The page arrives two back: two pages lie ahead now.
    visit(cx, &page, URL, "Start");
    right_click(cx, "web-forward");
    check_trail(cx, &["https://one.test/", "https://two.test/"]);
    keys(cx, "escape");

    click(cx, "web-forward");
    visit(cx, &page, "https://one.test/", "One");
    right_click(cx, "web-forward");
    assert!(exists(cx, "web-menu-item-0"));
    check_trail(cx, &["https://two.test/"]);
}

#[gpui::test]
fn the_address_field_suggests_from_the_history(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (ws, page, cx) = viewer(cx, &fixture);
    visit(cx, &page, "https://rust.test/", "Rust");
    visit(cx, &page, "https://news.test/rusty", "News");
    visit(cx, &page, "https://other.test/", "Other");

    click(cx, "web-address");
    keys(cx, "secondary-a");
    input(cx, "rust");
    assert!(exists(cx, "web-suggestions"));
    assert!(exists(cx, "web-suggestion-1"));
    assert!(!shown(cx, &page));
    keys(cx, "escape");
    assert!(!state(cx, &ws).1, "escape closes the list");
    assert!(shown(cx, &page));

    input(cx, "y");
    keys(cx, "down enter");
    assert_eq!(address(cx, &page), "https://news.test/rusty");

    click(cx, "web-address");
    keys(cx, "secondary-a");
    input(cx, "rust");
    keys(cx, "down down up enter");
    assert_eq!(address(cx, &page), "https://rust.test/");

    click(cx, "web-address");
    keys(cx, "secondary-a");
    input(cx, "other");
    click(cx, "web-suggestion-0");
    repaint(cx);
    assert_eq!(address(cx, &page), "https://other.test/");
    assert!(!state(cx, &ws).1);
}

fn saved_settings(fixture: &Fixture) -> Value {
    serde_json::from_str(&fs::read_to_string(fixture.dir.path().join("settings.json")).unwrap()).unwrap()
}

#[gpui::test]
fn the_button_counts_what_was_stopped_and_its_menu_switches_and_allows(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (ws, page, cx) = viewer(cx, &fixture);
    ws.update(cx, |ws, cx| ws.apply_web_adblock(false, cx));
    let blocker = cx.read(olivin_web_view::adblock::blocker).expect("the app has a blocker");
    blocker.set_rules(Vec::new(), &["||ads.test^".to_owned()]);
    cx.run_until_parked();
    let ask = r#"{"k":"ask","id":1,"url":"https://ads.test/a.js","type":"script"}"#;
    cx.update(|_, app| page.update(app, |page, cx| page.guard_for_test(ask, cx)));
    repaint(cx);
    assert!(exists(cx, "web-adblock-count-1"));

    click(cx, "web-adblock");
    repaint(cx);
    click(cx, "web-menu-item-1");
    repaint(cx);
    assert_eq!(saved_settings(&fixture)["web_adblock_allowed"], "example.com");
    assert!(!blocker.blocks("https://ads.test/a.js", URL, "script"));

    click(cx, "web-adblock");
    repaint(cx);
    click(cx, "web-menu-item-0");
    repaint(cx);
    assert_eq!(saved_settings(&fixture)["web_adblock"], false);
    assert!(!blocker.enabled());
}

/// Answers one request with `length` bytes announced and `body` sent, then holds the line while `hold` lives.
fn serve(length: usize, body: &'static [u8]) -> (String, std::sync::mpsc::Sender<()>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = format!("http://127.0.0.1:{}/report.txt", listener.local_addr().unwrap().port());
    let (hold, held) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = stream.read(&mut [0; 4096]).unwrap();
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n").unwrap();
        stream.write_all(body).unwrap();
        stream.flush().unwrap();
        let _ = held.recv();
    });
    (address, hold)
}

/// Waits for the thread of a download to get as far as `done` says.
fn wait_for(cx: &mut VisualTestContext, done: impl Fn() -> bool) {
    for _ in 0..500 {
        advance(cx, 300);
        if done() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the download did not get there");
}

#[gpui::test]
fn a_file_the_page_offers_gets_a_row_that_can_stop_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (ws, page, cx) = viewer(cx, &fixture);
    let file = fixture.dir.path().join("Downloads/report.txt");
    let offer = |cx: &mut VisualTestContext, address: String| {
        let event = WebViewEvent::Download { address, path: "/anywhere/report.txt".into(), by_view: false };
        cx.update(|_, app| page.update(app, |_, cx| cx.emit(event)));
        repaint(cx);
    };

    let (from, _hold) = serve(1000, b"part");
    offer(cx, from);
    wait_for(cx, || fs::read(&file).is_ok_and(|bytes| bytes == b"part"));
    assert!(exists(cx, "web-download-0-show"));
    click(cx, "web-download-0-stop");
    wait_for(cx, || !file.exists());
    advance(cx, 300);
    assert_eq!(state(cx, &ws).3, 0, "stopped");
    click(cx, "web-download-0-close");
    repaint(cx);
    assert_eq!(state(cx, &ws).2, 0);

    let (from, _hold) = serve(4, b"full");
    offer(cx, from);
    wait_for(cx, || fs::read(&file).is_ok_and(|bytes| bytes == b"full"));
    advance(cx, 300);
    assert!(exists(cx, "web-download-0-show"));
}

#[gpui::test]
fn the_settings_switch_the_blocking_off(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (_, _, cx) = viewer(cx, &fixture);
    keys(cx, "secondary-,");
    click(cx, "settings-section-files");
    crate::settings_view_tests::reveal(cx, "settings-web-adblock");
    click(cx, "settings-web-adblock");
    repaint(cx);
    assert_eq!(saved_settings(&fixture)["web_adblock"], false);
}
