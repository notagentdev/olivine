//! A numbered list keeps its order: the rule on texts, and the keys in a headless window.

use std::time::Instant;

use gpui::{AnyView, ClipboardItem, Entity, TestAppContext, VisualTestContext, point, px, size};

use crate::format::commands;
use crate::layout::renumber::renumber;
use crate::{Editor, init};

fn open<'a>(source: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
    cx.update(init);
    let (view, cx) = cx.add_window_view(|_, cx| Editor::new(source.to_owned(), cx));
    cx.simulate_resize(size(px(800.), px(600.)));
    let focus = view.read_with(cx, |editor, _| editor.focus_handle.clone());
    cx.update(|window, _| window.focus(&focus));
    paint(&view, cx);
    (view, cx)
}

fn paint(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.), px(0.)), size(px(800.), px(600.)), |_, _| AnyView::from(view.clone()));
}

fn press(view: &Entity<Editor>, cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    paint(view, cx);
}

fn text(view: &Entity<Editor>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |editor, _| editor.text().to_owned())
}

fn select(view: &Entity<Editor>, cx: &mut VisualTestContext, range: std::ops::Range<usize>) {
    view.update(cx, |editor, cx| {
        editor.move_to(range.start, cx);
        editor.buffer.select(range);
    });
    paint(view, cx);
}

fn caret(view: &Entity<Editor>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |editor, _| editor.buffer.cursor())
}

fn command(view: &Entity<Editor>, cx: &mut VisualTestContext, id: &str) {
    let found = commands().iter().find(|command| command.id == id).map(|command| command.action);
    let action = found.expect("a command");
    cx.update(|window, app| window.dispatch_action(action(), app));
    paint(view, cx);
}

/// What the rule makes of `after`, when `before` became it by a change at `at`.
fn numbered(before: &str, after: &str, at: std::ops::Range<usize>) -> String {
    let mut out = after.to_owned();
    for (range, digits) in renumber(before, after, at).into_iter().rev() {
        out.replace_range(range, &digits);
    }
    out
}

#[test]
fn the_rule_numbers_a_list_that_was_in_order() {
    let result = numbered("1. a\n2. b\n3. c", "1. a\n2. \n2. b\n3. c", 4..9);
    assert_eq!(result, "1. a\n2. \n3. b\n4. c");
    assert_eq!(numbered("1. a\n2. b\n3. c", "1. a\n3. c", 4..9), "1. a\n2. c", "an item removed");
    assert_eq!(numbered("5. a\n6. b", "5. a\n5. b\n6. \n", 4..4), "5. a\n5. b\n6. \n", "not a change of this list");
}

#[test]
fn the_rule_leaves_a_list_that_was_not_in_order() {
    assert_eq!(numbered("1. a\n1. b\n1. c", "1. a\n1. b\n", 10..15), "1. a\n1. b\n");
    assert_eq!(numbered("1. a\n3. b\n7. c", "1. a\n2. \n3. b\n7. c", 4..9), "1. a\n2. \n3. b\n7. c");
}

#[test]
fn the_rule_keeps_the_first_number_and_the_delimiter() {
    assert_eq!(numbered("5) a\n6) b\n7) c", "5) a\n6) \n6) b\n7) c", 4..9), "5) a\n6) \n7) b\n8) c");
}

#[test]
fn the_rule_leaves_what_is_no_list() {
    let code = "```\n1. x\n3. y\n```";
    assert_eq!(numbered(code, "```\n1. x\n3. y\nz\n```", 15..17), "```\n1. x\n3. y\nz\n```");
    assert_eq!(numbered("# 1. a\n", "# 1. a\n\n", 7..8), "# 1. a\n\n");
    assert_eq!(numbered("x 1. a", "x 1. a\n", 6..7), "x 1. a\n");
}

