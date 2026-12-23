//! The reading view in a headless window: what it draws, what it refuses, what it follows.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyView, ClipboardItem, CursorStyle, Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext,
    VisualTestContext, point, px, size,
};

use crate::layout::PADDING;
use crate::{Editor, EditorEvent, Embed, Mode, init};

const WIDTH: f32 = 800.;
const HEIGHT: f32 = 600.;

/// One of each thing Reading draws, and a last line the caret can wait on.
const NOTE: &str = "# Heading\n\
Some **strong** text with [[Note]] and [link](https://example.org)\n\
\n\
- item\n\
- [ ] task\n\
\n\
| a | b |\n\
|---|---|\n\
| 1 | 2 |\n\
\n\
> [!note] Title\n\
> body\n\
\n\
```rust\n\
let x = 1;\n\
```\n\
end";

fn open<'a>(source: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
    cx.update(init);
    let (view, cx) = cx.add_window_view(|_, cx| Editor::new(source.to_owned(), cx));
    cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
    paint(&view, cx);
    (view, cx)
}

/// A note in Reading, focused and drawn.
fn reading<'a>(source: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
    let (view, cx) = open(source, cx);
    focus(&view, cx);
    set_mode(&view, cx, Mode::Reading);
    (view, cx)
}

fn paint(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.), px(0.)), size(px(WIDTH), px(HEIGHT)), |_, _| AnyView::from(view.clone()));
}

fn focus(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    let handle = view.read_with(cx, |view, _| view.focus_handle.clone());
    cx.update(|window, _| window.focus(&handle));
    paint(view, cx);
}

fn set_mode(view: &Entity<Editor>, cx: &mut VisualTestContext, mode: Mode) {
    view.update(cx, |view, cx| view.set_mode(mode, cx));
    paint(view, cx);
    paint(view, cx);
}

fn press(view: &Entity<Editor>, cx: &mut VisualTestContext, keys: &str) {
    paint(view, cx);
    cx.simulate_keystrokes(keys);
    paint(view, cx);
}

fn events(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Rc<RefCell<Vec<EditorEvent>>> {
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    cx.update(|_, app| {
        app.subscribe(view, move |_, event: &EditorEvent, _| sink.borrow_mut().push(event.clone())).detach()
    });
    log
}

fn text(view: &Entity<Editor>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, _| view.text().to_owned())
}

fn caret(view: &Entity<Editor>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |view, _| view.buffer.cursor())
}

