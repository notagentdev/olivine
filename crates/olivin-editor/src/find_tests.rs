//! Headless tests of the find bar: simulated keys, typing and clicks on a real window.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{AnyView, Entity, Modifiers, TestAppContext, VisualTestContext, point, px, size};

use crate::find::find_all;
use crate::{Editor, EditorEvent, init};

const WIDTH: f32 = 800.0;
const HEIGHT: f32 = 600.0;

fn open<'a>(source: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
    cx.update(init);
    let (view, cx) = cx.add_window_view(|_, cx| Editor::new(source.to_owned(), cx));
    cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
    paint(&view, cx);
    (view, cx)
}

fn paint(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.0), px(0.0)), size(px(WIDTH), px(HEIGHT)), |_, _| AnyView::from(view.clone()));
}

/// Focuses the note and draws, which registers its input handler.
fn focus(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    let handle = view.read_with(cx, |view, _| view.focus_handle.clone());
    cx.update(|window, _| window.focus(&handle));
    paint(view, cx);
}

/// Presses `keys` and draws the frame that follows.
fn press(view: &Entity<Editor>, cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    paint(view, cx);
}

/// Types `text` and draws.
fn type_text(view: &Entity<Editor>, cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
    paint(view, cx);
}

/// Opens the bar on `source` with the focus in the find field and `query` typed into it.
fn searched<'a>(source: &str, query: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
    let (view, cx) = open(source, cx);
    focus(&view, cx);
    press(&view, cx, "secondary-f");
    type_text(&view, cx, query);
    (view, cx)
}

