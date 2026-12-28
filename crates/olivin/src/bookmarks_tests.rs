//! Headless tests of the bookmarks: the list, its file, the panel and its menu.

use std::fs;

use gpui::{Entity, TestAppContext, VisualTestContext, point, px};
use olivin_vault::VaultEvent;
use serde_json::{Value, json};

use crate::root::Launch;
use crate::sidebar::SidebarEvent;
use crate::ui_tests::{
    Fixture, active_path, advance, apply, bounds, click, disk, drag, opening, path, repaint, right_click, row_of,
    start, status, text, titles, workspace,
};
use crate::workspace::Workspace;

const FILE: &str = ".olivin/bookmarks.json";

fn open<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    notes: &[&str],
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let launch = Launch { open: notes.iter().map(|note| (*note).into()).collect(), ..opening(fixture) };
    let (root, cx) = start(cx, fixture, launch);
    let ws = workspace(cx, &root);
    repaint(cx);
    (ws, cx)
}

/// The rows of the panel: the name and whether it is drawn as gone.
fn list(cx: &TestAppContext, ws: &Entity<Workspace>) -> Vec<(String, bool)> {
    cx.read(|app| ws.read(app).bookmarks_for_test(app))
}

fn names(cx: &TestAppContext, ws: &Entity<Workspace>) -> Vec<String> {
    list(cx, ws).into_iter().map(|(name, _)| name).collect()
}

fn file(fixture: &Fixture) -> Value {
    serde_json::from_str(&disk(fixture, FILE)).expect("the bookmarks file is JSON")
}

fn items(fixture: &Fixture) -> Vec<Value> {
    file(fixture)["items"].as_array().cloned().unwrap_or_default()
}

/// Runs a command from the palette.
fn run(cx: &mut VisualTestContext, title: &str) {
    cx.simulate_keystrokes("secondary-p");
    cx.simulate_input(title);
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
}

fn show(cx: &mut VisualTestContext) {
    click(cx, "bookmarks-toggle");
    repaint(cx);
}

fn menu(cx: &TestAppContext, ws: &Entity<Workspace>) -> Vec<&'static str> {
    cx.read(|app| ws.read(app).sidebar_for_test().read(app).menu_for_test())
}

fn seed(files: &[(&str, &str)], bookmarks: Value) -> Fixture {
    let text = bookmarks.to_string();
    let mut all = files.to_vec();
    all.push((FILE, &text));
    Fixture::new(&all)
}

#[gpui::test]
fn the_active_tab_is_bookmarked_once(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    run(cx, "Bookmark the active tab");
    assert_eq!(items(&fixture), [json!({"type": "file", "path": "a.md"})]);
    assert_eq!(status(cx, &ws), None);
    show(cx);
    bounds(cx, "bookmark-row-0");
    assert_eq!(list(cx, &ws), [("a".to_owned(), false)]);

    run(cx, "Bookmark the active tab");
    assert_eq!(status(cx, &ws).as_deref(), Some("Already bookmarked"));
    assert_eq!(items(&fixture).len(), 1);

    // The button at the top of the panel does the same.
    click(cx, "bookmarks-add");
    repaint(cx);
    assert_eq!(items(&fixture).len(), 1);
}

#[gpui::test]
fn the_button_at_the_top_bookmarks_the_active_tab(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    show(cx);
    assert_eq!(list(cx, &ws), []);
    bounds(cx, "no-bookmarks");
    click(cx, "bookmarks-add");
    repaint(cx);
    assert_eq!(names(cx, &ws), ["a"]);
    assert_eq!(items(&fixture), [json!({"type": "file", "path": "a.md"})]);
}

#[gpui::test]
fn the_tree_menu_bookmarks_a_file_and_a_folder_and_takes_them_away(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("notes/b.md", "two")]);
    let (ws, cx) = open(cx, &fixture, &[]);

    right_click(cx, &row_of(cx, &ws, "a.md"));
    assert_eq!(
        menu(cx, &ws),
        [
            "Open in new tab",
            "Open to the right",
            "Make a copy",
            "Move file to…",
            "Bookmark",
            "Merge entire file with…",
            "Copy path",
            "Open in default app",
            "Show in system explorer",
            "Rename",
            "Delete",
            "Copy path as URL",
            "Open in new window",
        ]
    );
    click(cx, "menu-item-4");
    repaint(cx);
    right_click(cx, &row_of(cx, &ws, "notes"));
    assert_eq!(
        menu(cx, &ws),
        [
            "New note here",
            "New folder here",
            "New whiteboard here",
            "Move folder to…",
            "Bookmark",
            "Copy path",
            "Show in system explorer",
            "Rename",
            "Delete",
            "New base",
            "New board",
            "Make a copy",
            "Copy path as URL",
        ]
    );
    click(cx, "menu-item-4");
    repaint(cx);
    assert_eq!(items(&fixture), [json!({"type": "file", "path": "a.md"}), json!({"type": "folder", "path": "notes"})]);
    assert_eq!(names(cx, &ws), ["a", "notes"]);

    right_click(cx, &row_of(cx, &ws, "a.md"));
    assert_eq!(menu(cx, &ws)[4], "Remove bookmark");
    click(cx, "menu-item-4");
    repaint(cx);
    right_click(cx, &row_of(cx, &ws, "notes"));
    assert_eq!(menu(cx, &ws)[4], "Remove bookmark");
    click(cx, "menu-item-4");
    repaint(cx);
    assert!(items(&fixture).is_empty());
    assert!(names(cx, &ws).is_empty());
}

