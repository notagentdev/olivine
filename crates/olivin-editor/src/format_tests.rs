//! Tests of the formatting and list commands: a table for the pure functions, run again through an editor
//! with its undo, then keys on a real window.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    AnyView, ClipboardItem, DummyKeyboardMapper, Entity, KeyBinding, TestAppContext, VisualTestContext, point, px, size,
};

use crate::format::{Cmd, Mark, commands};
use crate::{Editor, EditorEvent, init};

const WIDTH: f32 = 800.0;
const HEIGHT: f32 = 600.0;

/// A text with the selection written into it between `«` and `»`.
fn parse(marked: &str) -> (String, Range<usize>) {
    let start = marked.find('«').unwrap_or(0);
    let text = marked.replacen('«', "", 1);
    let end = text.find('»').unwrap_or(start);
    (text.replacen('»', "", 1), start..end)
}

fn show(text: &str, selection: &Range<usize>) -> String {
    let mut out = text.to_owned();
    out.insert(selection.end, '»');
    out.insert(selection.start, '«');
    out
}

const BOLD: Cmd = Cmd::Mark(Mark::Bold);
const ITALIC: Cmd = Cmd::Mark(Mark::Italic);
const STRIKE: Cmd = Cmd::Mark(Mark::Strike);
const HIGHLIGHT: Cmd = Cmd::Mark(Mark::Highlight);
const CODE: Cmd = Cmd::Mark(Mark::Code);
const COMMENT: Cmd = Cmd::Mark(Mark::Comment);

