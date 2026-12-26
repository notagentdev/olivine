//! Widgets in the background, in a real window on a vault in a temporary folder: the one frame, the question, the menu,
//! the store and the start.

use std::fs;

use gpui::{TestAppContext, VisualTestContext, px, size};
use olivin_core::Edit;
use olivin_vault::{Trash, VaultEvent};
use olivin_widgets::{DEFAULT_STATE, Message, Post, Request};
use serde_json::{Value, json};

use super::super::panels::PanelKind;
use super::super::widget_net::QUESTION;
use super::super::widgets::OLDER;
use super::*;
use crate::root::{Launch, Root};
use crate::settings::Settings;
use crate::ui_tests::{Fixture, apply, bounds, click, opening, path, repaint, start, workspace};

const BITCOIN: &str = "Widgets/Bitcoin.widget";
const FEED: &str = "Widgets/Feed.widget";
const V1: &str = "<!doctype html><p>One</p>";
const V2: &str = "<!doctype html><p>Two</p>";
const NOTE: &str = "Host.md";
const LINK: &str = "![[Bitcoin.widget]]";

fn open<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    files: &[&str],
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let launch = Launch { open: files.iter().map(|name| (*name).into()).collect(), ..opening(fixture) };
    let (root, cx) = start(cx, fixture, launch);
    cx.simulate_resize(size(px(1400.), px(900.)));
    repaint(cx);
    (workspace(cx, &root), cx)
}

/// The frame of the widget tab of `at`.
fn tab_frame(cx: &VisualTestContext, ws: &Entity<Workspace>, at: &str) -> Entity<WidgetFrame> {
    cx.read(|app| {
        ws.read(app)
            .tabs
            .iter()
            .find_map(|tab| match &tab.kind {
                TabKind::Widget(widget) if tab.path() == Some(&path(at)) => Some(widget.frame.clone()),
                _ => None,
            })
            .unwrap()
    })
}

fn note_frames(cx: &VisualTestContext, ws: &Entity<Workspace>) -> Vec<Entity<WidgetFrame>> {
    cx.read(|app| ws.read(app).tabs.iter().flat_map(|tab| tab.note_widgets.frames().cloned()).collect())
}

fn new_frame(cx: &mut VisualTestContext, ws: &Entity<Workspace>, at: &str) -> Entity<WidgetFrame> {
    let frame = cx.update(|window, app| ws.update(app, |ws, cx| ws.widget_frame(&path(at), DEFAULT_STATE, window, cx)));
    repaint(cx);
    frame
}

fn receive(cx: &mut VisualTestContext, frame: &Entity<WidgetFrame>, message: Message) {
    frame.update(cx, |frame, cx| frame.receive(message, cx));
    repaint(cx);
}

fn ask(cx: &mut VisualTestContext, frame: &Entity<WidgetFrame>, id: u64, on: bool) {
    receive(cx, frame, Message::Background { id, on });
}

fn posts(cx: &VisualTestContext, frame: &Entity<WidgetFrame>) -> Vec<Post> {
    cx.read(|app| frame.read(app).posts().to_vec())
}

fn settled(cx: &VisualTestContext, frame: &Entity<WidgetFrame>) -> Vec<(u64, Option<String>)> {
    posts(cx, frame)
        .into_iter()
        .filter_map(|post| match post {
            Post::Settled { id, error } => Some((id, error)),
            _ => None,
        })
        .collect()
}

fn opens(cx: &VisualTestContext, frame: &Entity<WidgetFrame>) -> Vec<String> {
    posts(cx, frame)
        .into_iter()
        .filter_map(|post| match post {
            Post::Open { html } => Some(html),
            _ => None,
        })
        .collect()
}

fn held(cx: &VisualTestContext, ws: &Entity<Workspace>) -> Vec<String> {
    cx.read(|app| {
        ws.read(app).background_widgets.held_frames().into_iter().map(|(path, _, _)| path.to_string()).collect()
    })
}