#[gpui::test]
fn the_current_search_is_bookmarked_and_a_click_runs_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "alpha"), ("b.md", "alpha too"), ("c.md", "nothing")]);
    let (ws, cx) = open(cx, &fixture, &[]);

    // With no search there is nothing to bookmark.
    run(cx, "Bookmark the current search");
    assert!(items_missing(&fixture));

    cx.simulate_keystrokes("secondary-shift-f");
    repaint(cx);
    cx.simulate_input("alpha");
    repaint(cx);
    run(cx, "Bookmark the current search");
    assert_eq!(items(&fixture), [json!({"type": "search", "query": "alpha"})]);
    assert_eq!(names(cx, &ws), ["alpha"]);

    show(cx);
    assert!(cx.read(|app| ws.read(app).search_for_test().is_none()));
    click(cx, "bookmark-row-0");
    repaint(cx);
    let search = cx.read(|app| ws.read(app).search_for_test().cloned()).expect("the search panel is shown");
    assert_eq!(cx.read(|app| search.read(app).query().to_owned()), "alpha");
    assert_eq!(cx.read(|app| search.read(app).count_for_test()).as_deref(), Some("2 notes"));
}

fn items_missing(fixture: &Fixture) -> bool {
    !fixture.root.join(FILE).exists()
}

#[gpui::test]
fn a_click_opens_a_file_and_shows_a_folder_in_the_tree(cx: &mut TestAppContext) {
    let fixture = seed(
        &[("a.md", "one"), ("notes/b.md", "two")],
        json!({"items": [{"type": "file", "path": "a.md"}, {"type": "folder", "path": "notes"}]}),
    );
    let (ws, cx) = open(cx, &fixture, &[]);
    assert_eq!(names(cx, &ws), ["a", "notes"]);
    show(cx);
    click(cx, "bookmark-row-0");
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
    assert!(cx.read(|app| ws.read(app).bookmarks_shown_for_test()), "the panel stays");

    click(cx, "bookmark-row-1");
    repaint(cx);
    assert!(!cx.read(|app| ws.read(app).bookmarks_shown_for_test()));
    let rows = cx.read(|app| ws.read(app).sidebar_for_test().read(app).rows_for_test());
    assert_eq!(rows, ["notes", "notes/b.md", "a.md"]);
    bounds(cx, "row-2");
}

#[gpui::test]
fn a_bookmark_is_renamed_moved_and_removed_from_its_menu(cx: &mut TestAppContext) {
    let fixture = seed(
        &[("a.md", "1"), ("b.md", "2"), ("c.md", "3")],
        json!({"items": [{"type": "file", "path": "a.md"}, {"type": "file", "path": "b.md"}, {"type": "file", "path": "c.md"}]}),
    );
    let (ws, cx) = open(cx, &fixture, &[]);
    show(cx);

    right_click(cx, "bookmark-row-0");
    for item in ["bookmark-menu-0", "bookmark-menu-1", "bookmark-menu-2", "bookmark-menu-3"] {
        bounds(cx, item);
    }
    click(cx, "bookmark-menu-0");
    repaint(cx);
    cx.simulate_input("First");
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(names(cx, &ws), ["First", "b", "c"]);
    assert_eq!(items(&fixture)[0], json!({"type": "file", "path": "a.md", "title": "First"}));

    // An empty title gives the name of the file back; escape leaves the title alone.
    right_click(cx, "bookmark-row-0");
    click(cx, "bookmark-menu-0");
    repaint(cx);
    cx.simulate_keystrokes("escape");
    repaint(cx);
    assert_eq!(names(cx, &ws), ["First", "b", "c"]);
    right_click(cx, "bookmark-row-0");
    click(cx, "bookmark-menu-0");
    repaint(cx);
    cx.simulate_keystrokes("backspace enter");
    repaint(cx);
    assert_eq!(names(cx, &ws), ["a", "b", "c"]);
    assert_eq!(items(&fixture)[0], json!({"type": "file", "path": "a.md"}));

    right_click(cx, "bookmark-row-0");
    click(cx, "bookmark-menu-2");
    repaint(cx);
    assert_eq!(names(cx, &ws), ["b", "a", "c"]);
    assert_eq!(items(&fixture)[1]["path"], "a.md");
    right_click(cx, "bookmark-row-1");
    click(cx, "bookmark-menu-1");
    repaint(cx);
    assert_eq!(names(cx, &ws), ["a", "b", "c"]);
    assert_eq!(items(&fixture)[0]["path"], "a.md");

    right_click(cx, "bookmark-row-1");
    click(cx, "bookmark-menu-3");
    repaint(cx);
    assert_eq!(names(cx, &ws), ["a", "c"]);
    assert_eq!(items(&fixture).len(), 2);
}