fn click_named(view: &Entity<Editor>, cx: &mut VisualTestContext, key: &'static str) {
    let bounds = cx.debug_bounds(key).unwrap_or_else(|| panic!("no element called {key:?}"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    paint(view, cx);
}

fn text(view: &Entity<Editor>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, _| view.text().to_owned())
}

fn selection(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Option<Range<usize>> {
    view.read_with(cx, |view, _| view.buffer.selection())
}

fn count(view: &Entity<Editor>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, cx| view.find_count_text(cx))
}

fn field_text(view: &Entity<Editor>, cx: &mut VisualTestContext) -> String {
    let field = view.read_with(cx, |view, _| view.find_field());
    field.map(|field| field.read_with(cx, |field, _| field.text().to_owned())).unwrap_or_default()
}

fn events(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Rc<RefCell<Vec<EditorEvent>>> {
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    cx.update(|_, app| {
        app.subscribe(view, move |_, event: &EditorEvent, _| sink.borrow_mut().push(event.clone())).detach()
    });
    log
}

const FOUR: &str = "word one\nWord two\nsome word three\nWORD end";

#[gpui::test]
fn a_failed_search_has_no_vim_destination_and_closing_it_clears_the_counter(cx: &mut TestAppContext) {
    let (view, cx) = searched("body", "missing", cx);
    view.update(cx, |v, cx| assert_eq!(v.vim_find(0, true, 1, cx), None));
    press(&view, cx, "tab");
    assert_eq!(field_text(&view, cx), "missing");
    press(&view, cx, "escape");
    assert_eq!(count(&view, cx), "");
}

#[gpui::test]
fn the_key_shows_the_bar_and_its_field_takes_the_typing(cx: &mut TestAppContext) {
    let (view, cx) = open("hello world", cx);
    focus(&view, cx);
    press(&view, cx, "secondary-f");
    assert!(view.read_with(cx, |view, _| view.find_shown()));
    assert!(cx.debug_bounds("find-field").is_some() && cx.debug_bounds("find-close").is_some());
    assert!(cx.debug_bounds("find-replace-field").is_none(), "no replace row for find");
    type_text(&view, cx, "wor");
    assert_eq!(text(&view, cx), "hello world", "the note did not take the typing");
    assert_eq!(field_text(&view, cx), "wor");
    assert_eq!(selection(&view, cx), Some(6..9));
}

#[gpui::test]
fn the_field_takes_a_selection_inside_one_line(cx: &mut TestAppContext) {
    let (view, cx) = open("one two\nthree", cx);
    focus(&view, cx);
    view.update(cx, |view, _| view.buffer.select(4..7));
    press(&view, cx, "secondary-f");
    assert_eq!(field_text(&view, cx), "two");
    // A selection over two lines is not taken: the field keeps its text, all selected.
    view.update(cx, |view, _| view.buffer.select(4..11));
    focus(&view, cx);
    press(&view, cx, "secondary-f");
    assert_eq!(field_text(&view, cx), "two");
    type_text(&view, cx, "one");
    assert_eq!(field_text(&view, cx), "one", "the text of the field was selected");
}

#[gpui::test]
fn replace_keys_show_the_replace_row(cx: &mut TestAppContext) {
    for keys in ["secondary-h", "secondary-alt-f"] {
        let (view, cx) = open("a", cx);
        focus(&view, cx);
        press(&view, cx, keys);
        assert!(cx.debug_bounds("find-replace-field").is_some(), "{keys}");
        assert!(cx.debug_bounds("find-replace").is_some() && cx.debug_bounds("find-replace-all").is_some());
    }
}

#[gpui::test]
fn the_count_and_the_steps_go_round(cx: &mut TestAppContext) {
    let (view, cx) = searched(FOUR, "word", cx);
    let starts = view.read_with(cx, |view, _| view.find_matches().iter().map(|found| found.start).collect::<Vec<_>>());
    assert_eq!(starts.len(), 4, "case does not count");
    assert_eq!(count(&view, cx), "1 of 4");
    assert_eq!(selection(&view, cx), Some(starts[0]..starts[0] + 4));
    for (step, start) in starts.iter().enumerate().skip(1) {
        press(&view, cx, "enter");
        assert_eq!(selection(&view, cx), Some(*start..*start + 4), "enter {step}");
        assert_eq!(count(&view, cx), format!("{} of 4", step + 1));
    }
    press(&view, cx, "enter");
    assert_eq!(selection(&view, cx), Some(starts[0]..starts[0] + 4), "round to the first");
    press(&view, cx, "shift-enter");
    assert_eq!(selection(&view, cx), Some(starts[3]..starts[3] + 4), "round to the last");
    press(&view, cx, "shift-enter");
    assert_eq!(selection(&view, cx), Some(starts[2]..starts[2] + 4));
    assert_eq!(text(&view, cx), FOUR);
    assert_eq!(field_text(&view, cx), "word", "the focus stayed in the bar");
}

#[gpui::test]
fn the_buttons_step_too(cx: &mut TestAppContext) {
    let (view, cx) = searched(FOUR, "word", cx);
    click_named(&view, cx, "find-next");
    assert_eq!(count(&view, cx), "2 of 4");
    click_named(&view, cx, "find-previous");
    assert_eq!(count(&view, cx), "1 of 4");
}

#[gpui::test]
fn typing_goes_to_the_first_match_from_where_the_bar_opened(cx: &mut TestAppContext) {
    let (view, cx) = open("ab one\nab two\nab three", cx);
    focus(&view, cx);
    view.update(cx, |view, cx| view.move_to(8, cx));
    press(&view, cx, "secondary-f");
    type_text(&view, cx, "a");
    assert_eq!(selection(&view, cx), Some(14..15), "from the caret, not the start");
    type_text(&view, cx, "b");
    assert_eq!(selection(&view, cx), Some(14..16), "one more character does not jump on");
}

#[gpui::test]
fn the_case_and_whole_word_buttons(cx: &mut TestAppContext) {
    let (view, cx) = searched("Word word concatenate cat", "word", cx);
    assert_eq!(count(&view, cx), "1 of 2");
    click_named(&view, cx, "find-case");
    assert_eq!(count(&view, cx), "1 of 1");
    assert_eq!(selection(&view, cx), Some(5..9));
    click_named(&view, cx, "find-case");
    assert_eq!(count(&view, cx), "1 of 2");
}

#[gpui::test]
fn whole_word_leaves_out_a_word_inside_another(cx: &mut TestAppContext) {
    let (view, cx) = searched("concatenate cat cat_x cat.", "cat", cx);
    assert_eq!(count(&view, cx), "1 of 4");
    click_named(&view, cx, "find-word");
    assert_eq!(count(&view, cx), "1 of 2");
    assert_eq!(view.read_with(cx, |view, _| view.find_matches()), vec![12..15, 22..25]);
}

#[gpui::test]
fn a_text_that_is_not_there(cx: &mut TestAppContext) {
    let (view, cx) = open("one two", cx);
    focus(&view, cx);
    view.update(cx, |view, cx| view.move_to(3, cx));
    press(&view, cx, "secondary-f");
    type_text(&view, cx, "zzz");
    assert_eq!(count(&view, cx), "No results");
    assert_eq!(selection(&view, cx), None);
    press(&view, cx, "enter");
    press(&view, cx, "shift-enter");
    assert_eq!(selection(&view, cx), None);
    assert_eq!(view.read_with(cx, |view, _| view.buffer.cursor()), 3);
}

#[gpui::test]
fn a_match_in_hidden_markup_is_found_and_selected(cx: &mut TestAppContext) {
    let source = "see [[Target|shown]] end";
    let (view, cx) = searched(source, "Target", cx);
    assert_eq!(view.read_with(cx, |view, _| view.mode()), crate::Mode::LivePreview);
    assert_eq!(count(&view, cx), "1 of 1");
    assert_eq!(selection(&view, cx), Some(6..12));
    press(&view, cx, "enter");
    assert_eq!(selection(&view, cx), Some(6..12));
}

#[gpui::test]
fn the_count_follows_the_text(cx: &mut TestAppContext) {
    let (view, cx) = searched("a word", "word", cx);
    assert_eq!(count(&view, cx), "1 of 1");
    // Click into the note, put the caret at its end and type there.
    focus(&view, cx);
    view.update(cx, |view, cx| view.move_to_end(cx));
    type_text(&view, cx, " word word");
    assert_eq!(text(&view, cx), "a word word word");
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |view, _| view.find_matches().len()), 3);
    assert_eq!(count(&view, cx), "3 results", "the selection is no match any more");
    press(&view, cx, "secondary-z");
    assert_eq!(view.read_with(cx, |view, _| view.find_matches().len()), 1);
}

