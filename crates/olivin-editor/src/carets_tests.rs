use std::{
    ops::Range,
    time::{Duration, Instant},
};

use gpui::{
    ClipboardItem, Entity, EntityInputHandler, Modifiers, MouseButton, Pixels, Point, TestAppContext,
    VisualTestContext, point, px,
};
use olivin_core::Edit;

use crate::{
    Editor, EditorEvent,
    carets::Caret,
    ui_tests::{bench_note, events, focus, open, paint, point_at},
};

fn install(view: &Entity<Editor>, cx: &mut VisualTestContext, ranges: &[(usize, usize)]) {
    view.update(cx, |view, cx| {
        view.buffer.set_carets(ranges.iter().map(|&(anchor, head)| Caret::new(anchor, head)).collect());
        cx.notify();
    });
    cx.update(|window, _| window.refresh());
    paint(view, cx);
}

fn selections(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<Range<usize>> {
    view.read_with(cx, |view, _| view.selections())
}

fn text(view: &Entity<Editor>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, _| view.text().to_owned())
}

fn alt() -> Modifiers {
    Modifiers { alt: true, ..Modifiers::none() }
}

pub(crate) fn click(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize, modifiers: Modifiers) {
    cx.update(|window, _| window.refresh());
    let at = point_at(view, cx, offset);
    cx.simulate_click(at, modifiers);
    paint(view, cx);
    cx.update(|window, _| window.refresh());
}

fn drag(
    view: &Entity<Editor>,
    cx: &mut VisualTestContext,
    from: Point<Pixels>,
    to: Point<Pixels>,
    button: MouseButton,
) {
    let modifiers = if button == MouseButton::Middle { Modifiers::none() } else { Modifiers { shift: true, ..alt() } };
    cx.simulate_mouse_down(from, button, modifiers);
    cx.simulate_mouse_move(to, Some(button), modifiers);
    cx.simulate_mouse_up(to, button, modifiers);
    cx.update(|window, _| window.refresh());
    paint(view, cx);
}

#[gpui::test]
fn alt_click_toggles_and_the_last_placed_caret_is_main(cx: &mut TestAppContext) {
    let (view, cx) = open("abcdef", cx);
    click(&view, cx, 4, alt());
    click(&view, cx, 2, alt());
    assert_eq!(selections(&view, cx), [0..0, 2..2, 4..4]);
    assert_eq!(view.read_with(cx, |view, _| (view.cursor(), view.selection())), (2, 2..2));
    click(&view, cx, 2, alt());
    assert_eq!(view.read_with(cx, |view, _| view.cursor()), 4);
    click(&view, cx, 0, alt());
    click(&view, cx, 4, alt());
    assert_eq!(selections(&view, cx), std::iter::once(4..4).collect::<Vec<_>>());
    click(&view, cx, 1, alt());
    cx.simulate_keystrokes("escape");
    assert_eq!(selections(&view, cx), std::iter::once(1..1).collect::<Vec<_>>());
    click(&view, cx, 3, alt());
    click(&view, cx, 2, Modifiers::none());
    assert_eq!(selections(&view, cx), std::iter::once(2..2).collect::<Vec<_>>());
}

#[gpui::test]
fn typing_and_ime_commit_are_one_edit_each(cx: &mut TestAppContext) {
    let (view, cx) = open("ab cd ef", cx);
    focus(&view, cx);
    for (input, expected, offsets) in [("x", "axb cxd exf", [2, 6, 10]), ("日本", "a日本b c日本d e日本f", [7, 16, 25])]
    {
        install(&view, cx, &[(1, 1), (7, 7), (4, 4)]);
        let log = events(&view, cx);
        let version = view.read_with(cx, |view, _| view.buffer.version());
        if input == "x" {
            cx.simulate_input(input);
        } else {
            view.update_in(cx, |view, window, cx| view.replace_text_in_range(Some(4..4), input, window, cx));
        }
        assert_eq!(text(&view, cx), expected);
        assert_eq!(selections(&view, cx), offsets.map(|offset| offset..offset));
        view.read_with(cx, |view, _| {
            assert_eq!(view.buffer.version(), version + 1);
            assert_eq!(view.buffer.undo_depth(), 1);
            assert_eq!(view.buffer.last_edit, Some((1..offsets[2], "b cd e".into())));
            assert_eq!(view.buffer.last_splice.as_ref().unwrap().replaced(), 1..7);
        });
        assert_eq!(&*log.borrow(), &[EditorEvent::Changed]);
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(text(&view, cx), "ab cd ef");
        assert_eq!(selections(&view, cx), std::iter::once(4..4).collect::<Vec<_>>());
        paint(&view, cx);
    }
}