fn selection(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Option<Range<usize>> {
    view.read_with(cx, |view, _| view.buffer.selection())
}

fn scroll(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Pixels {
    view.read_with(cx, |view, _| view.scroll.get())
}

fn line_height(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Pixels {
    view.read_with(cx, |view, _| view.layout.borrow().line_height())
}

/// What every paragraph draws; `None` where a block draws it itself.
fn drawn(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<Option<String>> {
    view.read_with(cx, |view, _| {
        let layout = view.layout.borrow();
        (0..layout.paragraph_heights().len()).map(|index| layout.paragraph_text(index).map(str::to_owned)).collect()
    })
}

fn heights(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<Pixels> {
    view.read_with(cx, |view, _| view.layout.borrow().paragraph_heights())
}

/// A point inside the glyph at `offset`, in window pixels.
fn point_at(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize) -> Point<Pixels> {
    view.read_with(cx, |view, _| {
        let column = view.column.get();
        let caret = view.layout.borrow().caret(offset);
        point(
            column.left() - view.scroll_x.get() + caret.x + px(2.),
            column.top() + px(PADDING) - view.scroll.get() + caret.y + px(3.),
        )
    })
}

fn click(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize) {
    let at = point_at(view, cx, offset);
    cx.simulate_click(at, Modifiers::none());
}

/// Clicks `x` from the left of the column and `y` from the top of paragraph `index`.
fn click_in(view: &Entity<Editor>, cx: &mut VisualTestContext, index: usize, x: Pixels, y: Pixels) {
    let top = heights(view, cx).into_iter().take(index).fold(px(0.), |top, height| top + height);
    let (left, column_top) = view.read_with(cx, |view, _| (view.column.get().left(), view.column.get().top()));
    cx.simulate_click(point(left + x, column_top + px(PADDING) + top + y), Modifiers::none());
}

fn offset_of(source: &str, needle: &str) -> usize {
    source.find(needle).unwrap_or_default()
}

#[gpui::test]
fn no_line_shows_its_markup_wherever_the_caret_was(cx: &mut TestAppContext) {
    // What Live Preview draws with the caret on the last line, which is plain text.
    let (live, cx) = open(NOTE, cx);
    live.update(cx, |view, cx| view.move_to_end(cx));
    paint(&live, cx);
    let expected = drawn(&live, cx);
    let last = expected.len() - 1;
    assert_eq!(expected.get(1).cloned().flatten().as_deref(), Some("Some strong text with Note and link"));

    let starts: Vec<usize> = NOTE
        .match_indices('\n')
        .map(|(at, _)| at + 1)
        .chain(std::iter::once(0))
        .filter(|at| *at < NOTE.len())
        .collect();
    for start in starts {
        let (view, cx) = open(NOTE, cx);
        view.update(cx, |view, cx| view.move_to(start, cx));
        paint(&view, cx);
        set_mode(&view, cx, Mode::Reading);
        let got = drawn(&view, cx);
        assert_eq!(got.get(..last), expected.get(..last), "caret was at {start}");
        assert!(got.iter().flatten().all(|line| !line.contains("**") && !line.contains("[[")), "{got:?}");
    }
}

#[gpui::test]
fn a_click_does_not_reveal_a_line_and_a_selection_does_not_either(cx: &mut TestAppContext) {
    let (view, cx) = reading(NOTE, cx);
    let before = drawn(&view, cx);
    click(&view, cx, offset_of(NOTE, "strong") + 2);
    assert_eq!(drawn(&view, cx), before, "the line of the click keeps its markup hidden");
    view.update(cx, |view, cx| view.select_all(cx));
    paint(&view, cx);
    assert_eq!(drawn(&view, cx), before, "a selection does not reveal markup");
}

#[gpui::test]
fn direct_edit_actions_are_inert_in_reading_mode(cx: &mut TestAppContext) {
    let (view, cx) = reading("body", cx);
    focus(&view, cx);
    view.update(cx, |v, cx| v.insert("!", cx));
    let actions: Vec<Box<dyn gpui::Action>> = vec![
        Box::new(crate::Backspace),
        Box::new(crate::Delete),
        Box::new(crate::format::DeleteWordBack),
        Box::new(crate::format::DeleteWordForward),
        Box::new(crate::Enter),
        Box::new(crate::ShiftEnter),
        Box::new(crate::Tab),
        Box::new(crate::ShiftTab),
        Box::new(crate::Undo),
        Box::new(crate::Redo),
        Box::new(crate::Paste),
        Box::new(crate::PastePlain),
    ];
    for action in actions {
        cx.update(|window, app| window.dispatch_action(action, app));
        paint(&view, cx);
        assert_eq!(text(&view, cx), "!body");
    }
}

#[gpui::test]
fn nothing_can_be_typed(cx: &mut TestAppContext) {
    let (view, cx) = reading(NOTE, cx);
    let log = events(&view, cx);
    cx.write_to_clipboard(ClipboardItem::new_string("pasted".into()));
    view.update(cx, |view, cx| view.select_all(cx));
    for keys in ["backspace", "delete", "enter", "tab", "shift-tab", "secondary-v", "secondary-x", "secondary-b"] {
        press(&view, cx, keys);
    }
    cx.simulate_input("typed");
    view.update(cx, |view, cx| {
        view.move_to(3, cx);
        view.command(crate::format::Cmd::DeleteLine, cx);
        view.drop_paths(vec!["a.png".into()], point(px(10.), px(10.)), cx);
    });
    paint(&view, cx);
    assert_eq!(text(&view, cx), NOTE);
    assert!(log.borrow().is_empty(), "no event: {:?}", log.borrow());
}

#[gpui::test]
fn the_host_still_edits(cx: &mut TestAppContext) {
    let (view, cx) = reading("one two", cx);
    let log = events(&view, cx);
    view.update(cx, |view, cx| {
        view.edit(&olivin_core::Edit { range: 0..3, text: "1".into() }, cx);
    });
    assert_eq!(text(&view, cx), "1 two");
    view.update(cx, |view, cx| view.set_text("new".into(), cx));
    assert_eq!(text(&view, cx), "new");
    view.update(cx, |view, cx| view.insert("!", cx));
    assert_eq!(text(&view, cx), "!new");
    assert_eq!(log.borrow().iter().filter(|event| **event == EditorEvent::Changed).count(), 2);
}

#[gpui::test]
fn a_click_on_a_task_box_ticks_it_in_one_undo_step(cx: &mut TestAppContext) {
    let (view, cx) = open("- [ ] task\n\nx", cx);
    focus(&view, cx);
    view.update(cx, |view, cx| view.move_to(12, cx));
    set_mode(&view, cx, Mode::Reading);
    let log = events(&view, cx);

    click_in(&view, cx, 0, px(12.), px(8.));
    assert_eq!(text(&view, cx), "- [x] task\n\nx");
    assert_eq!(*log.borrow(), [EditorEvent::Changed], "one Changed");
    assert_eq!(caret(&view, cx), 12, "the caret stays");

    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), "- [x] task\n\nx", "undo is not a key of this mode");
    set_mode(&view, cx, Mode::LivePreview);
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), "- [ ] task\n\nx", "one step takes it back");
}

#[gpui::test]
fn a_plain_click_follows_a_link(cx: &mut TestAppContext) {
    let (view, cx) = reading("see [[Note]] and [text](https://example.org)", cx);
    let log = events(&view, cx);
    click(&view, cx, 7);
    assert!(
        matches!(log.borrow().as_slice(), [EditorEvent::OpenLink(link)] if link.target == "Note"),
        "{:?}",
        log.borrow()
    );
    log.borrow_mut().clear();
    click(&view, cx, offset_of(view.read_with(cx, |view, _| view.text().to_owned()).as_str(), "text") + 1);
    assert_eq!(*log.borrow(), [EditorEvent::OpenUrl("https://example.org".into())]);
    log.borrow_mut().clear();
    click(&view, cx, 1);
    assert!(log.borrow().is_empty(), "plain text follows nothing");
}

#[gpui::test]
fn a_drag_that_starts_on_a_link_selects_and_follows_nothing(cx: &mut TestAppContext) {
    let (view, cx) = reading("see [[Note]] and more", cx);
    let log = events(&view, cx);
    let start = point_at(&view, cx, 7);
    let end = point_at(&view, cx, 18);
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    assert!(log.borrow().is_empty(), "{:?}", log.borrow());
    assert!(selection(&view, cx).is_some_and(|range| range.len() > 5));
}

#[gpui::test]
fn a_selection_is_copied_as_source(cx: &mut TestAppContext) {
    let source = "one **two** three";
    let (view, cx) = reading(source, cx);
    let start = point_at(&view, cx, 0);
    let end = point_at(&view, cx, source.len());
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    let range = selection(&view, cx).unwrap_or_default();
    assert!(range.len() > 8, "{range:?}");
    press(&view, cx, "secondary-c");
    let copied = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
    assert_eq!(copied, source.get(range).unwrap_or_default());

    press(&view, cx, "secondary-a");
    press(&view, cx, "secondary-c");
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some(source));

    // No selection, nothing copied: the line of a hidden caret is not the user's.
    cx.write_to_clipboard(ClipboardItem::new_string("keep".into()));
    view.update(cx, |view, cx| view.move_to(2, cx));
    press(&view, cx, "secondary-c");
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("keep"));
}

