//! Headless tests of the links panel: a real window, laid out and clicked, the
//! way a user does it.

use gpui::{AnyView, Entity, Modifiers, ScrollStrategy, TestAppContext, VisualTestContext, point, px, size};
use olivin_core::VaultPath;

use super::*;

const WIDTH: f32 = 300.0;
const HEIGHT: f32 = 600.0;

/// A panel in its own window, bound and drawn once.
fn open(cx: &mut TestAppContext) -> (Entity<LinksPanel>, &mut VisualTestContext) {
    cx.update(olivin_ui::init);
    let (panel, cx) = cx.add_window_view(|_, cx| LinksPanel::new(cx));
    cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
    draw(&panel, cx);
    (panel, cx)
}

/// Draws one frame; the panel is the whole window.
fn draw(panel: &Entity<LinksPanel>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.0), px(0.0)), size(px(WIDTH), px(HEIGHT)), |_, _| AnyView::from(panel.clone()));
}

/// Repaints, which is where deferred effects reach subscribers.
fn repaint(cx: &mut VisualTestContext) {
    cx.update(|_, _| {});
    cx.run_until_parked();
}

fn path(rel: &str) -> VaultPath {
    VaultPath::new(rel).expect("a vault path")
}

/// The panel showing one note with one link each way.
fn two_rows(panel: &Entity<LinksPanel>, cx: &mut TestAppContext) {
    panel.update(cx, |panel, cx| {
        panel.set_links(Some(path("notes/open.md")), vec![path("notes/alpha.md")], vec![path("beta.md")], cx);
    });
}

fn click(cx: &mut VisualTestContext, key: &str) {
    let selector: &'static str = Box::leak(key.to_string().into_boxed_str());
    let center = cx.debug_bounds(selector).unwrap_or_else(|| panic!("no element called {key:?}")).center();
    cx.simulate_click(center, Modifiers::none());
    repaint(cx);
}

/// Whether the panel draws the element `key`.
fn drawn(cx: &mut VisualTestContext, key: &str) -> bool {
    let selector: &'static str = Box::leak(key.to_string().into_boxed_str());
    cx.debug_bounds(selector).is_some()
}

#[gpui::test]
fn the_headings_name_the_two_lists(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    two_rows(&panel, cx);

    let (backlinks, outgoing) = panel.read_with(cx, |panel, _| panel.headings_for_test());
    assert_eq!(backlinks, "Linked mentions (1)", "the first list is named and counted");
    assert_eq!(outgoing, "Outgoing links (1)", "so is the second");
}

#[gpui::test]
fn a_heading_folds_its_rows_away_and_unfolds_them_again(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    two_rows(&panel, cx);
    draw(&panel, cx);
    assert!(drawn(cx, "backlinks-0"), "the linked mentions are shown at first");
    assert!(drawn(cx, "links-0"), "so are the outgoing links");

    click(cx, "backlinks-heading");
    draw(&panel, cx);
    assert!(panel.read_with(cx, |panel, _| panel.backlinks_folded), "clicking the heading folds its rows away");
    assert!(drawn(cx, "backlinks-heading"), "the heading stays");
    assert!(!panel.read_with(cx, |panel, _| panel.outgoing_folded), "the other list is untouched");

    click(cx, "backlinks-heading");
    draw(&panel, cx);
    assert!(!panel.read_with(cx, |panel, _| panel.backlinks_folded), "clicking it again unfolds them");
    assert!(drawn(cx, "backlinks-0"), "and its rows are back");

    click(cx, "links-heading");
    draw(&panel, cx);
    assert!(panel.read_with(cx, |panel, _| panel.outgoing_folded), "the outgoing links fold too");
}

#[gpui::test]
fn many_backlinks_scroll_in_their_list(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    let backlinks = (0..60).map(|number| path(&format!("notes/{number}.md"))).collect();
    panel.update(cx, |panel, cx| panel.set_links(Some(path("notes/open.md")), backlinks, vec![], cx));
    draw(&panel, cx);

    panel.update(cx, |panel, _| panel.backlinks_scroll.scroll_to_item(59, ScrollStrategy::Top));
    draw(&panel, cx);
    let offset = panel.read_with(cx, |panel, _| panel.backlinks_scroll.0.borrow().base_handle.offset().y);
    assert!(offset < px(0.0), "a long list of backlinks scrolls down");
    assert!(drawn(cx, "backlinks-59"), "the last row is drawn after scrolling to it");
}

#[gpui::test]
fn without_a_note_there_are_no_headings(cx: &mut TestAppContext) {
    let (_, cx) = open(cx);
    assert!(drawn(cx, "no-note"), "no note open says so");
    assert!(!drawn(cx, "backlinks-heading"), "and there is nothing to head");
}
