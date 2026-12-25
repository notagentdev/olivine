use gpui::{TestAppContext, VisualTestContext, size};
use olivin_core::Edit;
use olivin_editor::{Editor, Mode};
use olivin_widgets::{Message, Post, Request};

use super::super::widget_net::REFUSED;

use super::*;
use crate::root::Launch;
use crate::ui_tests::{Fixture, active_path, bounds, click, opening, path, repaint, start, workspace};

const HTML: &str = "<!DOCTYPE html><p>Trip</p>";

fn open<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    files: &[&str],
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let launch = Launch { open: files.iter().map(|name| (*name).into()).collect(), ..opening(fixture) };
    let (root, cx) = start(cx, fixture, launch);
    cx.simulate_resize(size(px(1500.), px(900.)));
    repaint(cx);
    (workspace(cx, &root), cx)
}

fn fixture(note: &str) -> Fixture {
    Fixture::new(&[("Trip.widget", HTML), ("Other.widget", HTML), ("Host.md", note)])
}

/// The state name and frame of every widget of the active note tab, in order.
fn hosted(cx: &VisualTestContext, ws: &Entity<Workspace>) -> Vec<(String, String, Entity<WidgetFrame>)> {
    cx.read(|app| {
        let ws = ws.read(app);
        let tab = ws.active.and_then(|index| ws.tabs.get(index)).unwrap();
        tab.note_widgets
            .hosts
            .iter()
            .map(|host| (host.path.to_string(), host.state.clone(), host.frame.clone().unwrap()))
            .collect()
    })
}

fn editor(cx: &VisualTestContext, ws: &Entity<Workspace>) -> Entity<Editor> {
    cx.read(|app| ws.read(app).open_editor(&path("Host.md")).unwrap().clone())
}

fn edit(cx: &mut VisualTestContext, ws: &Entity<Workspace>, range: std::ops::Range<usize>, text: &str) {
    let view = editor(cx, ws);
    cx.update(|_, app| view.update(app, |view, cx| assert!(view.edit(&Edit { range, text: text.into() }, cx))));
    repaint(cx);
}

fn set_height(cx: &mut VisualTestContext, frame: &Entity<WidgetFrame>, height: f32) {
    cx.update(|_, app| frame.update(app, |frame, cx| frame.receive(Message::Height { height }, cx)));
    repaint(cx);
}

#[gpui::test]
fn a_widget_with_and_without_a_state_has_a_frame_and_a_bar(cx: &mut TestAppContext) {
    let fixture = fixture("Host\n\n![[Trip.widget]]\n\n![[Trip.widget#Lisbon]]\n");
    let (ws, cx) = open(cx, &fixture, &["Host.md"]);
    let hosts = hosted(cx, &ws);
    let states: Vec<_> = hosts.iter().map(|(path, state, _)| (path.as_str(), state.as_str())).collect();
    assert_eq!(states, [("Trip.widget", "default"), ("Trip.widget", "Lisbon")]);
    assert_eq!(bounds(cx, "widget-embed").size.height, px(BAR + UNKNOWN + BORDER));
    bounds(cx, "widget-embed-name");
    cx.read(|app| assert_eq!(ws.read(app).tabs.iter().map(|tab| tab.note_widgets.frames().count()).sum::<usize>(), 2));
}

#[gpui::test]
fn frames_stay_while_the_note_is_edited_and_saved(cx: &mut TestAppContext) {
    let fixture = fixture("Host\n\n![[Trip.widget]]\n");
    let (ws, cx) = open(cx, &fixture, &["Host.md"]);
    let [(_, _, frame)] = hosted(cx, &ws).try_into().unwrap();
    edit(cx, &ws, 0..0, "x");
    assert_eq!(hosted(cx, &ws)[0].2, frame);
    edit(cx, &ws, 0..0, "![[Other.widget]]\n\n");
    let hosts = hosted(cx, &ws);
    assert_eq!(hosts.len(), 2);
    assert_eq!(hosts[0].0, "Other.widget");
    assert_eq!(hosts[1].2, frame);
    cx.simulate_keystrokes("secondary-s");
    repaint(cx);
    assert_eq!(hosted(cx, &ws)[1].2, frame);
}

#[gpui::test]
fn two_links_are_two_frames_and_a_link_taken_out_or_changed_drops_its_frame(cx: &mut TestAppContext) {
    // shortcut: two links with the same state are one link to the editor (`links_of` dedupes), so they differ here.
    let text = "Host\n\n![[Trip.widget#A]]\n\n![[Trip.widget#B]]\n";
    let fixture = fixture(text);
    let (ws, cx) = open(cx, &fixture, &["Host.md"]);
    let hosts = hosted(cx, &ws);
    assert_eq!(hosts.len(), 2);
    assert_ne!(hosts[0].2, hosts[1].2);
    let first = hosts[0].2.clone();
    let second = text.rfind("![[").unwrap();
    edit(cx, &ws, second..text.len(), "");
    let [(_, _, kept)] = hosted(cx, &ws).try_into().unwrap();
    assert_eq!(kept, first);
    let link = text.find("Trip").unwrap();
    edit(cx, &ws, link..link + 4, "Other");
    let [(path, _, other)] = hosted(cx, &ws).try_into().unwrap();
    assert_eq!(path, "Other.widget");
    assert_ne!(other, first);
}

#[gpui::test]
fn the_height_follows_the_widget_between_60_and_900(cx: &mut TestAppContext) {
    let fixture = fixture("Host\n\n![[Trip.widget]]\n\nBelow\n");
    let (ws, cx) = open(cx, &fixture, &["Host.md"]);
    let frame = hosted(cx, &ws)[0].2.clone();
    let chrome = BAR + BORDER;
    for (height, shown) in [(20., MIN), (400., 400.), (2000., MAX), (400., 400.), (400.6, 400.)] {
        set_height(cx, &frame, height);
        assert_eq!(bounds(cx, "widget-embed").size.height, px(shown + chrome), "height {height}");
    }
    assert_eq!(hosted(cx, &ws)[0].2, frame);
}

