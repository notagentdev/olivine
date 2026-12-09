use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px, size};

use crate::root::Launch;
use crate::ui_tests::{
    Fixture, active_path, advance, backlinks, bounds, click, disk, double_click, drag, opening, repaint, right_click,
    row_of, start, text, workspace,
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

fn groups(cx: &TestAppContext, ws: &Entity<Workspace>, focused: usize, expected: &[&[&str]]) {
    let (at, tabs) = ws.read_with(cx, |ws, _| ws.groups_for_test());
    assert_eq!(tabs, expected);
    assert_eq!(at, focused);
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

fn open_row(cx: &mut VisualTestContext, ws: &Entity<Workspace>, file: &str) {
    click(cx, &row_of(cx, ws, file));
    repaint(cx);
}

fn open_row_right(cx: &mut VisualTestContext, ws: &Entity<Workspace>, file: &str) {
    right_click(cx, &row_of(cx, ws, file));
    // After "Rename", "Delete", "Bookmark" and "Merge entire file with…".
    click(cx, "menu-item-4");
    repaint(cx);
}

#[gpui::test]
fn split_moves_the_active_tab_and_its_panels(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "three small words"), ("b.md", "one"), ("c.md", "[[b]]")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    command(cx, "Split right");
    groups(cx, &ws, 1, &[&["a"], &["b"]]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));
    assert_eq!(backlinks(cx, &ws), ["c"]);
    assert_eq!(ws.read_with(cx, |ws, cx| ws.status_entries_for_test(cx)), ["1 backlinks", "1 words", "3 characters"]);
}

#[gpui::test]
fn an_empty_split_takes_the_next_file_or_closes_on_blur(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, cx) = open(cx, &fixture, &["a"]);
    command(cx, "Split right");
    groups(cx, &ws, 1, &[&["a"], &[]]);
    bounds(cx, "group-empty");
    click(cx, "group-0-tab-0-label");
    repaint(cx);
    groups(cx, &ws, 0, &[&["a"]]);

    command(cx, "Split right");
    open_row(cx, &ws, "b.md");
    groups(cx, &ws, 1, &[&["a"], &["b"]]);
}

#[gpui::test]
fn the_tree_and_switcher_use_the_right_neighbour_and_reuse_open_files(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("bravo.md", "two"), ("charlie.md", "three")]);
    let (ws, cx) = open(cx, &fixture, &["a"]);
    open_row_right(cx, &ws, "bravo.md");
    groups(cx, &ws, 1, &[&["a"], &["bravo"]]);

    open_row(cx, &ws, "a.md");
    groups(cx, &ws, 0, &[&["a"], &["bravo"]]);
    keys(cx, "secondary-o");
    cx.simulate_input("charlie");
    repaint(cx);
    keys(cx, "secondary-alt-enter");
    groups(cx, &ws, 1, &[&["a"], &["bravo", "charlie"]]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("charlie.md"));
}

#[gpui::test]
fn a_modified_link_click_opens_to_the_right(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "[[bravo]]"), ("bravo.md", "two")]);
    let (ws, cx) = open(cx, &fixture, &["a"]);
    let document = bounds(cx, "document");
    // The first glyph starts in the editor's centred column (32px padding, 700px maximum).
    let left = document.left() + ((document.size.width - px(700.)) / 2.).max(px(32.));
    let position = point(left + px(18.), document.top() + px(39.));
    cx.simulate_click(position, Modifiers { alt: true, ..Modifiers::secondary_key() });
    repaint(cx);
    groups(cx, &ws, 1, &[&["a"], &["bravo"]]);
}

#[gpui::test]
fn moving_to_either_edge_creates_a_group_and_closing_tabs_removes_empty_groups(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    command(cx, "Move tab to the group on the right");
    groups(cx, &ws, 1, &[&["a"], &["b"]]);
    command(cx, "Focus the group on the left");
    groups(cx, &ws, 0, &[&["a"], &["b"]]);
    command(cx, "Move tab to the group on the left");
    groups(cx, &ws, 0, &[&["a"], &["b"]]);
    command(cx, "Focus the group on the right");
    groups(cx, &ws, 1, &[&["a"], &["b"]]);
    keys(cx, "secondary-w");
    groups(cx, &ws, 0, &[&["a"]]);
    keys(cx, "secondary-w");
    groups(cx, &ws, 0, &[&[]]);
}

