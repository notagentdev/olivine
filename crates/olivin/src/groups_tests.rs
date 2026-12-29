use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px, size};

use crate::root::Launch;
use crate::ui_tests::{
    Fixture, active_path, advance, backlinks, bounds, click, disk, double_click, drag, opening, repaint, right_click,
    row_of, selector, start, status, text, workspace,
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
    // The second row: "Open to the right".
    click(cx, "menu-item-1");
    repaint(cx);
}

#[gpui::test]
fn split_moves_the_active_tab_and_its_panels(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "three small words"), ("b.md", "one"), ("c.md", "[[b]]")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    command(cx, "Split right");
    groups(cx, &ws, 1, &[&["a", "b"], &["b"]]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));
    assert_eq!(backlinks(cx, &ws), ["c"]);
    assert_eq!(ws.read_with(cx, |ws, cx| ws.status_entries_for_test(cx)), ["1 backlinks", "1 words", "3 characters"]);
}

#[gpui::test]
fn an_empty_split_takes_the_next_file_or_closes_on_blur(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, cx) = open(cx, &fixture, &[]);
    keys(cx, "secondary-g");
    command(cx, "Split right");
    groups(cx, &ws, 1, &[&["Graph"], &[]]);
    bounds(cx, "group-empty");
    click(cx, "group-0-tab-0-label");
    repaint(cx);
    groups(cx, &ws, 0, &[&["Graph"]]);

    command(cx, "Split right");
    open_row(cx, &ws, "b.md");
    groups(cx, &ws, 1, &[&["Graph"], &["b"]]);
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
    assert_eq!(active_path(cx, &ws).as_deref(), Some("c.md"));
    keys(cx, "secondary-alt-left");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));
    groups(cx, &ws, 0, &[&["a", "b", "c"], &["c"]]);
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
            "Split down",
            "Move to the group on the right",
            "Move to the group on the left",
            "Pin",
            "Start presentation",
            "Close",
            "Close others",
            "Close tabs to the right",
            "Close all",
            "Duplicate tab"
        ]
    );
    click(cx, "tab-menu-item-0");
    repaint(cx);
    groups(cx, &ws, 1, &[&["a", "b"], &["b"]]);
    right_click(cx, "group-1-tab-0-label");
    click(cx, "tab-menu-item-6");
    repaint(cx);
    groups(cx, &ws, 0, &[&["a", "b"]]);
}

#[gpui::test]
fn the_splitter_makes_a_group_as_narrow_as_wanted_and_double_click_equalises_them(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (_, cx) = open(cx, &fixture, &["a", "b"]);
    command(cx, "Split right");
    let first = bounds(cx, "group-0-document").size.width;
    assert!(first > px(240.));
    let splitter = bounds(cx, "group-splitter-0").center();
    drag(cx, splitter, point(splitter.x - (first - px(100.)), splitter.y));
    assert_eq!(bounds(cx, "group-0-document").size.width, px(100.));
    assert!(bounds(cx, "group-1-document").size.width > first);
    let splitter = bounds(cx, "group-splitter-0").center();
    drag(cx, splitter, point(px(1250.), splitter.y));
    assert_eq!(bounds(cx, "group-1-document").size.width, px(40.));
    double_click(cx, "group-splitter-0");
    assert_eq!(bounds(cx, "group-0-document").size.width, first);
    assert_eq!(bounds(cx, "group-1-document").size.width, first);
}

#[gpui::test]
fn focusing_a_group_in_a_narrow_window_scrolls_its_strip_and_document_together(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (_, cx) = open(cx, &fixture, &["a", "b"]);
    cx.simulate_resize(size(px(500.), px(800.)));
    repaint(cx);
    command(cx, "Split right");
    let right = bounds(cx, "group-1-document");
    let strip = bounds(cx, "group-1-strip");
    assert_eq!(right.size.width, px(40.));
    assert!(right.right() <= px(500.));
    assert_eq!(strip.left(), right.left());

    command(cx, "Focus the group on the left");
    let left = bounds(cx, "group-0-document");
    assert_eq!(left.size.width, px(40.));
    assert_eq!(left.left(), bounds(cx, "splitter-left").right());
}