#[gpui::test]
fn bookmarks_follow_a_rename_a_move_and_a_delete_made_in_the_app(cx: &mut TestAppContext) {
    let fixture = seed(
        &[("a.md", "one"), ("notes/b.md", "two"), ("notes/sub/c.md", "three"), ("archive/d.md", "four")],
        json!({"items": [
            {"type": "file", "path": "a.md"},
            {"type": "file", "path": "notes/b.md"},
            {"type": "folder", "path": "notes/sub"},
            {"type": "file", "path": "archive/d.md"},
        ]}),
    );
    let (ws, cx) = open(cx, &fixture, &[]);

    // Renamed in the tree.
    right_click(cx, &row_of(cx, &ws, "a.md"));
    click(cx, "menu-item-9");
    repaint(cx);
    cx.simulate_input("z");
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(items(&fixture)[0]["path"], "z.md");

    // A folder moved with what is in it.
    let sidebar = cx.read(|app| ws.read(app).sidebar_for_test().clone());
    sidebar.update(cx, |_, cx| cx.emit(SidebarEvent::Move { from: path("notes"), into: Some(path("archive")) }));
    repaint(cx);
    let paths: Vec<String> =
        items(&fixture).iter().map(|item| item["path"].as_str().unwrap_or_default().to_owned()).collect();
    assert_eq!(paths, ["z.md", "archive/notes/b.md", "archive/notes/sub", "archive/d.md"]);
    assert_eq!(list(cx, &ws).iter().filter(|(_, gone)| *gone).count(), 0);

    // A delete removes the bookmark, and those below a folder.
    right_click(cx, &row_of(cx, &ws, "z.md"));
    click(cx, "menu-item-10");
    repaint(cx);
    assert_eq!(items(&fixture).len(), 3);
    right_click(cx, &row_of(cx, &ws, "archive"));
    click(cx, "menu-item-8");
    repaint(cx);
    assert!(items(&fixture).is_empty());
    assert!(names(cx, &ws).is_empty());
}

#[gpui::test]
fn a_file_deleted_outside_the_app_is_drawn_as_gone_and_says_so(cx: &mut TestAppContext) {
    let fixture = seed(&[("a.md", "one"), ("b.md", "two")], json!({"items": [{"type": "file", "path": "a.md"}]}));
    let (ws, cx) = open(cx, &fixture, &[]);
    assert_eq!(list(cx, &ws), [("a".to_owned(), false)]);

    fs::remove_file(fixture.root.join("a.md")).expect("remove the file");
    apply(cx, &ws, vec![VaultEvent::Removed(path("a.md"))]);
    advance(cx, 100);
    assert_eq!(list(cx, &ws), [("a".to_owned(), true)]);
    assert_eq!(items(&fixture).len(), 1);

    show(cx);
    click(cx, "bookmark-row-0");
    repaint(cx);
    assert_eq!(status(cx, &ws).as_deref(), Some("a.md is not in the vault any more"));
    assert!(active_path(cx, &ws).is_none());
}

#[gpui::test]
fn what_the_app_does_not_know_stays_and_a_broken_file_stays_until_a_bookmark_is_added(cx: &mut TestAppContext) {
    let fixture = seed(
        &[("a.md", "one"), ("b.md", "two")],
        json!({"version": 3, "items": [
            {"type": "file", "path": "a.md", "icon": "star"},
            {"type": "group", "items": []},
        ]}),
    );
    let (ws, cx) = open(cx, &fixture, &["b.md"]);
    run(cx, "Bookmark the active tab");
    assert_eq!(
        file(&fixture),
        json!({"version": 3, "items": [
            {"type": "file", "path": "a.md", "icon": "star"},
            {"type": "file", "path": "b.md"},
            {"type": "group", "items": []},
        ]})
    );
    assert_eq!(names(cx, &ws), ["a", "b"]);
}

