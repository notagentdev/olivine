use std::fs;

use gpui::{
    Entity, Modifiers, ScrollDelta, ScrollWheelEvent, TestAppContext, TouchPhase, VisualTestContext, point, px, size,
};
use olivin_editor::{Editor, Embed, Mode};

use crate::root::Launch;
use crate::ui_tests::{
    Fixture, active_path, bounds, click, opening, repaint, right_click, start, status, text, titles, workspace,
};
use crate::workspace::{Workspace, slides::split};

const THREE: &str = "a\n\n---\n\nb\n\n---\n\nc";

#[test]
fn only_hyphen_rules_split_and_front_matter_is_removed() {
    assert_eq!(split(THREE), ["a", "b", "c"]);
    assert_eq!(split("one\n\ntwo"), ["one\n\ntwo"]);
    assert_eq!(split("a\n\n- - -\n\nc"), ["a", "c"]);
    assert_eq!(split("---\r\ntitle: Note\r\n---\r\n\r\na\r\n\r\n---\r\n\r\nb"), ["a", "b"]);
    assert_eq!(split("a\n\n---\n \n---\n\nb\n\n---\n"), ["a", "b"]);
    assert_eq!(split("\n \n"), Vec::<&str>::new());

    let other = "Title\n---\n\n***\n\n___\n\n```text\n---\n```\n\n    indented code";
    assert_eq!(split(other), [other]);
}

fn open<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    files: &[&str],
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let launch = Launch { open: files.iter().map(|name| (*name).into()).collect(), ..opening(fixture) };
    let (root, cx) = start(cx, fixture, launch);
    cx.simulate_resize(size(px(1260.), px(800.)));
    repaint(cx);
    (workspace(cx, &root), cx)
}

fn keys(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

fn present(cx: &mut VisualTestContext) {
    keys(cx, "secondary-p");
    cx.simulate_input("Start presentation");
    repaint(cx);
    keys(cx, "enter");
}

fn shown(cx: &TestAppContext, ws: &Entity<Workspace>, count: &str, text: &str) -> Entity<Editor> {
    cx.read(|app| {
        let (editor, shown) = ws.read(app).slides_for_test().expect("a presentation is open");
        assert_eq!(shown, count);
        assert_eq!(editor.read(app).text(), text);
        editor
    })
}

#[gpui::test]
fn palette_starts_a_reading_presentation_and_the_keys_navigate(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", THREE)]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    present(cx);
    assert_eq!(bounds(cx, "slides").size, size(px(1260.), px(800.)));
    assert!(cx.debug_bounds("slides-count").is_some());
    let editor = shown(cx, &ws, "1 / 3", "a");
    assert_eq!(editor.read_with(cx, |editor, _| (editor.mode(), editor.scale())), (Mode::Reading, 1.5));

    for (key, count, text) in [
        ("right", "2 / 3", "b"),
        ("space", "3 / 3", "c"),
        ("right", "3 / 3", "c"),
        ("left", "2 / 3", "b"),
        ("up", "1 / 3", "a"),
        ("down", "2 / 3", "b"),
        ("pagedown", "3 / 3", "c"),
        ("pageup", "2 / 3", "b"),
        ("home", "1 / 3", "a"),
        ("end", "3 / 3", "c"),
    ] {
        keys(cx, key);
        assert_eq!(shown(cx, &ws, count, text), editor, "{key} reuses the slide editor");
    }

    keys(cx, "x secondary-w secondary-n");
    cx.simulate_input("x");
    shown(cx, &ws, "3 / 3", "c");
    assert_eq!(titles(cx, &ws), ["a"]);
    assert_eq!(text(cx, &ws).as_deref(), Some(THREE));
    keys(cx, "escape");
    assert_closed_then_type(cx, &ws, THREE);
}

fn assert_closed_then_type(cx: &mut VisualTestContext, ws: &Entity<Workspace>, source: &str) {
    assert!(ws.read_with(cx, |ws, _| ws.slides_for_test().is_none()));
    assert_eq!(text(cx, ws).as_deref(), Some(source));
    let mut expected = source.to_owned();
    let cursor = cx.read(|app| ws.read(app).note_for_test().expect("note is shown").read(app).cursor());
    expected.insert(cursor, 'z');
    cx.simulate_input("z");
    repaint(cx);
    assert_eq!(text(cx, ws).as_deref(), Some(expected.as_str()));
}

#[gpui::test]
fn arrows_stop_at_the_ends_and_close_gives_focus_back(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", THREE)]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    present(cx);
    for (button, count, text) in [
        ("slides-previous", "1 / 3", "a"),
        ("slides-next", "2 / 3", "b"),
        ("slides-previous", "1 / 3", "a"),
        ("slides-next", "2 / 3", "b"),
        ("slides-next", "3 / 3", "c"),
        ("slides-next", "3 / 3", "c"),
    ] {
        click(cx, button);
        repaint(cx);
        shown(cx, &ws, count, text);
    }
    click(cx, "slides-close");
    repaint(cx);
    assert_closed_then_type(cx, &ws, THREE);
}

#[gpui::test]
fn presenting_a_background_note_activates_it_before_returning_focus(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", THREE), ("b.md", "other")]);
    let (ws, cx) = open(cx, &fixture, &["a.md", "b.md"]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));
    ws.update_in(cx, |w, window, cx| w.start_slides(Some(crate::ui_tests::path("a.md")), window, cx));
    repaint(cx);
    shown(cx, &ws, "1 / 3", "a");
    keys(cx, "escape");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
    assert_closed_then_type(cx, &ws, THREE);
}

