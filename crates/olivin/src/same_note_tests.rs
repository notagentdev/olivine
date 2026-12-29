//! Interaction tests for one note displayed in multiple groups.

use std::fs;
use std::time::Instant;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px, size};
use olivin_editor::{Editor, Mode};
use olivin_vault::{Vault, VaultConfig, VaultEvent};
use serde_json::{Value, json};

use crate::root::Launch;
use crate::ui_tests::{
    Fixture, advance, apply, bounds, click, disk, opening, path, repaint, right_click, row_of, start, status, tabs,
    workspace,
};
use crate::workspace::Workspace;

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

fn input(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
    repaint(cx);
}

fn command(cx: &mut VisualTestContext, title: &str) {
    keys(cx, "secondary-p");
    input(cx, title);
    keys(cx, "enter");
}

fn groups(cx: &TestAppContext, ws: &Entity<Workspace>, expected: (usize, &[&[&str]])) {
    let (at, tabs) = ws.read_with(cx, |ws, _| ws.groups_for_test());
    assert_eq!(at, expected.0);
    assert_eq!(tabs, expected.1);
}

fn pair(cx: &TestAppContext, ws: &Entity<Workspace>) -> [Entity<Editor>; 2] {
    ws.read_with(cx, |ws, _| ws.note_views_for_test()).try_into().unwrap()
}

fn matching_text(cx: &TestAppContext, views: &[Entity<Editor>; 2], expected: Option<&str>) {
    cx.read(|cx| {
        let [left, right] = views;
        let text = left.read(cx).text();
        assert_eq!(right.read(cx).text(), text);
        if let Some(expected) = expected {
            assert_eq!(text, expected);
        }
    });
}

fn active(cx: &TestAppContext, ws: &Entity<Workspace>) -> Entity<Editor> {
    ws.read_with(cx, |ws, _| ws.note_for_test().unwrap().clone())
}

fn writes(cx: &TestAppContext, ws: &Entity<Workspace>) -> usize {
    ws.read_with(cx, |ws, _| ws.note_writes_for_test())
}

#[gpui::test]
fn split_right_and_down_copy_the_mode_and_scroll_but_graph_still_moves(cx: &mut TestAppContext) {
    let text = "# Heading\n\nBody text.\n\n".repeat(150);
    let fixture = Fixture::new(&[("a.md", &text)]);
    for (split, columns) in [("Split right", [0, 1]), ("Split down", [0, 0])] {
        let (ws, cx) = open(cx, &fixture, &["a.md"]);
        active(cx, &ws).update(cx, |editor, cx| {
            editor.set_mode(Mode::Source, cx);
            editor.set_scroll_top(504., cx);
        });
        repaint(cx);
        command(cx, split);
        groups(cx, &ws, (1, &[&["a"], &["a"]]));
        let [left, right] = pair(cx, &ws);
        assert_ne!(left, right);
        cx.read(|cx| {
            for view in [&left, &right] {
                assert_eq!(view.read(cx).mode(), Mode::Source);
                assert_eq!(view.read(cx).scroll_top(), 504.);
            }
            for (group, column) in ws.read(cx).layout_for_test()["groups"].as_array().unwrap().iter().zip(columns) {
                assert_eq!(group["column"], column);
            }
        });
        assert_eq!(active(cx, &ws), right);
    }
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    keys(cx, "secondary-g");
    command(cx, "Split right");
    groups(cx, &ws, (1, &[&["a"], &["Graph"]]));
}

#[gpui::test]
fn a_key_mirrors_before_the_next_frame_preserving_peer_caret_and_scroll(cx: &mut TestAppContext) {
    let text = "abcdef\n".repeat(200);
    let fixture = Fixture::new(&[("a.md", &text)]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    command(cx, "Split right");
    let [left, right] = pair(cx, &ws);
    right.update(cx, |editor, cx| {
        editor.move_to(5, cx);
        editor.set_scroll_top(340., cx);
    });
    repaint(cx);
    click(cx, "group-0-tab-0-label");
    left.update(cx, |editor, cx| editor.move_to(2, cx));
    input(cx, "x");
    let edited = text.replacen("ab", "abx", 1);
    matching_text(cx, &[left, right.clone()], Some(&edited));
    cx.read(|cx| {
        let editor = right.read(cx);
        assert_eq!(editor.cursor(), 6);
        assert_eq!(editor.scroll_top(), 340.);
        assert_eq!(editor.text().get(editor.cursor()..editor.cursor() + 1), Some("f"));
    });
    click(cx, "group-1-tab-0-label");
    keys(cx, "secondary-z");
    matching_text(cx, &pair(cx, &ws), Some(&text));
}

#[gpui::test]
fn forty_mixed_edits_in_both_groups_stay_equal_after_every_key(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "0123456789\nαβγδεζη\nend")]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    command(cx, "Split right");
    let views = pair(cx, &ws);
    for round in 0..12 {
        let tab = round % 2;
        click(cx, &format!("group-{tab}-tab-0-label"));
        views[tab].update(cx, |editor, cx| editor.move_to(round % 9, cx));
        input(cx, if round % 3 == 0 { "é" } else { "x" });
        matching_text(cx, &views, None);
        for key in ["backspace", "secondary-z", "secondary-shift-z"] {
            keys(cx, key);
            matching_text(cx, &views, None);
        }
    }
}