#[gpui::test]
fn tab_navigation_stays_in_the_focused_group(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b", "c"]);
    command(cx, "Split right");
    click(cx, "group-0-tab-0-label");
    repaint(cx);
    keys(cx, "secondary-2");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));
    keys(cx, "secondary-alt-right");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
    keys(cx, "secondary-alt-left");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));
    groups(cx, &ws, 0, &[&["a", "b"], &["c"]]);
}

#[gpui::test]
fn tab_menu_splits_and_closes(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    right_click(cx, "tab-1-label");
    assert_eq!(
        ws.read_with(cx, |ws, _| ws.tab_menu_labels_for_test()),
        [
            "Split right",
            "Move to the group on the right",
            "Move to the group on the left",
            "Start presentation",
            "Close"
        ]
    );
    click(cx, "tab-menu-item-0");
    repaint(cx);
    groups(cx, &ws, 1, &[&["a"], &["b"]]);
    right_click(cx, "group-1-tab-0-label");
    click(cx, "tab-menu-item-4");
    repaint(cx);
    groups(cx, &ws, 0, &[&["a"]]);
}

#[gpui::test]
fn the_splitter_clamps_both_groups_and_double_click_equalises_them(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (_, cx) = open(cx, &fixture, &["a", "b"]);
    command(cx, "Split right");
    let first = bounds(cx, "group-0-document").size.width;
    assert!(first > px(240.));
    let splitter = bounds(cx, "group-splitter-0").center();
    drag(cx, splitter, point(splitter.x - px(320.), splitter.y));
    assert_eq!(bounds(cx, "group-0-document").size.width, px(240.));
    assert!(bounds(cx, "group-1-document").size.width > first);
    let splitter = bounds(cx, "group-splitter-0").center();
    drag(cx, splitter, point(splitter.x + px(520.), splitter.y));
    assert_eq!(bounds(cx, "group-1-document").size.width, px(240.));
    double_click(cx, "group-splitter-0");
    assert_eq!(bounds(cx, "group-0-document").size.width, first);
    assert_eq!(bounds(cx, "group-1-document").size.width, first);
}

#[gpui::test]
fn focusing_a_group_in_a_narrow_window_scrolls_its_strip_and_document_together(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (_, cx) = open(cx, &fixture, &["a", "b"]);
    cx.simulate_resize(size(px(760.), px(800.)));
    repaint(cx);
    command(cx, "Split right");
    let right = bounds(cx, "group-1-document");
    let tab = bounds(cx, "group-1-tab-0-label");
    assert_eq!(right.size.width, px(240.));
    assert!(right.right() <= px(760.));
    assert!(right.left() <= tab.left() && tab.right() <= right.right());

    command(cx, "Focus the group on the left");
    let left = bounds(cx, "group-0-document");
    assert_eq!(left.size.width, px(240.));
    assert_eq!(left.left(), bounds(cx, "splitter-left").right());
}

#[gpui::test]
fn clicking_a_document_focuses_its_editor_and_both_notes_save(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    command(cx, "Split right");
    keys(cx, "secondary-a");
    cx.simulate_input("right edit");
    repaint(cx);
    click(cx, "group-0-document");
    keys(cx, "secondary-a");
    cx.simulate_input("left edit");
    repaint(cx);
    assert_eq!(text(cx, &ws).as_deref(), Some("left edit"));
    groups(cx, &ws, 0, &[&["a"], &["b"]]);
    advance(cx, 1600);
    assert_eq!(disk(&fixture, "a.md"), "left edit");
    assert_eq!(disk(&fixture, "b.md"), "right edit");

    right_click(cx, &row_of(cx, &ws, "b.md"));
    click(cx, "menu-item-0");
    cx.simulate_input("renamed");
    keys(cx, "enter");
    groups(cx, &ws, 0, &[&["a"], &["renamed"]]);
    assert_eq!(disk(&fixture, "renamed.md"), "right edit");
}

#[gpui::test]
fn history_follows_the_note_back_and_forward_between_groups(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    command(cx, "Split right");
    keys(cx, "secondary-[");
    groups(cx, &ws, 0, &[&["a"], &["b"]]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
    keys(cx, "secondary-]");
    groups(cx, &ws, 1, &[&["a"], &["b"]]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));
}