fn question(cx: &VisualTestContext, ws: &Entity<Workspace>, at: &str) -> Option<Question> {
    cx.read(|app| ws.read(app).widget_question(&path(at), DEFAULT_STATE))
}

fn store(fixture: &Fixture) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(fixture.dir.path().join("widget-background.json")).ok()?).ok()
}

fn limit(cx: &mut VisualTestContext, ws: &Entity<Workspace>, fixture: &Fixture, max: u32) {
    let file = fixture.dir.path().join("settings.json");
    ws.update(cx, |ws, _| ws.settings = Some((file, Settings { max_background_widgets: max, ..Settings::default() })));
}

fn open_tab(cx: &mut VisualTestContext, ws: &Entity<Workspace>, at: &str) {
    cx.update(|window, app| ws.update(app, |ws, cx| ws.open_path(&path(at), window, cx)));
    repaint(cx);
}

fn close_tab(cx: &mut VisualTestContext, ws: &Entity<Workspace>, at: &str) {
    cx.update(|window, app| {
        ws.update(app, |ws, cx| {
            let index = ws.tabs.iter().position(|tab| tab.path() == Some(&path(at))).unwrap();
            ws.close_tab(index, window, cx);
        })
    });
    repaint(cx);
}

/// One more frame of the window.
fn tick(cx: &mut VisualTestContext, ws: &Entity<Workspace>) {
    ws.update(cx, |_, cx| cx.notify());
    repaint(cx);
}

fn edit_note(cx: &mut VisualTestContext, ws: &Entity<Workspace>, range: std::ops::Range<usize>, text: &str) {
    let editor = cx.read(|app| ws.read(app).open_editor(&path(NOTE)).unwrap().clone());
    cx.update(|_, app| editor.update(app, |editor, cx| assert!(editor.edit(&Edit { range, text: text.into() }, cx))));
    repaint(cx);
}

fn shown(cx: &VisualTestContext, frame: &Entity<WidgetFrame>) -> bool {
    cx.read(|app| frame.read(app).shown())
}

#[gpui::test]
fn a_frame_that_asked_lives_on_after_its_tab_and_comes_back_to_the_next_tab(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[(BITCOIN, V1), ("Other.md", "")]);
    let (ws, cx) = open(cx, &fixture, &["Other.md", BITCOIN]);
    let frame = tab_frame(cx, &ws, BITCOIN);
    ask(cx, &frame, 1, true);
    assert_eq!(settled(cx, &frame), [(1, None)]);
    assert_eq!(store(&fixture), Some(json!({BITCOIN: {"default": "on"}})));
    assert!(shown(cx, &frame));

    close_tab(cx, &ws, BITCOIN);
    assert!(!shown(cx, &frame), "hidden with the workspace");
    assert_eq!(held(cx, &ws), [BITCOIN]);
    fs::write(fixture.root.join("Widgets/Bitcoin.widget.json"), r#"{"default": {"price": 9}}"#).unwrap();
    apply(cx, &ws, vec![VaultEvent::Changed(path("Widgets/Bitcoin.widget.json"))]);
    assert_eq!(posts(cx, &frame).last(), Some(&Post::State { value: json!({"price": 9}) }));
    fs::write(fixture.root.join(BITCOIN), V2).unwrap();
    apply(cx, &ws, vec![VaultEvent::Changed(path(BITCOIN))]);
    assert_eq!(opens(cx, &frame), [V1, V2]);

    open_tab(cx, &ws, BITCOIN);
    let again = tab_frame(cx, &ws, BITCOIN);
    assert_eq!(again.entity_id(), frame.entity_id());
    assert_eq!(opens(cx, &frame), [V1, V2], "nothing opened anew");
    assert!(shown(cx, &frame));
}

