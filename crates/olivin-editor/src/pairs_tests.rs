use std::ops::Range;

use gpui::{ClipboardItem, Modifiers, TestAppContext};
use olivin_markdown::syntax::syntax;

use crate::{
    EditorOptions,
    carets_tests::click,
    pairs,
    ui_tests::{focus, open},
};

fn edit(text: &str, range: Range<usize>, ch: char, options: EditorOptions) -> (String, Range<usize>) {
    let mut result = text.to_owned();
    let select = if let Some(edit) = pairs::typed(text, &syntax(text), range.clone(), ch, options) {
        if let Some(insertion) = edit.insert {
            result.replace_range(range, &insertion);
        }
        edit.select
    } else {
        let end = range.start + ch.len_utf8();
        result.replace_range(range, &ch.to_string());
        end..end
    };
    (result, select)
}

#[test]
fn brackets_and_quotes_wrap_and_pair_only_in_room() {
    let options = EditorOptions::default();
    for (left, right) in [('(', ')'), ('[', ']'), ('{', '}'), ('"', '"'), ('\'', '\'')] {
        for (text, range, expected, select) in [
            ("x", 0..1, format!("{left}x{right}"), 1..2),
            (" ", 0..0, format!("{left}{right} "), 1..1),
            ("x", 0..0, format!("{left}x"), 1..1),
            ("", 0..0, format!("{left}{right}"), 1..1),
            (")", 0..0, format!("{left}{right})"), 1..1),
        ] {
            assert_eq!(edit(text, range, left, options), (expected, select));
        }
        let text = format!("{left}{right}");
        assert_eq!(pairs::backspace(&text, 1, options), Some(0..2));
        assert_eq!(edit(&text, 1..1, right, options), (text, 2..2));
    }
    assert_eq!(edit("x ", 1..1, '"', options), ("x\" ".into(), 2..2));
}

#[test]
fn markdown_wraps_pairs_and_can_be_switched_off_independently() {
    let options = EditorOptions::default();
    for ch in ['*', '_', '`', '~', '=', '$', '%'] {
        assert_eq!(edit("x", 0..1, ch, options), (format!("{ch}x{ch}"), 1..2));
        let literal = if ch == '`' { "``".into() } else { ch.to_string() };
        assert_eq!(edit("", 0..0, ch, options), (literal, 1..1));
    }
    assert_eq!(edit("*x*", 1..2, '*', options), ("**x**".into(), 2..3));
    let no_brackets = EditorOptions { pair_brackets: false, ..options };
    assert_eq!(edit("", 0..0, '(', no_brackets), ("(".into(), 1..1));
    assert_eq!(pairs::backspace("()", 1, no_brackets), None);
    assert_eq!(edit("", 0..0, '`', no_brackets), ("``".into(), 1..1));
    let no_markdown = EditorOptions { pair_markdown: false, ..options };
    assert_eq!(edit("", 0..0, '`', no_markdown), ("`".into(), 1..1));
    assert_eq!(edit("x", 0..1, '*', no_markdown), ("*".into(), 1..1));
    assert_eq!(edit("", 0..0, '(', no_markdown), ("()".into(), 1..1));
}

#[test]
fn neither_option_pairs_inside_code() {
    let options = EditorOptions::default();
    for (text, at) in [("`x y`", 2), ("```\nx y\n```", 5)] {
        let parsed = syntax(text);
        for ch in ['(', '[', '{', '"', '\'', '`', '*'] {
            assert_eq!(pairs::typed(text, &parsed, at..at, ch, options), None);
            assert_eq!(pairs::typed(text, &parsed, at..at + 1, ch, options), None);
        }
        assert!(!pairs::backspace_allowed(&parsed, at));
    }
}

#[gpui::test]
fn three_pairs_undo_as_one_and_paste_remains_literal(cx: &mut TestAppContext) {
    let (view, cx) = open("a b c", cx);
    focus(&view, cx);
    click(&view, cx, 1, Modifiers::none());
    let alt = Modifiers { alt: true, ..Modifiers::none() };
    click(&view, cx, 3, alt);
    click(&view, cx, 5, alt);
    assert_eq!(view.read_with(cx, |editor, _| editor.selections()), [1..1, 3..3, 5..5]);
    cx.simulate_input("(");
    assert_eq!(
        view.read_with(cx, |editor, _| (editor.text().to_owned(), editor.selections())),
        ("a() b() c()".into(), vec![2..2, 6..6, 10..10])
    );
    cx.simulate_keystrokes("secondary-z");
    assert_eq!(view.read_with(cx, |editor, _| editor.text().to_owned()), "a b c");
    cx.write_to_clipboard(ClipboardItem::new_string("(".into()));
    cx.simulate_keystrokes("secondary-v");
    assert_eq!(view.read_with(cx, |editor, _| editor.text().to_owned()), "a b c(");
}

#[gpui::test]
fn typing_over_the_partner_does_not_add_undo_and_backspace_takes_the_empty_pair(cx: &mut TestAppContext) {
    let (view, cx) = open("", cx);
    focus(&view, cx);
    cx.simulate_input("(");
    cx.simulate_input(")");
    assert_eq!(
        view.read_with(cx, |editor, _| (editor.text().to_owned(), editor.buffer.cursor(), editor.buffer.undo_depth())),
        ("()".into(), 2, 1)
    );
    cx.simulate_keystrokes("left backspace");
    assert_eq!(view.read_with(cx, |editor, _| editor.text().to_owned()), "");
}