#[gpui::test]
fn clicking_a_document_focuses_its_editor_and_both_notes_save(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    command(cx, "Split right");
    click(cx, "group-0-tab-0-label");
    command(cx, "Focus the group on the right");
    keys(cx, "secondary-a");
    cx.simulate_input("right edit");
    repaint(cx);
    click(cx, "group-0-document");
    keys(cx, "secondary-a");
    cx.simulate_input("left edit");
    repaint(cx);
    assert_eq!(text(cx, &ws).as_deref(), Some("left edit"));
    groups(cx, &ws, 0, &[&["a", "b"], &["b"]]);
    advance(cx, 1600);
    assert_eq!(disk(&fixture, "a.md"), "left edit");
    assert_eq!(disk(&fixture, "b.md"), "right edit");

    right_click(cx, &row_of(cx, &ws, "b.md"));
    click(cx, "menu-item-9");
    cx.simulate_input("renamed");
    keys(cx, "enter");
    groups(cx, &ws, 0, &[&["a", "renamed"], &["renamed"]]);
    assert_eq!(disk(&fixture, "renamed.md"), "right edit");
}

#[gpui::test]
fn history_follows_the_note_back_and_forward_between_groups(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    command(cx, "Split right");
    keys(cx, "secondary-[");
    groups(cx, &ws, 0, &[&["a", "b"], &["b"]]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
    keys(cx, "secondary-]");
    groups(cx, &ws, 0, &[&["a", "b"], &["b"]]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));
}

#[gpui::test]
fn a_split_down_from_the_tab_menu_stacks_groups_in_one_column(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    let centre = bounds(cx, "group-0-pane");
    right_click(cx, "tab-1-label");
    click(cx, "tab-menu-item-1");
    repaint(cx);
    groups(cx, &ws, 1, &[&["a", "b"], &["b"]]);
    let upper = bounds(cx, "group-0-pane");
    let lower = bounds(cx, "group-1-pane");
    let splitter = bounds(cx, "group-row-splitter-0");
    assert_eq!(upper.size.height, lower.size.height);
    assert_eq!(upper.size.width, lower.size.width);
    assert_eq!(upper.left(), lower.left());
    assert_eq!(upper.top(), centre.top());
    assert_eq!(upper.bottom(), splitter.top());
    assert_eq!(lower.top(), splitter.bottom());
    assert_eq!(lower.bottom(), centre.bottom());
    assert_eq!(bounds(cx, "group-0-strip").bottom(), upper.top());
    let lower_strip = bounds(cx, "group-1-strip");
    assert_eq!(lower_strip.top(), lower.top());
    assert_eq!(lower_strip.size.height, px(40.));
    assert!(bounds(cx, "group-1-tab-0-label").bottom() <= lower_strip.bottom());

    open_row(cx, &ws, "c.md");
    command(cx, "Split right");
    groups(cx, &ws, 2, &[&["a", "b"], &["b", "c"], &["c"]]);
    let right = bounds(cx, "group-2-pane");
    assert_eq!(right.size.height, centre.size.height);
    assert_eq!(right.top(), upper.top());
    assert!(right.left() > bounds(cx, "group-1-pane").right());
    keys(cx, "secondary-w");
    groups(cx, &ws, 1, &[&["a", "b"], &["b", "c"]]);
    assert_eq!(bounds(cx, "group-1-pane").size.width, centre.size.width);
    keys(cx, "secondary-w secondary-w");
    groups(cx, &ws, 0, &[&["a", "b"]]);
    assert_eq!(bounds(cx, "group-0-pane"), centre);
}

#[gpui::test]
fn the_row_splitter_makes_a_group_as_low_as_wanted(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (_, cx) = open(cx, &fixture, &["a", "b"]);
    command(cx, "Split down");
    let first = bounds(cx, "group-0-pane").size.height;
    let splitter = bounds(cx, "group-row-splitter-0").center();
    drag(cx, splitter, point(splitter.x, splitter.y + px(100.)));
    assert_eq!(bounds(cx, "group-0-pane").size.height, first + px(100.));
    assert_eq!(bounds(cx, "group-1-pane").size.height, first - px(100.));
    let splitter = bounds(cx, "group-row-splitter-0").center();
    drag(cx, splitter, point(splitter.x, splitter.y + first - px(160.)));
    assert_eq!(bounds(cx, "group-1-pane").size.height, px(60.));
    double_click(cx, "group-row-splitter-0");
    assert_eq!(bounds(cx, "group-0-pane").size.height, first);
    assert_eq!(bounds(cx, "group-1-pane").size.height, first);
}

