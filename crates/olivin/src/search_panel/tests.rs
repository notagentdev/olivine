//! Headless tests of the search panel: a real window, laid out, clicked, typed
//! into and scrolled, the way a user does it.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{AnyView, Entity, Modifiers, Pixels, TestAppContext, VisualTestContext, point, px, size};
use olivin_index::{LineHit, SearchIndex, SearchOutcome, SearchResult, SearchSort};

use super::*;

const WIDTH: f32 = 500.0;
const HEIGHT: f32 = 500.0;

/// A panel in its own window, with every switch off, bound and drawn once.
fn open(cx: &mut TestAppContext) -> (Entity<SearchPanel>, &mut VisualTestContext) {
    open_with(cx, SearchPreferences::default())
}

/// A panel with these switches in its own window, bound and drawn once.
fn open_with(cx: &mut TestAppContext, preferences: SearchPreferences) -> (Entity<SearchPanel>, &mut VisualTestContext) {
    cx.update(|cx| {
        olivin_ui::init(cx);
        olivin_editor::init(cx);
        super::init(cx);
    });
    let (panel, cx) = cx.add_window_view(|_, cx| SearchPanel::new(preferences, cx));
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

/// Shows these results at once, as a search that did not run out of time would.
fn set(panel: &Entity<SearchPanel>, cx: &mut TestAppContext, results: Vec<SearchResult>) {
    set_outcome(panel, cx, SearchOutcome { results, cut_short: false });
}

fn set_outcome(panel: &Entity<SearchPanel>, cx: &mut TestAppContext, outcome: SearchOutcome) {
    panel.update(cx, |panel, cx| panel.set_outcome_for_test(outcome, cx));
}

/// An index of these `(path, text)` notes, for a search that runs through it.
fn indexed(notes: &[(&str, &str)]) -> SearchIndex {
    let mut index = SearchIndex::default();
    for (rel, text) in notes {
        index.set(path(rel), text);
    }
    index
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
    line_hit(0, text, offset, matches)
}

fn line_hit(line: u32, text: &str, offset: usize, matches: Vec<Range<usize>>) -> LineHit {
    LineHit { line, offset, text: text.to_owned(), matches }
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

fn first_note(panel: &Entity<SearchPanel>, cx: &TestAppContext) -> String {
    match rows(panel, cx).first().map(|row| &row.kind) {
        Some(RowKind::Note { name, .. }) => name.clone(),
        _ => panic!("the first row of a search that found a note is that note"),
    }
}

fn count(panel: &Entity<SearchPanel>, cx: &TestAppContext) -> Option<String> {
    panel.read_with(cx, |panel, _| panel.count_for_test())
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

/// How tall the element `key` is drawn.
fn height(cx: &mut VisualTestContext, key: &str) -> Pixels {
    let selector: &'static str = Box::leak(key.to_string().into_boxed_str());
    cx.debug_bounds(selector).unwrap_or_else(|| panic!("no element called {key:?}")).size.height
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
        RowKind::Line { .. } | RowKind::Context { .. } => panic!("the first row of a note is the note itself"),
    }
    assert_eq!(rows.first().expect("a row").offset, 0);
    for (index, offset, text) in [(1, 0, "alpha one"), (2, 40, "two alpha")] {
        let row = rows.get(index).expect("a row");
        assert_eq!(row.offset, offset, "a line row opens where its line starts");
        match &row.kind {
            RowKind::Line { parts } => assert_eq!(joined(parts), text),
            RowKind::Note { .. } | RowKind::Context { .. } => panic!("a line hit is a line row"),
        }
    }
    match &rows.get(3).expect("a row").kind {
        RowKind::Note { name, count, .. } => {
            assert_eq!(name, "beta", "a note without a line hit still has its row");
            assert_eq!(*count, 0);
        }
        RowKind::Line { .. } | RowKind::Context { .. } => panic!("a note with no lines is a note row"),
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

    focus(&panel, cx);
    cx.simulate_input("a");
    repaint(cx);
    assert_eq!(count(&panel, cx), Some("No results".to_owned()), "there is no index to search yet");

    set(&panel, cx, vec![note("a.md", 1, vec![])]);
    assert_eq!(count(&panel, cx), Some("1 note".to_owned()));

    set(&panel, cx, vec![note("a.md", 1, vec![]), note("b.md", 2, vec![])]);
    assert_eq!(count(&panel, cx), Some("2 notes".to_owned()));

    set(&panel, cx, vec![]);
    assert_eq!(count(&panel, cx), Some("No results".to_owned()));
}

#[gpui::test]
fn the_options_row_holds_the_count_and_three_buttons(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    draw(&panel, cx);
    for key in ["search-options", "search-count", "search-match-case", "search-sort", "search-more"] {
        assert!(drawn(cx, key), "the options row draws {key:?}");
    }
    assert_eq!(height(cx, "search-options"), px(OPTIONS_HEIGHT), "the row is 28 pixels high");
}

#[gpui::test]
fn a_slow_search_says_so_until_the_answer_arrives(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    panel.update(cx, |panel, cx| panel.set_index(indexed(&[("a.md", "alpha")]), cx));
    panel.update(cx, |panel, _| panel.delay_next_search_for_test(Duration::from_millis(400)));
    focus(&panel, cx);

    cx.simulate_input("a");
    repaint(cx);
    assert_eq!(count(&panel, cx), Some("No results".to_owned()), "the answer is not in yet");

    cx.executor().advance_clock(SEARCHING_AFTER);
    repaint(cx);
    assert_eq!(count(&panel, cx), Some("Searching…".to_owned()), "a search over 200 ms says it is running");

    cx.executor().advance_clock(Duration::from_millis(300));
    repaint(cx);
    assert_eq!(count(&panel, cx), Some("1 note".to_owned()), "the answer takes the wait away");
}

#[gpui::test]
fn the_newest_answer_is_the_only_one_shown(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    panel.update(cx, |panel, cx| panel.set_index(indexed(&[("a.md", "alpha"), ("b.md", "beta")]), cx));
    panel.update(cx, |panel, _| panel.delay_next_search_for_test(Duration::from_millis(300)));
    focus(&panel, cx);

    cx.simulate_input("b");
    repaint(cx);
    panel.update(cx, |panel, cx| panel.set_query("alpha".to_owned(), cx));
    repaint(cx);
    assert_eq!(first_note(&panel, cx), "a", "the newest answer is shown at once");

    cx.executor().advance_clock(Duration::from_millis(400));
    repaint(cx);
    assert_eq!(first_note(&panel, cx), "a", "the late answer to the old request is dropped");
}

#[gpui::test]
fn the_match_case_button_toggles_the_case_and_searches_again(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    let events = events(&panel, cx);
    panel.update(cx, |panel, cx| panel.set_index(indexed(&[("a.md", "alpha one")]), cx));
    focus(&panel, cx);
    cx.simulate_input("ALPHA");
    repaint(cx);
    draw(&panel, cx);
    assert_eq!(count(&panel, cx), Some("1 note".to_owned()), "the case is ignored at first");

    click(cx, "search-match-case");
    assert_eq!(
        events.borrow().last(),
        Some(&SearchPanelEvent::Preferences(SearchPreferences { match_case: true, ..Default::default() })),
        "the switch is on and the workspace keeps it"
    );
    assert_eq!(count(&panel, cx), Some("No results".to_owned()), "the search ran again with the case on");
}

#[gpui::test]
fn the_order_menu_lists_every_order_and_checks_the_one_in_use(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    let events = events(&panel, cx);
    draw(&panel, cx);

    click(cx, "search-sort");
    draw(&panel, cx);
    for key in ["relevance", "name", "name-desc", "modified", "modified-asc", "created", "created-asc"] {
        assert!(drawn(cx, &format!("search-sort-{key}")), "the menu lists {key}");
    }

    click(cx, "search-sort-name");
    assert!(panel.read_with(cx, |panel, _| panel.menu.is_none()), "choosing an order closes the menu");
    assert_eq!(
        events.borrow().last(),
        Some(&SearchPanelEvent::Preferences(SearchPreferences {
            sort: SearchSort::NameAscending,
            ..Default::default()
        })),
        "the order is the one that was clicked"
    );
}

#[gpui::test]
fn the_more_menu_collapses_the_lines_and_explains_the_terms(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    let events = events(&panel, cx);
    panel.update(cx, |panel, cx| panel.set_index(indexed(&[("notes/alpha.md", "alpha one\ntwo alpha")]), cx));
    focus(&panel, cx);
    cx.simulate_input("alpha");
    repaint(cx);
    draw(&panel, cx);
    assert_eq!(shown(&panel, cx), 3, "a note row and one row per matching line");

    click(cx, "search-more");
    draw(&panel, cx);
    assert!(drawn(cx, "search-more-copy"), "the menu holds the copy of the results");

    click(cx, "search-more-collapse");
    assert_eq!(shown(&panel, cx), 1, "the matching lines are hidden, the note rows not");
    assert_eq!(
        events.borrow().last(),
        Some(&SearchPanelEvent::Preferences(SearchPreferences { collapse: true, ..Default::default() }))
    );

    click(cx, "search-more");
    draw(&panel, cx);
    click(cx, "search-more-explain");
    draw(&panel, cx);
    assert!(drawn(cx, "search-explain-0"), "the terms are explained above the results");
    assert!(
        !panel.read_with(cx, |panel, _| panel.explanation_for_test().is_empty()),
        "the explanation has a line per term"
    );
}

#[test]
fn a_row_draws_a_long_line_around_its_first_match_up_to_its_right_edge() {
    let line = format!("{}東京{}", "é".repeat(100_000), "z".repeat(100_000));
    let start = 200_000;
    let whole = parts(&line, std::slice::from_ref(&(start..start + 6)));
    assert_eq!(joined(&whole), line);
    let shown = in_view(&whole, px(260.));
    assert_eq!(shown.first(), Some(&("…".into(), false)));
    assert_eq!(shown.get(2), Some(&("東京".into(), true)));
    let drawn = joined(&shown).chars().count();
    assert!((100..=140).contains(&drawn), "{drawn}");
    // A wider panel shows more of it, and a match that is in view anyway moves nothing.
    assert!(joined(&in_view(&whole, px(1000.))).chars().count() > 3 * drawn);
    let near = parts("one 東京 two", std::slice::from_ref(&(4..10)));
    assert_eq!(in_view(&near, px(260.)), near);
}

#[gpui::test]
fn the_pointer_on_a_cut_row_shows_the_whole_line(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    let long = format!("{} alpha {}", "x ".repeat(300), "y ".repeat(300));
    panel.update(cx, |panel, cx| panel.set_index(indexed(&[("a.md", &long)]), cx));
    focus(&panel, cx);
    cx.simulate_input("alpha");
    repaint(cx);
    let row = cx.debug_bounds("search-row-1").unwrap().center();
    cx.simulate_mouse_move(row, None, gpui::Modifiers::none());
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    repaint(cx);
    assert!(drawn(cx, "search-whole-line"));
}

#[gpui::test]
fn choosing_the_current_sort_does_not_emit_a_preference_change(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    let log = events(&panel, cx);
    draw(&panel, cx);
    click(cx, "search-sort");
    draw(&panel, cx);
    assert!(panel.read_with(cx, |p, _| p.menu_open()));
    click(cx, "search-sort-relevance");
    assert!(!panel.read_with(cx, |p, _| p.menu_open()));
    assert!(log.borrow().is_empty());
}

#[gpui::test]
fn show_more_context_adds_the_lines_around_a_hit(cx: &mut TestAppContext) {
    let (panel, cx) = open_with(cx, SearchPreferences { more_context: true, ..Default::default() });
    let long = "y".repeat(300);
    let mut index = indexed(&[("a.md", "before\nalpha here\nafter\n")]);
    index.set(path("b.md"), &format!("{long}\nalpha\n\n"));
    panel.update(cx, |panel, cx| panel.set_index(index, cx));
    focus(&panel, cx);
    cx.simulate_input("alpha");
    repaint(cx);

    let rows = rows(&panel, cx);
    let contexts = |note: &str| {
        rows.iter()
            .filter(|row| row.path.as_str() == note)
            .filter_map(|row| match &row.kind {
                RowKind::Context { text } => Some(text.to_string()),
                RowKind::Note { .. } | RowKind::Line { .. } => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(contexts("a.md"), ["before", "after"]);
    let other = contexts("b.md");
    assert_eq!(other.len(), 1, "a blank line is left out");
    assert_eq!(other.first(), Some(&long), "a long line of context is whole");
}

#[gpui::test]
fn copy_sends_each_result_path_to_the_workspace(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    let events = events(&panel, cx);
    set(&panel, cx, vec![note("notes/alpha.md", 0, vec![]), note("board/beta.canvas", 0, vec![])]);
    draw(&panel, cx);

    click(cx, "search-more");
    draw(&panel, cx);
    click(cx, "search-more-copy");

    assert_eq!(
        events.borrow().last(),
        Some(&SearchPanelEvent::CopyResults(vec![path("notes/alpha.md"), path("board/beta.canvas")])),
        "the workspace receives the paths in result order"
    );
}

#[gpui::test]
fn a_search_that_ran_out_of_time_says_so(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    set_outcome(&panel, cx, SearchOutcome { results: vec![note("a.md", 1, vec![])], cut_short: true });
    draw(&panel, cx);

    assert!(drawn(cx, "search-cut-short"), "the panel warns that notes may be missing");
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

#[gpui::test]
fn a_saved_note_keeps_the_place_in_the_results(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    let notes = |extra: &str| indexed(&[("a.md", "word one\nword two"), ("b.md", "word"), ("c.md", extra)]);
    panel.update(cx, |panel, cx| panel.set_index(notes("x"), cx));
    focus(&panel, cx);
    cx.simulate_input("word");
    repaint(cx);
    let at = rows(&panel, cx).iter().position(|row| row.path == path("a.md")).unwrap();
    panel.update(cx, |panel, cx| {
        panel.folded.insert(path("a.md"));
        panel.rebuild_visible();
        panel.marked = panel.visible.iter().position(|row| *row == at);
        cx.notify();
    });
    let marked_path = |panel: &Entity<SearchPanel>, cx: &TestAppContext| {
        panel.read_with(cx, |panel, _| {
            panel.marked.and_then(|at| panel.rows.get(*panel.visible.get(at)?)).map(|row| row.path.clone())
        })
    };
    let before = shown(&panel, cx);
    panel.update(cx, |panel, cx| panel.set_index(notes("a word more"), cx));
    repaint(cx);
    assert!(rows(&panel, cx).iter().any(|row| row.path == path("c.md")), "the new match is in the list");
    assert_eq!(shown(&panel, cx), before + 2, "the folded note stays folded");
    assert_eq!(marked_path(&panel, cx), Some(path("a.md")));

    panel.update(cx, |panel, cx| panel.set_query("one".to_owned(), cx));
    repaint(cx);
    assert_eq!(marked(&panel, cx), Some(0));
    assert_eq!(shown(&panel, cx), 2, "a new query shows every line");
}

#[gpui::test]
fn every_note_with_a_match_is_listed_and_counted(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    let names: Vec<String> = (0..230).map(|i| format!("n{i:03}.md")).collect();
    let notes: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), "harbor")).collect();
    panel.update(cx, |panel, cx| panel.set_index(indexed(&notes), cx));
    panel.update(cx, |panel, cx| panel.set_query("harbor".to_owned(), cx));
    repaint(cx);
    assert_eq!(count(&panel, cx).as_deref(), Some("230 notes"));
    let listed = rows(&panel, cx).iter().filter(|row| matches!(row.kind, RowKind::Note { .. })).count();
    assert_eq!(listed, 230);
}

#[gpui::test]
fn a_slow_expression_is_searched_to_its_end(cx: &mut TestAppContext) {
    let (panel, cx) = open(cx);
    let slow = format!("{}b\n", "a".repeat(1990));
    let names: Vec<String> = (0..60).map(|i| format!("n{i:02}.md")).collect();
    let mut notes: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), slow.as_str())).collect();
    notes.push(("z.md", "harbor"));
    panel.update(cx, |panel, cx| panel.set_index(indexed(&notes), cx));
    panel.update(cx, |panel, cx| panel.set_query(r"/((a+)\2?)+$|harbor/".to_owned(), cx));
    repaint(cx);
    assert_eq!(count(&panel, cx).as_deref(), Some("1 note"));
    assert_eq!(first_note(&panel, cx), "z");
    assert!(!drawn(cx, "search-cut-short"));
}
