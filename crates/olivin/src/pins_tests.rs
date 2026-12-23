//! Headless tests of pinned tabs, closing many tabs and a closed tab again: a real window with a simulated
//! pointer on a vault in a temporary folder.

use std::fs;

use gpui::{Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px, size};
use serde_json::{Value, json};

use crate::root::Launch;
use crate::sidebar::SidebarEvent;
use crate::ui_tests::{
    Fixture, active_path, advance, bounds, click, disk, opening, path, repaint, right_click, row_of, start, titles,
    workspace,
};
use crate::workspace::Workspace;

const LAST: &str = ".olivin/workspace.json";
const NAMED: &str = ".olivin/workspaces.json";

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

fn names(cx: &TestAppContext, ws: &Entity<Workspace>) -> Vec<Vec<String>> {
    ws.read_with(cx, |ws, _| ws.groups_for_test()).1
}

fn groups(cx: &TestAppContext, ws: &Entity<Workspace>, expected: &[&[&str]]) {
    assert_eq!(names(cx, ws), expected);
}

fn pinned(cx: &TestAppContext, ws: &Entity<Workspace>) -> Vec<Vec<String>> {
    ws.read_with(cx, |ws, _| ws.pinned_for_test())
}

fn labels(cx: &TestAppContext, ws: &Entity<Workspace>) -> Vec<&'static str> {
    ws.read_with(cx, |ws, _| ws.tab_menu_labels_for_test())
}

/// Opens the menu of the tab at `selector` and runs its row `label`.
fn menu(cx: &mut VisualTestContext, ws: &Entity<Workspace>, selector: &str, label: &str) {
    right_click(cx, selector);
    let item = labels(cx, ws).iter().position(|row| *row == label).unwrap_or_else(|| panic!("no row {label:?}"));
    click(cx, &format!("tab-menu-item-{item}"));
    repaint(cx);
}

fn middle_click(cx: &mut VisualTestContext, selector: &str) {
    let position = bounds(cx, selector).center();
    cx.simulate_mouse_down(position, MouseButton::Middle, Modifiers::none());
    cx.simulate_mouse_up(position, MouseButton::Middle, Modifiers::none());
    repaint(cx);
}

fn drag_tab(cx: &mut VisualTestContext, from: &str, to: Point<Pixels>) {
    let start = bounds(cx, from).center();
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    repaint(cx);
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::default());
    repaint(cx);
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    repaint(cx);
}

fn delete(cx: &mut VisualTestContext, ws: &Entity<Workspace>, file: &str) {
    let sidebar = ws.read_with(cx, |ws, _| ws.sidebar_for_test().clone());
    sidebar.update(cx, |_, cx| cx.emit(SidebarEvent::Delete(path(file))));
    repaint(cx);
}

fn four() -> Fixture {
    Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three"), ("d.md", "four")])
}

#[gpui::test]
fn pin_by_the_menu_and_the_command_and_unpin_by_a_click_on_the_icon(cx: &mut TestAppContext) {
    let fixture = four();
    let (ws, cx) = open(cx, &fixture, &["a", "b", "c", "d"]);

    menu(cx, &ws, "tab-2-label", "Pin");
    assert_eq!(titles(cx, &ws), ["c", "a", "b", "d"]);
    assert_eq!(pinned(cx, &ws), [["c"]]);
    // The icon stands where the close button of another tab stands, at the same size.
    let (pin, close) = (bounds(cx, "tab-0-pin"), bounds(cx, "tab-1-close"));
    let (first, second) = (bounds(cx, "tab-0"), bounds(cx, "tab-1"));
    assert_eq!(pin.size, close.size);
    assert_eq!(first.right() - pin.right(), second.right() - close.right());
    assert_eq!(first.size.width, second.size.width, "a pinned tab is as wide as the others");
    right_click(cx, "tab-0-label");
    assert!(labels(cx, &ws).contains(&"Unpin") && !labels(cx, &ws).contains(&"Pin"));
    keys(cx, "escape");

    // The active tab is `d`.
    command(cx, "Toggle pin of the tab");
    assert_eq!(titles(cx, &ws), ["c", "d", "a", "b"]);
    assert_eq!(pinned(cx, &ws), [["c", "d"]]);

    click(cx, "tab-0-pin");
    assert_eq!(titles(cx, &ws), ["d", "c", "a", "b"]);
    assert_eq!(pinned(cx, &ws), [["d"]]);
    command(cx, "Toggle pin of the tab");
    assert_eq!(pinned(cx, &ws), [Vec::<String>::new()], "the command unpins the active tab `d`");
    assert_eq!(titles(cx, &ws), ["d", "c", "a", "b"]);
}