#[gpui::test]
fn double_click_selects_a_word(cx: &mut TestAppContext) {
    let (view, cx) = reading("alpha beta gamma", cx);
    let at = point_at(&view, cx, 8);
    cx.simulate_event(gpui::MouseDownEvent {
        position: at,
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count: 2,
        first_mouse: false,
    });
    assert_eq!(selection(&view, cx), Some(6..10));
}

#[gpui::test]
fn find_opens_and_walks_but_replace_does_not_open(cx: &mut TestAppContext) {
    let (view, cx) = reading("word one\nword two\nword three", cx);
    press(&view, cx, "secondary-f");
    assert!(view.read_with(cx, |view, _| view.find_shown()));
    cx.simulate_input("word");
    paint(&view, cx);
    assert_eq!(selection(&view, cx), Some(0..4));
    press(&view, cx, "enter");
    assert_eq!(selection(&view, cx), Some(9..13));
    press(&view, cx, "enter");
    assert_eq!(selection(&view, cx), Some(18..22));
    assert_eq!(text(&view, cx), "word one\nword two\nword three");

    // Nothing was painted of a replace row before: the headless window keeps the bounds it has seen.
    for keys in ["secondary-h", "secondary-alt-f"] {
        press(&view, cx, keys);
        assert!(cx.debug_bounds("find-replace-field").is_none(), "{keys}");
        assert!(cx.debug_bounds("find-field").is_some(), "find stays: {keys}");
    }
}

