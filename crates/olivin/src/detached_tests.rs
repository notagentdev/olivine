//! Headless tests of a tab moved into a window of its own: a real window, a simulated pointer and the
//! command that detaches, on a vault in a temporary folder.

use gpui::{
    AnyWindowHandle, Entity, Focusable, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px, size,
};

use super::Workspace;
use super::detached::DetachedWindow;
use crate::keys;
use crate::root::Launch;
use crate::ui_tests::{
    Fixture, active_path, bounds, click, opening, repaint, right_click, row_of, start, text, workspace,
};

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

/// The windows of the app, in the order gpui keeps them.
fn windows(cx: &TestAppContext) -> Vec<AnyWindowHandle> {
    cx.read(|app| app.windows())
}

fn groups(cx: &TestAppContext, ws: &Entity<Workspace>, expected: &[&[&str]]) {
    let (_, tabs) = ws.read_with(cx, |ws, _| ws.groups_for_test());
    assert_eq!(tabs, expected);
}

/// Detaches the active tab with the command and answers the window it got.
fn detach(cx: &mut VisualTestContext) -> AnyWindowHandle {
    let known = windows(cx);
    cx.dispatch_action(keys::DetachTab);
    repaint(cx);
    let open = windows(cx);
    assert_eq!(open.len(), known.len() + 1, "the tab did not get a window of its own");
    open.into_iter().find(|window| !known.contains(window)).expect("the new window is the one that was not there")
}

fn close(cx: &mut VisualTestContext, window: AnyWindowHandle) {
    window.update(cx, |_, window, _| window.remove_window()).expect("the window closes");
    repaint(cx);
}

/// The path of the tab that is away in a window of its own.
fn detached_path(cx: &TestAppContext, ws: &Entity<Workspace>) -> Option<String> {
    ws.read_with(cx, |ws, _| {
        ws.tabs
            .iter()
            .find(|tab| tab.detached.is_some())
            .and_then(|tab| tab.path().map(|path| path.as_str().to_owned()))
    })
}

/// How many tabs hold the file called `name`.
fn tabs_of(cx: &TestAppContext, ws: &Entity<Workspace>, name: &str) -> usize {
    ws.read_with(cx, |ws, _| ws.tabs.iter().filter(|tab| tab.path().is_some_and(|path| path.as_str() == name)).count())
}

/// Chooses "Open in new window" in the menu of the file tree row of `name`, and answers the window it opened.
fn open_from_tree(cx: &mut VisualTestContext, ws: &Entity<Workspace>, name: &str) -> AnyWindowHandle {
    let known = windows(cx);
    right_click(cx, &row_of(cx, ws, name));
    let sidebar = ws.read_with(cx, |ws, _| ws.sidebar.clone());
    let labels = sidebar.read_with(cx, |sidebar, _| sidebar.menu_for_test());
    let at = labels.iter().position(|label| *label == "Open in new window").expect("the file menu offers a window");
    click(cx, &format!("menu-item-{at}"));
    repaint(cx);
    let open = windows(cx);
    assert_eq!(open.len(), known.len() + 1, "the note did not get a window of its own");
    open.into_iter().find(|window| !known.contains(window)).expect("the new window is the one that was not there")
}

