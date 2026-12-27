//! Headless tests of the width of a tab: a real window with a simulated pointer, made narrower so that the tabs of
//! a strip must give way.

use gpui::{Bounds, Entity, Pixels, SharedString, TestAppContext, VisualTestContext, px, size};

use crate::root::Launch;
use crate::settings::WindowFrame;
use crate::tabs::{DrawnTabTitles, MIN_WIDTH};
use crate::title_bar::{Platform, TitleBar};
use crate::title_bar_tests::start;
use crate::ui_tests::{Fixture, active_path, bounds, click, opening, repaint, titles, workspace};
use crate::workspace::Workspace;

const LONG: [&str; 4] =
    ["a-note-with-a-long-name", "another-note-with-a-long-name", "a-third-long-note-name", "one-more-long-name"];

/// A vault with the long note names, so that a tab is wide by itself.
fn fixture() -> Fixture {
    let files: Vec<String> = LONG.iter().map(|name| format!("{name}.md")).collect();
    Fixture::new(&files.iter().map(|name| (name.as_str(), "one")).collect::<Vec<_>>())
}

fn open<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    files: &[&str],
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let launch = Launch { open: files.iter().map(|name| format!("{name}.md")).collect(), ..opening(fixture) };
    // One title bar on every system: the window buttons of Windows would take room from the tabs.
    let (root, cx) = start(cx, fixture, launch, TitleBar::new(Platform::Mac, WindowFrame::Custom));
    cx.simulate_resize(size(px(1260.), px(800.)));
    repaint(cx);
    (workspace(cx, &root), cx)
}