/// Each row: the command, the text with its selection, and the text with the selection after it; `None`
/// when the command changes nothing.
#[rustfmt::skip]
const ROWS: &[(Cmd, &str, Option<&str>)] = &[
    // Marks with a selection: on, off from inside and from outside, spaces stay outside.
    (BOLD, "a «word» b", Some("a **«word»** b")),
    (BOLD, "a **«word»** b", Some("a «word» b")),
    (BOLD, "a «**word**» b", Some("a «word» b")),
    (BOLD, "a« word »b", Some("a **«word»** b")),
    (BOLD, "a« **word** »b", Some("a «word» b")),
    (STRIKE, "a «word» b", Some("a ~~«word»~~ b")),
    (STRIKE, "a ~~«word»~~ b", Some("a «word» b")),
    (HIGHLIGHT, "a «word» b", Some("a ==«word»== b")),
    (HIGHLIGHT, "a «==word==» b", Some("a «word» b")),
    (CODE, "a «word» b", Some("a `«word»` b")),
    (CODE, "a `«word»` b", Some("a «word» b")),
    (COMMENT, "a «word» b", Some("a %%«word»%% b")),
    (COMMENT, "a %%«word»%% b", Some("a «word» b")),
    (BOLD, "«   »", None),
    // A word at the caret keeps the caret in it; an empty pair, and off again.
    (ITALIC, "a wo«»rd b", Some("a *wo«»rd* b")),
    (ITALIC, "a «»word b", Some("a *«»word* b")),
    (ITALIC, "a word«» b", Some("a *word«»* b")),
    (ITALIC, "a *wo«»rd* b", Some("a wo«»rd b")),
    (BOLD, "a **wo«»rd** b", Some("a wo«»rd b")),
    (BOLD, "a «» b", Some("a **«»** b")),
    (BOLD, "a **«»** b", Some("a «» b")),
    (CODE, "a «» b", Some("a `«»` b")),
    (CODE, "a `«»` b", Some("a «» b")),
    (ITALIC, "«»", Some("*«»*")),
    // Italic and bold do not confuse each other.
    (ITALIC, "**«word»**", Some("***«word»***")),
    (ITALIC, "***«word»***", Some("**«word»**")),
    (BOLD, "***«word»***", Some("*«word»*")),
    (BOLD, "*«word»*", Some("***«word»***")),
    (ITALIC, "**wo«»rd**", Some("***wo«»rd***")),
    (ITALIC, "*«word»*", Some("«word»")),
    (BOLD, "**«word»**", Some("«word»")),
    (ITALIC, "_«word»_", Some("«word»")),
    (BOLD, "__«word»__", Some("«word»")),
    (ITALIC, "__«word»__", Some("__*«word»*__")),
    (ITALIC, "snake_ca«»se", Some("*snake_ca«»se*")),
    // A selection over lines: a pair per line that is not blank, all off in one command.
    (BOLD, "«one\n\ntwo\nthree»", Some("**«one**\n\n**two**\n**three»**")),
    (BOLD, "«**one**\n\n**two**\n**three**»", Some("«one\n\ntwo\nthree»")),
    (ITALIC, "one\n«two\n  three»\nfour", Some("one\n*«two*\n  *three»*\nfour")),
    (BOLD, "«a\r\nb»", Some("**«a**\r\n**b»**")),
    (BOLD, "«**one**\ntwo»", Some("«**one**\n**two»**")),
    (BOLD, "ä «öü» é", Some("ä **«öü»** é")),
    (BOLD, "ä **öü«»** é", Some("ä öü«» é")),
    (STRIKE, "ä «» é", Some("ä ~~«»~~ é")),
    // Links.
    (Cmd::Link, "a «text» b", Some("a [text](«») b")),
    (Cmd::Link, "a «https://x.org/a» b", Some("a [«»](https://x.org/a) b")),
    (Cmd::Link, "a «http://x.org» b", Some("a [«»](http://x.org) b")),
    (Cmd::Link, "a «https://x.org y» b", Some("a [https://x.org y](«») b")),
    (Cmd::Link, "a «» b", Some("a [«»]() b")),
    (Cmd::Link, "ä «ö» é", Some("ä [ö](«») é")),
    // Task boxes.
    (Cmd::Task, "pla«»in", Some("- [ ] pla«»in")),
    (Cmd::Task, "- a«»", Some("- [ ] a«»")),
    (Cmd::Task, "- [ ] a«»", Some("- [x] a«»")),
    (Cmd::Task, "- [x] a«»", Some("- [ ] a«»")),
    (Cmd::Task, "- [X] a«»", Some("- [ ] a«»")),
    (Cmd::Task, "1. a«»", Some("1. [ ] a«»")),
    (Cmd::Task, "«a\n- [x] b\n- [ ] c»", Some("«- [ ] a\n- [ ] b\n- [ ] c»")),
    (Cmd::Task, "«- [ ] a\n- [x] b\n- c»", Some("«- [x] a\n- [x] b\n- [x] c»")),
    (Cmd::Task, "«a\n\nb»", Some("«- [ ] a\n\n- [ ] b»")),
    (Cmd::Task, "- a\n  - x«»", Some("- a\n  - [ ] x«»")),
    (Cmd::Task, "  indented«»", Some("  - [ ] indented«»")),
    (Cmd::Numbered, "- a\n  - b«»", Some("- a\n  1. b«»")),
    (Cmd::Task, "> - a«»", Some("> - [ ] a«»")),
    (Cmd::Task, "> - [ ] a«»", Some("> - [x] a«»")),
    (Cmd::Task, "> a«»", Some("> - [ ] a«»")),
    (Cmd::Task, "ä - ö«»", Some("- [ ] ä - ö«»")),
    (Cmd::Task, "«a\r\nb»", Some("«- [ ] a\r\n- [ ] b»")),
    (Cmd::Task, "«»", Some("- [ ] «»")),
    (Cmd::Task, "```\n«code»\n```", None),
    // Headings.
    (Cmd::Heading(1), "«»text", Some("# «»text")),
    (Cmd::Heading(3), "text«»", Some("### text«»")),
    (Cmd::Heading(1), "## a«»", Some("# a«»")),
    (Cmd::Heading(2), "# a«»", Some("## a«»")),
    (Cmd::Heading(1), "# a«»", Some("a«»")),
    (Cmd::Heading(6), "###### a«»", Some("a«»")),
    (Cmd::Heading(0), "## a«»", Some("a«»")),
    (Cmd::Heading(0), "a«»", None),
    (Cmd::Heading(1), "«a\n# b»", Some("«# a\n# b»")),
    (Cmd::Heading(1), "«# a\n# b»", Some("«a\nb»")),
    (Cmd::Heading(2), "«# a\n\n## b\nc»", Some("«## a\n\n## b\n## c»")),
    (Cmd::Heading(1), "#tag«»", Some("# #tag«»")),
    (Cmd::Heading(2), "- a«»", Some("- ## a«»")),
    (Cmd::Heading(1), "> a«»", Some("> # a«»")),
    (Cmd::Heading(1), "ä«»", Some("# ä«»")),
    // Bullet and numbered lists, and the quote.
    (Cmd::Bullet, "a«»", Some("- a«»")),
    (Cmd::Bullet, "- a«»", Some("a«»")),
    (Cmd::Bullet, "- [ ] a«»", Some("a«»")),
    (Cmd::Bullet, "«a\n- b\n\n1. c»", Some("«- a\n- b\n\n- c»")),
    (Cmd::Bullet, "«- a\n\n- b»", Some("«a\n\nb»")),
    (Cmd::Numbered, "a«»", Some("1. a«»")),
    (Cmd::Numbered, "x\n«y»", Some("x\n«1. y»")),
    (Cmd::Numbered, "1. a\n2. b\n«c»", Some("1. a\n2. b\n«3. c»")),
    (Cmd::Numbered, "«- a\n- b»", Some("«1. a\n2. b»")),
    (Cmd::Numbered, "«1. a\n2. b»", Some("«a\nb»")),
    (Cmd::Bullet, "«1. a\n2. b»", Some("«- a\n- b»")),
    (Cmd::Numbered, "- [ ] a«»", Some("1. [ ] a«»")),
    (Cmd::Bullet, "1. [x] a«»", Some("- [x] a«»")),
    (Cmd::Numbered, "«a\n\nb»", Some("«1. a\n\n2. b»")),
    (Cmd::Numbered, "3) a\n«b»", Some("3) a\n«4. b»")),
    (Cmd::SwapUp, "ä\nö«ü»", Some("ö«ü»\nä")),
    (Cmd::Numbered, "ä«»", Some("1. ä«»")),
    (Cmd::Quote, "a«»", Some("> a«»")),
    (Cmd::Quote, "> a«»", Some("a«»")),
    (Cmd::Quote, "«a\n> b»", Some("«> a\n> b»")),
    (Cmd::Quote, "«> a\n\n> b»", Some("«a\n\nb»")),
    (Cmd::Quote, "> > a«»", Some("> a«»")),
    (Cmd::Quote, "- a«»", Some("> - a«»")),
    (Cmd::Quote, "«a\r\nb»", Some("«> a\r\n> b»")),
    // Moving lines.
    (Cmd::SwapUp, "a\n«b»\nc", Some("«b»\na\nc")),
    (Cmd::SwapDown, "a\n«b»\nc", Some("a\nc\n«b»")),
    (Cmd::SwapDown, "«a\nb»\nc\nd", Some("c\n«a\nb»\nd")),
    (Cmd::SwapUp, "a\nb\n«c\nd»", Some("a\n«c\nd»\nb")),
    (Cmd::SwapUp, "a\nb«»\nc", Some("b«»\na\nc")),
    (Cmd::SwapUp, "«a»\nb", None),
    (Cmd::SwapDown, "a\n«b»", None),
    (Cmd::SwapDown, "a\n«b»\n", None),
    (Cmd::SwapDown, "a\n\n«b»", None),
    (Cmd::SwapUp, "a\n\n«b»", Some("a\n«b»\n")),
    (Cmd::SwapUp, "a\r\n«b»\r\nc", Some("«b»\r\na\r\nc")),
    (Cmd::SwapDown, "a\r\n«b»\r\nc", Some("a\r\nc\r\n«b»")),
    (Cmd::SwapDown, "ä\n«ö»\nü", Some("ä\nü\n«ö»")),
    (
        Cmd::SwapDown,
        "- «a»\n  - a1\n  - a2\n- b\n  - b1\n  - b2\n- c",
        Some("- b\n  - b1\n  - b2\n- «a»\n  - a1\n  - a2\n- c"),
    ),
    (
        Cmd::SwapUp,
        "- a\n  - a1\n  - a2\n- «b»\n  - b1\n  - b2\n- c",
        Some("- «b»\n  - b1\n  - b2\n- a\n  - a1\n  - a2\n- c"),
    ),
    (Cmd::SwapUp, "- a\n  - «a1»\n  - a2\n- b", None),
    (Cmd::SwapDown, "- a\n  - a1\n  - «a2»\n- b", None),
    (Cmd::SwapUp, "- a\n  - a1\n  - «a2»\n- b", Some("- a\n  - «a2»\n  - a1\n- b")),
    (Cmd::SwapDown, "- a\n  - «a1»\n  - a2\n- b", Some("- a\n  - a2\n  - «a1»\n- b")),
    (Cmd::SwapUp, "- «a»\n- b", None),
    (Cmd::SwapDown, "- a\n- «b»", None),
    (Cmd::SwapDown, "- «a»\n\n- b", Some("- b\n\n- «a»")),
    (Cmd::SwapDown, "- «a»\n  cont\n- b", Some("- b\n- «a»\n  cont")),
    (Cmd::SwapDown, "# T\n- «a»\n\nText", None),
    // Delete and duplicate.
    (Cmd::DeleteLine, "a\nb«»\nc", Some("a\nc«»")),
    (Cmd::DeleteLine, "a\n«»b\nc", Some("a\n«»c")),
    (Cmd::DeleteLine, "a\nxy«»\nlonger", Some("a\nlo«»nger")),
    (Cmd::DeleteLine, "«a\nb\nc»\nd", Some("d«»")),
    (Cmd::DeleteLine, "a\nb«»", Some("a«»")),
    (Cmd::DeleteLine, "a«»", Some("«»")),
    (Cmd::DeleteLine, "a\r\nb«»\r\nc", Some("a\r\nc«»")),
    (Cmd::DeleteLine, "a\r\nb«»", Some("a«»")),
    (Cmd::DeleteLine, "ä\nöü«»\nxyz", Some("ä\nxy«»z")),
    (Cmd::DeleteLine, "«»", None),
    (Cmd::DuplicateLine, "a\nb«»\nc", Some("a\nb\nb«»\nc")),
    (Cmd::DuplicateLine, "a\nb«»", Some("a\nb\nb«»")),
    (Cmd::DuplicateLine, "«a\nb\nc»\nd", Some("a\nb\nc\n«a\nb\nc»\nd")),
    (Cmd::DuplicateLine, "a\r\nb«»\r\nc", Some("a\r\nb\r\nb«»\r\nc")),
    (Cmd::DuplicateLine, "a\r\nb«»", Some("a\r\nb\r\nb«»")),
    (Cmd::DuplicateLine, "ä«ö»ü", Some("äöü\nä«ö»ü")),
    (Cmd::DuplicateLine, "«»", Some("\n«»")),
];