#[gpui::test]
fn a_detached_tab_keeps_its_text_and_leaves_its_group(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    click(cx, "tab-0-label");
    cx.simulate_input("!");
    repaint(cx);
    groups(cx, &ws, &[&["a", "b"]]);
    assert_eq!(text(cx, &ws).as_deref(), Some("!one"));

    let window = detach(cx);

    assert!(window.downcast::<DetachedWindow>().is_some(), "the new window shows a detached tab");
    assert_eq!(ws.read_with(cx, |ws, _| ws.detached.count()), 1, "the workspace holds the tab away");
    groups(cx, &ws, &[&["b"]]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"), "the group shows the tab after the one that left");
    let held =
        ws.read_with(cx, |ws, app| ws.tabs.iter().find(|tab| tab.detached.is_some()).and_then(|tab| tab.document(app)));
    assert_eq!(held, Some(Ok("!one".to_string())), "the tab kept its text");
}

#[gpui::test]
fn closing_the_window_of_a_detached_tab_puts_it_back_where_it_left(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b", "c"]);
    click(cx, "tab-1-label");
    repaint(cx);
    cx.simulate_input("!");
    repaint(cx);

    let window = detach(cx);
    groups(cx, &ws, &[&["a", "c"]]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("c.md"));

    close(cx, window);

    assert_eq!(windows(cx).len(), 1, "the window is gone");
    assert_eq!(ws.read_with(cx, |ws, _| ws.detached.count()), 0, "the tab is back");
    groups(cx, &ws, &[&["a", "b", "c"]]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"), "the tab is shown again");
    assert_eq!(text(cx, &ws).as_deref(), Some("!two"), "with the text it had");
}

#[gpui::test]
fn closing_the_parent_saves_edits_in_a_detached_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    click(cx, "tab-0-label");
    cx.simulate_input("!");
    repaint(cx);
    let child = detach(cx);
    assert_eq!(detached_path(cx, &ws).as_deref(), Some("a.md"));
    let weak = ws.downgrade();
    let editor = ws.read_with(cx, |ws, _| {
        ws.tabs
            .iter()
            .find_map(|tab| match &tab.kind {
                super::TabKind::Note(editor) if tab.detached.is_some() => Some(editor.clone()),
                _ => None,
            })
            .expect("the detached editor")
    });
    drop(ws);

    assert!(cx.simulate_close(), "the parent can close after saving");
    assert_eq!(crate::ui_tests::disk(&fixture, "a.md"), "!one");
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert!(windows(cx).contains(&child), "the detached window is still open");
    assert!(weak.upgrade().is_some(), "the detached window keeps its workspace alive");
    let mut child_cx = VisualTestContext::from_window(child, cx);
    child_cx.update(|window, app| window.focus(&editor.read(app).focus_handle(app)));
    repaint(&mut child_cx);
    child_cx.simulate_input("?");
    repaint(&mut child_cx);
    assert!(child_cx.simulate_close(), "the detached note can save and close");
    assert!(crate::ui_tests::disk(&fixture, "a.md").contains('?'), "edits after the parent closes are saved");
}

#[gpui::test]
fn detached_note_saves_after_parent_returns_to_picker(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (root, cx) = start(cx, &fixture, Launch { open: vec!["a.md".to_owned()], ..opening(&fixture) });
    repaint(cx);
    let ws = workspace(cx, &root);
    let child = detach(cx);
    let editor = ws.read_with(cx, |ws, _| {
        ws.tabs
            .iter()
            .find_map(|tab| match &tab.kind {
                super::TabKind::Note(editor) if tab.detached.is_some() => Some(editor.clone()),
                _ => None,
            })
            .expect("the detached editor")
    });
    root.update_in(cx, |root, window, cx| root.show_picker_for_test(window, cx));
    repaint(cx);
    let mut child_cx = VisualTestContext::from_window(child, cx);
    child_cx.update(|window, app| window.focus(&editor.read(app).focus_handle(app)));
    repaint(&mut child_cx);
    child_cx.simulate_input("?");
    repaint(&mut child_cx);
    assert!(child_cx.simulate_close(), "the orphan can save and close");
    assert!(crate::ui_tests::disk(&fixture, "a.md").contains('?'));
}

#[gpui::test]
fn escape_gives_the_drag_up_and_no_window_opens(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);

    let start = bounds(cx, "tab-0-label").center();
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    repaint(cx);
    let over = bounds(cx, "row-0").center();
    cx.simulate_mouse_move(over, Some(MouseButton::Left), Modifiers::default());
    repaint(cx);
    cx.simulate_keystrokes("escape");
    repaint(cx);

    // Let go over the title bar, where a live drag would take the tab into a window of its own.
    let outside = point(over.x, px(-20.));
    cx.simulate_mouse_move(outside, Some(MouseButton::Left), Modifiers::default());
    cx.simulate_mouse_up(outside, MouseButton::Left, Modifiers::default());
    repaint(cx);

    assert_eq!(windows(cx).len(), 1, "a tab cancelled with escape gets no window");
    groups(cx, &ws, &[&["a", "b"]]);
}

#[gpui::test]
fn a_tab_let_go_outside_the_window_gets_a_window_of_its_own(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);

    let start = bounds(cx, "tab-1-label").center();
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    repaint(cx);
    let over = bounds(cx, "row-0").center();
    cx.simulate_mouse_move(over, Some(MouseButton::Left), Modifiers::default());
    repaint(cx);
    let outside = point(over.x, px(-20.));
    cx.simulate_mouse_move(outside, Some(MouseButton::Left), Modifiers::default());
    cx.simulate_mouse_up(outside, MouseButton::Left, Modifiers::default());
    repaint(cx);

    assert_eq!(windows(cx).len(), 2, "the tab was let go outside the window");
    assert_eq!(ws.read_with(cx, |ws, _| ws.detached.count()), 1);
    groups(cx, &ws, &[&["a"]]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
}

