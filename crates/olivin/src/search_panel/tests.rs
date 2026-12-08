//! Headless tests of the search panel: a real window, laid out, clicked, typed
//! into and scrolled, the way a user does it.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{AnyView, Entity, Modifiers, Pixels, TestAppContext, VisualTestContext, point, px, size};
use olivin_index::{LineHit, SearchResult};

use super::*;

const WIDTH: f32 = 500.0;
const HEIGHT: f32 = 500.0;

/// A panel in its own window, bound and drawn once.
fn open(cx: &mut TestAppContext) -> (Entity<SearchPanel>, &mut VisualTestContext) {
    cx.update(|cx| {
        olivin_ui::init(cx);
        olivin_editor::init(cx);
        super::init(cx);
    });
    let (panel, cx) = cx.add_window_view(|_, cx| SearchPanel::new(cx));
    cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
    draw(&panel, cx);
    (panel, cx)
}

/// Draws one frame; the panel is the whole window.
fn draw(panel: &Entity<SearchPanel>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.0), px(0.0)), size(px(WIDTH), px(HEIGHT)), |_, _| AnyView::from(panel.clone()));
}

/// Repaints, which is where deferred effects (the events) reach subscribers.
fn repaint(cx: &mut VisualTestContext) {
    cx.update(|_, _| {});
    cx.run_until_parked();
}

fn set(panel: &Entity<SearchPanel>, cx: &mut TestAppContext, results: Vec<SearchResult>) {
    panel.update(cx, |panel, cx| panel.set_results(results, cx));
}

fn path(rel: &str) -> VaultPath {
    VaultPath::new(rel).expect("a vault path")
}

fn note(rel: &str, count: u32, lines: Vec<LineHit>) -> SearchResult {
    SearchResult { path: path(rel), name_match: false, count, lines }
}

/// The one range `matches` for a line that matches once.
fn one(range: Range<usize>) -> Vec<Range<usize>> {
    [range].into()
}

fn hit(text: &str, offset: usize, matches: Vec<Range<usize>>) -> LineHit {
    LineHit { line: 0, offset, text: text.to_owned(), matches }
}

fn rows(panel: &Entity<SearchPanel>, cx: &TestAppContext) -> Rc<Vec<Row>> {
    panel.read_with(cx, |panel, _| panel.rows.clone())
}

/// How many rows the list draws: the notes and the lines not folded away.
fn shown(panel: &Entity<SearchPanel>, cx: &TestAppContext) -> usize {
    panel.read_with(cx, |panel, _| panel.visible.len())
}

fn marked(panel: &Entity<SearchPanel>, cx: &TestAppContext) -> Option<usize> {
    panel.read_with(cx, |panel, _| panel.marked)
}

fn count(panel: &Entity<SearchPanel>, cx: &TestAppContext) -> Option<String> {
    panel.read_with(cx, |panel, cx| panel.count_for_test(cx))
}

/// How far down the list is scrolled: negative, as gpui keeps it.
fn scroll_y(panel: &Entity<SearchPanel>, cx: &TestAppContext) -> Pixels {
    panel.read_with(cx, |panel, _| panel.scroll.0.borrow().base_handle.offset().y)
}

/// Collects the events the panel emits.
fn events(panel: &Entity<SearchPanel>, cx: &mut TestAppContext) -> Rc<RefCell<Vec<SearchPanelEvent>>> {
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    cx.update(|app| {
        app.subscribe(panel, move |_, event: &SearchPanelEvent, _| sink.borrow_mut().push(event.clone())).detach()
    });
    log
}

/// Focuses the field and draws, which registers its input handler.
fn focus(panel: &Entity<SearchPanel>, cx: &mut VisualTestContext) {
    let handle = panel.read_with(cx, |panel, cx| panel.focus_handle(cx));
    cx.update(|window, _| window.focus(&handle));
    draw(panel, cx);
}

fn click(cx: &mut VisualTestContext, key: &str) {
    let selector: &'static str = Box::leak(key.to_string().into_boxed_str());
    let center = cx.debug_bounds(selector).unwrap_or_else(|| panic!("no element called {key:?}")).center();
    cx.simulate_click(center, Modifiers::none());
    repaint(cx);
}

/// Whether the list draws the row `key`.
fn drawn(cx: &mut VisualTestContext, key: &str) -> bool {
    let selector: &'static str = Box::leak(key.to_string().into_boxed_str());
    cx.debug_bounds(selector).is_some()
}

/// The text of `parts`, joined back to what the row shows.
fn joined(parts: &[(SharedString, bool)]) -> String {
    parts.iter().map(|(text, _)| text.to_string()).collect()
}