#[test]
fn the_pure_commands_make_the_text_of_the_table() {
    for (command, before, after) in ROWS {
        let (text, selection) = parse(before);
        let change = command.apply(&text, &selection);
        match after {
            None => assert_eq!(change, None, "{command:?} on {before:?} changes nothing"),
            Some(after) => {
                let Some(change) = change else { panic!("{command:?} on {before:?} did nothing") };
                let new = change.edit.apply(&text).unwrap_or_default();
                assert_eq!(show(&new, &change.select), *after, "{command:?} on {before:?}");
            }
        }
    }
}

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

fn focus(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    let handle = view.read_with(cx, |view, _| view.focus_handle.clone());
    cx.update(|window, _| window.focus(&handle));
    paint(view, cx);
}

fn press(view: &Entity<Editor>, cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    paint(view, cx);
}

fn select(view: &Entity<Editor>, cx: &mut VisualTestContext, range: Range<usize>) {
    view.update(cx, |view, _| view.buffer.select(range));
}

fn text(view: &Entity<Editor>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, _| view.text().to_owned())
}

fn selection(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Range<usize> {
    view.read_with(cx, |view, _| view.buffer.selection().unwrap_or(view.buffer.cursor()..view.buffer.cursor()))
}

fn events(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Rc<RefCell<Vec<EditorEvent>>> {
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    cx.update(|_, app| {
        app.subscribe(view, move |_, event: &EditorEvent, _| sink.borrow_mut().push(event.clone())).detach()
    });
    log
}

#[gpui::test]
fn every_row_is_one_step_of_undo_and_undo_gives_the_text_back(cx: &mut TestAppContext) {
    let (view, cx) = open("", cx);
    for (command, before, after) in ROWS {
        let (source, range) = parse(before);
        view.update(cx, |view, cx| {
            view.set_text(source.clone(), cx);
            view.buffer.select(range.clone());
            let depth = view.buffer.undo_depth();
            view.command(*command, cx);
            let (expected, expected_selection) = parse(after.unwrap_or(before));
            assert_eq!(view.text(), expected, "{command:?} on {before:?}");
            if after.is_some() {
                let now = view.buffer.selection().unwrap_or(view.buffer.cursor()..view.buffer.cursor());
                assert_eq!(now, expected_selection, "selection of {command:?} on {before:?}");
                assert_eq!(view.buffer.undo_depth(), depth + 1, "one step: {command:?} on {before:?}");
                view.buffer.undo();
            }
            assert_eq!(view.text(), source, "undo of {command:?} on {before:?}");
            assert_eq!(view.buffer.undo_depth(), depth, "no step left or made: {command:?} on {before:?}");
        });
    }
}

#[gpui::test]
fn secondary_b_and_i_make_marks_with_one_change_each(cx: &mut TestAppContext) {
    let (view, cx) = open("one two three", cx);
    let log = events(&view, cx);
    focus(&view, cx);
    select(&view, cx, 4..7);
    press(&view, cx, "secondary-b");
    assert_eq!(text(&view, cx), "one **two** three");
    assert_eq!(selection(&view, cx), 6..9);
    assert_eq!(*log.borrow(), vec![EditorEvent::Changed]);
    press(&view, cx, "secondary-i");
    assert_eq!(text(&view, cx), "one ***two*** three");
    assert_eq!(selection(&view, cx), 7..10);
    assert_eq!(log.borrow().len(), 2);
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), "one **two** three");
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), "one two three");
}