#[gpui::test]
fn both_tabs_show_dirty_but_autosave_writes_the_note_once(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "first")]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    command(cx, "Split right");
    input(cx, "x");
    assert_eq!(tabs(cx, &ws), [("a".into(), true), ("a".into(), true)]);
    assert_eq!(disk(&fixture, "a.md"), "first");
    advance(cx, 1000);
    assert_eq!(tabs(cx, &ws), [("a".into(), false), ("a".into(), false)]);
    assert_eq!(disk(&fixture, "a.md"), "xfirst");
    assert_eq!(writes(cx, &ws), 1);
}

#[gpui::test]
fn closing_one_dirty_tab_keeps_the_edit_and_only_closing_the_last_saves(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "first")]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    command(cx, "Split right");
    input(cx, "x");
    // Close the nonfocused copy using its own context menu.
    right_click(cx, "group-0-tab-0-label");
    click(cx, "tab-menu-item-6");
    repaint(cx);
    assert_eq!(tabs(cx, &ws), [("a".into(), true)]);
    assert_eq!(active(cx, &ws).read_with(cx, |editor, _| editor.text().to_owned()), "xfirst");
    assert_eq!(writes(cx, &ws), 0);
    keys(cx, "secondary-w");
    assert!(tabs(cx, &ws).is_empty());
    assert_eq!(disk(&fixture, "a.md"), "xfirst");
    assert_eq!(writes(cx, &ws), 1);
}

#[gpui::test]
fn rename_external_reload_and_delete_reach_both_tabs(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "old")]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    command(cx, "Split right");
    let views = pair(cx, &ws);
    right_click(cx, &row_of(cx, &ws, "a.md"));
    click(cx, "menu-item-9");
    input(cx, "renamed");
    keys(cx, "enter");
    groups(cx, &ws, (1, &[&["renamed"], &["renamed"]]));
    assert_eq!(pair(cx, &ws), views);
    click(cx, "group-1-tab-0-label");
    input(cx, "x");
    matching_text(cx, &views, Some("xold"));
    keys(cx, "secondary-s");
    fs::write(fixture.root.join("renamed.md"), "external").unwrap();
    apply(cx, &ws, vec![VaultEvent::Changed(path("renamed.md"))]);
    matching_text(cx, &views, Some("external"));
    right_click(cx, &row_of(cx, &ws, "renamed.md"));
    click(cx, "menu-item-10");
    repaint(cx);
    assert!(tabs(cx, &ws).is_empty());
    assert_eq!(disk(&fixture, ".trash/renamed.md"), "external");
}

#[gpui::test]
fn an_embed_edit_reaches_both_source_tabs_and_writes_once(cx: &mut TestAppContext) {
    let original = "- item ^id\n  - one\n  - two\n\nOutside\n";
    let fixture = Fixture::new(&[("Host.md", "![[Note#^id]]\n"), ("Note.md", original)]);
    let (ws, cx) = open(cx, &fixture, &["Host.md", "Note.md"]);
    command(cx, "Split right");
    let [_, left, right]: [Entity<Editor>; 3] = ws.read_with(cx, |ws, _| ws.note_views_for_test()).try_into().unwrap();
    click(cx, "group-0-tab-0-label");
    let document = bounds(cx, "group-0-document");
    cx.simulate_click(point(document.center().x, document.top() + px(101.)), Modifiers::default());
    input(cx, "x");
    let edited = original.replace("item", "itemx");
    matching_text(cx, &[left, right], Some(&edited));
    advance(cx, 1000);
    assert_eq!(disk(&fixture, "Note.md"), edited);
    assert_eq!(writes(cx, &ws), 1);
}