#[gpui::test]
fn a_split_divides_only_its_source_row_when_there_is_room(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    command(cx, "Split down");
    let upper = bounds(cx, "group-0-pane");
    let lower = bounds(cx, "group-1-pane");
    open_row(cx, &ws, "c.md");
    command(cx, "Split down");
    groups(cx, &ws, 2, &[&["a", "b"], &["b", "c"], &["c"]]);
    assert_eq!(bounds(cx, "group-0-pane"), upper);
    let middle = bounds(cx, "group-1-pane");
    let bottom = bounds(cx, "group-2-pane");
    assert_eq!(middle.top(), lower.top());
    assert_eq!(bottom.bottom(), lower.bottom());
    assert!((middle.size.height - bottom.size.height).abs() <= px(1.));
}

#[gpui::test]
fn focusing_a_group_in_a_short_window_keeps_it_visible_and_at_least_40_high(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    command(cx, "Split down");
    cx.simulate_resize(size(px(1260.), px(120.)));
    repaint(cx);
    let lower = bounds(cx, "group-1-pane");
    assert_eq!(lower.size.height, px(40.));
    assert_eq!(lower.bottom(), px(120.));
    command(cx, "Focus the group above");
    groups(cx, &ws, 0, &[&["a", "b"], &["b"]]);
    let upper = bounds(cx, "group-0-pane");
    assert_eq!(upper.size.height, px(40.));
    assert_eq!(upper.top(), px(40.));
}

#[gpui::test]
fn vertical_focus_moves_the_panels_and_vertical_move_creates_or_reuses_a_group(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "three small words"), ("b.md", "one"), ("c.md", "[[b]]")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    command(cx, "Move tab to the group below");
    for _ in 0..2 {
        groups(cx, &ws, 1, &[&["a"], &["b"]]);
        assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));
        assert_eq!(backlinks(cx, &ws), ["c"]);
        assert_eq!(
            ws.read_with(cx, |ws, cx| ws.status_entries_for_test(cx)),
            ["1 backlinks", "1 words", "3 characters"]
        );
        command(cx, "Focus the group below");
    }
    command(cx, "Focus the group above");
    command(cx, "Focus the group above");
    groups(cx, &ws, 0, &[&["a"], &["b"]]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
    assert!(backlinks(cx, &ws).is_empty());
    let status = ws.read_with(cx, |ws, cx| ws.status_entries_for_test(cx));
    assert!(status.iter().any(|entry| entry == "3 words"));
    command(cx, "Focus the group below");
    assert_eq!(backlinks(cx, &ws), ["c"]);
    command(cx, "Move tab to the group above");
    groups(cx, &ws, 0, &[&["a", "b"]]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));
}

#[gpui::test]
fn horizontal_focus_and_open_to_the_right_follow_the_height_of_the_current_group(cx: &mut TestAppContext) {
    let fixture =
        Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three"), ("d.md", "four"), ("e.md", "five")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b", "c"]);
    command(cx, "Split right");
    open_row(cx, &ws, "d.md");
    command(cx, "Split down");
    click(cx, "group-0-tab-1-label");
    repaint(cx);
    command(cx, "Split down");
    let split = &[&["a", "b", "c"][..], &["b"], &["c", "d"], &["d"]];
    groups(cx, &ws, 1, split);
    command(cx, "Focus the group above");
    command(cx, "Focus the group on the right");
    groups(cx, &ws, 2, split);
    command(cx, "Focus the group below");
    command(cx, "Focus the group on the left");
    groups(cx, &ws, 1, split);
    open_row_right(cx, &ws, "e.md");
    groups(cx, &ws, 3, &[&["a", "b", "c"], &["b"], &["c", "d"], &["d", "e"]]);
}

