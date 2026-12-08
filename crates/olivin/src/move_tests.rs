//! Headless tests of dragging a file or a folder of the file tree into a folder.

use gpui::{Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px};

use crate::root::Launch;
use crate::ui_tests::{
    Fixture, active_path, advance, backlinks, bounds, click, disk, opening, path, repaint, right_click, row_of, rows,
    start, status, tabs, text, titles, workspace,
};
use crate::workspace::Workspace;

/// Where a drag starts or ends.
#[derive(Clone, Copy)]
enum Target<'a> {
    /// The centre of the row called this.
    Row(&'a str),
    /// The empty space below the last row.
    Empty,
    At(Point<Pixels>),
}

/// The window point of `target`.
fn point_of(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, target: Target<'_>) -> Point<Pixels> {
    match target {
        Target::Row(name) => bounds(cx, &row_of(cx, workspace, name)).center(),
        Target::At(at) => at,
        Target::Empty => {
            let last = rows(cx, workspace).len().saturating_sub(1);
            let row = bounds(cx, &format!("row-{last}"));
            point(row.center().x, row.bottom() + px(40.))
        }
    }
}

/// Presses the left button on `from` and moves to `to` without letting go: a
/// drag that is still in the air.
fn grab(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, from: Target<'_>, to: Target<'_>) {
    let from = point_of(cx, workspace, from);
    let to = point_of(cx, workspace, to);
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::default());
    repaint(cx);
}

/// Lets go of a drag wherever the pointer is.
fn let_go(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, at: Target<'_>) {
    let at = point_of(cx, workspace, at);
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
    repaint(cx);
}

/// A whole drag of the row `from` onto `to`.
fn drag_row(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, from: &str, to: Target<'_>) {
    grab(cx, workspace, Target::Row(from), to);
    let_go(cx, workspace, to);
}

/// Where a drag that is in the air would land, as the sidebar sees it: `None`
/// for no target at all, then `None` for the vault root.
fn drop_target(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<Option<String>> {
    cx.read(|app| {
        let sidebar = workspace.read(app).sidebar_for_test();
        sidebar.read(app).drop_for_test()
    })
}

/// A launch that opens one note.
fn opened(fixture: &Fixture, open: &str) -> Launch {
    Launch { open: vec![open.to_owned()], ..opening(fixture) }
}

#[gpui::test]
fn a_note_dropped_onto_a_folder_moves_there_and_its_links_follow(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "[[a]]"), ("docs/c.md", "three")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);
    assert_eq!(rows(cx, &workspace), ["docs", "a.md", "b.md"]);

    drag_row(cx, &workspace, "a.md", Target::Row("docs"));

    assert_eq!(disk(&fixture, "docs/a.md"), "one");
    assert!(!fixture.root.join("a.md").exists());
    // The folder the note went into is open, and shows it.
    assert_eq!(rows(cx, &workspace), ["docs", "docs/a.md", "docs/c.md", "b.md"]);
    assert_eq!(status(cx, &workspace), None);

    // A link from another note still finds it.
    click(cx, &row_of(cx, &workspace, "docs/a.md"));
    repaint(cx);
    assert_eq!(backlinks(cx, &workspace), ["b"]);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("docs/a.md"));
}

#[gpui::test]
fn a_moved_note_that_was_open_keeps_its_text_and_saves_to_the_new_place(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("docs/c.md", "three")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture, "a.md"));
    let workspace = workspace(cx, &root);
    repaint(cx);
    cx.simulate_input("!");
    repaint(cx);
    let typed = text(cx, &workspace).expect("a note tab");
    assert_eq!(tabs(cx, &workspace), [("a".to_owned(), true)]);

    drag_row(cx, &workspace, "a.md", Target::Row("docs"));

    assert_eq!(active_path(cx, &workspace).as_deref(), Some("docs/a.md"));
    assert_eq!(text(cx, &workspace).as_deref(), Some(typed.as_str()), "the tab kept its text");
    assert_eq!(tabs(cx, &workspace), [("a".to_owned(), false)], "the move wrote the note first");
    assert_eq!(disk(&fixture, "docs/a.md"), typed);

    click(cx, "tab-0-label");
    repaint(cx);
    cx.simulate_input("?");
    repaint(cx);
    let edited = text(cx, &workspace).expect("a note tab");
    assert_ne!(edited, typed, "typing reached the moved note");
    cx.simulate_keystrokes("secondary-s");
    repaint(cx);
    assert_eq!(disk(&fixture, "docs/a.md"), edited);
    assert!(!fixture.root.join("a.md").exists());
}

