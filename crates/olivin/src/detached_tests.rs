//! Headless tests of a tab moved into a window of its own: a real window, a simulated pointer and the
//! command that detaches, on a vault in a temporary folder.

use gpui::{AnyWindowHandle, Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px, size};

use super::Workspace;
use super::detached::DetachedWindow;
use crate::keys;
use crate::root::Launch;
use crate::ui_tests::{Fixture, active_path, bounds, click, opening, repaint, start, text, workspace};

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