#[gpui::test]
fn a_note_keeps_the_frame_when_its_link_goes_and_a_tab_beside_it_has_its_own(cx: &mut TestAppContext) {
    let text = format!("Host\n\n{LINK}\n");
    let fixture = Fixture::new(&[(BITCOIN, V1), (NOTE, &text)]);
    let (ws, cx) = open(cx, &fixture, &[NOTE]);
    let [frame] = note_frames(cx, &ws).try_into().unwrap();
    ask(cx, &frame, 1, true);
    assert_eq!(settled(cx, &frame), [(1, None)]);

    let link = text.find(LINK).unwrap();
    edit_note(cx, &ws, link..link + LINK.len(), "");
    assert!(note_frames(cx, &ws).is_empty());
    assert!(!shown(cx, &frame), "the link went: the frame lives, hidden");
    assert_eq!(held(cx, &ws), [BITCOIN]);
    edit_note(cx, &ws, link..link, LINK);
    assert_eq!(note_frames(cx, &ws), std::slice::from_ref(&frame), "the link back gets the same frame");

    open_tab(cx, &ws, BITCOIN);
    let tab = tab_frame(cx, &ws, BITCOIN);
    assert_ne!(tab.entity_id(), frame.entity_id(), "a tab and a note at once have two frames");
    close_tab(cx, &ws, NOTE);
    assert_eq!(held(cx, &ws), [BITCOIN]);
    assert!(!shown(cx, &frame), "the note was closed: the frame lives, hidden");
    let tab = {
        let weak = tab.downgrade();
        drop(tab);
        weak
    };
    close_tab(cx, &ws, BITCOIN);
    assert!(tab.upgrade().is_none(), "the second frame never asked");
}

#[gpui::test]
fn a_widget_that_never_asked_ends_with_its_tab(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[(BITCOIN, V1), ("Other.md", "")]);
    let (ws, cx) = open(cx, &fixture, &["Other.md", BITCOIN]);
    let frame = tab_frame(cx, &ws, BITCOIN).downgrade();
    close_tab(cx, &ws, BITCOIN);
    assert!(frame.upgrade().is_none());
    assert!(cx.read(|app| ws.read(app).widget_doc(&path(BITCOIN)).is_none()));
    assert_eq!(store(&fixture), None);
}

#[gpui::test]
fn a_widget_that_is_still_to_start_counts(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[(BITCOIN, V1), (FEED, V1)]);
    let (ws, cx) = open(cx, &fixture, &[BITCOIN]);
    limit(cx, &ws, &fixture, 1);
    let waiting = VecDeque::from([(path(FEED), DEFAULT_STATE.to_owned())]);
    ws.update(cx, |ws, _| ws.background_widgets.starts = Some(waiting));
    let taken =
        |cx: &VisualTestContext, at| cx.read(|app| ws.read(app).background_widgets.taken(&path(at), DEFAULT_STATE));
    assert_eq!(taken(cx, BITCOIN), 1);
    assert_eq!(taken(cx, FEED), 0, "its own place");
}