#[gpui::test]
fn secondary_slash_k_and_l_write_a_comment_a_link_and_a_task(cx: &mut TestAppContext) {
    let (view, cx) = open("note", cx);
    let log = events(&view, cx);
    focus(&view, cx);
    select(&view, cx, 0..4);
    press(&view, cx, "secondary-k");
    assert_eq!(text(&view, cx), "[note]()");
    assert_eq!(selection(&view, cx), 7..7);
    press(&view, cx, "secondary-z");
    press(&view, cx, "secondary-/");
    assert_eq!(text(&view, cx), "%%note%%");
    press(&view, cx, "secondary-z");
    log.borrow_mut().clear();
    select(&view, cx, 2..2);
    press(&view, cx, "secondary-l");
    assert_eq!(text(&view, cx), "- [ ] note");
    press(&view, cx, "secondary-l");
    assert_eq!(text(&view, cx), "- [x] note");
    assert_eq!(log.borrow().len(), 2);
}

#[gpui::test]
fn alt_up_and_down_move_lines_and_secondary_shift_k_deletes_them(cx: &mut TestAppContext) {
    let (view, cx) = open("a\nb\nc", cx);
    let log = events(&view, cx);
    focus(&view, cx);
    select(&view, cx, 2..2);
    press(&view, cx, "alt-up");
    assert_eq!((text(&view, cx), selection(&view, cx)), ("b\na\nc".to_owned(), 0..0));
    log.borrow_mut().clear();
    // At the first line nothing happens: no step, no event.
    press(&view, cx, "alt-up");
    assert_eq!(text(&view, cx), "b\na\nc");
    assert!(log.borrow().is_empty());
    press(&view, cx, "alt-down");
    assert_eq!(text(&view, cx), "a\nb\nc");
    assert_eq!(log.borrow().len(), 1);
    press(&view, cx, "secondary-shift-k");
    assert_eq!(text(&view, cx), "a\nc");
    assert_eq!(log.borrow().len(), 2);
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), "a\nb\nc");
}