#[gpui::test]
fn a_folder_dropped_into_a_folder_takes_its_files_and_their_tabs_along(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("notes/a.md", "one"), ("docs/c.md", "three")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture, "notes/a.md"));
    let workspace = workspace(cx, &root);
    repaint(cx);
    assert_eq!(rows(cx, &workspace), ["docs", "notes", "notes/a.md"]);

    drag_row(cx, &workspace, "notes", Target::Row("docs"));

    assert_eq!(disk(&fixture, "docs/notes/a.md"), "one");
    assert!(!fixture.root.join("notes").exists());
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("docs/notes/a.md"));
    assert_eq!(titles(cx, &workspace), ["a"]);
    assert_eq!(text(cx, &workspace), Some("one".to_owned()));
    let shown = rows(cx, &workspace);
    assert!(shown.contains(&"docs/notes/a.md".to_owned()), "{shown:?}");
    assert_eq!(status(cx, &workspace), None);
}

#[gpui::test]
fn a_note_dropped_onto_a_note_goes_into_that_note_s_folder(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("docs/c.md", "three")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);
    click(cx, &row_of(cx, &workspace, "docs"));
    repaint(cx);

    drag_row(cx, &workspace, "a.md", Target::Row("docs/c.md"));

    assert_eq!(disk(&fixture, "docs/a.md"), "one");
    assert!(!fixture.root.join("a.md").exists());
}

#[gpui::test]
fn a_note_dropped_on_the_empty_space_goes_back_to_the_vault_root(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("docs/a.md", "one")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);
    click(cx, &row_of(cx, &workspace, "docs"));
    repaint(cx);
    assert_eq!(rows(cx, &workspace), ["docs", "docs/a.md"]);

    drag_row(cx, &workspace, "docs/a.md", Target::Empty);

    assert_eq!(disk(&fixture, "a.md"), "one");
    assert!(!fixture.root.join("docs/a.md").exists());
    assert_eq!(rows(cx, &workspace), ["docs", "a.md"]);
    assert_eq!(status(cx, &workspace), None);
}

#[gpui::test]
fn a_folder_that_holds_the_drop_or_already_holds_the_row_takes_nothing(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("notes/a.md", "one"), ("notes/deep/b.md", "two"), ("docs/c.md", "three")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);
    click(cx, &row_of(cx, &workspace, "notes"));
    repaint(cx);

    // A folder onto itself.
    let before = rows(cx, &workspace);
    let itself = bounds(cx, &row_of(cx, &workspace, "notes")).center();
    grab(cx, &workspace, Target::At(itself), Target::At(point(itself.x + px(20.), itself.y)));
    assert_eq!(drop_target(cx, &workspace), None);
    let_go(cx, &workspace, Target::At(point(itself.x + px(20.), itself.y)));
    assert_eq!(rows(cx, &workspace), before);
    assert_eq!(status(cx, &workspace), None);

    // A folder into what is inside it.
    click(cx, &row_of(cx, &workspace, "notes/deep"));
    repaint(cx);
    let before = rows(cx, &workspace);
    drag_row(cx, &workspace, "notes", Target::Row("notes/deep"));
    assert_eq!(rows(cx, &workspace), before);
    assert_eq!(status(cx, &workspace), None);

    // A note onto the folder it is already in.
    drag_row(cx, &workspace, "notes/a.md", Target::Row("notes"));
    assert_eq!(rows(cx, &workspace), before);
    assert_eq!(status(cx, &workspace), None);

    assert_eq!(disk(&fixture, "notes/a.md"), "one");
    assert_eq!(disk(&fixture, "notes/deep/b.md"), "two");
    assert!(!fixture.root.join("notes/notes").exists());
}

#[gpui::test]
fn a_name_that_is_taken_stops_the_move_and_says_so(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("docs/a.md", "other")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    drag_row(cx, &workspace, "a.md", Target::Row("docs"));

    assert_eq!(disk(&fixture, "a.md"), "one");
    assert_eq!(disk(&fixture, "docs/a.md"), "other");
    let said = status(cx, &workspace).expect("the status bar says why");
    assert!(said.contains("already exists in"), "{said}");
}