#[gpui::test]
fn replace_takes_the_current_match_in_one_step_of_undo(cx: &mut TestAppContext) {
    let (view, cx) = open("cat and cat and cat", cx);
    focus(&view, cx);
    press(&view, cx, "secondary-h");
    type_text(&view, cx, "cat");
    press(&view, cx, "tab");
    type_text(&view, cx, "dog");
    let log = events(&view, cx);
    assert_eq!(count(&view, cx), "1 of 3");
    click_named(&view, cx, "find-replace");
    assert_eq!(text(&view, cx), "dog and cat and cat");
    assert_eq!(count(&view, cx), "1 of 2");
    assert_eq!(selection(&view, cx), Some(8..11), "the next match");
    assert_eq!(*log.borrow(), vec![EditorEvent::Changed]);
    // The text of the replace field goes in as it is.
    focus(&view, cx);
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), "cat and cat and cat", "one undo brings the match back");
}

#[gpui::test]
fn replace_all_is_one_step_of_undo_and_one_event(cx: &mut TestAppContext) {
    let (view, cx) = open("a cat, a Cat, a cat\nthe cat and CAT", cx);
    focus(&view, cx);
    press(&view, cx, "secondary-h");
    type_text(&view, cx, "cat");
    press(&view, cx, "tab");
    type_text(&view, cx, "$1\\n");
    let log = events(&view, cx);
    click_named(&view, cx, "find-replace-all");
    assert_eq!(text(&view, cx), "a $1\\n, a $1\\n, a $1\\n\nthe $1\\n and $1\\n");
    assert_eq!(view.read_with(cx, |view, _| view.find_matches().len()), 0);
    assert_eq!(count(&view, cx), "No results");
    assert_eq!(*log.borrow(), vec![EditorEvent::Changed]);
    focus(&view, cx);
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), "a cat, a Cat, a cat\nthe cat and CAT", "one undo brings all five back");
}

#[gpui::test]
fn replace_without_a_match_does_nothing(cx: &mut TestAppContext) {
    let (view, cx) = open("one", cx);
    focus(&view, cx);
    press(&view, cx, "secondary-h");
    type_text(&view, cx, "zzz");
    let log = events(&view, cx);
    click_named(&view, cx, "find-replace");
    click_named(&view, cx, "find-replace-all");
    assert_eq!(text(&view, cx), "one");
    assert!(log.borrow().is_empty());
}

#[gpui::test]
fn escape_closes_the_bar_and_the_match_stays_selected(cx: &mut TestAppContext) {
    let (view, cx) = searched("one two three", "two", cx);
    press(&view, cx, "escape");
    assert!(!view.read_with(cx, |view, _| view.find_shown()));
    assert_eq!(selection(&view, cx), Some(4..7));
    type_text(&view, cx, "2");
    assert_eq!(text(&view, cx), "one 2 three", "the typing replaced the selected match");
    // The close button does the same.
    press(&view, cx, "secondary-f");
    click_named(&view, cx, "find-close");
    assert!(!view.read_with(cx, |view, _| view.find_shown()));
}

#[gpui::test]
fn a_click_in_the_bar_does_not_move_the_caret(cx: &mut TestAppContext) {
    let (view, cx) = searched("one two", "two", cx);
    let before = selection(&view, cx);
    let bounds = cx.debug_bounds("find-bar").unwrap_or_default();
    cx.simulate_click(bounds.origin + point(px(2.), px(2.)), Modifiers::none());
    paint(&view, cx);
    assert_eq!(selection(&view, cx), before);
    type_text(&view, cx, "x");
    assert_eq!(text(&view, cx), "one two", "the focus stayed in the bar");
}

#[gpui::test]
fn a_one_line_field_has_no_bar(cx: &mut TestAppContext) {
    cx.update(init);
    let (view, cx) = cx.add_window_view(|_, cx| Editor::single_line("abc".to_owned(), "", cx));
    cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
    paint(&view, cx);
    focus(&view, cx);
    press(&view, cx, "secondary-f");
    press(&view, cx, "secondary-h");
    assert!(!view.read_with(cx, |view, _| view.find_shown()));
    assert!(cx.debug_bounds("find-field").is_none());
    view.update_in(cx, |view, window, cx| view.find(true, window, cx));
    assert!(!view.read_with(cx, |view, _| view.find_shown()));
}