#[test]
fn the_rule_numbers_each_level_and_skips_bullets() {
    let before = "1. a\n   1. x\n   2. y\n2. b\n- bullet\n- bullet";
    let after = "1. a\n   1. x\n   2. \n   2. y\n2. b\n- bullet\n- bullet";
    assert_eq!(numbered(before, after, 18..26), "1. a\n   1. x\n   2. \n   3. y\n2. b\n- bullet\n- bullet");
    let tasks = "1. a\n- [ ] t\n2. b";
    assert_eq!(numbered(tasks, "1. a\n- [ ] t\n\n2. b", 13..14), "1. a\n- [ ] t\n\n2. b");
}

#[gpui::test]
fn smart_lists_off_leaves_enter_and_numbering_plain(cx: &mut TestAppContext) {
    for source in ["- a", "- ", "- [x] done", "1. a\n2. b"] {
        let (view, cx) = open(source, cx);
        view.update(cx, |editor, cx| {
            editor.set_options(crate::EditorOptions { smart_lists: false, ..editor.options() }, cx);
            editor.move_to(source.find('\n').unwrap_or(source.len()), cx);
        });
        press(&view, cx, "enter");
        let at = source.find('\n').unwrap_or(source.len());
        let mut expected = source.to_owned();
        expected.insert(at, '\n');
        assert_eq!(text(&view, cx), expected);
    }
    let (view, cx) = open("1. a\n2. b\n3. c", cx);
    view.update(cx, |editor, cx| {
        editor.set_options(crate::EditorOptions { smart_lists: false, ..editor.options() }, cx)
    });
    select(&view, cx, 5..10);
    press(&view, cx, "backspace");
    assert_eq!(text(&view, cx), "1. a\n3. c");
    let (view, cx) = open("1. a\n2. b\n3. c", cx);
    view.update(cx, |editor, cx| {
        editor.set_options(crate::EditorOptions { smart_lists: false, ..editor.options() }, cx)
    });
    cx.update(|_, app| app.write_to_clipboard(ClipboardItem::new_string("2. x\n".to_owned())));
    view.update(cx, |editor, cx| editor.move_to(5, cx));
    press(&view, cx, "secondary-v");
    assert_eq!(text(&view, cx), "1. a\n2. x\n2. b\n3. c");
    select(&view, cx, 5..10);
    press(&view, cx, "backspace");
    view.update(cx, |editor, cx| editor.move_to(7, cx));
    press(&view, cx, "tab");
    assert_eq!(text(&view, cx), "1. a\n   2. b\n3. c");
    let (view, cx) = open("- a\n- b", cx);
    view.update(cx, |editor, cx| {
        editor.set_options(crate::EditorOptions { smart_lists: false, ..editor.options() }, cx);
        editor.move_to(6, cx);
    });
    press(&view, cx, "tab");
    assert_eq!(text(&view, cx), "- a\n  - b");
    view.update(cx, |editor, cx| editor.move_to(8, cx));
    press(&view, cx, "shift-tab");
    assert_eq!(text(&view, cx), "- a\n- b");
}

#[gpui::test]
fn enter_numbers_the_items_after_it_and_one_undo_gives_them_back(cx: &mut TestAppContext) {
    let (view, cx) = open("1. a\n2. b\n3. c", cx);
    view.update(cx, |editor, cx| editor.move_to(4, cx));
    press(&view, cx, "enter");
    assert_eq!(text(&view, cx), "1. a\n2. \n3. b\n4. c");
    assert_eq!(caret(&view, cx), 8, "the caret is behind the new marker");
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), "1. a\n2. b\n3. c");
}

#[gpui::test]
fn removing_an_item_numbers_the_rest(cx: &mut TestAppContext) {
    let (view, cx) = open("1. a\n2. b\n3. c", cx);
    select(&view, cx, 5..10);
    press(&view, cx, "backspace");
    assert_eq!(text(&view, cx), "1. a\n2. c");

    let (view, cx) = open("1. a\n2. b\n3. c", cx);
    view.update(cx, |editor, cx| editor.move_to(5, cx));
    press(&view, cx, "backspace");
    assert_eq!(text(&view, cx), "1. a2. b\n2. c", "the join leaves two items, in order");
}