fn resize(cx: &mut VisualTestContext, width: f32) {
    cx.simulate_resize(size(px(width), px(800.)));
    repaint(cx);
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

fn tab(cx: &mut VisualTestContext, group: Option<usize>, index: usize) -> Bounds<Pixels> {
    let name = match group {
        Some(group) => format!("group-{group}-tab-{index}"),
        None => format!("tab-{index}"),
    };
    bounds(cx, &name)
}

/// The tabs of a strip; each of them must lie inside the strip and left of the new tab button.
fn tabs_inside(cx: &mut VisualTestContext, group: Option<usize>, count: usize) -> Vec<Bounds<Pixels>> {
    let (strip, button) = match group {
        Some(group) => (bounds(cx, &format!("group-{group}-strip")), bounds(cx, &format!("group-{group}-new-tab"))),
        None => (bounds(cx, "group-0-strip"), bounds(cx, "new-tab")),
    };
    let tabs: Vec<Bounds<Pixels>> = (0..count).map(|index| tab(cx, group, index)).collect();
    for now in &tabs {
        assert!(strip.left() <= now.left() && now.right() <= strip.right(), "{now:?} is outside {strip:?}");
        assert!(now.right() <= button.left(), "{now:?} runs under the new tab button");
    }
    tabs
}

#[gpui::test]
fn tabs_give_way_down_to_the_least_width_and_take_the_place_back(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (ws, cx) = open(cx, &fixture, &[LONG[0], LONG[1], LONG[2]]);
    let first = tabs_inside(cx, None, 3);
    assert!(first.iter().all(|tab| tab.size.width > px(MIN_WIDTH)), "{first:?}");

    // Too little room, but enough for every tab at the least width: each one gives way.
    resize(cx, 1000.);
    for (was, now) in first.iter().zip(tabs_inside(cx, None, 3)) {
        assert!(now.size.width < was.size.width, "{now:?} is not narrower than {was:?}");
        assert!(now.size.width >= px(MIN_WIDTH), "{now:?} is under the least width");
    }

    // Wide again: the tabs have their first widths.
    resize(cx, 1260.);
    for (index, was) in first.iter().enumerate() {
        assert_eq!(tab(cx, None, index), *was, "tab {index}");
    }

    // Too little room even at the least width: the strip scrolls and shows the active tab. The first tab is
    // made active first, so that the two steps below end on the last one.
    click(cx, "tab-0-label");
    repaint(cx);
    resize(cx, 700.);
    for index in 0..3 {
        assert_eq!(tab(cx, None, index).size.width, px(MIN_WIDTH), "tab {index}");
    }
    keys(cx, "secondary-alt-right");
    keys(cx, "secondary-alt-right");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a-third-long-note-name.md"));
    let strip = bounds(cx, "group-0-strip");
    let last = tab(cx, None, 2);
    assert!(strip.left() <= last.left() && last.right() <= strip.right(), "{last:?} is outside {strip:?}");
}

fn drawn_title(cx: &mut VisualTestContext, index: usize) -> SharedString {
    let (text, drawn) = cx.update(|_, app| app.global_mut::<DrawnTabTitles>().0.remove(&index).unwrap());
    let tab = tab(cx, None, index);
    let close = bounds(cx, &format!("tab-{index}-close"));
    assert!(tab.left() <= drawn.left() && drawn.right() <= close.left(), "{text:?} at {drawn:?} in {tab:?}");
    assert!(tab.top() <= drawn.top() && drawn.bottom() <= tab.bottom());
    text
}

#[gpui::test]
fn narrowed_tabs_draw_an_ellipsis_and_recover_the_full_title(cx: &mut TestAppContext) {
    cx.set_global(DrawnTabTitles::default());
    // Leave room for the file icon at the widest and narrowest tab sizes.
    let mut names: Vec<_> = (0..11).map(|i| format!("Long title {i:02}")).collect();
    names.push("A".to_string());
    let files: Vec<_> = names.iter().map(|name| format!("{name}.md")).collect();
    let fixture = Fixture::new(&files.iter().map(|name| (name.as_str(), "one")).collect::<Vec<_>>());
    let (_, cx) = open(cx, &fixture, &names.iter().map(String::as_str).collect::<Vec<_>>());

    resize(cx, 3000.);
    let wide = tabs_inside(cx, None, names.len());
    assert_eq!(drawn_title(cx, 0).as_ref(), names[0]);
    assert_eq!(drawn_title(cx, names.len() - 1).as_ref(), "A");

    resize(cx, 1760.);
    let narrow = tabs_inside(cx, None, names.len());
    assert!(narrow[0].size.width < wide[0].size.width);
    let drawn = drawn_title(cx, 0);
    let prefix = drawn.strip_suffix('…').expect("the drawn title ends with an ellipsis");
    assert!(!prefix.is_empty() && names[0].starts_with(prefix));
    assert_eq!(drawn_title(cx, names.len() - 1).as_ref(), "A");

    resize(cx, 3000.);
    assert_eq!(drawn_title(cx, 0).as_ref(), names[0]);
}

#[gpui::test]
fn a_click_on_a_narrowed_tab_activates_it_and_its_close_button_closes_it(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (ws, cx) = open(cx, &fixture, &[LONG[0], LONG[1], LONG[2]]);
    resize(cx, 900.);
    tabs_inside(cx, None, 3);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a-third-long-note-name.md"));

    click(cx, "tab-0-label");
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a-note-with-a-long-name.md"));

    // A pinned tab gives way by the same rule.
    let narrowed = tabs_inside(cx, None, 3);
    command(cx, "Toggle pin of the tab");
    let pinned = tabs_inside(cx, None, 3);
    assert!((pinned[2].right() - narrowed[2].right()).abs() < px(1.), "{pinned:?}");

    click(cx, "tab-1-close");
    repaint(cx);
    assert_eq!(titles(cx, &ws), [LONG[0], LONG[2]]);
    tabs_inside(cx, None, 2);
}

#[gpui::test]
fn two_strips_side_by_side_give_way_each_in_its_own_group(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (ws, cx) = open(cx, &fixture, &[LONG[0], LONG[1], LONG[2], LONG[3]]);
    command(cx, "Move tab to the group on the right");
    command(cx, "Focus the group on the left");
    command(cx, "Move tab to the group on the right");
    assert_eq!(titles(cx, &ws), [LONG[0], LONG[1], LONG[3], LONG[2]]);
    let wide: Vec<Vec<Bounds<Pixels>>> = (0..2).map(|group| tabs_inside(cx, Some(group), 2)).collect();

    resize(cx, 1000.);
    for (group, was) in wide.iter().enumerate() {
        for (before, now) in was.iter().zip(tabs_inside(cx, Some(group), 2)) {
            assert!(now.size.width < before.size.width, "group {group}: {now:?} is not narrower than {before:?}");
            assert!(now.size.width >= px(MIN_WIDTH), "group {group}: {now:?} is under the least width");
        }
    }
}

#[gpui::test]
fn a_long_name_is_shown_whole_while_there_is_room(cx: &mut TestAppContext) {
    cx.set_global(DrawnTabTitles::default());
    let name = "a note with a name that is much longer than two hundred points of a tab can hold";
    let file = format!("{name}.md");
    let fixture = Fixture::new(&[(file.as_str(), "one")]);
    let (_, cx) = open(cx, &fixture, &[name]);
    resize(cx, 2000.);
    assert_eq!(drawn_title(cx, 0).as_ref(), name);
}

#[gpui::test]
fn a_long_name_gives_way_before_a_short_one(cx: &mut TestAppContext) {
    cx.set_global(DrawnTabTitles::default());
    let long = "a note with a name that is much longer than two hundred points of a tab can hold";
    let files = [format!("{long}.md"), "Prose.md".to_owned(), "Plan.md".to_owned()];
    let fixture = Fixture::new(&files.each_ref().map(|file| (file.as_str(), "one")));
    let (_, cx) = open(cx, &fixture, &[long, "Prose", "Plan"]);
    resize(cx, 1100.);
    tabs_inside(cx, None, 3);
    assert!(drawn_title(cx, 0).ends_with('…'));
    assert_eq!(drawn_title(cx, 1).as_ref(), "Prose");
    assert_eq!(drawn_title(cx, 2).as_ref(), "Plan");

    // Every tab is as wide as its name when there is room, and the rest of the strip stays free.
    resize(cx, 2400.);
    assert_eq!(drawn_title(cx, 0).as_ref(), long);
    let last = tab(cx, None, 2);
    assert!(last.size.width < px(120.), "{last:?}");
}