#[gpui::test]
fn copy_and_cut_without_a_selection_take_the_line(cx: &mut TestAppContext) {
    let (view, cx) = open("one\ntwo\nthree", cx);
    let log = events(&view, cx);
    focus(&view, cx);
    select(&view, cx, 5..5);
    press(&view, cx, "secondary-c");
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()), Some("two\n".to_owned()));
    assert!(log.borrow().is_empty());
    press(&view, cx, "secondary-x");
    assert_eq!(text(&view, cx), "one\nthree");
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()), Some("two\n".to_owned()));
    assert_eq!(log.borrow().len(), 1);
    // A selection is still what copy takes.
    select(&view, cx, 0..2);
    press(&view, cx, "secondary-c");
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()), Some("on".to_owned()));
}

#[gpui::test]
fn alt_backspace_and_alt_delete_delete_a_word(cx: &mut TestAppContext) {
    let (view, cx) = open("one two three", cx);
    let log = events(&view, cx);
    focus(&view, cx);
    select(&view, cx, 7..7);
    press(&view, cx, "alt-backspace");
    assert_eq!(text(&view, cx), "one  three");
    assert_eq!(selection(&view, cx), 4..4);
    press(&view, cx, "alt-delete");
    assert_eq!(text(&view, cx), "one three");
    assert_eq!(log.borrow().len(), 2);
    // With a selection they delete the selection.
    select(&view, cx, 0..2);
    press(&view, cx, "alt-backspace");
    assert_eq!(text(&view, cx), "e three");
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), "one three");
}

