//! Headless tests of the quick switcher: the panel typed into, clicked and
//! keyed the way a user would.

use std::{cell::RefCell, rc::Rc};

use gpui::{
    Bounds, Context, Entity, IntoElement, Modifiers, Pixels, Render, Subscription, TestAppContext, VisualTestContext,
    Window, div, prelude::*, px, size,
};
use olivin_core::VaultPath;
use olivin_ui::theme;

use super::*;
use crate::FileMatch;
use crate::modal::WIDTH;

/// A view that hosts the switcher and keeps every event it emits.
struct Host {
    switcher: Entity<Switcher>,
    events: Rc<RefCell<Vec<SwitcherEvent>>>,
    _events: Subscription,
}

impl Host {
    fn new(cx: &mut Context<Self>) -> Self {
        let events = Rc::new(RefCell::new(Vec::new()));
        let log = events.clone();
        let switcher = cx.new(Switcher::new);
        let subscription = cx.subscribe(&switcher, move |_, _, event: &SwitcherEvent, _| {
            log.borrow_mut().push(event.clone());
        });
        Self { switcher, events, _events: subscription }
    }
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme(cx).background)
            .text_color(theme(cx).text)
            .child(self.switcher.clone())
    }
}

/// A selector gpui can keep for the rest of the test.
fn selector(key: &str) -> &'static str {
    Box::leak(key.to_string().into_boxed_str())
}

/// Repaints the window: gpui only hands out bounds and input handlers after a frame.
fn paint(cx: &mut VisualTestContext) {
    cx.update(|_, _| {});
    cx.run_until_parked();
}

fn maybe_bounds(cx: &mut VisualTestContext, key: &str) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(selector(key))
}

fn bounds(cx: &mut VisualTestContext, key: &str) -> Bounds<Pixels> {
    maybe_bounds(cx, key).unwrap_or_else(|| panic!("no element called {key:?} in the window"))
}

/// Opens a window with the switcher in it, the field focused, and paints it.
fn open(cx: &mut TestAppContext) -> (Entity<Host>, &mut VisualTestContext) {
    cx.update(|cx| {
        olivin_ui::init(cx);
        olivin_editor::init(cx);
        init(cx);
    });
    let (host, cx) = cx.add_window_view(|_, cx| Host::new(cx));
    cx.simulate_resize(size(px(800.), px(600.)));
    focus(&host, cx);
    paint(cx);
    (host, cx)
}

/// Puts the focus in the field, as the workspace does when it shows the panel.
fn focus(host: &Entity<Host>, cx: &mut VisualTestContext) {
    let handle = cx.read(|app| host.read(app).switcher.read(app).focus_handle(app));
    cx.update(|window, _| window.focus(&handle));
}

fn switcher(cx: &VisualTestContext, host: &Entity<Host>) -> Entity<Switcher> {
    cx.read(|app| host.read(app).switcher.clone())
}

/// The events emitted since the last call.
fn take(cx: &TestAppContext, host: &Entity<Host>) -> Vec<SwitcherEvent> {
    cx.read(|app| std::mem::take(&mut *host.read(app).events.borrow_mut()))
}

/// Gives the switcher matches, as the workspace answers a query with.
fn set(cx: &mut VisualTestContext, host: &Entity<Host>, matches: Vec<FileMatch>) {
    let switcher = switcher(cx, host);
    switcher.update(cx, |switcher, cx| switcher.set_matches(matches, cx));
    paint(cx);
}

fn path(rel: &str) -> VaultPath {
    VaultPath::new(rel).expect("a vault path")
}

fn found(rel: &str, positions: &[usize]) -> FileMatch {
    FileMatch { path: path(rel), positions: positions.to_vec() }
}

/// The matches for the paths, with no character marked.
fn plain(paths: &[&str]) -> Vec<FileMatch> {
    paths.iter().map(|rel| found(rel, &[])).collect()
}

fn text(runs: &[(String, bool)]) -> String {
    runs.iter().map(|(text, _)| text.as_str()).collect()
}

fn marked(runs: &[(String, bool)]) -> Vec<String> {
    runs.iter().filter(|(_, marked)| *marked).map(|(text, _)| text.clone()).collect()
}

fn row_text(row: &RowData) -> (String, String) {
    (text(&row.name), text(&row.folder))
}

fn row_marked(row: &RowData) -> (Vec<String>, Vec<String>) {
    (marked(&row.name), marked(&row.folder))
}

/// The rows as (name, folder) pairs.
fn rows(cx: &TestAppContext, switcher: &Entity<Switcher>) -> Vec<(String, String)> {
    cx.read(|app| switcher.read(app).modal.rows().iter().map(row_text).collect())
}