#[gpui::test]
fn pinned_tabs_stay_in_front_for_pinning_unpinning_and_drags(cx: &mut TestAppContext) {
    let fixture = four();
    let (ws, cx) = open(cx, &fixture, &["a", "b", "c", "d"]);
    menu(cx, &ws, "tab-2-label", "Pin");
    assert_eq!(titles(cx, &ws), ["c", "a", "b", "d"], "the third of four is the first");
    menu(cx, &ws, "tab-3-label", "Pin");
    assert_eq!(titles(cx, &ws), ["c", "d", "a", "b"], "another one is the second");
    menu(cx, &ws, "tab-0-label", "Unpin");
    assert_eq!(titles(cx, &ws), ["d", "c", "a", "b"], "the first tab that is not pinned");

    // A tab that is not pinned, dragged in front of the pinned tab, ends behind it.
    let front = bounds(cx, "tab-0");
    drag_tab(cx, "tab-3-label", point(front.origin.x + px(2.), front.center().y));
    assert_eq!(titles(cx, &ws), ["d", "b", "c", "a"]);
    // A pinned tab dragged behind the others ends before the first that is not pinned.
    let strip = bounds(cx, "group-0-strip");
    drag_tab(cx, "tab-0-label", point(strip.right() - px(4.), strip.center().y));
    assert_eq!(titles(cx, &ws), ["d", "b", "c", "a"]);
    assert_eq!(pinned(cx, &ws), [["d"]]);
}

#[gpui::test]
fn a_pinned_tab_that_goes_to_another_group_is_pinned_there_behind_its_pinned_tabs(cx: &mut TestAppContext) {
    let fixture = four();
    let (ws, cx) = open(cx, &fixture, &["a", "b", "c", "d"]);
    command(cx, "Move tab to the group on the right");
    groups(cx, &ws, &[&["a", "b", "c"], &["d"]]);
    command(cx, "Toggle pin of the tab");
    assert_eq!(pinned(cx, &ws), [vec![], vec!["d".to_string()]]);

    click(cx, "group-0-tab-0-label");
    command(cx, "Toggle pin of the tab");
    assert_eq!(pinned(cx, &ws), [vec!["a".to_string()], vec!["d".to_string()]]);
    command(cx, "Move tab to the group on the right");
    groups(cx, &ws, &[&["b", "c"], &["d", "a"]]);
    assert_eq!(pinned(cx, &ws), [vec![], vec!["d".to_string(), "a".to_string()]]);

    // A tab that is not pinned is put behind the pinned tabs by a drag to the front of that group.
    let front = bounds(cx, "group-1-tab-0");
    drag_tab(cx, "group-0-tab-0-label", point(front.origin.x + px(2.), front.center().y));
    groups(cx, &ws, &[&["c"], &["d", "a", "b"]]);
}

#[gpui::test]
fn a_note_in_two_groups_is_pinned_in_one_and_not_in_the_other(cx: &mut TestAppContext) {
    let fixture = four();
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    command(cx, "Split right");
    groups(cx, &ws, &[&["a", "b"], &["b"]]);
    command(cx, "Toggle pin of the tab");
    assert_eq!(pinned(cx, &ws), [vec![], vec!["b".to_string()]]);
    right_click(cx, "group-0-tab-1-label");
    assert!(labels(cx, &ws).contains(&"Pin"), "the other copy is not pinned");
    keys(cx, "escape");
    right_click(cx, "group-1-tab-0-label");
    assert!(labels(cx, &ws).contains(&"Unpin"));
}

#[gpui::test]
fn a_click_with_the_middle_button_closes_a_tab_that_is_not_pinned(cx: &mut TestAppContext) {
    let fixture = four();
    let (ws, cx) = open(cx, &fixture, &["a", "b", "c"]);
    middle_click(cx, "tab-1-label");
    assert_eq!(titles(cx, &ws), ["a", "c"]);
    middle_click(cx, "tab-1");
    assert_eq!(titles(cx, &ws), ["a"]);
}

#[gpui::test]
fn a_pinned_tab_stays_for_every_way_to_close_it_but_a_deleted_file(cx: &mut TestAppContext) {
    let fixture = four();
    let (ws, cx) = open(cx, &fixture, &["a", "b", "c"]);
    menu(cx, &ws, "tab-0-label", "Pin");
    click(cx, "tab-0-label");
    assert_eq!(titles(cx, &ws), ["a", "b", "c"]);

    menu(cx, &ws, "tab-0-label", "Close");
    keys(cx, "secondary-w");
    middle_click(cx, "tab-0-label");
    for title in ["Close other tabs", "Close tabs to the right", "Close all tabs"] {
        for file in ["b.md", "c.md"] {
            if titles(cx, &ws).len() < 3 {
                click(cx, &row_of(cx, &ws, file));
            }
        }
        click(cx, "tab-0-label");
        command(cx, title);
        assert_eq!(titles(cx, &ws), ["a"], "{title}");
    }
    assert_eq!(pinned(cx, &ws), [["a"]]);

    delete(cx, &ws, "a.md");
    assert!(titles(cx, &ws).is_empty(), "the file is deleted");
}