#[gpui::test]
fn a_file_that_is_no_json_is_no_bookmarks_and_is_not_overwritten_before_an_add(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), (FILE, "not json {")]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    show(cx);
    bounds(cx, "no-bookmarks");
    assert_eq!(disk(&fixture, FILE), "not json {");
    click(cx, "bookmarks-add");
    repaint(cx);
    assert_eq!(items(&fixture), [json!({"type": "file", "path": "a.md"})]);
    assert_eq!(names(cx, &ws), ["a"]);
}

#[gpui::test]
fn the_list_is_there_when_the_vault_is_opened_again_and_every_vault_has_its_own(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    {
        let (_, cx) = open(cx, &fixture, &["a.md"]);
        run(cx, "Bookmark the active tab");
    }
    let (ws, cx) = open(cx, &fixture, &[]);
    assert_eq!(names(cx, &ws), ["a"]);

    let other = Fixture::new(&[("x.md", "x")]);
    let (ws, cx) = open(cx, &other, &[]);
    assert!(names(cx, &ws).is_empty());
}

#[gpui::test]
fn the_third_toggle_switches_between_the_tree_the_search_and_the_bookmarks(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx) = open(cx, &fixture, &[]);
    bounds(cx, "row-0");

    click(cx, "bookmarks-toggle");
    repaint(cx);
    bounds(cx, "no-bookmarks");
    assert!(cx.read(|app| ws.read(app).bookmarks_shown_for_test()));

    click(cx, "search-toggle");
    repaint(cx);
    bounds(cx, "search-field");
    assert!(!cx.read(|app| ws.read(app).bookmarks_shown_for_test()));

    click(cx, "bookmarks-toggle");
    repaint(cx);
    bounds(cx, "no-bookmarks");
    assert!(cx.read(|app| ws.read(app).search_for_test().is_none()));
    assert!(cx.read(|app| ws.read(app).bookmarks_shown_for_test()));

    click(cx, "files-toggle");
    repaint(cx);
    bounds(cx, "row-0");
    assert!(!cx.read(|app| ws.read(app).bookmarks_shown_for_test()));

    run(cx, "Show bookmarks");
    bounds(cx, "no-bookmarks");
}

/// The visible rows as how many groups hold them.
fn depths(cx: &TestAppContext, ws: &Entity<Workspace>) -> Vec<usize> {
    cx.read(|app| ws.read(app).bookmark_rows_for_test(app)).into_iter().map(|(_, depth)| depth).collect()
}

/// Where the caret of the note a tab shows is.
fn cursor(cx: &TestAppContext, ws: &Entity<Workspace>) -> Option<usize> {
    cx.read(|app| ws.read(app).note_for_test().map(|view| view.read(app).cursor()))
}

/// A point inside the top or the bottom band of a row.
fn edge(cx: &mut VisualTestContext, key: &str, top: bool) -> gpui::Point<gpui::Pixels> {
    let bounds = bounds(cx, key);
    let y = if top { bounds.top() + px(3.) } else { bounds.bottom() - px(3.) };
    point(bounds.left() + px(30.), y)
}

#[gpui::test]
fn a_group_is_created_named_and_takes_a_bookmark_that_is_dragged_into_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    run(cx, "Bookmark the active tab");
    show(cx);
    assert_eq!(names(cx, &ws), ["a"]);

    // The button on the right of the bar adds a group, its name in a field.
    click(cx, "bookmarks-add-group");
    repaint(cx);
    bounds(cx, "bookmark-row-1");
    cx.simulate_input("Ideas");
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(names(cx, &ws), ["a", "Ideas"]);
    assert_eq!(
        items(&fixture),
        [json!({"type": "file", "path": "a.md"}), json!({"type": "group", "title": "Ideas", "items": []}),]
    );

    // Let go in the middle of the group: at the end of what it holds.
    let (from, to) = (bounds(cx, "bookmark-row-0").center(), bounds(cx, "bookmark-row-1").center());
    drag(cx, from, to);
    assert_eq!(names(cx, &ws), ["Ideas", "a"]);
    assert_eq!(depths(cx, &ws), [0, 1]);
    assert_eq!(
        items(&fixture),
        [json!({"type": "group", "title": "Ideas", "items": [{"type": "file", "path": "a.md"}]})]
    );

    // A click on the group opens and closes it.
    click(cx, "bookmark-row-0");
    repaint(cx);
    assert_eq!(names(cx, &ws), ["Ideas"]);
    assert_eq!(
        items(&fixture),
        [json!({"type": "group", "title": "Ideas", "collapsed": true, "items": [{"type": "file", "path": "a.md"}]})]
    );
    click(cx, "bookmark-row-0");
    repaint(cx);
    assert_eq!(names(cx, &ws), ["Ideas", "a"]);

    // Removing the group takes what it holds with it.
    right_click(cx, "bookmark-row-0");
    click(cx, "bookmark-menu-3");
    repaint(cx);
    assert!(items(&fixture).is_empty());
    bounds(cx, "no-bookmarks");
}