#[gpui::test]
fn the_wheel_scrolls_the_note_and_not_a_tab(cx: &mut TestAppContext) {
    let text = format!("{}![[Trip.widget]]\n\n{}", "Above\n\n".repeat(60), "Below\n\n".repeat(60));
    let fixture = fixture(&text);
    let (ws, cx) = open(cx, &fixture, &["Host.md"]);
    let frame = hosted(cx, &ws)[0].2.clone();
    let view = editor(cx, &ws);
    let top = cx.read(|app| view.read(app).scroll_top());
    cx.update(|_, app| ws.update(app, |ws, cx| ws.scroll_widget_host(&frame, 0., 50., cx)));
    assert_eq!(cx.read(|app| view.read(app).scroll_top()), top + 50.);
    cx.update(|window, app| ws.update(app, |ws, cx| ws.open_path(&path("Trip.widget"), window, cx)));
    repaint(cx);
    let tab_frame = cx.read(|app| {
        ws.read(app)
            .tabs
            .iter()
            .find_map(|tab| match &tab.kind {
                TabKind::Widget(widget) => Some(widget.frame.clone()),
                _ => None,
            })
            .unwrap()
    });
    cx.update(|_, app| ws.update(app, |ws, cx| ws.scroll_widget_host(&tab_frame, 0., 50., cx)));
    assert_eq!(cx.read(|app| view.read(app).scroll_top()), top + 50.);
}

#[gpui::test]
fn a_click_on_the_name_opens_the_widget_also_in_reading(cx: &mut TestAppContext) {
    let fixture = fixture("Host\n\n![[Trip.widget#Lisbon]]\n");
    let (ws, cx) = open(cx, &fixture, &["Host.md"]);
    let view = editor(cx, &ws);
    view.update(cx, |view, cx| view.set_mode(Mode::Reading, cx));
    repaint(cx);
    click(cx, "widget-embed-name");
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Trip.widget"));
}

#[gpui::test]
fn a_missing_widget_stays_the_name_of_its_link(cx: &mut TestAppContext) {
    let fixture = fixture("Host\n\n![[Gone.widget]]\n");
    let (ws, cx) = open(cx, &fixture, &["Host.md"]);
    assert!(hosted(cx, &ws).is_empty());
    cx.read(|app| {
        let embeds = &ws.read(app).embeds_trace;
        assert!(matches!(embeds.as_slice(), [(_, Embed::File { name })] if name == "Gone.widget"), "{embeds:?}");
    });
}

#[gpui::test]
fn the_same_note_in_two_panes_has_a_frame_in_each(cx: &mut TestAppContext) {
    let fixture = fixture("Host\n\n![[Trip.widget]]\n");
    let (ws, cx) = open(cx, &fixture, &["Host.md"]);
    cx.simulate_keystrokes("secondary-p");
    cx.simulate_input("Split right");
    cx.simulate_keystrokes("enter");
    repaint(cx);
    let frames: Vec<_> = cx.read(|app| {
        ws.read(app)
            .tabs
            .iter()
            .filter(|tab| matches!(tab.kind, TabKind::Note(_)))
            .flat_map(|tab| tab.note_widgets.frames().cloned().collect::<Vec<_>>())
            .collect()
    });
    assert_eq!(frames.len(), 2);
    assert_ne!(frames[0], frames[1]);
    click(cx, "widget-embed-name");
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Trip.widget"));
}

#[gpui::test]
fn the_question_grows_the_embed_shows_in_the_tab_too_and_one_answer_takes_it_away_everywhere(cx: &mut TestAppContext) {
    let fixture = fixture("Host\n\n![[Trip.widget]]\n\nBelow\n");
    let (ws, cx) = open(cx, &fixture, &["Host.md"]);
    let frame = hosted(cx, &ws)[0].2.clone();
    let chrome = BAR + BORDER;
    let fetch = |cx: &mut VisualTestContext, id: u64| {
        let url = "https://api.coinbase.com/v2/prices".to_owned();
        let request = Request { url, method: "GET".into(), headers: Vec::new(), body: None };
        frame.update(cx, |frame, cx| frame.receive(Message::Fetch { id, request }, cx));
        repaint(cx);
    };
    fetch(cx, 1);
    fetch(cx, 2);
    assert_eq!(bounds(cx, "widget-embed").size.height, px(chrome + QUESTION + UNKNOWN));
    assert_eq!(bounds(cx, "widget-embed-question").size.height, px(QUESTION));

    cx.update(|window, app| ws.update(app, |ws, cx| ws.open_path(&path("Trip.widget"), window, cx)));
    repaint(cx);
    bounds(cx, "widget-question");
    cx.update(|window, app| ws.update(app, |ws, cx| ws.open_path(&path("Host.md"), window, cx)));
    repaint(cx);
    click(cx, "widget-embed-deny");
    repaint(cx);
    let refused: Vec<_> = cx.read(|app| {
        frame
            .read(app)
            .posts()
            .iter()
            .filter_map(|post| match post {
                Post::Fetched { id, error, .. } => Some((*id, error.clone())),
                _ => None,
            })
            .collect()
    });
    assert_eq!(refused, [(1, Some(REFUSED.to_owned())), (2, Some(REFUSED.to_owned()))]);
    assert_eq!(bounds(cx, "widget-embed").size.height, px(chrome + UNKNOWN));
    assert_eq!(cx.read(|app| ws.read(app).widgets.net.question(&path("Trip.widget"))), None, "gone in the tab too");
}