#[gpui::test]
fn a_note_of_the_file_tree_opens_in_a_window_of_its_own(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, cx) = open(cx, &fixture, &["a"]);
    cx.simulate_input("!");
    repaint(cx);
    assert_eq!(text(cx, &ws).as_deref(), Some("!one"), "an edit that is not written yet");

    let window = open_from_tree(cx, &ws, "b.md");

    assert!(window.downcast::<DetachedWindow>().is_some(), "the new window shows a detached tab");
    assert_eq!(detached_path(cx, &ws).as_deref(), Some("b.md"), "the note the menu was used on");
    assert_eq!(tabs_of(cx, &ws, "b.md"), 1, "one tab of the note, no copy");
    groups(cx, &ws, &[&["a"]]);
    assert_eq!(text(cx, &ws).as_deref(), Some("!one"), "the note that stayed kept its edit");

    close(cx, window);

    assert_eq!(windows(cx).len(), 1);
    groups(cx, &ws, &[&["a", "b"]]);
    assert_eq!(tabs_of(cx, &ws, "b.md"), 1, "still no copy");
}

#[gpui::test]
fn a_note_already_open_moves_into_its_window_without_a_copy(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, cx) = open(cx, &fixture, &["a", "b"]);
    click(cx, "tab-0-label");
    repaint(cx);
    cx.simulate_input("!");
    repaint(cx);
    assert_eq!(text(cx, &ws).as_deref(), Some("!one"));

    let window = open_from_tree(cx, &ws, "a.md");

    assert!(window.downcast::<DetachedWindow>().is_some());
    assert_eq!(detached_path(cx, &ws).as_deref(), Some("a.md"), "the tab moved, it was not opened again");
    assert_eq!(tabs_of(cx, &ws, "a.md"), 1, "no second copy of the note");
    groups(cx, &ws, &[&["b"]]);
    assert_eq!(text(cx, &ws).as_deref(), Some("two"), "the note left the window it was in");
    let held =
        ws.read_with(cx, |ws, app| ws.tabs.iter().find(|tab| tab.detached.is_some()).and_then(|tab| tab.document(app)));
    assert_eq!(held, Some(Ok("!one".to_string())), "the window shows the note with its edit");

    close(cx, window);

    assert_eq!(windows(cx).len(), 1);
    groups(cx, &ws, &[&["a", "b"]]);
    assert_eq!(text(cx, &ws).as_deref(), Some("!one"), "the tab comes back with its edit");
}

#[gpui::test]
fn the_tree_loads_a_restored_tab_before_detaching_it(cx: &mut TestAppContext) {
    let saved = serde_json::json!({
        "groups": [{"share": 1., "column": 0, "height": 1., "tabs": ["a.md", "b.md"], "active": 1}],
        "focused": 0, "sidebar_width": 260., "links_width": 240., "links_shown": true, "right_tab": "links"
    });
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), (".olivin/workspace.json", &saved.to_string())]);
    let (ws, cx) = open(cx, &fixture, &[]);
    assert_eq!(ws.read_with(cx, |ws, _| ws.view_titles_for_test()), ["b"]);

    let window = open_from_tree(cx, &ws, "a.md");
    assert_eq!(tabs_of(cx, &ws, "a.md"), 1);
    let held =
        ws.read_with(cx, |ws, app| ws.tabs.iter().find(|tab| tab.detached.is_some()).and_then(|tab| tab.document(app)));
    assert_eq!(held, Some(Ok("one".to_owned())));
    assert_eq!(text(cx, &ws).as_deref(), Some("two"));
    close(cx, window);
    groups(cx, &ws, &[&["a", "b"]]);
}

#[gpui::test]
fn detached_windows_remember_their_own_size_without_changing_the_main_window(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let (ws, view) = open(cx, &fixture, &["a", "b"]);
    ws.update(view, |ws, cx| ws.set_settings_file(fixture.dir.path().join("settings.json"), cx));
    let child = detach(view);
    let resized = size(px(760.), px(510.));
    view.simulate_window_resize(child, resized);
    repaint(view);
    close(view, child);
    assert!(!fixture.dir.path().join("window.json").exists());
    let reopened = detach(view);
    let restored = reopened.update(view, |_, window, _| window.viewport_size()).unwrap();
    assert_eq!(restored, resized);
    assert_eq!(view.update(|window, _| window.viewport_size()), size(px(1260.), px(800.)));
}