#[gpui::test]
fn preedit_then_commit_share_an_undo_step(cx: &mut TestAppContext) {
    let (view, cx) = open("ab cd ef", cx);
    focus(&view, cx);
    install(&view, cx, &[(1, 1), (4, 4), (7, 7)]);
    view.update_in(cx, |view, window, cx| {
        view.replace_and_mark_text_in_range(None, "に", None, window, cx);
        view.replace_and_mark_text_in_range(None, "にほ", None, window, cx);
        view.replace_text_in_range(None, "日本", window, cx);
    });
    assert_eq!(text(&view, cx), "a日本b c日本d e日本f");
    cx.simulate_keystrokes("secondary-z");
    assert_eq!(text(&view, cx), "ab cd ef");
    assert_eq!(selections(&view, cx), std::iter::once(7..7).collect::<Vec<_>>());
}

#[gpui::test]
fn backspace_and_delete_use_each_caret_or_selection(cx: &mut TestAppContext) {
    let (view, cx) = open("abcdefghi", cx);
    focus(&view, cx);
    for (key, slots, expected, after) in [
        ("backspace", [(1, 1), (4, 4), (7, 7)], "bcefhi", vec![0..0, 2..2, 4..4]),
        ("delete", [(1, 1), (4, 4), (7, 7)], "acdfgi", vec![1..1, 3..3, 5..5]),
        ("backspace", [(2, 2), (3, 3), (6, 8)], "adefi", vec![1..1, 4..4]),
        ("delete", [(2, 2), (3, 3), (8, 6)], "abefi", vec![2..2, 4..4]),
    ] {
        install(&view, cx, &slots);
        cx.simulate_keystrokes(key);
        assert_eq!(text(&view, cx), expected, "{key}");
        assert_eq!(selections(&view, cx), after, "{key}");
        cx.simulate_keystrokes("secondary-z");
    }
}

#[gpui::test]
fn movement_and_extension_run_at_every_caret(cx: &mut TestAppContext) {
    let (view, cx) = open("abc def\nabc def\nabc def\nabc def", cx);
    focus(&view, cx);
    for (key, range1, range2) in [
        ("left", 9..9, 17..17),
        ("shift-left", 9..10, 17..18),
        ("right", 11..11, 19..19),
        ("shift-right", 10..11, 18..19),
        ("up", 2..2, 10..10),
        ("shift-up", 2..10, 10..18),
        ("down", 18..18, 26..26),
        ("shift-down", 10..18, 18..26),
        ("alt-left", 8..8, 16..16),
        ("alt-shift-left", 8..10, 16..18),
        ("alt-right", 12..12, 20..20),
        ("alt-shift-right", 10..12, 18..20),
        ("home", 8..8, 16..16),
        ("shift-home", 8..10, 16..18),
        ("end", 15..15, 23..23),
        ("shift-end", 10..15, 18..23),
        ("secondary-up", 0..0, 0..0),
        ("secondary-shift-up", 0..10, 0..18),
        ("secondary-down", 31..31, 31..31),
        ("secondary-shift-down", 10..31, 18..31),
    ] {
        install(&view, cx, &[(10, 10), (18, 18)]);
        cx.simulate_keystrokes(key);
        let expected = if range1.end >= range2.start {
            std::iter::once(range1.start.min(range2.start)..range1.end.max(range2.end)).collect()
        } else {
            vec![range1, range2]
        };
        assert_eq!(selections(&view, cx), expected, "{key}");
    }
}

#[gpui::test]
fn enter_tab_and_bold_reuse_the_single_caret_commands(cx: &mut TestAppContext) {
    let (view, cx) = open("8. one\n9. two\n10. tail", cx);
    focus(&view, cx);
    install(&view, cx, &[(6, 6), (13, 13)]);
    let version = view.read_with(cx, |view, _| view.buffer.version());
    cx.simulate_keystrokes("enter");
    assert_eq!(text(&view, cx), "8. one\n9. \n10. two\n11. \n12. tail");
    view.read_with(cx, |view, _| {
        assert_eq!(view.buffer.version(), version + 1);
        assert_eq!(view.buffer.undo_depth(), 1);
    });
    let after_enter = view.read_with(cx, |view, _| view.cursor());
    cx.simulate_keystrokes("secondary-z");
    assert_eq!(text(&view, cx), "8. one\n9. two\n10. tail");
    assert_eq!(selections(&view, cx).as_slice(), std::slice::from_ref(&(13..13)));
    cx.simulate_keystrokes("secondary-shift-z");
    assert_eq!(text(&view, cx), "8. one\n9. \n10. two\n11. \n12. tail");
    assert_eq!(selections(&view, cx).as_slice(), std::slice::from_ref(&(after_enter..after_enter)));
    view.update(cx, |view, cx| view.set_text("one\ntwo".into(), cx));
    install(&view, cx, &[(1, 1), (5, 5)]);
    cx.simulate_keystrokes("tab");
    assert_eq!(text(&view, cx), "o\tne\nt\two");
    view.update(cx, |view, cx| view.set_text("one two".into(), cx));
    install(&view, cx, &[(0, 3), (7, 4)]);
    cx.simulate_keystrokes("secondary-b");
    assert_eq!(text(&view, cx), "**one** **two**");
}