#[gpui::test]
fn a_dragged_row_lands_between_two_rows_and_comes_back_out_of_a_group(cx: &mut TestAppContext) {
    let fixture = seed(
        &[("a.md", "1"), ("b.md", "2"), ("c.md", "3")],
        json!({"items": [
            {"type": "file", "path": "a.md"},
            {"type": "group", "title": "G", "items": [{"type": "file", "path": "b.md"}]},
            {"type": "file", "path": "c.md"},
        ]}),
    );
    let (ws, cx) = open(cx, &fixture, &[]);
    show(cx);
    assert_eq!(names(cx, &ws), ["a", "G", "b", "c"]);

    // A group goes neither into itself nor in front of one of its own rows.
    let before = items(&fixture);
    let group = bounds(cx, "bookmark-row-1").center();
    drag(cx, group, point(group.x + px(8.), group.y));
    assert_eq!(items(&fixture), before);
    let above = edge(cx, "bookmark-row-2", true);
    drag(cx, group, above);
    assert_eq!(items(&fixture), before);

    // On the top of the first row: in front of it.
    let from = bounds(cx, "bookmark-row-3").center();
    let top = edge(cx, "bookmark-row-0", true);
    drag(cx, from, top);
    assert_eq!(names(cx, &ws), ["c", "a", "G", "b"]);
    let order: Vec<String> =
        items(&fixture).iter().map(|item| item["path"].as_str().unwrap_or("group").to_owned()).collect();
    assert_eq!(order, ["c.md", "a.md", "group"]);
    assert_eq!(items(&fixture)[2]["items"], json!([{"type": "file", "path": "b.md"}]));

    // The bottom of the first row: behind it, and out of the group.
    let child = bounds(cx, "bookmark-row-3").center();
    let bottom = edge(cx, "bookmark-row-0", false);
    drag(cx, child, bottom);
    assert_eq!(names(cx, &ws), ["c", "b", "a", "G"]);
    assert_eq!(depths(cx, &ws), [0, 0, 0, 0]);
    assert_eq!(items(&fixture)[3], json!({"type": "group", "title": "G", "items": []}));
}

#[gpui::test]
fn dragging_a_child_into_a_later_group_preserves_it(cx: &mut TestAppContext) {
    let fixture = seed(
        &[("a.md", "1"), ("b.md", "2")],
        json!({"items": [
            {"type": "group", "title": "First", "items": [{"type": "file", "path": "a.md"}]},
            {"type": "file", "path": "b.md"},
            {"type": "group", "title": "Last", "items": []},
        ]}),
    );
    let (ws, cx) = open(cx, &fixture, &[]);
    show(cx);
    let from = bounds(cx, "bookmark-row-1").center();
    let to = bounds(cx, "bookmark-row-3").center();
    drag(cx, from, to);
    assert_eq!(names(cx, &ws), ["First", "b", "Last", "a"]);
    assert_eq!(depths(cx, &ws), [0, 0, 0, 1]);
    assert_eq!(items(&fixture)[0]["items"], json!([]));
    assert_eq!(items(&fixture)[2]["items"], json!([{"type": "file", "path": "a.md"}]));
}

#[gpui::test]
fn dragging_down_within_a_list_lands_before_the_marked_row(cx: &mut TestAppContext) {
    let fixture = seed(
        &[("a.md", "1"), ("b.md", "2"), ("c.md", "3")],
        json!({"items": [
            {"type": "file", "path": "a.md"},
            {"type": "file", "path": "b.md"},
            {"type": "file", "path": "c.md"},
        ]}),
    );
    let (ws, cx) = open(cx, &fixture, &[]);
    show(cx);
    let from = bounds(cx, "bookmark-row-0").center();
    let to = edge(cx, "bookmark-row-2", true);
    drag(cx, from, to);
    assert_eq!(names(cx, &ws), ["b", "a", "c"]);
}

#[gpui::test]
fn a_bookmark_inside_a_group_is_renamed_moved_and_removed_there(cx: &mut TestAppContext) {
    let fixture = seed(
        &[("a.md", "1"), ("b.md", "2")],
        json!({"items": [{"type": "group", "title": "G", "items": [
            {"type": "file", "path": "a.md"},
            {"type": "file", "path": "b.md"},
        ]}]}),
    );
    let (ws, cx) = open(cx, &fixture, &[]);
    show(cx);
    assert_eq!(names(cx, &ws), ["G", "a", "b"]);

    // Moved up among the items of its own group, not out of it.
    right_click(cx, "bookmark-row-2");
    click(cx, "bookmark-menu-1");
    repaint(cx);
    assert_eq!(names(cx, &ws), ["G", "b", "a"]);
    assert_eq!(items(&fixture)[0]["items"][0]["path"], "b.md");

    right_click(cx, "bookmark-row-1");
    click(cx, "bookmark-menu-0");
    repaint(cx);
    cx.simulate_input("Second");
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(names(cx, &ws), ["G", "Second", "a"]);
    assert_eq!(items(&fixture)[0]["items"][0], json!({"type": "file", "path": "b.md", "title": "Second"}));

    right_click(cx, "bookmark-row-1");
    click(cx, "bookmark-menu-3");
    repaint(cx);
    assert_eq!(names(cx, &ws), ["G", "a"]);
    assert_eq!(items(&fixture)[0]["items"], json!([{"type": "file", "path": "a.md"}]));
}