fn paragraphs(count: usize) -> String {
    (0..count).map(|index| format!("paragraph {index}\n")).collect()
}

#[gpui::test]
fn the_keys_scroll_and_there_is_no_caret_to_move(cx: &mut TestAppContext) {
    let (view, cx) = reading(&paragraphs(200), cx);
    let line = line_height(&view, cx);
    assert_eq!(scroll(&view, cx), px(0.));

    press(&view, cx, "down");
    assert_eq!(scroll(&view, cx), line);
    press(&view, cx, "up");
    assert_eq!(scroll(&view, cx), px(0.));
    press(&view, cx, "pagedown");
    let page = scroll(&view, cx);
    assert!(page > line * 10. && page < px(HEIGHT), "a page: {page:?}");
    press(&view, cx, "pageup");
    assert_eq!(scroll(&view, cx), px(0.));
    press(&view, cx, "secondary-end");
    assert!(scroll(&view, cx) > px(2000.));
    press(&view, cx, "secondary-home");
    assert_eq!(scroll(&view, cx), px(0.));
    press(&view, cx, "secondary-down");
    assert!(scroll(&view, cx) > px(2000.));

    for keys in ["left", "right", "home", "end", "shift-down", "alt-right"] {
        press(&view, cx, keys);
    }
    assert_eq!(caret(&view, cx), 0, "no key moves a caret");
    assert_eq!(selection(&view, cx), None);
}

#[gpui::test]
fn switching_keeps_the_scroll_and_gives_the_caret_back(cx: &mut TestAppContext) {
    let source = paragraphs(200);
    let (view, cx) = open(&source, cx);
    focus(&view, cx);
    let line_40 = offset_of(&source, "paragraph 40\n");
    view.update(cx, |view, cx| view.move_to(line_40, cx));
    paint(&view, cx);
    paint(&view, cx);
    let at = scroll(&view, cx);
    assert!(at > px(0.));

    set_mode(&view, cx, Mode::Reading);
    assert_eq!(scroll(&view, cx), at, "into Reading");
    assert_eq!(caret(&view, cx), line_40);
    set_mode(&view, cx, Mode::LivePreview);
    assert_eq!(scroll(&view, cx), at, "and back");
    assert_eq!(caret(&view, cx), line_40);
    set_mode(&view, cx, Mode::Source);
    set_mode(&view, cx, Mode::Reading);
    assert_eq!(scroll(&view, cx), at, "from Source");
}

fn strict(view: &Entity<Editor>, cx: &mut VisualTestContext, on: bool) {
    view.update(cx, |view, cx| view.set_strict_line_breaks(on, cx));
    paint(view, cx);
}