#[gpui::test]
fn closing_many_leaves_the_pinned_tabs_and_the_other_group(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "1"), ("b.md", "2"), ("c.md", "3"), ("d.md", "4"), ("e.md", "5")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b", "c", "d", "e"]);
    command(cx, "Split right");
    groups(cx, &ws, &[&["a", "b", "c", "d", "e"], &["e"]]);
    click(cx, "group-0-tab-0-label");
    menu(cx, &ws, "group-0-tab-1-label", "Pin");
    assert_eq!(names(cx, &ws)[0], ["b", "a", "c", "d", "e"]);

    // Close tabs to the right of `c`.
    menu(cx, &ws, "group-0-tab-2-label", "Close tabs to the right");
    groups(cx, &ws, &[&["b", "a", "c"], &["e"]]);
    // Close the others, `b` is pinned.
    menu(cx, &ws, "group-0-tab-2-label", "Close others");
    groups(cx, &ws, &[&["b", "c"], &["e"]]);
    // Close all: the pinned tab stays.
    menu(cx, &ws, "group-0-tab-1-label", "Close all");
    groups(cx, &ws, &[&["b"], &["e"]]);

    // Without a pinned tab the group closes with its last tab.
    menu(cx, &ws, "group-0-tab-0-label", "Unpin");
    command(cx, "Close all tabs");
    groups(cx, &ws, &[&["e"]]);
}

fn kept(fixture: &Fixture, file: &str) -> Value {
    serde_json::from_str(&disk(fixture, file)).unwrap()
}

#[gpui::test]
fn pins_come_back_from_the_layout_file_and_a_saved_layout(cx: &mut TestAppContext) {
    let fixture = four();
    let (ws, cx) = open(cx, &fixture, &["a", "b", "c"]);
    menu(cx, &ws, "tab-2-label", "Pin");
    menu(cx, &ws, "tab-2-label", "Pin");
    assert_eq!(titles(cx, &ws), ["c", "b", "a"]);
    command(cx, "Manage layouts");
    cx.simulate_input("Pinned");
    keys(cx, "enter escape");
    advance(cx, 1200);
    let group = &kept(&fixture, LAST)["groups"][0];
    assert_eq!((group["tabs"].clone(), group["pinned"].clone()), (json!(["c.md", "b.md", "a.md"]), json!(2)));
    assert_eq!(kept(&fixture, NAMED)["layouts"]["Pinned"]["groups"][0]["pinned"], 2);
    command(cx, "Close vault");

    let (ws, cx) = open(cx, &fixture, &[]);
    assert_eq!(titles(cx, &ws), ["c", "b", "a"]);
    assert_eq!(pinned(cx, &ws), [["c", "b"]]);
    click(cx, "tab-0-pin");
    command(cx, "Manage layouts");
    keys(cx, "enter");
    assert_eq!(pinned(cx, &ws), [["c", "b"]], "the saved layout holds the pins");
}

#[gpui::test]
fn a_layout_file_without_the_field_reads_as_not_pinned(cx: &mut TestAppContext) {
    let layout = json!({
        "groups": [{"share": 1., "column": 0, "height": 1., "tabs": ["a.md", "b.md"], "active": 0}],
        "focused": 0, "sidebar_width": 260., "links_width": 240., "links_shown": true, "right_tab": "links"
    });
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), (LAST, &layout.to_string())]);
    let (ws, cx) = open(cx, &fixture, &[]);
    assert_eq!(titles(cx, &ws), ["a", "b"]);
    assert_eq!(pinned(cx, &ws), [Vec::<String>::new()]);
    advance(cx, 1200);
    menu(cx, &ws, "tab-1-label", "Pin");
    advance(cx, 1200);
    assert_eq!(kept(&fixture, LAST)["groups"][0]["pinned"], 1);
    menu(cx, &ws, "tab-0-label", "Unpin");
    advance(cx, 1200);
    assert!(kept(&fixture, LAST)["groups"][0].get("pinned").is_none());
}