#[gpui::test]
fn a_lower_document_takes_focus_and_the_switcher_reuses_its_open_tabs(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("bravo.md", "two"), ("charlie.md", "three")]);
    let (ws, cx) = open(cx, &fixture, &["a", "bravo"]);
    command(cx, "Split down");
    command(cx, "Focus the group above");
    click(cx, "group-1-document");
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("bravo.md"));
    keys(cx, "secondary-o");
    cx.simulate_input("charlie");
    repaint(cx);
    keys(cx, "enter");
    groups(cx, &ws, 1, &[&["a", "bravo"], &["bravo", "charlie"]]);
    command(cx, "Focus the group above");
    keys(cx, "secondary-o");
    cx.simulate_input("bravo");
    repaint(cx);
    keys(cx, "enter");
    groups(cx, &ws, 0, &[&["a", "bravo"], &["bravo", "charlie"]]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("bravo.md"));
}

#[gpui::test]
fn stacked_tabs_show_a_strip_and_a_document_per_tab_and_close_the_one_clicked(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "three small words"), ("b.md", "one"), ("c.md", "two")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b", "c"]);
    // Keep all three columns visible for these clicks. The narrow window is tested separately.
    cx.simulate_resize(size(px(1800.), px(800.)));
    repaint(cx);
    assert_eq!(ws.read_with(cx, |ws, _| ws.side_by_side_for_test()), vec![false]);
    command(cx, "Toggle stacked tabs");
    assert_eq!(ws.read_with(cx, |ws, _| ws.side_by_side_for_test()), vec![true]);
    assert_eq!(status(cx, &ws).as_deref(), Some("Stacked tabs"));
    // The order and the active tab are the ones the bar showed.
    groups(cx, &ws, 0, &[&["a", "b", "c"]]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("c.md"));
    for local in 0..3 {
        assert!(cx.debug_bounds(selector(&format!("group-0-stack-strip-{local}"))).is_some());
        assert!(cx.debug_bounds(selector(&format!("group-0-stack-document-{local}"))).is_some());
    }
    // The bar keeps naming the tabs above the strips, so the title bar and dragged tabs still work.
    assert!(cx.debug_bounds(selector("tab-0")).is_some());
    // A click on a strip shows that tab.
    click(cx, "group-0-stack-strip-0");
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
    assert_eq!(text(cx, &ws).as_deref(), Some("three small words"));
    // A press on a document makes its tab the one the group shows.
    click(cx, "group-0-stack-document-2");
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("c.md"));
    assert_eq!(text(cx, &ws).as_deref(), Some("two"));
    // The close button of a strip closes that tab, not the active one.
    click(cx, "group-0-stack-close-1");
    groups(cx, &ws, 0, &[&["a", "c"]]);
    assert_eq!(disk(&fixture, "b.md"), "one");
    let stacked_width = bounds(cx, "group-0-stack-document-0").size.width;
    // Switching back leaves the tabs and their order alone.
    command(cx, "Toggle stacked tabs");
    assert_eq!(ws.read_with(cx, |ws, _| ws.side_by_side_for_test()), vec![false]);
    assert_eq!(status(cx, &ws).as_deref(), Some("Standard tabs"));
    groups(cx, &ws, 0, &[&["a", "c"]]);
    // The standard document fills the space previously shared by two columns.
    assert!(bounds(cx, "document").size.width > stacked_width);
    assert!(cx.debug_bounds(selector("tab-0")).is_some());
}

#[gpui::test]
fn stacked_tabs_scroll_to_the_active_tab_and_back(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b", "c"]);
    cx.simulate_resize(size(px(760.), px(800.)));
    repaint(cx);
    command(cx, "Toggle stacked tabs");
    // Three columns are wider than the window: the row starts at the active, last one.
    let offsets = ws.read_with(cx, |ws, _| ws.stack_offset_for_test());
    assert!(offsets.first().is_some_and(|offset| *offset < 0.), "the row starts at the active tab: {offsets:?}");
    keys(cx, "secondary-1");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
    assert_eq!(ws.read_with(cx, |ws, _| ws.stack_offset_for_test()), vec![0.]);
    // The stack belongs to the group: another group keeps its own bar.
    command(cx, "Split right");
    repaint(cx);
    assert_eq!(ws.read_with(cx, |ws, _| ws.side_by_side_for_test()), vec![true, false]);
    assert!(cx.debug_bounds(selector("group-1-pane")).is_some());
    assert!(cx.debug_bounds(selector("group-1-stack-strip-0")).is_none());
}