#[gpui::test]
fn strict_joins_soft_breaks_only_in_reading(cx: &mut TestAppContext) {
    let (view, cx) = reading("one \r\n  two\nthree", cx);
    assert!(!view.read_with(cx, |view, _| view.strict_line_breaks()));
    assert_eq!(heights(&view, cx).len(), 3);
    strict(&view, cx, true);
    assert_eq!(drawn(&view, cx), [Some("one two three".into())]);
    assert_eq!(heights(&view, cx), [line_height(&view, cx)]);
    for mode in [Mode::LivePreview, Mode::Source] {
        set_mode(&view, cx, mode);
        assert_eq!(heights(&view, cx).len(), 3, "{mode:?}");
    }
    set_mode(&view, cx, Mode::Reading);
    strict(&view, cx, false);
    assert_eq!(heights(&view, cx).len(), 3);
}

#[gpui::test]
fn strict_joins_item_and_quote_continuations_but_not_block_boundaries(cx: &mut TestAppContext) {
    let source = "---\na: 1\nb: 2\n---\n\
One\n# Heading\n- first\n  continued\n- second\n\n\
> quote\n> continued\n\n\
| a |\n|---|\n| b |\n\n\
```\ncode one\ncode two\n```\n\n\
$$\nx +\ny\n$$";
    let (view, cx) = reading(source, cx);
    let rows = heights(&view, cx).len();
    strict(&view, cx, true);
    assert_eq!(heights(&view, cx).len(), rows - 2);
    let strings = drawn(&view, cx);
    assert!(strings.contains(&Some("first continued".into())), "{strings:?}");
    assert!(strings.contains(&Some("second".into())), "{strings:?}");
    assert!(strings.contains(&Some("quote continued".into())), "{strings:?}");
}

#[gpui::test]
fn strict_keeps_all_three_hard_breaks(cx: &mut TestAppContext) {
    let source = "one  \ntwo\\\nthree<br>\nfour\nfive";
    let (view, cx) = reading(source, cx);
    strict(&view, cx, true);
    let y: Vec<_> = ["one", "two", "three", "four", "five"]
        .into_iter()
        .map(|word| point_at(&view, cx, offset_of(source, word) + 1).y)
        .collect();
    let line = line_height(&view, cx);
    assert_eq!(y, [y[0], y[0] + line, y[0] + line * 2., y[0] + line * 3., y[0] + line * 3.]);
}

#[gpui::test]
fn joined_text_follows_links_toggles_tasks_copies_source_and_marks_find(cx: &mut TestAppContext) {
    let source = "- [ ] first\n  see [[Note]] second";
    let (view, cx) = reading(source, cx);
    strict(&view, cx, true);
    assert_eq!(heights(&view, cx).len(), 1);
    let log = events(&view, cx);
    click(&view, cx, offset_of(source, "Note") + 1);
    assert!(matches!(log.borrow().as_slice(), [EditorEvent::OpenLink(link)] if link.target == "Note"));
    click_in(&view, cx, 0, px(12.), px(8.));
    assert_eq!(text(&view, cx), source.replacen("[ ]", "[x]", 1));
    paint(&view, cx);

    let start = point_at(&view, cx, offset_of(source, "first") + 1);
    let end = point_at(&view, cx, source.len());
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    let range = selection(&view, cx).unwrap();
    let updated = text(&view, cx);
    let copied = updated.get(range).unwrap();
    assert!(copied.contains("\n  see [[Note]]"));
    press(&view, cx, "secondary-c");
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some(copied));

    press(&view, cx, "secondary-f");
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("second");
    paint(&view, cx);
    let start = offset_of(source, "second");
    assert_eq!(selection(&view, cx), Some(start..source.len()));
    let rects = view.read_with(cx, |view, _| {
        let ranges = view.find_matches();
        assert_eq!(ranges.as_slice(), std::slice::from_ref(&(start..source.len())));
        view.layout.borrow().selection_rects(ranges[0].clone(), point(px(0.), px(0.)))
    });
    assert_eq!(rects.len(), 1);
    assert_eq!(rects[0].origin.y, px(0.));
    assert!(rects[0].size.width > px(0.));
}