#[gpui::test]
fn the_seventh_asks_once_and_allow_and_dont_allow_work_by_mouse(cx: &mut TestAppContext) {
    let mut files: Vec<(String, &str)> = (1..=6).map(|n| (format!("Widgets/W{n}.widget"), V1)).collect();
    files.extend([(BITCOIN.to_owned(), V1), (FEED.to_owned(), V1)]);
    let files: Vec<(&str, &str)> = files.iter().map(|(name, html)| (name.as_str(), *html)).collect();
    let fixture = Fixture::new(&files);
    let (ws, cx) = open(cx, &fixture, &[BITCOIN]);
    let six: Vec<_> = (1..=6).map(|n| new_frame(cx, &ws, &format!("Widgets/W{n}.widget"))).collect();
    for frame in &six {
        ask(cx, frame, 1, true);
        assert_eq!(settled(cx, frame), [(1, None)]);
    }
    assert_eq!(held(cx, &ws).len(), 6);

    let tab = tab_frame(cx, &ws, BITCOIN);
    ask(cx, &tab, 1, true);
    ask(cx, &tab, 2, true);
    let text = "6 widgets already run in the background. Let Bitcoin run too?";
    assert_eq!(question(cx, &ws, BITCOIN), Some(Question::Background(text.to_owned())));
    assert!(settled(cx, &tab).is_empty(), "it waits while the question stands");
    click(cx, "widget-allow");
    repaint(cx);
    assert_eq!(settled(cx, &tab), [(1, None), (2, None)], "both calls get the same answer");
    assert_eq!(question(cx, &ws, BITCOIN), None);
    assert_eq!(held(cx, &ws).len(), 7);
    ask(cx, &tab, 3, true);
    assert_eq!(settled(cx, &tab).last(), Some(&(3, None)));
    assert_eq!(question(cx, &ws, BITCOIN), None, "asked once");

    open_tab(cx, &ws, FEED);
    let feed = tab_frame(cx, &ws, FEED);
    ask(cx, &feed, 1, true);
    assert!(question(cx, &ws, FEED).is_some());
    click(cx, "widget-deny");
    repaint(cx);
    assert_eq!(settled(cx, &feed), [(1, Some(STOPPED.to_owned()))]);
    ask(cx, &feed, 2, true);
    assert_eq!(settled(cx, &feed).last(), Some(&(2, Some(STOPPED.to_owned()))));
    assert_eq!(question(cx, &ws, FEED), None, "asked once");
    let stored = store(&fixture).unwrap();
    assert_eq!((&stored[BITCOIN], &stored[FEED]), (&json!({"default": "more"}), &json!({"default": "off"})));
    assert_eq!(stored["Widgets/W1.widget"], json!({"default": "on"}));
}

#[gpui::test]
fn with_a_limit_of_0_the_first_asks_and_the_question_in_a_note_makes_it_higher(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[(BITCOIN, V1), (NOTE, &format!("Host\n\n{LINK}\n"))]);
    let (ws, cx) = open(cx, &fixture, &[NOTE]);
    limit(cx, &ws, &fixture, 0);
    let [frame] = note_frames(cx, &ws).try_into().unwrap();
    let before = bounds(cx, "widget-embed").size.height;
    ask(cx, &frame, 1, true);
    let text = "0 widgets already run in the background. Let Bitcoin run too?";
    assert_eq!(question(cx, &ws, BITCOIN), Some(Question::Background(text.to_owned())));
    assert_eq!(bounds(cx, "widget-embed").size.height, before + px(QUESTION));
    click(cx, "widget-embed-allow");
    repaint(cx);
    assert_eq!(settled(cx, &frame), [(1, None)]);
    assert_eq!(held(cx, &ws), [BITCOIN]);
    assert_eq!(bounds(cx, "widget-embed").size.height, before);
}

#[gpui::test]
fn the_internet_is_asked_first_then_the_background(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[(BITCOIN, V1)]);
    let (ws, cx) = open(cx, &fixture, &[BITCOIN]);
    limit(cx, &ws, &fixture, 0);
    let tab = tab_frame(cx, &ws, BITCOIN);
    let request = Request {
        url: "https://api.coinbase.com/v2/time".into(),
        method: "GET".into(),
        headers: Vec::new(),
        body: None,
    };
    receive(cx, &tab, Message::Fetch { id: 1, request });
    ask(cx, &tab, 2, true);
    assert!(matches!(question(cx, &ws, BITCOIN), Some(Question::Internet(_))));
    click(cx, "widget-deny");
    repaint(cx);
    assert!(matches!(question(cx, &ws, BITCOIN), Some(Question::Background(_))));
    assert!(settled(cx, &tab).is_empty());
    click(cx, "widget-allow");
    repaint(cx);
    assert_eq!(settled(cx, &tab), [(2, None)]);
    assert_eq!(question(cx, &ws, BITCOIN), None);
}

