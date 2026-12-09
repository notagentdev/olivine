//! Headless tests of the empty tab: a real window on a vault in a temporary folder.

use gpui::{Entity, TestAppContext, VisualTestContext, px, size};
use serde_json::Value;

use crate::palette::key_chips;
use crate::root::Launch;
use crate::ui_tests::{
    Fixture, active_path, advance, bounds, click, disk, opening, repaint, right_click, row_of, start, switcher_shown,
    titles, workspace,
};
use crate::workspace::Workspace;

fn open<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    files: &[&str],
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let launch = Launch { open: files.iter().map(|name| format!("{name}.md")).collect(), ..opening(fixture) };
    let (root, cx) = start(cx, fixture, launch);
    cx.simulate_resize(size(px(1260.), px(800.)));
    repaint(cx);
    (workspace(cx, &root), cx)
}

fn keys(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

fn command(cx: &mut VisualTestContext, title: &str) {
    keys(cx, "secondary-p");
    cx.simulate_input(title);
    repaint(cx);
    keys(cx, "enter");
}

fn groups(cx: &TestAppContext, ws: &Entity<Workspace>) -> Vec<Vec<String>> {
    ws.read_with(cx, |ws, _| ws.groups_for_test()).1
}

fn fixture() -> Fixture {
    Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")])
}

#[gpui::test]
fn a_new_tab_by_the_command_the_key_and_the_button_of_the_second_group(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    command(cx, "New tab");
    assert_eq!(titles(cx, &ws), ["a", "b", "New tab"]);
    assert_eq!(ws.read_with(cx, |ws, _| ws.active_for_test()), Some(2));
    assert_eq!(active_path(cx, &ws), None);
    bounds(cx, "empty-tab");

    keys(cx, "secondary-w");
    assert_eq!(titles(cx, &ws), ["a", "b"]);
    keys(cx, "secondary-t");
    assert_eq!(titles(cx, &ws), ["a", "b", "New tab"]);
    keys(cx, "secondary-t");
    assert_eq!(titles(cx, &ws), ["a", "b", "New tab"], "a group has one empty tab");
    keys(cx, "secondary-w");

    command(cx, "Split right");
    assert_eq!(groups(cx, &ws), [vec!["a", "b"], vec!["b"]]);
    click(cx, "group-0-tab-0-label");
    click(cx, "group-1-new-tab");
    assert_eq!(groups(cx, &ws), [vec!["a", "b"], vec!["b", "New tab"]]);
    assert_eq!(ws.read_with(cx, |ws, _| ws.groups_for_test().0), 1, "the group of the button is focused");
    assert_eq!(ws.read_with(cx, |ws, _| ws.active_for_test()), Some(3));
}

#[gpui::test]
fn the_rows_have_the_keys_of_their_commands_and_start_them(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (ws, cx) = open(cx, &fixture, &["a"]);
    keys(cx, "secondary-t");
    let rows = cx.read(Workspace::empty_tab_rows);
    let shown: Vec<_> = rows.iter().map(|(_, title, key)| (*title, key.as_deref().map(key_chips))).collect();
    assert_eq!(
        shown,
        [
            ("New note", Some(key_chips("secondary-n"))),
            ("Open quick switcher", Some(key_chips("secondary-o"))),
            ("Close tab", Some(key_chips("secondary-w"))),
        ]
    );

    // "New note" makes a note in place of the empty tab.
    click(cx, "empty-tab-row-0");
    assert_eq!(titles(cx, &ws), ["a", "Untitled"]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Untitled.md"));

    // "Open quick switcher": the file chosen there takes the place of the empty tab.
    keys(cx, "secondary-t");
    click(cx, "empty-tab-row-1");
    assert!(switcher_shown(cx, &ws));
    cx.simulate_input("b");
    repaint(cx);
    keys(cx, "enter");
    assert!(!switcher_shown(cx, &ws));
    assert_eq!(titles(cx, &ws), ["a", "Untitled", "b"]);

    // "Close tab" closes it.
    keys(cx, "secondary-t");
    click(cx, "empty-tab-row-2");
    assert_eq!(titles(cx, &ws), ["a", "Untitled", "b"]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));

    // The keys of the rows work with the empty tab shown.
    keys(cx, "secondary-t secondary-n");
    assert_eq!(titles(cx, &ws), ["a", "Untitled", "b", "Untitled 1"]);
    keys(cx, "secondary-t secondary-o");
    assert!(switcher_shown(cx, &ws));
    keys(cx, "escape");
    keys(cx, "secondary-w");
    assert_eq!(titles(cx, &ws), ["a", "Untitled", "b", "Untitled 1"]);
}

#[gpui::test]
fn a_file_from_the_tree_takes_the_place_of_the_empty_tab_only_while_it_is_active(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (ws, cx) = open(cx, &fixture, &["a"]);
    keys(cx, "secondary-t");
    click(cx, &row_of(cx, &ws, "b.md"));
    assert_eq!(titles(cx, &ws), ["a", "b"], "the count of tabs stays");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));

    keys(cx, "secondary-t");
    click(cx, "tab-0-label");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
    click(cx, &row_of(cx, &ws, "c.md"));
    assert_eq!(titles(cx, &ws), ["a", "b", "New tab", "c"]);
}

#[gpui::test]
fn the_menu_of_an_empty_tab_has_no_pin_no_split_and_no_presentation(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (ws, cx) = open(cx, &fixture, &["a"]);
    keys(cx, "secondary-t");
    right_click(cx, "tab-1-label");
    assert_eq!(
        ws.read_with(cx, |ws, _| ws.tab_menu_labels_for_test()),
        [
            "Move to the group on the right",
            "Move to the group on the left",
            "Close",
            "Close others",
            "Close tabs to the right",
            "Close all"
        ]
    );
    keys(cx, "escape");
    command(cx, "Toggle pin of the tab");
    assert_eq!(ws.read_with(cx, |ws, _| ws.pinned_for_test()), [Vec::<String>::new()]);
}

#[gpui::test]
fn back_and_forward_skip_the_empty_tab_and_it_is_not_remembered(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (ws, cx) = open(cx, &fixture, &["a"]);
    click(cx, &row_of(cx, &ws, "b.md"));
    keys(cx, "secondary-t");
    click(cx, "nav-back");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
    click(cx, "nav-forward");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));

    keys(cx, "secondary-t secondary-w");
    assert_eq!(ws.read_with(cx, |ws, _| ws.closed_for_test()), 0);
    command(cx, "Reopen closed tab");
    assert_eq!(titles(cx, &ws), ["a", "b"]);
}

#[gpui::test]
fn the_empty_tab_is_not_in_the_layout_file(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    keys(cx, "secondary-t");
    click(cx, "tab-0-label");
    keys(cx, "secondary-t");
    assert_eq!(titles(cx, &ws), ["a", "b", "New tab"]);
    advance(cx, 1200);
    let last: Value = serde_json::from_str(&disk(&fixture, ".olivin/workspace.json")).unwrap();
    assert_eq!(last["groups"][0]["tabs"], serde_json::json!(["a.md", "b.md"]));
    assert_eq!(last["groups"][0]["active"], 1, "the empty tab is active: the nearest note stands for it");

    let (ws, _) = open(cx, &fixture, &[]);
    assert_eq!(titles(cx, &ws), ["a", "b"]);
}