#[gpui::test]
fn a_passage_has_the_commands_too(cx: &mut TestAppContext) {
    cx.update(init);
    let passage: Vec<String> = crate::bindings("Passage").iter().map(unparsed).collect();
    for command in commands().iter().filter(|command| !command.id.starts_with("editor:open-search")) {
        if let Some(key) = command.key {
            assert!(passage.contains(&shown(key)), "{key} of {} is bound in a passage", command.id);
        }
    }
}

fn unparsed(binding: &KeyBinding) -> String {
    binding.keystrokes().iter().map(|stroke| stroke.unparse()).collect::<Vec<_>>().join(" ")
}

fn shown(key: &str) -> String {
    let parsed = KeyBinding::load(key, Box::new(crate::format::DeleteLine), None, false, None, &DummyKeyboardMapper);
    parsed.map(|binding| unparsed(&binding)).unwrap_or_default()
}

#[gpui::test]
fn a_one_line_field_has_the_word_deletes_and_nothing_else(cx: &mut TestAppContext) {
    cx.update(init);
    let (view, cx) = cx.add_window_view(|_, cx| Editor::single_line("one two".to_owned(), "", cx));
    cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
    paint(&view, cx);
    focus(&view, cx);
    let log = events(&view, cx);
    view.update(cx, |view, _| view.buffer.select(0..3));
    press(&view, cx, "secondary-b");
    press(&view, cx, "secondary-k");
    press(&view, cx, "alt-up");
    assert_eq!(text(&view, cx), "one two");
    assert!(log.borrow().is_empty());
    select(&view, cx, 7..7);
    press(&view, cx, "alt-backspace");
    assert_eq!(text(&view, cx), "one ");
    // Neither cut nor copy without a selection takes the whole field.
    cx.write_to_clipboard(ClipboardItem::new_string("kept".to_owned()));
    press(&view, cx, "secondary-c");
    press(&view, cx, "secondary-x");
    assert_eq!(text(&view, cx), "one ");
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()), Some("kept".to_owned()));
    let input: Vec<String> = crate::bindings("Input").iter().map(unparsed).collect();
    assert!(!input.contains(&shown("secondary-b")) && input.contains(&shown("alt-backspace")));
}