#[gpui::test]
fn property_rename_applies_once_to_a_note_in_two_groups(cx: &mut TestAppContext) {
    let original = "---\nstatus: done\n---\n\nText\n";
    let fixture = Fixture::new(&[("a.md", original)]);
    let mut config = VaultConfig::default();
    config.recovery.on = false;
    config.save(&Vault::open(&fixture.root).unwrap()).unwrap();
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    command(cx, "Split right");
    click(cx, "right-tab-properties");
    click(cx, "properties-all");
    right_click(cx, "properties-all-row-status");
    click(cx, "properties-all-rename");
    input(cx, "state");
    keys(cx, "enter");
    for _ in 0..2500 {
        if status(cx, &ws).is_some_and(|status| status.starts_with("Renamed \"")) {
            break;
        }
        advance(cx, 16);
    }
    assert_eq!(status(cx, &ws).as_deref(), Some("Renamed \"status\" to \"state\" in 1 notes"));
    let edited = original.replace("status", "state");
    matching_text(cx, &pair(cx, &ws), Some(&edited));
    advance(cx, 1100);
    assert_eq!(disk(&fixture, "a.md"), edited);
    assert_eq!(writes(cx, &ws), 1);
}

#[gpui::test]
fn open_right_copies_plain_open_prefers_focused_and_move_collapses(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("alpha.md", "alpha")]);
    let (ws, cx) = open(cx, &fixture, &["alpha.md"]);
    let left = active(cx, &ws);
    right_click(cx, &row_of(cx, &ws, "alpha.md"));
    click(cx, "menu-item-1");
    repaint(cx);
    groups(cx, &ws, (1, &[&["alpha"], &["alpha"]]));
    let right = active(cx, &ws);
    assert_ne!(left, right);
    keys(cx, "secondary-o");
    input(cx, "alpha");
    keys(cx, "enter");
    assert_eq!(active(cx, &ws), right);
    groups(cx, &ws, (1, &[&["alpha"], &["alpha"]]));
    click(cx, "group-0-tab-0-label");
    input(cx, "x");
    command(cx, "Move tab to the group on the right");
    groups(cx, &ws, (0, &[&["alpha"]]));
    assert_eq!(active(cx, &ws), right);
    assert_eq!(tabs(cx, &ws), [("alpha".into(), true)]);
    assert_eq!(writes(cx, &ws), 0);
}

#[gpui::test]
fn the_layout_deduplicates_within_groups_and_keeps_each_groups_keys(cx: &mut TestAppContext) {
    const LAST: &str = ".olivin/workspace.json";
    let layout = json!({
        "groups": [
            {"share": 0.5, "tabs": ["a.md", "a.md"], "active": 1, "extra": "left"},
            {"share": 0.5, "tabs": ["a.md"], "active": 0, "extra": "right"}
        ],
        "focused": 1, "sidebar_width": 260., "links_width": 240., "links_shown": true, "right_tab": "outline"
    });
    let fixture = Fixture::new(&[("a.md", "text"), (LAST, &layout.to_string())]);
    let (ws, cx) = open(cx, &fixture, &[]);
    groups(cx, &ws, (1, &[&["a"], &["a"]]));
    click(cx, "links-toggle");
    command(cx, "Close vault");
    let written: Value = serde_json::from_str(&disk(&fixture, LAST)).unwrap();
    for (index, extra) in ["left", "right"].into_iter().enumerate() {
        assert_eq!(written["groups"][index]["tabs"], json!(["a.md"]));
        assert_eq!(written["groups"][index]["extra"], extra);
    }
    let (ws, cx) = open(cx, &fixture, &[]);
    groups(cx, &ws, (1, &[&["a"], &["a"]]));
    click(cx, "group-0-tab-0-label");
    command(cx, "Move tab to the group on the right");
    groups(cx, &ws, (0, &[&["a"]]));
    command(cx, "Close vault");
    let written: Value = serde_json::from_str(&disk(&fixture, LAST)).unwrap();
    assert_eq!(written["groups"][0]["extra"], "right");
}

#[gpui::test]
#[ignore = "interactive edit benchmark"]
fn key_in_a_300000_byte_note_with_one_and_two_tabs(cx: &mut TestAppContext) {
    let text = "A quiet line of text in a long ordinary note.\n".repeat(7000);
    let fixture = Fixture::new(&[("long.md", text.get(..300_000).unwrap())]);
    for count in [1, 2] {
        let (ws, cx) = open(cx, &fixture, &["long.md"]);
        if count == 2 {
            command(cx, "Split right");
        }
        let view = active(cx, &ws);
        view.update(cx, |editor, cx| editor.move_to(150_000, cx));
        repaint(cx);
        let start = Instant::now();
        input(cx, "x");
        println!("300,000-byte note, {count} tab(s): key to repaint {:?}", start.elapsed());
        if count == 2 {
            matching_text(cx, &pair(cx, &ws), None);
        }
    }
}