#[gpui::test]
fn a_closed_tab_comes_back_at_its_place_newest_first(cx: &mut TestAppContext) {
    let fixture = four();
    let (ws, cx) = open(cx, &fixture, &["a", "b", "c", "d"]);
    click(cx, "tab-2-close");
    click(cx, "tab-1-close");
    assert_eq!(titles(cx, &ws), ["a", "d"]);
    assert_eq!(ws.read_with(cx, |ws, _| ws.closed_for_test()), 2);
    command(cx, "Reopen closed tab");
    assert_eq!(titles(cx, &ws), ["a", "b", "d"]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));
    command(cx, "Reopen closed tab");
    assert_eq!(titles(cx, &ws), ["a", "b", "c", "d"]);
    command(cx, "Reopen closed tab");
    assert_eq!(titles(cx, &ws), ["a", "b", "c", "d"], "nothing is left to reopen");
}

#[gpui::test]
fn reopening_a_split_note_restores_its_copy_in_the_original_group(cx: &mut TestAppContext) {
    let fixture = four();
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    command(cx, "Split right");
    middle_click(cx, "group-0-tab-1-label");
    groups(cx, &ws, &[&["a"], &["b"]]);
    command(cx, "Reopen closed tab");
    groups(cx, &ws, &[&["a", "b"], &["b"]]);
}

#[gpui::test]
fn a_tab_whose_group_closed_comes_back_as_the_last_tab_of_the_active_group(cx: &mut TestAppContext) {
    let fixture = four();
    let (ws, cx) = open(cx, &fixture, &["a", "b", "c"]);
    command(cx, "Move tab to the group on the right");
    groups(cx, &ws, &[&["a", "b"], &["c"]]);
    keys(cx, "secondary-w");
    groups(cx, &ws, &[&["a", "b"]]);
    command(cx, "Reopen closed tab");
    groups(cx, &ws, &[&["a", "b", "c"]]);
}

#[gpui::test]
fn entries_that_are_gone_or_open_again_are_skipped(cx: &mut TestAppContext) {
    let fixture = four();
    let (ws, cx) = open(cx, &fixture, &["a", "b", "c", "d"]);
    click(cx, "tab-0-close");
    click(cx, "tab-1-close");
    click(cx, "tab-1-close");
    assert_eq!(titles(cx, &ws), ["b"]);
    // `c` is open again: its entry is skipped. `d` is deleted: its entry is gone.
    click(cx, &row_of(cx, &ws, "c.md"));
    delete(cx, &ws, "d.md");
    assert_eq!(ws.read_with(cx, |ws, _| ws.closed_for_test()), 2);
    command(cx, "Reopen closed tab");
    assert_eq!(titles(cx, &ws), ["a", "b", "c"]);
    command(cx, "Reopen closed tab");
    assert_eq!(titles(cx, &ws), ["a", "b", "c"]);
}

#[gpui::test]
fn a_tab_that_closed_with_its_file_is_not_remembered(cx: &mut TestAppContext) {
    let fixture = four();
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    delete(cx, &ws, "b.md");
    assert_eq!(titles(cx, &ws), ["a"]);
    assert_eq!(ws.read_with(cx, |ws, _| ws.closed_for_test()), 0);
}

#[gpui::test]
fn only_the_last_twenty_closed_tabs_are_remembered(cx: &mut TestAppContext) {
    let files: Vec<(String, &str)> = (0..22).map(|n| (format!("n{n:02}.md"), "x")).collect();
    let fixture = Fixture::new(&files.iter().map(|(name, text)| (name.as_str(), *text)).collect::<Vec<_>>());
    let names_open: Vec<String> = (0..22).map(|n| format!("n{n:02}")).collect();
    let (ws, cx) = open(cx, &fixture, &names_open.iter().map(String::as_str).collect::<Vec<_>>());
    for _ in 0..21 {
        keys(cx, "secondary-w");
    }
    assert_eq!(titles(cx, &ws), ["n00"]);
    assert_eq!(ws.read_with(cx, |ws, _| ws.closed_for_test()), 20);
    for _ in 0..21 {
        command(cx, "Reopen closed tab");
    }
    // `n21` was closed first and is forgotten.
    assert_eq!(titles(cx, &ws), names_open.iter().take(21).cloned().collect::<Vec<_>>());
}

#[gpui::test]
fn what_the_vault_keeps_of_a_closed_tab_is_nothing(cx: &mut TestAppContext) {
    let fixture = four();
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    keys(cx, "secondary-w");
    advance(cx, 1200);
    assert!(!fs::read_to_string(fixture.root.join(LAST)).unwrap_or_default().contains("closed"));
    command(cx, "Reopen closed tab");
    assert_eq!(titles(cx, &ws), ["a", "b"]);
}