#[gpui::test]
fn the_tab_menu_presents_its_note_not_the_active_graph(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", THREE)]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    keys(cx, "secondary-g");
    right_click(cx, "tab-1-label");
    assert_eq!(
        ws.read_with(cx, |ws, _| ws.tab_menu_labels_for_test()),
        [
            "Split right",
            "Split down",
            "Move to the group on the right",
            "Move to the group on the left",
            "Pin",
            "Close",
            "Close others",
            "Close tabs to the right",
            "Close all"
        ]
    );
    keys(cx, "escape");
    present(cx);
    assert_eq!(status(cx, &ws).as_deref(), Some("No note is open"));
    assert!(cx.debug_bounds("slides").is_none());

    right_click(cx, "tab-0-label");
    click(cx, "tab-menu-item-5");
    repaint(cx);
    shown(cx, &ws, "1 / 3", "a");
    keys(cx, "escape");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
    assert_closed_then_type(cx, &ws, THREE);
}

#[gpui::test]
fn a_slide_resolves_picture_and_note_embeds_from_its_origin(cx: &mut TestAppContext) {
    let content = "![[picture.png]]\n\n![[quote]]";
    let source = format!("first\n\n---\n\n{content}");
    let fixture = Fixture::new(&[("folder/a.md", &source), ("folder/quote.md", "An embedded note")]);
    let picture = fixture.root.join("folder").join("picture.png");
    fs::write(&picture, include_bytes!("../../../assets/app-icon/png/olivin-16.png")).expect("the picture");
    let (ws, cx) = open(cx, &fixture, &["folder/a.md"]);
    present(cx);
    assert_eq!(ws.read_with(cx, |ws, _| ws.slide_embeds_for_test().map(<[_]>::len)), Some(0));
    keys(cx, "right");
    shown(cx, &ws, "2 / 2", content);
    ws.read_with(cx, |ws, _| {
        let embeds = ws.slide_embeds_for_test().expect("the slide");
        assert_eq!(embeds.len(), 2);
        assert_eq!(embeds[0].1, Embed::Image(picture));
        assert_eq!(embeds[1].1, Embed::Note { name: "quote".into(), text: "An embedded note".into() });
    });
}

#[gpui::test]
fn clicking_a_slide_task_does_not_change_its_text(cx: &mut TestAppContext) {
    let task = "- [ ] task";
    let fixture = Fixture::new(&[("a.md", task)]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    present(cx);
    // The checkbox is just inside the left edge of the centered 1050 px column.
    cx.simulate_click(point(px(149.), px(400.)), Modifiers::default());
    repaint(cx);
    shown(cx, &ws, "1 / 1", task);
    assert_eq!(text(cx, &ws).as_deref(), Some(task));
}

#[gpui::test]
fn a_long_slide_scrolls_and_a_new_slide_starts_at_its_top(cx: &mut TestAppContext) {
    let long = "a line\n".repeat(60).trim_end().to_owned();
    let source = format!("{long}\n\n---\n\nsecond");
    let fixture = Fixture::new(&[("a.md", &source)]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    present(cx);
    let editor = shown(cx, &ws, "1 / 2", &long);
    let position = bounds(cx, "slides").center();
    cx.simulate_event(ScrollWheelEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.), px(-100.))),
        modifiers: Modifiers::default(),
        touch_phase: TouchPhase::Moved,
    });
    repaint(cx);
    assert_eq!(editor.read_with(cx, |editor, _| editor.scroll_top()), 100.);
    keys(cx, "right left");
    shown(cx, &ws, "1 / 2", &long);
    assert_eq!(editor.read_with(cx, |editor, _| editor.scroll_top()), 0.);
}