#[gpui::test]
fn duplicate_tab_keeps_two_views_one_save_and_the_active_copy_after_restart(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    let first = active(cx, &ws);
    right_click(cx, "tab-0-label");
    let row = ws
        .read_with(cx, |ws, _| ws.tab_menu_labels_for_test())
        .iter()
        .position(|label| *label == "Duplicate tab")
        .unwrap();
    click(cx, &format!("tab-menu-item-{row}"));
    repaint(cx);
    groups(cx, &ws, (0, &[&["a", "a"]]));
    let second = active(cx, &ws);
    assert_ne!(first, second);
    let views = pair(cx, &ws);
    keys(cx, "secondary-a");
    input(cx, "shared");
    matching_text(cx, &views, Some("shared"));
    click(cx, &row_of(cx, &ws, "a.md"));
    repaint(cx);
    assert_eq!(active(cx, &ws), second);
    advance(cx, 2000);
    assert_eq!(disk(&fixture, "a.md"), "shared");
    assert_eq!(writes(cx, &ws), 1);
    command(cx, "Close vault");
    let saved: Value = serde_json::from_str(&disk(&fixture, ".olivin/workspace.json")).unwrap();
    assert_eq!(saved["groups"][0]["tabs"], json!(["a.md", "a.md"]));
    assert_eq!(saved["groups"][0]["active"], 1);
    let (ws, cx) = open(cx, &fixture, &[]);
    groups(cx, &ws, (0, &[&["a", "a"]]));
    let restored = active(cx, &ws);
    click(cx, "tab-0-label");
    repaint(cx);
    assert_ne!(active(cx, &ws), restored);
    matching_text(cx, &pair(cx, &ws), Some("shared"));
    keys(cx, "secondary-w");
    groups(cx, &ws, (0, &[&["a"]]));
    assert_eq!(active(cx, &ws), restored);
}

#[gpui::test]
fn linked_scroll_survives_switching_tabs_and_editing_a_long_note(cx: &mut TestAppContext) {
    let text = "One paragraph.\n\n".repeat(300);
    let other = "Another paragraph.\n\n".repeat(300);
    let fixture = Fixture::new(&[("a.md", &text), ("b.md", &other)]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    command(cx, "Split right");
    let [left, right] = pair(cx, &ws);
    right_click(cx, "group-0-tab-0-label");
    let labels = ws.read_with(cx, |ws, _| ws.tab_menu_labels_for_test());
    let index = labels.iter().position(|label| *label == "Link scrolling").unwrap();
    click(cx, &format!("tab-menu-item-{index}"));
    repaint(cx);

    click(cx, "group-1-tab-0-label");
    click(cx, &row_of(cx, &ws, "b.md"));
    input(cx, "edited ");
    assert!(active(cx, &ws).read_with(cx, |editor, _| editor.text().contains("edited ")));
    click(cx, "group-1-tab-0-label");
    assert_eq!(active(cx, &ws), right);

    for (group, expected) in [(0, 60.), (1, 120.)] {
        let position = bounds(cx, &format!("group-{group}-document")).center();
        cx.simulate_event(gpui::ScrollWheelEvent {
            position,
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-60.))),
            modifiers: Modifiers::none(),
            touch_phase: gpui::TouchPhase::Moved,
        });
        repaint(cx);
        assert_eq!(cx.read(|app| (left.read(app).scroll_top(), right.read(app).scroll_top())), (expected, expected));
        assert_eq!(active(cx, &ws), right, "scrolling must not steal focus");
    }
}

#[gpui::test]
fn linked_scrolling_follows_both_views_until_unlinked(cx: &mut TestAppContext) {
    let text = "One paragraph.\n\n".repeat(300);
    let fixture = Fixture::new(&[("a.md", &text)]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    command(cx, "Split right");
    let [left, right] = pair(cx, &ws);
    let offset = |cx: &TestAppContext| cx.read(|app| (left.read(app).scroll_top(), right.read(app).scroll_top()));
    let scroll = |cx: &mut VisualTestContext, group| {
        let position = bounds(cx, &format!("group-{group}-document")).center();
        cx.simulate_event(gpui::ScrollWheelEvent {
            position,
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-60.))),
            modifiers: Modifiers::none(),
            touch_phase: gpui::TouchPhase::Moved,
        });
        repaint(cx);
    };
    let choose = |cx: &mut VisualTestContext, name: &str| {
        right_click(cx, "group-0-tab-0-label");
        let labels = ws.read_with(cx, |ws, _| ws.tab_menu_labels_for_test());
        let index = labels.iter().position(|label| *label == name).unwrap();
        click(cx, &format!("tab-menu-item-{index}"));
        repaint(cx);
    };
    scroll(cx, 0);
    assert_eq!(offset(cx), (60., 0.));
    choose(cx, "Link scrolling");
    assert_eq!(offset(cx), (60., 60.));
    scroll(cx, 1);
    assert_eq!(offset(cx), (120., 120.));
    scroll(cx, 0);
    assert_eq!(offset(cx), (180., 180.));
    choose(cx, "Unlink scrolling");
    scroll(cx, 1);
    assert_eq!(offset(cx), (180., 240.));
}