#[gpui::test]
fn a_press_of_two_pixels_is_still_a_click(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    let at = point_of(cx, &workspace, Target::Row("a.md"));
    let near = point(at.x + px(2.), at.y);
    grab(cx, &workspace, Target::At(at), Target::At(near));
    assert_eq!(drop_target(cx, &workspace), None, "no drag yet");
    let_go(cx, &workspace, Target::At(near));

    assert_eq!(active_path(cx, &workspace).as_deref(), Some("a.md"), "the click opened the note");
    assert_eq!(disk(&fixture, "a.md"), "one");
}

#[gpui::test]
fn escaping_ends_the_drag_without_moving_anything(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("docs/c.md", "three")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    grab(cx, &workspace, Target::Row("a.md"), Target::Row("docs"));
    assert_eq!(drop_target(cx, &workspace), Some(Some("docs".to_owned())));

    cx.simulate_keystrokes("escape");
    repaint(cx);
    assert_eq!(drop_target(cx, &workspace), None);
    let_go(cx, &workspace, Target::Row("docs"));
    assert_eq!(disk(&fixture, "a.md"), "one");
    assert_eq!(rows(cx, &workspace), ["docs", "a.md"]);
}

#[gpui::test]
fn a_drag_shows_where_it_would_land(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("docs/c.md", "three")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    click(cx, &row_of(cx, &workspace, "docs"));
    repaint(cx);

    // Nothing is on offer without a drag.
    assert_eq!(drop_target(cx, &workspace), None);

    grab(cx, &workspace, Target::Row("docs/c.md"), Target::Row("a.md"));
    assert_eq!(drop_target(cx, &workspace), Some(None), "a note row is its folder, the root");

    // The empty space below the rows is the vault root too.
    let empty = point_of(cx, &workspace, Target::Empty);
    cx.simulate_mouse_move(empty, Some(MouseButton::Left), Modifiers::default());
    repaint(cx);
    assert_eq!(drop_target(cx, &workspace), Some(None));

    let_go(cx, &workspace, Target::Empty);
    assert_eq!(active_path(cx, &workspace), None, "a drag does not open the note");
}

#[gpui::test]
fn a_closed_folder_under_a_drag_opens_after_six_hundred_milliseconds(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("docs/c.md", "three")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);
    assert_eq!(rows(cx, &workspace), ["docs", "a.md"]);

    grab(cx, &workspace, Target::Row("a.md"), Target::Row("docs"));
    advance(cx, 590);
    assert_eq!(rows(cx, &workspace), ["docs", "a.md"], "not before 600 ms");

    advance(cx, 40);
    assert_eq!(rows(cx, &workspace), ["docs", "docs/c.md", "a.md"], "the folder opened under the drag");

    // The drag still lands where the pointer is.
    assert_eq!(drop_target(cx, &workspace), Some(Some("docs".to_owned())));
    let_go(cx, &workspace, Target::Row("docs"));
    assert_eq!(disk(&fixture, "docs/a.md"), "one");
}

#[gpui::test]
fn a_release_outside_the_tree_moves_nothing(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("docs/c.md", "three")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    let from = point_of(cx, &workspace, Target::Row("a.md"));
    let outside = point(bounds(cx, "document").center().x, from.y);
    grab(cx, &workspace, Target::At(from), Target::At(outside));
    let_go(cx, &workspace, Target::At(outside));

    assert_eq!(disk(&fixture, "a.md"), "one");
    assert_eq!(rows(cx, &workspace), ["docs", "a.md"]);
    assert_eq!(active_path(cx, &workspace), None);
}

#[gpui::test]
fn a_row_being_renamed_does_not_start_a_drag(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("docs/c.md", "three")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);

    right_click(cx, &row_of(cx, &workspace, "a.md"));
    click(cx, "menu-item-0");
    repaint(cx);

    // The row is a field now: a press on it starts no drag.
    grab(cx, &workspace, Target::Row("a.md"), Target::Row("docs"));
    assert_eq!(drop_target(cx, &workspace), None);
    let_go(cx, &workspace, Target::Row("docs"));

    assert_eq!(disk(&fixture, "a.md"), "one");
    assert_eq!(rows(cx, &workspace), ["docs", "a.md"]);
    assert_eq!(path("a.md").as_str(), "a.md");
}