#[gpui::test]
fn clipboard_joins_selections_and_distributes_matching_lines(cx: &mut TestAppContext) {
    let (view, cx) = open("one two three!", cx);
    focus(&view, cx);
    install(&view, cx, &[(8, 13), (0, 3), (4, 7)]);
    cx.simulate_keystrokes("secondary-c");
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("one\ntwo\nthree"));
    cx.simulate_keystrokes("secondary-x");
    assert_eq!(text(&view, cx), "  !");
    assert_eq!(selections(&view, cx), [0..0, 1..1, 2..2]);
    cx.write_to_clipboard(ClipboardItem::new_string("A\r\nB\r\nC".into()));
    cx.simulate_keystrokes("secondary-v");
    assert_eq!(text(&view, cx), "A B C!");
    cx.write_to_clipboard(ClipboardItem::new_string("d\ne".into()));
    cx.simulate_keystrokes("secondary-v");
    assert_eq!(text(&view, cx), "Ad\ne Bd\ne Cd\ne!");
}

#[gpui::test]
fn both_rectangle_gestures_select_rows_and_short_ends(cx: &mut TestAppContext) {
    let (view, cx) = open("abcdef\na\nabcdef", cx);
    for button in [MouseButton::Left, MouseButton::Middle] {
        let from = point_at(&view, cx, 2);
        let to = point_at(&view, cx, 13);
        drag(&view, cx, from, to, button);
        assert_eq!(selections(&view, cx), [2..4, 8..8, 11..13]);
    }
}

#[gpui::test]
fn rectangle_uses_wrapped_rows(cx: &mut TestAppContext) {
    let source = "abcdefghij ".repeat(16);
    let (view, cx) = open(&source, cx);
    let start = point_at(&view, cx, 1);
    let end = point_at(&view, cx, source.len() - 1);
    let line_height = view.read_with(cx, |view, _| view.layout.borrow().line_height());
    let rows = ((end.y - start.y) / line_height).round() as usize + 1;
    assert!(rows > 1);
    drag(&view, cx, start, point(start.x + px(24.), end.y), MouseButton::Left);
    let after = selections(&view, cx);
    assert_eq!(after.len(), rows);
    assert!(after.iter().all(|selection| !selection.is_empty()));
}

#[gpui::test]
fn dragging_only_inside_a_grid_clears_the_rectangle_but_keeps_the_main_caret(cx: &mut TestAppContext) {
    let source = "abcdef\n\n| abc | def |\n| --- | --- |\n| ghi | jkl |";
    let (view, cx) = open(source, cx);
    click(&view, cx, 3, alt());
    let from = point_at(&view, cx, source.find("ghi").unwrap());
    let to = point_at(&view, cx, source.find("jkl").unwrap());
    for _ in 0..2 {
        drag(&view, cx, from, to, MouseButton::Middle);
        assert_eq!(selections(&view, cx), std::iter::once(3..3).collect::<Vec<_>>());
    }
}

#[gpui::test]
fn rectangle_skips_grid_and_alt_click_there_is_a_plain_click(cx: &mut TestAppContext) {
    let source = "abcdef\n\n| abc | def |\n| --- | --- |\n| ghi | jkl |\n\nabcdef";
    let (view, cx) = open(source, cx);
    let cell = source.find("ghi").unwrap();
    let from = point_at(&view, cx, 2);
    let to = point_at(&view, cx, source.len() - 2);
    drag(&view, cx, from, to, MouseButton::Left);
    let after = selections(&view, cx);
    assert_eq!(after.len(), 4, "only the text lines and their adjacent blank rows: {after:?}");
    assert!(
        after.iter().all(|range| range.end < source.find('|').unwrap() || range.start > source.rfind('|').unwrap())
    );
    click(&view, cx, cell, alt());
    assert_eq!(selections(&view, cx), std::iter::once(cell..cell).collect::<Vec<_>>());
}