#[gpui::test]
fn moving_an_item_keeps_the_numbers(cx: &mut TestAppContext) {
    let (view, cx) = open("1. a\n2. b\n3. c", cx);
    view.update(cx, |editor, cx| editor.move_to(2, cx));
    command(&view, cx, "editor:swap-line-down");
    assert_eq!(text(&view, cx), "1. b\n2. a\n3. c");
    command(&view, cx, "editor:swap-line-up");
    assert_eq!(text(&view, cx), "1. a\n2. b\n3. c");
}

#[gpui::test]
fn tab_and_shift_tab_number_both_lists(cx: &mut TestAppContext) {
    let (view, cx) = open("1. a\n2. b\n3. c", cx);
    view.update(cx, |editor, cx| editor.move_to(7, cx));
    press(&view, cx, "tab");
    assert_eq!(text(&view, cx), "1. a\n   1. b\n2. c");
    press(&view, cx, "shift-tab");
    assert_eq!(text(&view, cx), "1. a\n2. b\n3. c");
}

#[gpui::test]
fn a_list_that_starts_at_five_and_a_list_out_of_order_keep_theirs(cx: &mut TestAppContext) {
    let (view, cx) = open("5. a\n6. b\n7. c", cx);
    view.update(cx, |editor, cx| editor.move_to(4, cx));
    press(&view, cx, "enter");
    assert_eq!(text(&view, cx), "5. a\n6. \n7. b\n8. c");

    let (view, cx) = open("1. a\n1. b\n1. c", cx);
    view.update(cx, |editor, cx| editor.move_to(4, cx));
    press(&view, cx, "enter");
    assert_eq!(text(&view, cx), "1. a\n2. \n1. b\n1. c");

    let (view, cx) = open("1. a\n3. b\n7. c", cx);
    view.update(cx, |editor, cx| editor.move_to(4, cx));
    press(&view, cx, "enter");
    assert_eq!(text(&view, cx), "1. a\n2. \n3. b\n7. c");
}

#[gpui::test]
fn the_marker_keeps_its_parenthesis(cx: &mut TestAppContext) {
    let (view, cx) = open("1) a\n2) b", cx);
    view.update(cx, |editor, cx| editor.move_to(4, cx));
    press(&view, cx, "enter");
    assert_eq!(text(&view, cx), "1) a\n2) \n3) b");
}

#[gpui::test]
fn two_levels_and_a_bullet_list_between(cx: &mut TestAppContext) {
    let (view, cx) = open("1. a\n   1. x\n   2. y\n2. b\n- p\n- q\n3. c", cx);
    view.update(cx, |editor, cx| editor.move_to(12, cx));
    press(&view, cx, "enter");
    assert_eq!(text(&view, cx), "1. a\n   1. x\n   2. \n   3. y\n2. b\n- p\n- q\n3. c");
}

#[gpui::test]
fn lines_cut_from_the_middle_and_pasted_at_the_end(cx: &mut TestAppContext) {
    let (view, cx) = open("1. a\n2. b\n3. c\n4. d", cx);
    select(&view, cx, 5..10);
    press(&view, cx, "secondary-x");
    assert_eq!(text(&view, cx), "1. a\n2. c\n3. d");
    view.update(cx, |editor, cx| editor.move_to(14, cx));
    press(&view, cx, "enter");
    cx.update(|_, app| app.write_to_clipboard(ClipboardItem::new_string("9. b".to_owned())));
    press(&view, cx, "secondary-v");
    assert_eq!(text(&view, cx), "1. a\n2. c\n3. d\n4. 9. b");
}

#[gpui::test]
fn the_caret_keeps_its_place_when_a_number_gets_longer(cx: &mut TestAppContext) {
    let items: Vec<String> = (1..=10).map(|n| format!("{n}. a{n}")).collect();
    let (view, cx) = open(&items.join("\n"), cx);
    // Remove item 1: item 10 becomes 9, a digit shorter, and the caret in its text moves with the text.
    let at = text(&view, cx).find("a10").expect("item 10") + 1;
    view.update(cx, |editor, cx| {
        editor.move_to(at, cx);
        let edit = crate::blocks::Edit::Replace { range: 0..6, text: String::new(), select: at - 6..at - 6 };
        let changed = editor.apply(edit);
        editor.after_key(changed, cx);
        assert_eq!(editor.text().get(editor.buffer.cursor() - 1..editor.buffer.cursor()), Some("a"));
        assert!(editor.text().ends_with("9. a10"));
    });
}