#[gpui::test]
fn presentation_notes_follow_navigation_and_never_appear_in_the_export(cx: &mut TestAppContext) {
    let source = "# First\n\n???\nPrivate one\n\n---\n\n**Second**\n\nNote:\nPrivate two";
    let fixture = Fixture::new(&[("Talk.md", source)]);
    let (ws, cx) = open(cx, &fixture, &["Talk.md"]);
    present(cx);
    let editor = shown(cx, &ws, "1 / 2", "# First");
    let notes = |cx: &TestAppContext| ws.read_with(cx, |ws, _| ws.speaker_notes_for_test().map(String::from));
    assert_eq!(notes(cx), None);
    click(cx, "slides-notes");
    assert_eq!(notes(cx).as_deref(), Some("Private one"));
    assert!(cx.debug_bounds("slides-notes-panel").is_some());
    keys(cx, "right");
    shown(cx, &ws, "2 / 2", "**Second**");
    assert_eq!(notes(cx).as_deref(), Some("Private two"));
    click(cx, "slides-notes");
    assert_eq!(notes(cx), None);
    for expected in [1.35, 1.8, 1.5, 1.35] {
        click(cx, "slides-style");
        assert_eq!(editor.read_with(cx, |editor, _| editor.scale()), expected);
    }
    click(cx, "slides-export");
    assert!(cx.did_prompt_for_new_path());
    let saved = fixture.dir.path().join("Deck.html");
    let chosen = saved.clone();
    cx.simulate_new_path_selection(move |_| Some(chosen));
    repaint(cx);
    let html = fs::read_to_string(saved).unwrap();
    assert!(html.contains("class=\"Frame\""));
    assert!(html.contains("<h1>First</h1>"));
    assert!(html.contains("<strong>Second</strong>"));
    assert_eq!(html.matches("<section>").count(), 2);
    assert!(!html.contains("Private"));
    keys(cx, "escape");
    assert_eq!(text(cx, &ws).as_deref(), Some(source));
}

#[gpui::test]
fn presentation_export_keeps_literal_delimiters_and_hides_speaker_notes(cx: &mut TestAppContext) {
    let source = "# Public\n\n```text\n---\n???\nNote:\n```\n\n%%\n???\n---\nNote:\n%%\n\n[visible](https://example.org)\n\n???\nsecret speaker words\n\n---\n\nSecond slide";
    let fixture = Fixture::new(&[("Talk.md", source)]);
    let (_ws, cx) = open(cx, &fixture, &["Talk.md"]);
    present(cx);
    click(cx, "slides-export");
    let saved = fixture.dir.path().join("Deck.html");
    let chosen = saved.clone();
    cx.simulate_new_path_selection(move |_| Some(chosen));
    repaint(cx);
    let html = fs::read_to_string(saved).unwrap();
    assert_eq!(html.matches("<section>").count(), 2);
    assert!(html.contains("---\n???\nNote:"));
    assert!(html.contains("visible"));
    assert!(!html.contains("https://example.org"));
    assert!(!html.contains("secret speaker words"));
    assert!(html.contains("Second slide"));
}

#[gpui::test]
fn presentation_export_keeps_examples_and_escapes_raw_markup(cx: &mut TestAppContext) {
    let source = "```text\n???\n```\n\n<script>alert(1)</script>\n\n![label](https://example.org/a.png)";
    let fixture = Fixture::new(&[("Talk.md", source)]);
    let (ws, cx) = open(cx, &fixture, &["Talk.md"]);
    present(cx);
    shown(cx, &ws, "1 / 1", source);
    click(cx, "slides-export");
    let saved = fixture.dir.path().join("Deck.html");
    let chosen = saved.clone();
    cx.simulate_new_path_selection(move |_| Some(chosen));
    repaint(cx);
    let html = fs::read_to_string(saved).unwrap();
    assert!(html.contains("???"));
    assert!(html.contains("label"));
    assert!(!html.contains("example.org"));
    assert!(!html.contains("<script>"));
}