#[gpui::test]
fn switching_with_strict_keeps_the_same_part_of_the_note_in_view(cx: &mut TestAppContext) {
    let source: String = (0..100).map(|i| format!("first line of section {i}\nsecond line\n\n")).collect();
    let (view, cx) = open(&source, cx);
    strict(&view, cx, true);
    cx.simulate_event(gpui::ScrollWheelEvent {
        position: point(px(200.), px(220.)),
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-1450.))),
        modifiers: Modifiers::none(),
        touch_phase: gpui::TouchPhase::Moved,
    });
    paint(&view, cx);
    let at = scroll(&view, cx);
    assert!(at > px(1000.));
    let offset = view.read_with(cx, |view, _| view.layout.borrow().index_for_point(point(px(0.), at)));
    let y = point_at(&view, cx, offset).y;
    for mode in [Mode::Reading, Mode::LivePreview, Mode::Reading, Mode::Source, Mode::Reading] {
        set_mode(&view, cx, mode);
        let new_y = point_at(&view, cx, offset).y;
        let line = line_height(&view, cx);
        assert!(new_y >= y - line && new_y <= y + line, "{mode:?}: {new_y:?}, was {y:?}");
        assert_eq!(caret(&view, cx), 0);
    }
}

#[gpui::test]
fn a_field_of_one_line_has_no_reading_mode(cx: &mut TestAppContext) {
    cx.update(init);
    let (field, cx) = cx.add_window_view(|_, cx| Editor::single_line("text".into(), "", cx));
    field.update(cx, |field, cx| field.set_mode(Mode::Reading, cx));
    assert_eq!(field.read_with(cx, |field, _| field.mode()), Mode::LivePreview);
}

#[gpui::test]
fn a_plain_click_on_a_footnote_reference_scrolls_to_its_definition(cx: &mut TestAppContext) {
    let source = format!("note[^1] here\n\n{}[^1]: the note", paragraphs(100));
    let (view, cx) = reading(&source, cx);
    assert_eq!(scroll(&view, cx), px(0.));
    click(&view, cx, 5);
    paint(&view, cx);
    assert!(scroll(&view, cx) > px(1000.), "{:?}", scroll(&view, cx));
    assert_eq!(caret(&view, cx), 0, "the caret stays");
}

#[gpui::test]
fn a_click_on_the_chevron_of_a_callout_folds_it(cx: &mut TestAppContext) {
    let (view, cx) = reading("> [!note]- A title\n> one\n\nafter", cx);
    assert_eq!(heights(&view, cx).get(1), Some(&px(0.)), "folded");
    let width = view.read_with(cx, |view, _| view.column.get().size.width);
    click_in(&view, cx, 0, width - px(12.), px(8.));
    paint(&view, cx);
    assert!(heights(&view, cx).get(1).is_some_and(|height| *height > px(0.)), "unfolded");
    assert_eq!(text(&view, cx), "> [!note]- A title\n> one\n\nafter");
}

#[gpui::test]
fn a_table_has_no_menu(cx: &mut TestAppContext) {
    let (view, cx) = reading("| a | b |\n|---|---|\n| 1 | 2 |\n\nend", cx);
    let log = events(&view, cx);
    let at = point_at(&view, cx, 0);
    let at = point(at.x + px(20.), at.y + px(60.));
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
    paint(&view, cx);
    assert!(cx.debug_bounds("table-menu").is_none());
    assert!(log.borrow().is_empty());
}