#[gpui::test]
fn the_heading_under_the_caret_is_bookmarked_and_opened_at_its_place(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Note.md", "# One\nbody\n# Two\nmore\n")]);
    let (ws, cx) = open(cx, &fixture, &["Note.md"]);
    assert_eq!(cursor(cx, &ws), Some(0));

    run(cx, "Bookmark heading under cursor");
    assert_eq!(items(&fixture), [json!({"type": "file", "path": "Note.md", "subpath": "#One"})]);

    // The caret is in the section of the second heading now.
    cx.simulate_keystrokes("down down");
    repaint(cx);
    run(cx, "Bookmark heading under cursor");
    assert_eq!(items(&fixture)[1], json!({"type": "file", "path": "Note.md", "subpath": "#Two"}));

    show(cx);
    assert_eq!(names(cx, &ws), ["Note > One", "Note > Two"]);
    assert_eq!(depths(cx, &ws), [0, 0]);
    click(cx, "bookmark-row-1");
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Note.md"));
    assert_eq!(cursor(cx, &ws), Some(11), "the caret is on the heading the bookmark names");
    click(cx, "bookmark-row-0");
    repaint(cx);
    assert_eq!(cursor(cx, &ws), Some(0));
}

#[gpui::test]
fn a_note_without_a_heading_above_the_caret_says_so(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "just text\n")]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    run(cx, "Bookmark heading under cursor");
    assert_eq!(status(cx, &ws).as_deref(), Some("No heading here"));
    assert!(items_missing(&fixture));

    // And with no note in front either.
    click(cx, "files-toggle");
    repaint(cx);
    run(cx, "Bookmark heading under cursor");
    assert_eq!(status(cx, &ws).as_deref(), Some("No heading here"));
}

#[gpui::test]
fn block_bookmarks_reuse_headings_and_existing_ids_at_eof(cx: &mut TestAppContext) {
    let body = "# Café\n\nbody ^old";
    let fixture = Fixture::new(&[("Note.md", body)]);
    let (ws, cx) = open(cx, &fixture, &["Note.md"]);
    run(cx, "Bookmark block under cursor");
    assert_eq!(items(&fixture)[0]["subpath"], "#Café");
    cx.simulate_keystrokes("secondary-end");
    repaint(cx);
    assert_eq!(cursor(cx, &ws), Some(body.len()));
    run(cx, "Bookmark block under cursor");
    assert_eq!(items(&fixture)[1]["subpath"], "#^old");
    assert_eq!(text(cx, &ws).as_deref(), Some(body));
}

#[gpui::test]
fn missing_bookmark_targets_do_not_write_a_file(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (ws, cx) = open(cx, &fixture, &[]);
    for (command, message) in [
        ("Bookmark the active tab", "Only a file, web page or vault graph can be bookmarked"),
        ("Bookmark the current search", "There is no search to bookmark"),
        ("Bookmark heading under cursor", "No heading here"),
        ("Bookmark block under cursor", "There is no block at the caret"),
    ] {
        run(cx, command);
        assert_eq!(status(cx, &ws).as_deref(), Some(message));
    }
    assert!(items_missing(&fixture));
}

#[gpui::test]
fn the_block_under_the_caret_gets_an_id_and_is_bookmarked(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Note.md", "one\n\ntwo\n")]);
    let (ws, cx) = open(cx, &fixture, &["Note.md"]);

    run(cx, "Bookmark block under cursor");
    let subpath = items(&fixture)[0]["subpath"].as_str().unwrap_or_default().to_owned();
    let id = subpath.trim_start_matches("#^").to_owned();
    assert!(!id.is_empty(), "the block got an id: {subpath}");
    assert_eq!(text(cx, &ws).as_deref(), Some(format!("one ^{id}\n\ntwo\n").as_str()));

    show(cx);
    assert_eq!(names(cx, &ws), [format!("Note > ^{id}")]);
    click(cx, "bookmark-row-0");
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Note.md"));
    assert_eq!(cursor(cx, &ws), Some(0), "the caret is at the start of the block");
}