#[gpui::test]
fn the_key_inside_the_bar_finds_again(cx: &mut TestAppContext) {
    let (view, cx) = searched("x y x", "x", cx);
    press(&view, cx, "secondary-h");
    assert!(cx.debug_bounds("find-replace-field").is_some(), "the note took the key from the field");
    press(&view, cx, "secondary-f");
    type_text(&view, cx, "y");
    assert_eq!(field_text(&view, cx), "y", "the field is focused with its text selected");
    assert_eq!(text(&view, cx), "x y x");
}

#[gpui::test]
fn only_the_matches_on_screen_are_drawn(cx: &mut TestAppContext) {
    let note: String = (0..2000).map(|index| format!("line {index} word\n")).collect();
    let (view, cx) = searched(&note, "word", cx);
    assert_eq!(view.read_with(cx, |view, _| view.find_matches().len()), 2000);
    let middle = note.len() / 2;
    view.update(cx, |view, cx| view.move_to(middle, cx));
    paint(&view, cx);
    paint(&view, cx);
    let drawn = view.read_with(cx, |view, _| view.find_drawn());
    let fit = (HEIGHT / 24.0).ceil() as usize + 2;
    assert!(drawn > 5 && drawn <= fit, "{drawn} highlight rectangles for a window of {fit} lines");
}

#[test]
fn matches_are_found_in_bytes_of_the_source() {
    assert_eq!(find_all("aXa xa", "xa", false, false), vec![1..3, 4..6]);
    assert_eq!(find_all("aXa xa", "xa", true, false), vec![4..6]);
    assert_eq!(find_all("aaaa", "aa", true, false), vec![0..2, 2..4], "no overlap");
    assert!(find_all("abc", "", false, false).is_empty());
    // A letter whose lower case is longer than it (İ is two bytes, "i̇" three) shifts nothing after it.
    let text = "İ word Äb word";
    let found = find_all(text, "word", false, false);
    assert_eq!(found.iter().map(|range| text.get(range.clone())).collect::<Vec<_>>(), [Some("word"), Some("word")]);
    // A match inside such a letter takes the whole letter.
    assert_eq!(find_all("xİy", "i", false, false), vec![1..3]);
    assert_eq!(find_all("ÄÖÜ äöü", "äöü", false, false), vec![0..6, 7..13]);
    // A match that fails the word test does not hide one that starts inside it.
    assert_eq!(find_all("aaa aa", "aa", false, true), vec![4..6]);
    assert_eq!(find_all("_cat cat", "cat", false, true), vec![5..8]);
    assert_eq!(find_all("1cat cat9 cat", "cat", true, true), vec![10..13]);
}

/// The note of the benchmark: 300,000 bytes, 5,000 matches of "needle".
fn bench_note() -> String {
    let mut note = String::new();
    for index in 0..5000 {
        note.push_str(&format!("{index} needle in a line of ordinary prose that fills out the rest of the room\n"));
        while note.len() < (index + 1) * 60 {
            note.push('.');
        }
        note.push('\n');
    }
    note
}

#[gpui::test]
#[ignore = "a benchmark, not a test"]
fn finding_five_thousand_matches_is_fast(cx: &mut TestAppContext) {
    let note = bench_note();
    let start = Instant::now();
    let mut found = 0;
    for _ in 0..20 {
        found = find_all(&note, "NEEDLE", false, true).len();
    }
    let found_in = start.elapsed() / 20;
    println!("find: {found} matches in {} bytes took {found_in:?}", note.len());
    assert_eq!(found, 5000);
    assert!(found_in < Duration::from_millis(3), "finding took {found_in:?}");

    let (view, cx) = open(&note, cx);
    focus(&view, cx);
    let frame = |view: &Entity<Editor>, cx: &mut VisualTestContext| {
        let mut times: Vec<Duration> = (0..15)
            .map(|_| {
                let start = Instant::now();
                paint(view, cx);
                start.elapsed()
            })
            .collect();
        times.sort();
        times.get(times.len() / 2).copied().unwrap_or_default()
    };
    view.update(cx, |view, cx| view.move_to(note.len() / 2, cx));
    paint(&view, cx);
    let closed = frame(&view, cx);
    press(&view, cx, "secondary-f");
    type_text(&view, cx, "needle");
    assert_eq!(view.read_with(cx, |view, _| view.find_matches().len()), 5000);
    let open_frame = frame(&view, cx);
    let drawn = view.read_with(cx, |view, _| view.find_drawn());
    println!("find: a frame took {closed:?} with the bar closed, {open_frame:?} with it open ({drawn} highlights)");
}