#[gpui::test]
fn the_pointer_is_a_hand_over_a_link_and_an_arrow_elsewhere(cx: &mut TestAppContext) {
    let (view, cx) = open("plain [[Note]] and [t](https://example.org)\n\n> [!note]- T\n> body", cx);
    let style = |view: &Entity<Editor>, cx: &mut VisualTestContext| view.read_with(cx, |view, _| view.cursor_style());
    assert!(matches!(style(&view, cx), CursorStyle::IBeam), "Live Preview");
    set_mode(&view, cx, Mode::Reading);
    assert!(matches!(style(&view, cx), CursorStyle::Arrow));
    let on_link = point_at(&view, cx, 9);
    cx.simulate_mouse_move(on_link, None, Modifiers::none());
    assert!(matches!(style(&view, cx), CursorStyle::PointingHand), "over [[Note]]");
    let on_text = point_at(&view, cx, 1);
    cx.simulate_mouse_move(on_text, None, Modifiers::none());
    assert!(matches!(style(&view, cx), CursorStyle::Arrow), "over plain text");
    let on_url = point_at(&view, cx, 25);
    cx.simulate_mouse_move(on_url, None, Modifiers::none());
    assert!(matches!(style(&view, cx), CursorStyle::PointingHand), "over a web link");
}

const EMBEDDING: &str = "before\n![[Note]]\nnext";

/// A note with one embedded note whose text is `body`, in Reading.
fn embedded<'a>(body: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, Entity<Editor>, &'a mut VisualTestContext) {
    let (view, cx) = open(EMBEDDING, cx);
    focus(&view, cx);
    view.update(cx, |editor, cx| {
        let link = editor.embeds().remove(0);
        editor.set_embeds(vec![(link, Embed::Note { name: "Note".into(), text: body.into() })], cx);
    });
    set_mode(&view, cx, Mode::Reading);
    let child = view.read_with(cx, |editor, _| editor.embed_passage("before\n".len())).map(|(_, child)| child);
    let child = child.unwrap_or_else(|| view.clone());
    (view, child, cx)
}

#[gpui::test]
fn an_embedded_note_cannot_be_edited_and_its_links_are_followed(cx: &mut TestAppContext) {
    let (host, child, cx) = embedded("go to [[Other]] now", cx);
    assert_eq!(child.read_with(cx, |child, _| child.mode()), Mode::Reading);
    let log = events(&host, cx);

    // A click in the passage focuses it; typing in it changes nothing.
    let bounds = host.read_with(cx, |editor, _| editor.embed_passage("before\n".len())).map(|(bounds, _)| bounds);
    let bounds = bounds.unwrap_or_default();
    cx.simulate_click(point(bounds.left() + px(2.), bounds.top() + px(5.)), Modifiers::none());
    paint(&host, cx);
    cx.simulate_input("typed");
    cx.simulate_keystrokes("backspace enter secondary-v");
    paint(&host, cx);
    assert_eq!(child.read_with(cx, |child, _| child.text().to_owned()), "go to [[Other]] now");
    assert_eq!(text(&host, cx), EMBEDDING);
    assert!(
        !log.borrow().iter().any(|event| matches!(event, EditorEvent::EmbedEdited { .. } | EditorEvent::Changed)),
        "{:?}",
        log.borrow()
    );

    // A plain click on the link follows it.
    let at = child.read_with(cx, |child, _| {
        let origin = child.text_origin(child.column.get());
        let caret = child.layout.borrow().caret(8);
        point(origin.x + caret.x + px(2.), origin.y + caret.y + px(3.))
    });
    cx.simulate_click(at, Modifiers::none());
    assert!(
        // The host names the passage the link was followed in.
        log.borrow()
            .iter()
            .any(|event| matches!(event, EditorEvent::OpenLinkFrom { link, .. } if link.target == "Other")),
        "{:?}",
        log.borrow()
    );
}

#[gpui::test]
fn suggestions_do_not_open(cx: &mut TestAppContext) {
    let (view, cx) = open("see [[No", cx);
    focus(&view, cx);
    view.update(cx, |view, cx| view.move_to_end(cx));
    let log = events(&view, cx);
    set_mode(&view, cx, Mode::Reading);
    assert_eq!(*log.borrow(), [EditorEvent::Suggest(None)], "the request is withdrawn on the way in");
    log.borrow_mut().clear();
    view.update(cx, |view, cx| view.move_to_end(cx));
    assert!(log.borrow().is_empty());
}