fn marked_row(cx: &TestAppContext, switcher: &Entity<Switcher>) -> usize {
    cx.read(|app| switcher.read(app).modal.marked())
}

// ------------------------------------------------------------ the rows

#[test]
fn a_name_shows_without_its_md_extension_with_the_folder_beside_it() {
    let row = row_data(&found("notes/daily/a.md", &[]));
    assert_eq!(row_text(&row), ("a".to_string(), "notes/daily".to_string()));
}

#[test]
fn a_file_that_is_not_a_note_keeps_its_extension() {
    assert_eq!(row_text(&row_data(&found("images/photo.png", &[]))).0, "photo.png");
    assert_eq!(row_text(&row_data(&found(".gitignore", &[]))).0, ".gitignore");
}

#[test]
fn a_note_at_the_root_has_no_folder() {
    let row = row_data(&found("a.md", &[]));
    assert_eq!(row_text(&row), ("a".to_string(), String::new()));
}

#[test]
fn matched_characters_are_marked_in_the_name_or_the_folder() {
    // "notes/daily/a.md": 0 is the "n" of the folder, 15 the "a" of the name.
    let row = row_data(&found("notes/daily/a.md", &[0, 15]));
    assert_eq!(row_marked(&row), (vec!["a".to_string()], vec!["n".to_string()]));
    assert_eq!(row_text(&row), ("a".to_string(), "notes/daily".to_string()));
}

#[test]
fn a_mark_on_the_separator_or_in_the_extension_belongs_to_neither() {
    // 11 is the "/" and 13 sits inside ".md".
    let row = row_data(&found("notes/daily/a.md", &[11, 13]));
    assert_eq!(row_marked(&row), (Vec::new(), Vec::new()), "nothing is marked");
    assert_eq!(row_text(&row), ("a".to_string(), "notes/daily".to_string()));
}

#[test]
fn a_mark_never_cuts_a_character() {
    // "日本語/メモ.md": 1 bytes into the name's first character.
    let row = row_data(&found("日本語/メモ.md", &[14]));
    assert_eq!(row_text(&row), ("メモ".to_string(), "日本語".to_string()));
    assert_eq!(row_marked(&row), (Vec::new(), Vec::new()), "an offset inside a character marks nothing");
}

#[test]
fn a_mark_at_a_character_marks_the_whole_character() {
    let row = row_data(&found("日本語/メモ.md", &[0, 13]));
    assert_eq!(row_marked(&row), (vec!["メ".to_string()], vec!["日".to_string()]));
}

#[test]
fn runs_of_the_same_kind_are_one_run() {
    let runs = split("abcd", &[0, 1]);
    assert_eq!(runs, vec![("ab".to_string(), true), ("cd".to_string(), false)]);
}

// ------------------------------------------------------------ the field

#[gpui::test]
fn the_first_query_arrives_when_the_switcher_is_made_and_every_change_after_it(cx: &mut TestAppContext) {
    let (host, cx) = open(cx);
    assert_eq!(take(cx, &host), [SwitcherEvent::Query(String::new())], "the moment it is shown it asks");

    cx.simulate_input("ab");
    paint(cx);
    assert_eq!(
        take(cx, &host),
        [SwitcherEvent::Query("a".to_string()), SwitcherEvent::Query("ab".to_string())],
        "each character asks again"
    );
}

// ------------------------------------------------------------ the mark

#[gpui::test]
fn down_and_up_move_the_mark_and_wrap_around(cx: &mut TestAppContext) {
    let (host, cx) = open(cx);
    let entity = switcher(cx, &host);
    set(cx, &host, plain(&["a.md", "b.md", "c.md"]));
    assert_eq!(marked_row(cx, &entity), 0, "the first match is marked");

    cx.simulate_keystrokes("down");
    paint(cx);
    assert_eq!(marked_row(cx, &entity), 1);

    cx.simulate_keystrokes("down down");
    paint(cx);
    assert_eq!(marked_row(cx, &entity), 0, "down wraps to the first row");

    cx.simulate_keystrokes("up");
    paint(cx);
    assert_eq!(marked_row(cx, &entity), 2, "up wraps to the last row");
}