#[gpui::test]
fn rows_are_a_note_row_then_its_matching_lines(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    set(
        &panel,
        cx,
        vec![
            note("notes/alpha.md", 2, vec![hit("alpha one", 0, one(0..5)), hit("two alpha", 40, one(4..9))]),
            note("beta.md", 0, vec![]),
        ],
    );

    let rows = rows(&panel, cx);
    assert_eq!(rows.len(), 4, "one row per note and one per line hit");
    match &rows.first().expect("a row").kind {
        RowKind::Note { name, folder, count, .. } => {
            assert_eq!(name, "alpha", "the file name without its extension");
            assert_eq!(folder, "notes");
            assert_eq!(*count, 2);
        }
        RowKind::Line { .. } => panic!("the first row of a note is the note itself"),
    }
    assert_eq!(rows.first().expect("a row").offset, 0);
    for (index, offset, text) in [(1, 0, "alpha one"), (2, 40, "two alpha")] {
        let row = rows.get(index).expect("a row");
        assert_eq!(row.offset, offset, "a line row opens where its line starts");
        match &row.kind {
            RowKind::Line { parts } => assert_eq!(joined(parts), text),
            RowKind::Note { .. } => panic!("a line hit is a line row"),
        }
    }
    match &rows.get(3).expect("a row").kind {
        RowKind::Note { name, count, .. } => {
            assert_eq!(name, "beta", "a note without a line hit still has its row");
            assert_eq!(*count, 0);
        }
        RowKind::Line { .. } => panic!("a note with no lines is a note row"),
    }
}

#[gpui::test]
fn every_match_is_marked_and_the_text_is_all_there(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    // "日本" is six bytes: 0..6 and 24..30 of a thirty byte line.
    let text = "日本語のノートと日本";
    set(&panel, cx, vec![note("notes/jp.md", 2, vec![hit(text, 0, vec![0..6, 24..30])])]);

    let rows = rows(&panel, cx);
    let Some(RowKind::Line { parts }) = rows.get(1).map(|row| &row.kind) else {
        panic!("the second row is the line hit")
    };
    let marked: Vec<String> = parts.iter().filter(|(_, marked)| *marked).map(|(text, _)| text.to_string()).collect();
    assert_eq!(marked, ["日本", "日本"], "the matches are the marked parts");
    assert_eq!(joined(parts), text, "nothing is lost and no character is cut");
}

#[test]
fn a_bogus_range_never_cuts_a_character() {
    // Ranges that start or end inside 本 move to the nearest boundary, so the
    // parts still join back to the whole text.
    for (start, end) in [(1, 4), (4, 1), (0, 2), (2, 3), (5, 9)] {
        let range = start..end;
        let joined = joined(&parts("日本", std::slice::from_ref(&range)));
        assert_eq!(joined, "日本", "the parts join back for {range:?}");
    }
    let range = 0..4;
    assert_eq!(
        parts("日本", std::slice::from_ref(&range)),
        vec![(SharedString::from("日"), true), (SharedString::from("本"), false)],
        "the marked part is a whole character, not half of 本"
    );
}

#[gpui::test]
fn the_count_line_says_how_many_notes(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    assert_eq!(count(&panel, cx), None, "a blank text shows no count");

    set(&panel, cx, vec![note("a.md", 1, vec![])]);
    focus(&panel, cx);
    cx.simulate_input("a");
    repaint(cx);
    assert_eq!(count(&panel, cx), Some("1 note".to_owned()));

    set(&panel, cx, vec![note("a.md", 1, vec![]), note("b.md", 2, vec![])]);
    assert_eq!(count(&panel, cx), Some("2 notes".to_owned()));

    set(&panel, cx, vec![]);
    assert_eq!(count(&panel, cx), Some("No results".to_owned()));
}