#[gpui::test]
fn the_menu_runs_and_stops_it_and_the_panel_marks_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[(BITCOIN, V1)]);
    let (ws, cx) = open(cx, &fixture, &[BITCOIN]);
    cx.update(|window, app| ws.update(app, |ws, cx| ws.show_panel(PanelKind::Widgets, window, cx)));
    repaint(cx);
    let tab = tab_frame(cx, &ws, BITCOIN);
    let menu = |cx: &mut VisualTestContext| {
        click(cx, "widget-menu");
        repaint(cx);
        click(cx, "widget-menu-background");
        repaint(cx);
    };
    let marked = |cx: &VisualTestContext| cx.read(|app| ws.read(app).background_widgets.runs_any(&path(BITCOIN)));
    // gpui keeps the bounds of elements of earlier frames: the mark is seen by its bounds once, its absence by its cause.
    assert!(cx.debug_bounds("widget-background-0").is_none());
    menu(cx);
    assert_eq!(held(cx, &ws), [BITCOIN]);
    assert_eq!(store(&fixture), Some(json!({BITCOIN: {"default": "more"}})));
    bounds(cx, "widget-background-0");

    menu(cx);
    assert!(held(cx, &ws).is_empty());
    assert_eq!(store(&fixture), Some(json!({BITCOIN: {"default": "off"}})));
    assert!(!marked(cx));
    ask(cx, &tab, 1, true);
    assert_eq!(settled(cx, &tab), [(1, Some(STOPPED.to_owned()))]);
}

#[gpui::test]
fn what_is_kept_starts_with_the_vault_one_per_frame_more_before_on(cx: &mut TestAppContext) {
    let names = ["A", "B", "C", "D", "E", "F", "G", "H", "I"];
    let files: Vec<(String, &str)> = names.iter().map(|name| (format!("Widgets/{name}.widget"), V1)).collect();
    let files: Vec<(&str, &str)> = files.iter().map(|(name, html)| (name.as_str(), *html)).collect();
    let fixture = Fixture::new(&files);
    let widget = |name: &str| format!("Widgets/{name}.widget");
    let mut kept = serde_json::Map::new();
    for name in ["A", "B", "C", "D", "E", "F"] {
        kept.insert(widget(name), json!({"default": "on"}));
    }
    kept.insert(widget("G"), json!({"default": "more"}));
    kept.insert(widget("H"), json!({"default": "more"}));
    kept.insert(widget("I"), json!({"default": "off"}));
    kept.insert(widget("Gone"), json!({"default": "on"}));
    fs::write(fixture.dir.path().join("widget-background.json"), Value::Object(kept).to_string()).unwrap();

    let (ws, cx) = open(cx, &fixture, &[]);
    let mut counts = vec![held(cx, &ws).len()];
    while counts.last() != Some(&6) && counts.len() < 20 {
        tick(cx, &ws);
        counts.push(held(cx, &ws).len());
    }
    assert!(counts.windows(2).all(|pair| pair[1] - pair[0] <= 1), "one per frame: {counts:?}");
    assert_eq!(held(cx, &ws), ["G", "H", "A", "B", "C", "D"].map(widget));
    tick(cx, &ws);
    assert_eq!(held(cx, &ws).len(), 6, "the others stay out");

    let alerted = cx.read(|app| ws.read(app).background_widgets.alerted.clone());
    let text = "Does not run in the background: 6 other widgets do";
    let alert = Alert { title: None, text: text.into(), key: Some("olivine-background".into()) };
    assert_eq!(
        alerted,
        [
            (path(&widget("E")), DEFAULT_STATE.to_owned(), alert.clone()),
            (path(&widget("F")), DEFAULT_STATE.to_owned(), alert)
        ]
    );
    let stored = store(&fixture).unwrap();
    assert!(stored.get(widget("Gone")).is_none(), "a widget whose file is gone is taken out");
    assert_eq!(stored.as_object().unwrap().len(), 9);
}