#[gpui::test]
fn new_matches_mark_the_first_row_again(cx: &mut TestAppContext) {
    let (host, cx) = open(cx);
    let entity = switcher(cx, &host);
    set(cx, &host, plain(&["a.md", "b.md", "c.md"]));
    cx.simulate_keystrokes("down down");
    paint(cx);
    assert_eq!(marked_row(cx, &entity), 2);

    set(cx, &host, plain(&["d.md", "e.md"]));
    assert_eq!(marked_row(cx, &entity), 0);
    assert_eq!(rows(cx, &entity), [("d".to_string(), String::new()), ("e".to_string(), String::new())]);
}

#[gpui::test]
fn no_more_than_fifty_rows_are_kept(cx: &mut TestAppContext) {
    let (host, cx) = open(cx);
    let entity = switcher(cx, &host);
    let matches: Vec<FileMatch> = (0..60).map(|number| found(&format!("note{number}.md"), &[])).collect();
    set(cx, &host, matches);
    assert_eq!(rows(cx, &entity).len(), 50);
}

#[gpui::test]
fn the_marked_row_is_scrolled_into_view(cx: &mut TestAppContext) {
    let (host, cx) = open(cx);
    let entity = switcher(cx, &host);
    let matches: Vec<FileMatch> = (0..50).map(|number| found(&format!("note{number}.md"), &[])).collect();
    set(cx, &host, matches);
    assert_eq!(bounds(cx, "switcher").size.width, px(WIDTH), "the panel is 640 wide");
    assert_eq!(maybe_bounds(cx, "switcher-row-49"), None, "the last row is below the list");

    cx.simulate_keystrokes("up");
    paint(cx);
    assert_eq!(marked_row(cx, &entity), 49);
    let panel = bounds(cx, "switcher");
    let last = bounds(cx, "switcher-row-49");
    assert!(last.bottom() <= panel.bottom(), "the marked row is inside the panel: {last:?} vs {panel:?}");
    assert!(last.top() >= panel.top());
}

// ------------------------------------------------------------ opening, creating, leaving

#[gpui::test]
fn enter_opens_the_marked_row(cx: &mut TestAppContext) {
    let (host, cx) = open(cx);
    set(cx, &host, plain(&["a.md", "notes/b.md"]));
    take(cx, &host);

    cx.simulate_keystrokes("down enter");
    paint(cx);
    assert_eq!(take(cx, &host), [SwitcherEvent::Open(path("notes/b.md"))]);
}

#[gpui::test]
fn a_click_on_a_row_opens_it(cx: &mut TestAppContext) {
    let (host, cx) = open(cx);
    set(cx, &host, plain(&["a.md", "notes/b.md"]));
    take(cx, &host);

    let center = bounds(cx, "switcher-row-1").center();
    cx.simulate_click(center, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(take(cx, &host), [SwitcherEvent::Open(path("notes/b.md"))]);
}

#[gpui::test]
fn enter_with_no_match_creates_the_trimmed_text(cx: &mut TestAppContext) {
    let (host, cx) = open(cx);
    set(cx, &host, Vec::new());
    take(cx, &host);

    cx.simulate_input("  new note ");
    paint(cx);
    take(cx, &host);
    cx.simulate_keystrokes("enter");
    assert_eq!(take(cx, &host), [SwitcherEvent::Create("new note".to_string())]);
}

#[gpui::test]
fn enter_with_a_blank_text_creates_nothing(cx: &mut TestAppContext) {
    let (host, cx) = open(cx);
    set(cx, &host, Vec::new());
    take(cx, &host);

    cx.simulate_input("   ");
    paint(cx);
    take(cx, &host);
    cx.simulate_keystrokes("enter");
    assert_eq!(take(cx, &host), [], "a name of spaces is no name");
}

#[gpui::test]
fn shift_enter_creates_even_with_a_marked_row(cx: &mut TestAppContext) {
    let (host, cx) = open(cx);
    set(cx, &host, plain(&["a.md"]));
    cx.simulate_input("b");
    paint(cx);
    take(cx, &host);

    cx.simulate_keystrokes("shift-enter");
    assert_eq!(take(cx, &host), [SwitcherEvent::Create("b".to_string())]);
}

#[gpui::test]
fn escape_dismisses(cx: &mut TestAppContext) {
    let (host, cx) = open(cx);
    take(cx, &host);

    cx.simulate_keystrokes("escape");
    assert_eq!(take(cx, &host), [SwitcherEvent::Dismiss]);
}

#[gpui::test]
fn the_panel_draws_with_no_matches(cx: &mut TestAppContext) {
    let (host, cx) = open(cx);
    set(cx, &host, Vec::new());
    assert!(maybe_bounds(cx, "switcher").is_some(), "the field is there to type in");
    assert_eq!(maybe_bounds(cx, "switcher-row-0"), None, "and no row under it");
}