#[gpui::test]
fn the_graph_is_bookmarked_and_a_click_opens_it(cx: &mut TestAppContext) {
    let fixture = seed(&[("a.md", "one")], json!({"items": [{"type": "graph"}]}));
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    show(cx);
    assert_eq!(names(cx, &ws), ["Graph"]);

    click(cx, "bookmark-row-0");
    repaint(cx);
    assert_eq!(titles(cx, &ws), ["a", "Graph"]);
    assert_eq!(active_path(cx, &ws), None);
    assert_eq!(items(&fixture), [json!({"type": "graph"})]);
}

#[gpui::test]
fn the_active_graph_tab_is_bookmarked_but_the_graph_of_a_note_is_not(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let launch = Launch { open: vec!["a.md".to_owned()], graph: true, ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    repaint(cx);
    assert_eq!(titles(cx, &ws), ["a", "Graph"]);

    run(cx, "Bookmark the active tab");
    assert_eq!(items(&fixture), [json!({"type": "graph"})]);
    assert_eq!(names(cx, &ws), ["Graph"]);

    cx.simulate_keystrokes("secondary-shift-g");
    repaint(cx);
    run(cx, "Bookmark the active tab");
    assert_eq!(status(cx, &ws).as_deref(), Some("The graph of a note cannot be bookmarked"));
    assert_eq!(items(&fixture).len(), 1);
}

#[gpui::test]
fn a_bookmark_in_a_group_follows_a_rename_and_goes_with_a_deletion(cx: &mut TestAppContext) {
    let fixture = seed(
        &[("Note.md", "# One\nbody\n"), ("b.md", "# Two\nmore\n")],
        json!({"items": [{"type": "group", "title": "G", "items": [
            {"type": "file", "path": "Note.md", "subpath": "#One"},
            {"type": "file", "path": "b.md", "subpath": "#Two"},
        ]}]}),
    );
    let (ws, cx) = open(cx, &fixture, &[]);
    assert_eq!(names(cx, &ws), ["G", "Note > One", "b > Two"]);

    right_click(cx, &row_of(cx, &ws, "Note.md"));
    click(cx, "menu-item-9");
    repaint(cx);
    cx.simulate_input("Other");
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(items(&fixture)[0]["items"][0], json!({"type": "file", "path": "Other.md", "subpath": "#One"}));
    assert_eq!(names(cx, &ws), ["G", "Other > One", "b > Two"]);

    right_click(cx, &row_of(cx, &ws, "b.md"));
    click(cx, "menu-item-10");
    repaint(cx);
    assert_eq!(items(&fixture)[0]["items"], json!([{"type": "file", "path": "Other.md", "subpath": "#One"}]));
    assert_eq!(names(cx, &ws), ["G", "Other > One"]);
}

#[gpui::test]
fn a_change_here_keeps_the_bookmarks_that_came_from_outside(cx: &mut TestAppContext) {
    let entry = |path: &str| json!({"type": "file", "path": path});
    let fixture = seed(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")], json!({"items": [entry("a.md")]}));
    let (ws, cx) = open(cx, &fixture, &["c.md"]);
    std::fs::write(fixture.root.join(FILE), json!({"items": [entry("b.md"), entry("a.md")]}).to_string()).unwrap();
    run(cx, "Bookmark the active tab");
    assert_eq!(items(&fixture), [entry("b.md"), entry("a.md"), entry("c.md")]);

    // A file with the marks of a merge conflict is not written over.
    let conflict = "<<<<<<< HEAD\n{}\n=======\n{}\n>>>>>>> theirs\n";
    std::fs::write(fixture.root.join(FILE), conflict).unwrap();
    let sidebar = cx.read(|app| ws.read(app).sidebar_for_test().clone());
    sidebar.update(cx, |_, cx| cx.emit(SidebarEvent::ToggleBookmark { path: path("c.md"), is_dir: false }));
    repaint(cx);
    assert_eq!(disk(&fixture, FILE), conflict);
    assert!(status(cx, &ws).is_some_and(|status| status.starts_with("cannot save the bookmarks")));
}

#[gpui::test]
fn bookmark_title_can_be_cancelled_before_writing_and_saved_on_enter(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    show(cx);
    click(cx, "bookmarks-with-title");
    repaint(cx);
    bounds(cx, "bookmark-title");
    cx.simulate_input("Discard this");
    cx.simulate_keystrokes("escape");
    repaint(cx);
    assert!(items_missing(&fixture));
    click(cx, "bookmarks-with-title");
    repaint(cx);
    cx.simulate_input("  A title  ");
    assert!(items_missing(&fixture));
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(names(cx, &ws), ["A title"]);
    assert_eq!(items(&fixture), [json!({"type": "file", "path": "a.md", "title": "A title"})]);
}

#[gpui::test]
fn bookmark_open_files_keeps_existing_groups_and_skips_duplicates(cx: &mut TestAppContext) {
    let group = json!({"type":"group","title":"Kept","items":[{"type":"file","path":"a.md","title":"Custom"}]});
    let fixture = seed(&[("a.md", "a"), ("b.md", "b"), ("c.md", "c")], json!({"items":[group]}));
    let (ws, cx) = open(cx, &fixture, &["a.md", "b.md", "c.md"]);
    show(cx);
    for _ in 0..2 {
        click(cx, "bookmarks-open-files");
        repaint(cx);
        assert_eq!(
            items(&fixture),
            [group.clone(), json!({"type":"file","path":"b.md"}), json!({"type":"file","path":"c.md"})]
        );
    }
    assert_eq!(status(cx, &ws).as_deref(), Some("No new files to bookmark"));
}

#[gpui::test]
fn bookmark_web_page_saves_the_address_and_a_click_reopens_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "body")]);
    let (ws, cx) = open(cx, &fixture, &["note.md"]);
    run(cx, "Web viewer: Open");
    cx.simulate_input("example.com");
    cx.simulate_keystrokes("enter");
    repaint(cx);
    show(cx);
    click(cx, "bookmarks-add");
    repaint(cx);
    assert_eq!(items(&fixture), [json!({"type":"url","url":"https://example.com"})]);
    click(cx, "tab-0-label");
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("note.md"));
    click(cx, "bookmark-row-0");
    repaint(cx);
    assert_eq!(active_path(cx, &ws), None);
    assert_eq!(titles(cx, &ws), ["note", "example.com"]);
}