#[gpui::test]
fn host_operations_find_and_history_leave_one_selection(cx: &mut TestAppContext) {
    let (view, cx) = open("one two three", cx);
    focus(&view, cx);
    type HostAction = fn(&mut Editor, &mut gpui::Context<Editor>);
    for action in [
        (|view: &mut Editor, cx: &mut gpui::Context<Editor>| view.move_to(1, cx)) as HostAction,
        Editor::move_to_end,
        Editor::select_all,
        |view, cx| view.set_text(view.text().to_owned(), cx),
        |view, cx| {
            assert!(view.edit(&Edit { range: 0..0, text: "x".into() }, cx));
        },
        |view, cx| view.insert("x", cx),
    ] {
        install(&view, cx, &[(0, 0), (4, 4)]);
        view.update(cx, action);
        assert_eq!(selections(&view, cx).len(), 1);
    }
    for key in ["secondary-z", "secondary-shift-z"] {
        install(&view, cx, &[(0, 0), (4, 4)]);
        cx.simulate_keystrokes(key);
        assert_eq!(selections(&view, cx).len(), 1);
    }
    install(&view, cx, &[(0, 0), (4, 4)]);
    cx.simulate_keystrokes("secondary-f");
    paint(&view, cx);
    cx.simulate_input("three");
    assert_eq!(selections(&view, cx), std::iter::once(10..15).collect::<Vec<_>>());
}

#[gpui::test]
fn suggestions_need_one_caret_and_secondary_alt_still_opens_links(cx: &mut TestAppContext) {
    let (view, cx) = open("abc\nabc\n[[Target]]", cx);
    focus(&view, cx);
    install(&view, cx, &[(0, 0), (4, 4)]);
    let log = events(&view, cx);
    cx.simulate_input("[[");
    assert!(!log.borrow().iter().any(|e| matches!(e, EditorEvent::Suggest(Some(_)))));
    assert_eq!(selections(&view, cx).len(), 2);
    paint(&view, cx);
    let target = text(&view, cx).find("Target").unwrap();
    let modifiers = Modifiers { alt: true, ..Modifiers::secondary_key() };
    click(&view, cx, target + 2, modifiers);
    assert!(
        log.borrow().iter().any(|e| matches!(e, EditorEvent::OpenLink(link) if link.target == "Target")),
        "{:?}",
        log.borrow()
    );
    assert_eq!(selections(&view, cx).len(), 2);
    click(&view, cx, 0, Modifiers::none());
    cx.simulate_input("[[");
    assert!(log.borrow().iter().any(|e| matches!(e, EditorEvent::Suggest(Some(_)))));
}

#[gpui::test]
fn painting_records_all_carets_and_selections(cx: &mut TestAppContext) {
    let (view, cx) = open("abc\nabc\nabc", cx);
    focus(&view, cx);
    install(&view, cx, &[(0, 2), (4, 6), (8, 8)]);
    view.read_with(cx, |view, _| {
        assert_eq!(view.drawn_carets.borrow().len(), 3);
        assert_eq!(view.drawn_selections.borrow().len(), 2);
    });
}

#[test]
fn merging_touching_ranges_keeps_the_newest_direction() {
    let merged = crate::carets::merge(vec![Caret::new(1, 3), Caret::new(7, 7), Caret::new(5, 3), Caret::new(6, 6)]);
    assert_eq!(merged.iter().map(|c| (c.anchor, c.head)).collect::<Vec<_>>(), [(7, 7), (5, 1), (6, 6)]);
}

#[gpui::test]
#[ignore = "a benchmark, not a test"]
fn typing_at_one_hundred_carets_is_fast(cx: &mut TestAppContext) {
    let note = bench_note();
    assert!(note.len() >= 300_000);
    let (view, cx) = open(&note, cx);
    focus(&view, cx);
    let mut at = 0;
    let slots: Vec<_> = note
        .split_inclusive('\n')
        .enumerate()
        .filter_map(|(row, line)| {
            let end = at + line.len() - 1;
            at += line.len();
            (2400..2500).contains(&row).then_some((end, end))
        })
        .collect();
    assert_eq!(slots.len(), 100);
    install(&view, cx, &slots);
    view.update(cx, |view, cx| view.after_move(cx));
    paint(&view, cx);
    for _ in 0..3 {
        cx.simulate_input("x");
        paint(&view, cx);
    }
    let mut times: Vec<_> = (0..15)
        .map(|_| {
            let start = Instant::now();
            cx.simulate_input("x");
            paint(&view, cx);
            start.elapsed()
        })
        .collect();
    times.sort_unstable();
    let elapsed = times[times.len() / 2];
    assert_eq!(selections(&view, cx).len(), 100);
    assert_eq!(text(&view, cx).len(), note.len() + 1800);
    println!(
        "editor: one character typed at 100 carets into {} bytes took {elapsed:?} (median of {})",
        note.len(),
        times.len()
    );
    assert!(elapsed < Duration::from_millis(8), "100 carets took {elapsed:?}");
}