#[gpui::test]
fn a_nested_split_only_divides_its_row_and_restores_the_inner_width(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    command(cx, "Split down");
    let above = bounds(cx, "group-0-pane");
    command(cx, "Split right");
    groups(cx, &ws, 2, &[&["a", "b"], &["b"], &["b"]]);
    let left = bounds(cx, "group-1-pane");
    let right = bounds(cx, "group-2-pane");
    assert_eq!(bounds(cx, "group-0-pane"), above);
    assert!(left.top() >= above.bottom() && left.right() <= right.left());
    assert_eq!(left.top(), right.top());
    assert_eq!(right.right(), above.right());
    command(cx, "Focus the group on the left");
    groups(cx, &ws, 1, &[&["a", "b"], &["b"], &["b"]]);
    let grip = "group-nested-splitter-1";
    let at = bounds(cx, grip).center();
    drag(cx, at, point(at.x + px(70.), at.y));
    let resized = bounds(cx, "group-1-pane");
    assert!((resized.size.width - left.size.width - px(70.)).abs() <= px(1.));
    assert_eq!(bounds(cx, "group-0-pane"), above);
    advance(cx, 1001);
    let saved = ws.read_with(cx, |ws, _| ws.layout_for_test());
    assert!(saved.get("nested_groups").is_some());
    let (restored, cx) = open(cx, &fixture, &[]);
    assert_eq!(restored.read_with(cx, |ws, _| ws.layout_for_test()), saved);
    assert_eq!(bounds(cx, "group-1-pane"), resized);
    double_click(cx, grip);
    assert!((bounds(cx, "group-1-pane").size.width - left.size.width).abs() <= px(1.));
}

#[gpui::test]
fn nested_group_drag_close_restore_and_resize_preserves_other_panes(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    command(cx, "Split down");
    command(cx, "Split right");
    command(cx, "Split down");
    groups(cx, &ws, 3, &[&["a", "b"], &["b"], &["b"], &["b"]]);
    let source = bounds(cx, "group-3-handle").center();
    let target = bounds(cx, "group-0-pane");
    let destination = point(target.origin.x + target.size.width * 0.9, target.center().y);
    cx.simulate_mouse_down(source, MouseButton::Left, Modifiers::default());
    repaint(cx);
    cx.simulate_mouse_move(destination, Some(MouseButton::Left), Modifiers::default());
    repaint(cx);
    bounds(cx, "group-drag-zone");
    cx.simulate_mouse_up(destination, MouseButton::Left, Modifiers::default());
    repaint(cx);
    assert_eq!(ws.read_with(cx, |ws, _| ws.groups_for_test().1.len()), 4);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));
    keys(cx, "secondary-w");
    assert_eq!(ws.read_with(cx, |ws, _| ws.groups_for_test().1.len()), 3);
    let above = bounds(cx, "group-0-pane");
    let below = bounds(cx, "group-1-pane");
    advance(cx, 1001);
    let saved = ws.read_with(cx, |ws, _| ws.layout_for_test());
    assert!(saved.get("nested_groups").is_some());
    let (restored, cx) = open(cx, &fixture, &[]);
    assert_eq!(restored.read_with(cx, |ws, _| ws.layout_for_test()), saved);
    assert_eq!(bounds(cx, "group-0-pane"), above);
    let grip = bounds(cx, "group-nested-splitter-1").center();
    drag(cx, grip, point(grip.x + px(40.), grip.y));
    assert!((bounds(cx, "group-1-pane").size.width - below.size.width - px(40.)).abs() <= px(1.));
    assert_eq!(bounds(cx, "group-0-pane"), above);
}

#[gpui::test]
fn a_nested_split_can_split_again_and_collapse_when_its_tab_closes(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx) = open(cx, &fixture, &["a"]);
    command(cx, "Split down");
    command(cx, "Split right");
    let before = bounds(cx, "group-2-pane");
    command(cx, "Split down");
    groups(cx, &ws, 3, &[&["a"], &["a"], &["a"], &["a"]]);
    let lower = bounds(cx, "group-3-pane");
    assert_eq!(lower.left(), before.left());
    assert_eq!(lower.bottom(), before.bottom());
    assert!(lower.top() > before.top());
    keys(cx, "secondary-w");
    assert_eq!(bounds(cx, "group-2-pane"), before);
    assert_eq!(ws.read_with(cx, |ws, _| ws.groups_for_test().1.len()), 3);
}