#[gpui::test]
fn bookmark_web_page_only_opens_http_and_preserves_unrecognized_items(cx: &mut TestAppContext) {
    let unknown = json!({"type":"url","url":"javascript:alert(1)"});
    let private = json!({"type":"url","url":"https://user:password@example.org/"});
    let url = json!({"type":"url","url":"https://example.org/help#start","title":"Help","custom":4});
    let fixture = seed(&[("a.md", "one")], json!({"items":[url,unknown,private]}));
    let (ws, cx) = open(cx, &fixture, &["a.md"]);
    show(cx);
    assert_eq!(names(cx, &ws), ["Help"]);
    click(cx, "bookmarks-add");
    repaint(cx);
    assert_eq!(items(&fixture), [url, json!({"type":"file","path":"a.md"}), unknown, private]);
    click(cx, "bookmark-row-0");
    repaint(cx);
    assert_eq!(titles(cx, &ws), ["a", "example.org"]);
}

fn select_row(cx: &mut VisualTestContext, ws: &Entity<Workspace>, name: &str, modifiers: gpui::Modifiers) {
    let center = bounds(cx, &row_of(cx, ws, name)).center();
    cx.simulate_click(center, modifiers);
    repaint(cx);
}

#[gpui::test]
fn tree_selection_bookmarks_a_range_with_one_file_toggled_off(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "a"), ("b.md", "b"), ("c.md", "c"), ("d.md", "d")]);
    let (ws, cx) = open(cx, &fixture, &[]);
    select_row(cx, &ws, "a.md", gpui::Modifiers::default());
    select_row(cx, &ws, "d.md", gpui::Modifiers { shift: true, ..Default::default() });
    select_row(cx, &ws, "b.md", gpui::Modifiers::secondary_key());
    assert_eq!(titles(cx, &ws), ["a"]);
    right_click(cx, &row_of(cx, &ws, "c.md"));
    assert_eq!(menu(cx, &ws), ["Open selected files", "Bookmark selected files"]);
    click(cx, "menu-item-1");
    repaint(cx);
    assert_eq!(items(&fixture), ["a.md", "c.md", "d.md"].map(|path| json!({"type":"file","path":path})));
}

#[gpui::test]
fn tree_selection_can_open_disjoint_files_and_escape_clears_the_selection(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "a"), ("b.md", "b"), ("c.md", "c")]);
    let (ws, cx) = open(cx, &fixture, &[]);
    for name in ["c.md", "a.md"] {
        select_row(cx, &ws, name, gpui::Modifiers::secondary_key());
    }
    assert!(titles(cx, &ws).is_empty());
    right_click(cx, &row_of(cx, &ws, "c.md"));
    click(cx, "menu-item-0");
    repaint(cx);
    assert_eq!(titles(cx, &ws), ["a", "c"]);
    select_row(cx, &ws, "b.md", gpui::Modifiers::secondary_key());
    cx.simulate_keystrokes("escape");
    repaint(cx);
    right_click(cx, &row_of(cx, &ws, "a.md"));
    assert!(menu(cx, &ws).contains(&"Bookmark"));
}