#[gpui::test]
fn a_widget_that_asked_starts_again_when_the_vault_is_opened_again(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[(BITCOIN, V1), ("Other.md", "")]);
    {
        let (ws, window) = open(cx, &fixture, &[BITCOIN]);
        let tab = tab_frame(window, &ws, BITCOIN);
        ask(window, &tab, 1, true);
        window.update(Root::close_window);
    }
    assert_eq!(store(&fixture), Some(json!({BITCOIN: {"default": "on"}})));
    let (ws, cx) = open(cx, &fixture, &["Other.md"]);
    tick(cx, &ws);
    assert_eq!(held(cx, &ws), [BITCOIN]);
}

#[gpui::test]
fn it_moves_with_the_widget_and_its_folder_and_goes_with_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[(BITCOIN, V1), ("Other/a.md", "")]);
    fs::write(
        fixture.dir.path().join("widget-background.json"),
        json!({BITCOIN: {"default": "on"}, "Other/x.widget": {"default": "off"}}).to_string(),
    )
    .unwrap();
    let (ws, cx) = open(cx, &fixture, &["Other/a.md"]);
    tick(cx, &ws);
    assert_eq!(held(cx, &ws), [BITCOIN]);
    assert_eq!(store(&fixture), Some(json!({BITCOIN: {"default": "on"}})), "x.widget is gone");
    let relocate = |cx: &mut VisualTestContext, from: &str, to: &str| {
        cx.update(|_, app| ws.update(app, |ws, cx| ws.relocate_result(&path(from), &path(to), "move", cx))).unwrap();
        repaint(cx);
    };
    relocate(cx, BITCOIN, "Widgets/Coin.widget");
    assert_eq!(store(&fixture), Some(json!({"Widgets/Coin.widget": {"default": "on"}})));
    assert_eq!(held(cx, &ws), ["Widgets/Coin.widget"]);
    relocate(cx, "Widgets", "Apps");
    assert_eq!(store(&fixture), Some(json!({"Apps/Coin.widget": {"default": "on"}})));
    assert_eq!(held(cx, &ws), ["Apps/Coin.widget"]);
    let frame = cx.read(|app| ws.read(app).background_widgets.held_frames()[0].2.downgrade());
    cx.update(|window, app| ws.update(app, |ws, cx| ws.delete_with_result(&path("Apps"), Trash::Vault, window, cx)))
        .unwrap();
    repaint(cx);
    assert_eq!(store(&fixture), Some(json!({})));
    assert!(held(cx, &ws).is_empty());
    assert!(frame.upgrade().is_none());
}

#[gpui::test]
fn an_older_version_is_refused_and_left_behind_runs_the_newest(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[(BITCOIN, V1), ("Other.md", "")]);
    let (ws, cx) = open(cx, &fixture, &["Other.md", BITCOIN]);
    let frame = tab_frame(cx, &ws, BITCOIN);
    fs::write(fixture.root.join(BITCOIN), V2).unwrap();
    apply(cx, &ws, vec![VaultEvent::Changed(path(BITCOIN))]);
    ask(cx, &frame, 1, true);
    click(cx, "widget-older");
    repaint(cx);
    assert_eq!(opens(cx, &frame).last().map(String::as_str), Some(V1));
    ask(cx, &frame, 2, true);
    assert_eq!(settled(cx, &frame), [(1, None), (2, Some(OLDER.to_owned()))]);

    close_tab(cx, &ws, BITCOIN);
    assert_eq!(held(cx, &ws), [BITCOIN]);
    assert_eq!(opens(cx, &frame).last().map(String::as_str), Some(V2));
    let id = frame.entity_id();
    assert_eq!(cx.read(|app| ws.read(app).widgets.doc_of(id).map(|(_, doc)| doc.version_of(id))), Some(None));
}