#[gpui::test]
fn a_selection_behind_a_longer_number_still_selects_its_text(cx: &mut TestAppContext) {
    let items: Vec<String> = (1..=10).map(|n| format!("{n}. a{n}")).collect();
    let (view, cx) = open(&items.join("\n"), cx);
    // Remove item 1: the rest is numbered again, and `10.` becomes `9.`, in front of the selection.
    let at = text(&view, cx).find("a10").expect("item 10");
    view.update(cx, |editor, cx| {
        editor.buffer.select(at..at + 3);
        let edit = crate::blocks::Edit::Replace { range: 0..6, text: String::new(), select: at - 6..at - 3 };
        let changed = editor.apply(edit);
        editor.after_key(changed, cx);
        let now = editor.text().to_owned();
        assert!(now.starts_with("1. a2\n2. a3") && now.ends_with("9. a10"), "{now}");
        assert_eq!(now.get(editor.buffer.selection().unwrap_or(0..0)), Some("a10"));
    });
}

#[gpui::test]
fn the_host_undo_redo_and_set_text_number_nothing(cx: &mut TestAppContext) {
    let (view, cx) = open("1. a\n2. b\n3. c", cx);
    let edit = olivin_core::Edit { range: 4..4, text: "\n2. x".to_owned() };
    view.update(cx, |editor, cx| assert!(editor.edit(&edit, cx)));
    assert_eq!(text(&view, cx), "1. a\n2. x\n2. b\n3. c");
    view.update(cx, |editor, cx| {
        editor.buffer.select(9..9);
        editor.insert("\n9. z", cx);
    });
    assert_eq!(text(&view, cx), "1. a\n2. x\n9. z\n2. b\n3. c");
    view.update(cx, |editor, cx| editor.set_text("1. a\n1. b\n3. c".to_owned(), cx));
    assert_eq!(text(&view, cx), "1. a\n1. b\n3. c");

    let (view, cx) = open("1. a\n2. b\n3. c", cx);
    view.update(cx, |editor, cx| editor.move_to(4, cx));
    press(&view, cx, "enter");
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), "1. a\n2. b\n3. c");
    press(&view, cx, "secondary-shift-z");
    assert_eq!(text(&view, cx), "1. a\n2. \n3. b\n4. c", "redo gives the key and its numbers back");
}

#[gpui::test]
fn what_looks_like_a_list_is_left_alone(cx: &mut TestAppContext) {
    for (source, at, expected) in [
        ("```\n1. x\n3. y\n```", 8, "```\n1. x\n\n3. y\n```"),
        ("# 1. head\n\n2. b", 10, "# 1. head\n\n\n2. b"),
        ("text 1. a\n3. c", 9, "text 1. a\n\n3. c"),
    ] {
        let (view, cx) = open(source, cx);
        view.update(cx, |editor, cx| editor.move_to(at, cx));
        press(&view, cx, "enter");
        assert_eq!(text(&view, cx), expected);
    }
}

#[gpui::test]
#[ignore = "a benchmark, not a test"]
fn a_list_of_five_thousand_items_is_numbered_again_in_one_edit(cx: &mut TestAppContext) {
    let items: Vec<String> = (1..=5000).map(|n| format!("{n}. item {n}")).collect();
    let (view, cx) = open(&items.join("\n"), cx);
    view.update(cx, |editor, cx| editor.move_to(7, cx));
    paint(&view, cx);
    let start = Instant::now();
    cx.simulate_keystrokes("enter");
    paint(&view, cx);
    let took = start.elapsed();
    let now = text(&view, cx);
    assert!(now.ends_with("\n5001. item 5000"), "the last item is numbered again");
    println!("renumber: `enter` after the first of 5000 items and its frame took {took:?}");
}