#[gpui::test]
fn typing_tells_the_workspace_what_to_search(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    let events = events(&panel, cx);
    focus(&panel, cx);

    cx.simulate_input("a");
    repaint(cx);
    cx.simulate_input("b");
    repaint(cx);

    let queries: Vec<String> = events
        .borrow()
        .iter()
        .filter_map(|event| match event {
            SearchPanelEvent::Query(text) => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(queries, ["a", "ab"], "every change of the field is a query");
}

#[gpui::test]
fn clicking_a_row_opens_it_where_it_says(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    let events = events(&panel, cx);
    set(
        &panel,
        cx,
        vec![note("notes/alpha.md", 2, vec![hit("alpha one", 0, one(0..5)), hit("two alpha", 40, one(4..9))])],
    );
    draw(&panel, cx);

    click(cx, "search-row-2");
    assert_eq!(
        events.borrow().last(),
        Some(&SearchPanelEvent::Open { path: path("notes/alpha.md"), offset: 40 }),
        "a line row opens at its line"
    );

    click(cx, "search-row-0");
    assert_eq!(
        events.borrow().last(),
        Some(&SearchPanelEvent::Open { path: path("notes/alpha.md"), offset: 0 }),
        "a note row opens at the start of the note"
    );
}

#[gpui::test]
fn a_note_row_folds_its_lines_and_a_new_query_shows_them_again(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    let alpha = || note("notes/alpha.md", 2, vec![hit("alpha one", 0, one(0..5)), hit("two alpha", 40, one(4..9))]);
    set(&panel, cx, vec![alpha()]);
    draw(&panel, cx);
    assert_eq!(shown(&panel, cx), 3, "a note row and one row per matching line");
    assert!(drawn(cx, "search-row-2"), "the matching lines are drawn");

    click(cx, "search-row-0");
    draw(&panel, cx);
    assert_eq!(shown(&panel, cx), 1, "clicking a note row folds its lines away");
    assert!(drawn(cx, "search-row-0"), "the note row stays");

    click(cx, "search-row-0");
    draw(&panel, cx);
    assert_eq!(shown(&panel, cx), 3, "clicking it again unfolds them");
    assert!(drawn(cx, "search-row-2"));

    click(cx, "search-row-0");
    draw(&panel, cx);
    assert_eq!(shown(&panel, cx), 1, "a folded note stays folded");
    set(&panel, cx, vec![alpha()]);
    draw(&panel, cx);
    assert_eq!(shown(&panel, cx), 3, "a new query shows every line again");
}

#[gpui::test]
fn the_keys_move_the_mark_across_notes_and_lines(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    let events = events(&panel, cx);
    set(
        &panel,
        cx,
        vec![
            note("notes/alpha.md", 2, vec![hit("alpha one", 0, one(0..5)), hit("two alpha", 40, one(4..9))]),
            note("beta.md", 0, vec![]),
        ],
    );
    focus(&panel, cx);
    assert_eq!(marked(&panel, cx), Some(0), "new results mark the first row");

    cx.simulate_keystrokes("up");
    assert_eq!(marked(&panel, cx), Some(0), "the mark stops at the first row");
    cx.simulate_keystrokes("down down");
    assert_eq!(marked(&panel, cx), Some(2), "the mark walks into the lines of a note");
    cx.simulate_keystrokes("down down");
    assert_eq!(marked(&panel, cx), Some(3), "the mark stops at the last row");

    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(
        events.borrow().last(),
        Some(&SearchPanelEvent::Open { path: path("beta.md"), offset: 0 }),
        "enter opens the marked row"
    );
}

#[gpui::test]
fn escape_asks_for_the_panel_to_go_away(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    let events = events(&panel, cx);
    focus(&panel, cx);

    cx.simulate_keystrokes("escape");
    repaint(cx);

    assert_eq!(events.borrow().last(), Some(&SearchPanelEvent::Dismiss));
}

#[gpui::test]
fn new_results_mark_the_first_row_and_go_back_to_the_top(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);

    set(&panel, cx, (0..300).map(|number| note(&format!("notes/{number}.md"), 0, vec![])).collect());
    draw(&panel, cx);
    panel.update(cx, |panel, _| panel.scroll.scroll_to_item(100, ScrollStrategy::Top));
    draw(&panel, cx);
    assert!(scroll_y(&panel, cx) < px(0.0), "a long list scrolls down");

    set(&panel, cx, (0..300).map(|number| note(&format!("other/{number}.md"), 0, vec![])).collect());
    draw(&panel, cx);
    assert_eq!(marked(&panel, cx), Some(0));
    assert_eq!(scroll_y(&panel, cx), px(0.0), "the list is back at its top");

    set(&panel, cx, vec![]);
    assert_eq!(marked(&panel, cx), None, "there is nothing left to mark");
}

#[gpui::test]
fn thousands_of_rows_scroll_and_stay_marked(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    set(&panel, cx, (0..5000).map(|number| note(&format!("notes/{number}.md"), 0, vec![])).collect());
    focus(&panel, cx);

    let keys = vec!["down"; 4999].join(" ");
    cx.simulate_keystrokes(&keys);
    assert_eq!(marked(&panel, cx), Some(4999), "the mark reaches the last row");

    draw(&panel, cx);
    let last = "search-row-4999";
    let selector: &'static str = Box::leak(last.to_string().into_boxed_str());
    assert!(cx.debug_bounds(selector).is_some(), "the last row is drawn after scrolling to it");
}