#[test]
fn the_table_of_commands_is_in_order_with_unique_ids_and_keys() {
    let table = commands();
    assert_eq!(table.len(), 51);
    assert_eq!(table.first().map(|command| command.id), Some("editor:toggle-bold"));
    assert_eq!(table.last().map(|command| command.id), Some("editor:unfold-all"));
    let mut ids: Vec<_> = table.iter().map(|command| command.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), table.len(), "ids are unique");
    let mut keys: Vec<_> = table.iter().filter_map(|command| command.key).collect();
    for key in &keys {
        let parsed =
            KeyBinding::load(key, Box::new(crate::format::DeleteLine), None, false, None, &DummyKeyboardMapper);
        assert!(parsed.is_ok(), "{key} parses");
    }
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), table.iter().filter(|command| command.key.is_some()).count(), "no key twice");
    for command in table {
        assert!(!(command.action)().name().is_empty(), "{}", command.id);
    }
}

#[gpui::test]
fn the_keys_of_the_editor_context_are_the_keys_of_the_table(cx: &mut TestAppContext) {
    cx.update(init);
    let keys: Vec<String> = crate::format::bindings("Editor").iter().map(unparsed).collect();
    for command in commands().iter().filter(|command| !command.id.starts_with("editor:open-search")) {
        if let Some(key) = command.key {
            assert!(keys.contains(&shown(key)), "{key} of {} is bound", command.id);
        }
    }
}

#[gpui::test]
#[ignore = "a benchmark, not a test"]
fn swapping_a_line_down_in_a_note_of_300000_bytes_is_fast(cx: &mut TestAppContext) {
    let note: String = (0..5000)
        .map(|index| match index % 5 {
            0 => format!("# A heading of some considerable length, number {index}\n"),
            1 => format!("- a list item with **strong** text and a #tag numbered {index}\n"),
            2 => format!("> a quote with *emphasis* and ~~struck~~ text, number {index}\n"),
            3 => format!("A paragraph with `code` and a [[Link]] in it, number {index}\n"),
            _ => format!("Just some plain prose of the length that an ordinary note has, number {index}\n"),
        })
        .collect();
    assert!(note.len() > 300_000);
    let (view, cx) = open(&note, cx);
    focus(&view, cx);
    let middle = note.len() / 2;
    select(&view, cx, middle..middle);
    for _ in 0..3 {
        press(&view, cx, "alt-down");
    }
    let mut times: Vec<_> = (0..15)
        .map(|_| {
            let start = Instant::now();
            press(&view, cx, "alt-down");
            start.elapsed()
        })
        .collect();
    times.sort();
    let median = times.get(times.len() / 2).copied().unwrap_or_default();
    println!("editor: swap line down in {} bytes took {median:?} (median of {})", note.len(), times.len());
    let start = Instant::now();
    let change = Cmd::SwapDown.apply(&note, &(middle..middle));
    println!(
        "editor: the pure swap alone took {:?} ({} bytes of edit)",
        start.elapsed(),
        change.map_or(0, |change| change.edit.text.len())
    );
}
