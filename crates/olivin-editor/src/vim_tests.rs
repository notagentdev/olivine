use std::{cell::RefCell, ops::Range, rc::Rc, time::Instant};

use gpui::{
    ClipboardItem, Entity, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, TestAppContext,
    VisualTestContext, px, size,
};

use crate::{
    Editor, EditorEvent, EntityInputHandler, Mode, VimMode, init,
    ui_tests::{focus, open, paint, point_at},
};

fn note<'a>(text: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
    let (view, cx) = open(text, cx);
    focus(&view, cx);
    view.update(cx, |v, cx| v.set_vim_keys(true, cx));
    paint(&view, cx);
    (view, cx)
}

fn press(view: &Entity<Editor>, cx: &mut VisualTestContext, keys: &str) {
    for key in keys.split_whitespace() {
        cx.simulate_keystrokes(key);
        paint(view, cx);
    }
}

fn move_to(view: &Entity<Editor>, cx: &mut VisualTestContext, at: usize) {
    view.update(cx, |v, cx| v.move_to(at, cx));
    paint(view, cx);
}

fn text(view: &Entity<Editor>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |v, _| v.text().to_owned())
}

fn caret(view: &Entity<Editor>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |v, _| v.buffer.cursor())
}

fn selection(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Option<Range<usize>> {
    view.read_with(cx, |v, _| v.buffer.selection())
}

fn mode(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Option<VimMode> {
    view.read_with(cx, |v, _| v.vim_mode())
}

fn clipboard(cx: &VisualTestContext) -> String {
    cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default()
}

#[gpui::test]
fn vim_is_opt_in_and_emits_mode_changes(cx: &mut TestAppContext) {
    let (view, cx) = open("abc", cx);
    focus(&view, cx);
    assert_eq!(mode(&view, cx), None);
    assert!(!view.read_with(cx, |v, _| v.vim_keys()));
    cx.simulate_input("i");
    assert_eq!(text(&view, cx), "iabc");

    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    cx.update(|_, app| {
        app.subscribe(&view, move |_, event: &EditorEvent, _| sink.borrow_mut().push(event.clone())).detach();
    });
    view.update(cx, |v, cx| {
        v.buffer.toggle_caret(3);
        v.set_vim_keys(true, cx);
        v.set_vim_keys(true, cx);
    });
    paint(&view, cx);
    assert_eq!(mode(&view, cx), Some(VimMode::Normal));
    assert!(view.read_with(cx, |v, _| v.vim_keys() && !v.buffer.multiple()));
    assert_eq!(*log.borrow(), [EditorEvent::VimModeChanged]);
    press(&view, cx, "i");
    assert_eq!(mode(&view, cx), Some(VimMode::Insert));
    view.update(cx, |v, _| v.buffer.toggle_caret(3));
    press(&view, cx, "escape");
    assert!(view.read_with(cx, |v, _| !v.buffer.multiple()));
    view.update(cx, |v, cx| v.set_vim_keys(false, cx));
    assert_eq!(mode(&view, cx), None);
    assert_eq!(*log.borrow(), vec![EditorEvent::VimModeChanged; 4]);
    move_to(&view, cx, 0);
    cx.simulate_input("d");
    assert_eq!(text(&view, cx), "diabc");
}

#[gpui::test]
fn normal_and_visual_ignore_typed_text_and_ime(cx: &mut TestAppContext) {
    let (view, cx) = note("abc", cx);
    for (keys, expected_mode) in [("escape", VimMode::Normal), ("v", VimMode::Visual), ("V", VimMode::VisualLine)] {
        press(&view, cx, keys);
        cx.simulate_input("hljk");
        assert_eq!(mode(&view, cx), Some(expected_mode));
        view.update_in(cx, |v, window, cx| {
            v.replace_and_mark_text_in_range(Some(0..1), "日本", Some(0..2), window, cx);
            v.replace_text_in_range(Some(0..1), "日本", window, cx);
            assert!(v.marked_text_range(window, cx).is_none());
        });
        assert_eq!(text(&view, cx), "abc");
    }
    press(&view, cx, "escape backspace delete tab enter");
    assert_eq!(text(&view, cx), "abc");
}

#[gpui::test]
fn each_motion_accepts_its_count(cx: &mut TestAppContext) {
    let source = "  one two!\nalpha beta\n\nthird line\nfourth row\n\nlast word";
    let (view, cx) = note(source, cx);
    let alpha = source.find("alpha").unwrap();
    let third = source.find("third").unwrap();
    let fourth = source.find("fourth").unwrap();
    let last = source.find("last").unwrap();
    for (from, key, once, counted, twice) in [
        (5, "h", 4, "2 h", 3),
        (3, "l", 4, "2 l", 5),
        (2, "j", alpha + 2, "2 j", third - 1),
        (third + 2, "k", third - 1, "2 k", alpha + 2),
        (2, "w", 6, "2 w", 9),
        (9, "b", 6, "2 b", 2),
        (2, "e", 4, "2 e", 8),
        (7, "0", 0, "2 h 0", 0),
        (7, "^", 2, "2 ^", 2),
        (2, "$", 9, "2 $", alpha + 9),
        (fourth + 2, "g g", 2, "2 g g", alpha),
        (3, "G", last, "2 G", alpha),
        (last + 2, "{", last - 1, "2 {", third - 1),
        (2, "}", third - 1, "2 }", last - 1),
        (3, "right", 4, "2 right", 5),
        (5, "left", 4, "2 left", 3),
        (2, "down", alpha + 2, "2 down", third - 1),
        (third + 2, "up", third - 1, "2 up", alpha + 2),
    ] {
        for (keys, to) in [(key, once), (counted, twice)] {
            press(&view, cx, "escape");
            move_to(&view, cx, from);
            assert_eq!(caret(&view, cx), from);
            press(&view, cx, keys);
            assert_eq!(caret(&view, cx), to, "{keys} from {from}");
        }
    }
    move_to(&view, cx, 2);
    press(&view, cx, "$ j j j");
    assert_eq!(caret(&view, cx), fourth - 2, "vertical moves remember end of line");
}

#[gpui::test]
fn insert_commands_use_editor_input_then_escape_and_undo(cx: &mut TestAppContext) {
    let source = "  abc\nnext";
    let (view, cx) = note(source, cx);
    for (key, at, expected) in [
        ("i", 3, "  aXbc\nnext"),
        ("a", 4, "  abXc\nnext"),
        ("I", 2, "  Xabc\nnext"),
        ("A", 5, "  abcX\nnext"),
        ("o", 6, "  abc\nX\nnext"),
        ("O", 0, "X\n  abc\nnext"),
    ] {
        move_to(&view, cx, 3);
        press(&view, cx, key);
        assert_eq!(mode(&view, cx), Some(VimMode::Insert), "{key}");
        assert_eq!(caret(&view, cx), at, "{key}");
        cx.simulate_input("X");
        press(&view, cx, "escape");
        assert_eq!(mode(&view, cx), Some(VimMode::Normal));
        assert_eq!(text(&view, cx), expected, "{key}");
        assert_eq!(caret(&view, cx), at, "{key}");
        press(&view, cx, "u");
        assert_eq!(text(&view, cx), source, "one undo for {key}");
    }
    move_to(&view, cx, 3);
    press(&view, cx, "3 i");
    cx.simulate_input("XY");
    press(&view, cx, "escape");
    assert_eq!(text(&view, cx), "  aXYXYXYbc\nnext");
    press(&view, cx, "u 2 o");
    cx.simulate_input("X");
    press(&view, cx, "escape");
    assert_eq!(text(&view, cx), "  abc\nX\nX\nnext");
}

#[gpui::test]
fn operators_and_counts_fill_the_register_and_clipboard(cx: &mut TestAppContext) {
    let source = "one two\nthree four\nfive six\nlast";
    let (view, cx) = note(source, cx);
    for (keys, register, expected) in [
        ("d w", "one ", "two\nthree four\nfive six\nlast"),
        ("c w", "one", "X two\nthree four\nfive six\nlast"),
        ("y w", "one ", source),
        ("d $", "one two", "\nthree four\nfive six\nlast"),
        ("c $", "one two", "X\nthree four\nfive six\nlast"),
        ("y $", "one two", source),
        ("d j", "one two\nthree four\n", "five six\nlast"),
        ("c j", "one two\nthree four\n", "X\nfive six\nlast"),
        ("y j", "one two\nthree four\n", source),
        ("d d", "one two\n", "three four\nfive six\nlast"),
        ("c c", "one two\n", "X\nthree four\nfive six\nlast"),
        ("y y", "one two\n", source),
        ("2 d d", "one two\nthree four\n", "five six\nlast"),
        ("c 2 c", "one two\nthree four\n", "X\nfive six\nlast"),
        ("2 y y", "one two\nthree four\n", source),
        ("1 y G", "one two\nthree four\nfive six\nlast\n", source),
        ("d 2 w", "one two", "\nthree four\nfive six\nlast"),
        ("2 d 2 w", "one two\nthree four", "\nfive six\nlast"),
        ("D", "one two", "\nthree four\nfive six\nlast"),
        ("C", "one two", "X\nthree four\nfive six\nlast"),
        ("x", "o", "ne two\nthree four\nfive six\nlast"),
        ("2 x", "on", "e two\nthree four\nfive six\nlast"),
    ] {
        move_to(&view, cx, 0);
        press(&view, cx, keys);
        assert_eq!(clipboard(cx), register, "{keys}");
        if keys.contains(['c', 'C']) {
            assert_eq!(mode(&view, cx), Some(VimMode::Insert), "{keys}");
            cx.simulate_input("X");
            press(&view, cx, "escape");
        }
        assert_eq!(text(&view, cx), expected, "{keys}");
        if expected != source {
            press(&view, cx, "u");
            assert_eq!(text(&view, cx), source, "one undo for {keys}");
        }
    }
}

#[gpui::test]
fn put_places_characters_or_whole_lines_before_and_after(cx: &mut TestAppContext) {
    let (view, cx) = note("one two\n  last", cx);
    for (keys, expected, at, register) in [
        ("y w p", "oone ne two\n  last", 4, "one "),
        ("y w P", "one one two\n  last", 3, "one "),
        ("y y p", "one two\none two\n  last", 8, "one two\n"),
        ("y y P", "one two\none two\n  last", 0, "one two\n"),
        ("G y y 2 p", "one two\n  last\n  last\n  last", 17, "  last\n"),
        ("G d d p", "one two\n  last", 10, "  last\n"),
    ] {
        view.update(cx, |v, cx| v.set_text("one two\n  last".into(), cx));
        move_to(&view, cx, 0);
        press(&view, cx, keys);
        assert_eq!(clipboard(cx), register, "{keys}");
        assert_eq!(text(&view, cx), expected, "{keys}");
        assert_eq!(caret(&view, cx), at, "{keys}");
    }
}

#[gpui::test]
fn visual_extends_and_operates_in_both_modes(cx: &mut TestAppContext) {
    let source = "one two\nthree\nlast";
    let (view, cx) = note(source, cx);
    for (start, select, range, command, register, expected) in [
        (0, "v 2 l", 0..3, "d", "one", " two\nthree\nlast"),
        (4, "v 2 h", 2..5, "y", "e t", source),
        (0, "v e", 0..3, "c", "one", "X two\nthree\nlast"),
        (1, "v l", 1..3, "x", "ne", "o two\nthree\nlast"),
        (2, "V j", 0..14, "d", "one two\nthree\n", "last"),
        (10, "V k", 0..14, "y", "one two\nthree\n", source),
        (0, "v V j", 0..14, "c", "one two\nthree\n", "X\nlast"),
        (4, "V", 0..8, "escape", "", source),
    ] {
        move_to(&view, cx, start);
        press(&view, cx, select);
        assert_eq!(selection(&view, cx), Some(range), "{select}");
        assert_eq!(mode(&view, cx), Some(if select.contains('V') { VimMode::VisualLine } else { VimMode::Visual }));
        press(&view, cx, command);
        if command == "c" {
            assert_eq!(mode(&view, cx), Some(VimMode::Insert));
            cx.simulate_input("X");
            press(&view, cx, "escape");
        }
        if command != "escape" {
            assert_eq!(clipboard(cx), register);
        }
        assert_eq!(mode(&view, cx), Some(VimMode::Normal));
        assert_eq!(selection(&view, cx), None);
        assert_eq!(text(&view, cx), expected);
        if expected != source {
            press(&view, cx, "u");
        }
    }
}

#[gpui::test]
fn counted_visual_reuses_the_previous_shape_and_toggles_off(cx: &mut TestAppContext) {
    let (view, cx) = note("abcdef\nghijkl\nmnopqr\nstuvwx", cx);
    for (keys, range, toggle) in [("v l y 2 v", 0..4, "v"), ("V y 2 V", 0..14, "V"), ("v j l y 2 v", 0..23, "v")] {
        move_to(&view, cx, 0);
        press(&view, cx, keys);
        assert_eq!(selection(&view, cx), Some(range), "{keys}");
        press(&view, cx, toggle);
        assert_eq!(mode(&view, cx), Some(VimMode::Normal));
        assert_eq!(selection(&view, cx), None);
    }
    move_to(&view, cx, 4);
    press(&view, cx, "v 2 h V");
    assert_eq!(selection(&view, cx), Some(0..7));
}

#[gpui::test]
fn word_and_paragraph_motions_stop_at_document_and_macro_boundaries(cx: &mut TestAppContext) {
    let (view, cx) = note("one\n\ntwo\n\u{c}more", cx);
    for (from, keys, to) in
        [(0, "b", 0), (0, "{", 0), (4, "w", 5), (5, "}", 9), (9, "}", 13), (13, "e", 13), (13, "w", 13), (13, "j", 13)]
    {
        move_to(&view, cx, from);
        press(&view, cx, keys);
        assert_eq!(caret(&view, cx), to, "{keys}");
    }
}

#[gpui::test]
fn exclusive_paragraph_yanks_only_promote_whole_lines(cx: &mut TestAppContext) {
    let (view, cx) = note("one\ntwo\n\nend", cx);
    press(&view, cx, "y }");
    assert_eq!(clipboard(cx), "one\ntwo\n");
    move_to(&view, cx, 1);
    press(&view, cx, "y }");
    assert_eq!(clipboard(cx), "ne\ntwo");
    press(&view, cx, "P");
    assert_eq!(caret(&view, cx), 1);
    assert_eq!(text(&view, cx), "one\ntwone\ntwo\n\nend");
}

#[gpui::test]
fn linewise_put_keeps_crlf_and_undo_stops_at_empty_history(cx: &mut TestAppContext) {
    let (view, cx) = note("one\r\ntwo", cx);
    press(&view, cx, "G y y p");
    assert_eq!(text(&view, cx), "one\r\ntwo\r\ntwo");
    press(&view, cx, "3 u");
    assert_eq!(text(&view, cx), "one\r\ntwo");
}

#[gpui::test]
fn invalid_operator_pairs_and_empty_motions_do_not_delete(cx: &mut TestAppContext) {
    let (view, cx) = note("word", cx);
    // A key that is no motion after an operator, and motions that cannot move.
    press(&view, cx, "d y d k d h");
    assert_eq!(text(&view, cx), "word");
    assert_eq!(caret(&view, cx), 0);
    assert_eq!(mode(&view, cx), Some(VimMode::Normal));
    // A change of nothing changes nothing.
    press(&view, cx, "c h");
    assert_eq!(text(&view, cx), "word");
    assert_eq!(mode(&view, cx), Some(VimMode::Normal));
    // The same change moves with `l`, so it still works.
    press(&view, cx, "c l x escape");
    assert_eq!(text(&view, cx), "xord");
    assert_eq!(caret(&view, cx), 0);
}

#[gpui::test]
fn the_last_command_plays_as_a_macro_with_at_colon(cx: &mut TestAppContext) {
    let (view, cx) = note("one two\none two", cx);
    press(&view, cx, ": s / t w o / 2 / enter");
    assert_eq!(text(&view, cx), "one 2\none two");
    press(&view, cx, "j @ :");
    assert_eq!(text(&view, cx), "one 2\none 2");
    press(&view, cx, "u");
    assert_eq!(text(&view, cx), "one 2\none two");
    press(&view, cx, "@ @");
    assert_eq!(text(&view, cx), "one 2\none 2");
}

#[gpui::test]
fn g_n_selects_the_next_match_of_the_last_search(cx: &mut TestAppContext) {
    let (view, cx) = note("one two one three one", cx);
    press(&view, cx, "/ o n e enter");
    assert_eq!(caret(&view, cx), 0);
    assert_eq!(selection(&view, cx), None);
    press(&view, cx, "g n");
    assert_eq!(mode(&view, cx), Some(VimMode::Visual));
    assert_eq!(selection(&view, cx), Some(8..11));
    press(&view, cx, "escape g N");
    assert_eq!(mode(&view, cx), Some(VimMode::Visual));
    assert_eq!(selection(&view, cx), Some(0..3));
    press(&view, cx, "escape d g n");
    assert_eq!(text(&view, cx), "one two  three one");
    assert_eq!(mode(&view, cx), Some(VimMode::Normal));
}

#[gpui::test]
fn change_search_match_dot_repeats_multibyte_and_undoes(cx: &mut TestAppContext) {
    let (view, cx) = note("ééé", cx);
    press(&view, cx, "/ . enter c g n");
    assert_eq!(mode(&view, cx), Some(VimMode::Insert));
    cx.simulate_input("X");
    press(&view, cx, "escape");
    assert_eq!(text(&view, cx), "éXé");
    press(&view, cx, ".");
    assert_eq!(text(&view, cx), "éXX");
    assert_eq!(mode(&view, cx), Some(VimMode::Normal));
    press(&view, cx, "u");
    assert_eq!(text(&view, cx), "éXé");
}

#[gpui::test]
fn change_previous_search_match_dot_repeats(cx: &mut TestAppContext) {
    let (view, cx) = note("one one one", cx);
    press(&view, cx, "/ o n e enter");
    move_to(&view, cx, 10);
    press(&view, cx, "c g N");
    cx.simulate_input("X");
    press(&view, cx, "escape");
    assert_eq!(text(&view, cx), "one X one");
    press(&view, cx, ".");
    assert_eq!(text(&view, cx), "X X one");
    assert_eq!(mode(&view, cx), Some(VimMode::Normal));
    press(&view, cx, "u");
    assert_eq!(text(&view, cx), "one X one");
}

#[gpui::test]
fn dot_after_exhausting_search_never_executes_inserted_keys(cx: &mut TestAppContext) {
    let (view, cx) = note("one one\nsafe\nlast", cx);
    press(&view, cx, "/ o n e enter c g n");
    cx.simulate_input("dd");
    press(&view, cx, "escape");
    assert_eq!(text(&view, cx), "one dd\nsafe\nlast");
    press(&view, cx, ".");
    assert_eq!(text(&view, cx), "dd dd\nsafe\nlast");
    press(&view, cx, "3 .");
    assert_eq!(text(&view, cx), "dd dd\nsafe\nlast");
    assert_eq!(mode(&view, cx), Some(VimMode::Normal));
    press(&view, cx, "u");
    assert_eq!(text(&view, cx), "one dd\nsafe\nlast");
}

#[gpui::test]
fn dot_after_changing_search_does_not_run_backward_change_payload(cx: &mut TestAppContext) {
    let (view, cx) = note("one one one\nsafe\nlast", cx);
    press(&view, cx, "/ o n e enter");
    move_to(&view, cx, 10);
    press(&view, cx, "c g N");
    cx.simulate_input("dd");
    press(&view, cx, "escape");
    assert_eq!(text(&view, cx), "one dd one\nsafe\nlast");
    press(&view, cx, "/ z z z enter 2 .");
    assert_eq!(text(&view, cx), "one dd one\nsafe\nlast");
    assert_eq!(mode(&view, cx), Some(VimMode::Normal));
    press(&view, cx, "u");
    assert_eq!(text(&view, cx), "one one one\nsafe\nlast");
}

#[gpui::test]
fn g_i_goes_back_to_the_last_insert_and_g_i_to_the_start_of_the_line(cx: &mut TestAppContext) {
    let (view, cx) = note("one\ntwo\nthree", cx);
    press(&view, cx, "l l i x escape");
    assert_eq!(text(&view, cx), "onxe\ntwo\nthree");
    assert_eq!(caret(&view, cx), 2);
    press(&view, cx, "j");
    assert_eq!(caret(&view, cx), 7);
    press(&view, cx, "g i");
    assert_eq!(mode(&view, cx), Some(VimMode::Insert));
    assert_eq!(caret(&view, cx), 2);
    press(&view, cx, "y escape");
    assert_eq!(text(&view, cx), "onyxe\ntwo\nthree");
    move_to(&view, cx, 3);
    press(&view, cx, "g I");
    assert_eq!(mode(&view, cx), Some(VimMode::Insert));
    assert_eq!(caret(&view, cx), 0);
    press(&view, cx, "s escape");
    assert_eq!(text(&view, cx), "sonyxe\ntwo\nthree");
}

#[gpui::test]
fn escape_cancels_pending_commands_and_u_undoes_one_or_more(cx: &mut TestAppContext) {
    let (view, cx) = note("abcdef", cx);
    press(&view, cx, "d 2 escape l");
    assert_eq!(caret(&view, cx), 1);
    press(&view, cx, "3 escape l g escape l");
    assert_eq!(caret(&view, cx), 3);
    press(&view, cx, "x x");
    assert_eq!(text(&view, cx), "abcf");
    press(&view, cx, "u");
    assert_eq!(text(&view, cx), "abcef");
    press(&view, cx, "x 2 u");
    assert_eq!(text(&view, cx), "abcdef");
}

#[gpui::test]
fn slash_and_question_search_from_the_foot_line(cx: &mut TestAppContext) {
    let (view, cx) = note("one two one three one", cx);
    press(&view, cx, "/");
    assert_eq!(view.read_with(cx, |v, _| v.vim_foot_line()), Some(String::new()));
    assert!(!view.read_with(cx, |v, _| v.find_shown()));
    press(&view, cx, "o n e enter");
    assert_eq!(view.read_with(cx, |v, _| v.vim_foot_line()), None);
    assert_eq!(caret(&view, cx), 0);
    press(&view, cx, "n");
    assert_eq!(caret(&view, cx), 8);
    press(&view, cx, "n");
    assert_eq!(caret(&view, cx), 18);
    press(&view, cx, "n");
    assert_eq!(caret(&view, cx), 0);
    press(&view, cx, "? o n e enter");
    assert_eq!(caret(&view, cx), 18);
    // `n` keeps the direction of the search it repeats; `N` turns it around.
    press(&view, cx, "n");
    assert_eq!(caret(&view, cx), 8);
    press(&view, cx, "N");
    assert_eq!(caret(&view, cx), 18);
}

#[gpui::test]
fn foot_line_histories_restore_drafts_and_keep_unicode(cx: &mut TestAppContext) {
    let (view, cx) = note("one two 日本", cx);
    press(&view, cx, "/ o n e enter / t w o enter");
    press(&view, cx, ": s e t space i c enter");
    press(&view, cx, "/ d up");
    assert_eq!(view.read_with(cx, |v, _| v.vim_foot_line()), Some("two".into()));
    press(&view, cx, "up");
    assert_eq!(view.read_with(cx, |v, _| v.vim_foot_line()), Some("one".into()));
    press(&view, cx, "down down");
    assert_eq!(view.read_with(cx, |v, _| v.vim_foot_line()), Some("d".into()));
    press(&view, cx, "escape ? up");
    assert_eq!(view.read_with(cx, |v, _| v.vim_foot_line()), Some("two".into()));
    press(&view, cx, "escape : up");
    assert_eq!(view.read_with(cx, |v, _| v.vim_foot_line()), Some("set ic".into()));
    press(&view, cx, "escape /");
    cx.simulate_input("日本");
    assert_eq!(view.read_with(cx, |v, _| v.vim_foot_line()), Some("日本".into()));
    press(&view, cx, "enter / up");
    assert_eq!(view.read_with(cx, |v, _| v.vim_foot_line()), Some("日本".into()));
}

#[gpui::test]
fn unicode_search_history_preserves_draft_and_backspace_removes_graphemes(cx: &mut TestAppContext) {
    let (view, cx) = note("e\u{301} 日本 e\u{301}", cx);
    press(&view, cx, "/");
    cx.simulate_input("e\u{301}");
    press(&view, cx, "enter ?");
    cx.simulate_input("日本");
    press(&view, cx, "enter / ");
    cx.simulate_input("草e\u{301}");
    press(&view, cx, "up");
    assert_eq!(view.read_with(cx, |v, _| v.vim_foot_line()), Some("日本".into()));
    press(&view, cx, "up");
    assert_eq!(view.read_with(cx, |v, _| v.vim_foot_line()), Some("e\u{301}".into()));
    press(&view, cx, "down down");
    assert_eq!(view.read_with(cx, |v, _| v.vim_foot_line()), Some("草e\u{301}".into()));
    press(&view, cx, "backspace");
    assert_eq!(view.read_with(cx, |v, _| v.vim_foot_line()), Some("草".into()));
    press(&view, cx, "escape ? up");
    assert_eq!(view.read_with(cx, |v, _| v.vim_foot_line()), Some("日本".into()));
    press(&view, cx, "escape : up");
    assert_eq!(view.read_with(cx, |v, _| v.vim_foot_line()), Some(String::new()));
    cx.simulate_input("e\u{301}");
    press(&view, cx, "backspace");
    assert_eq!(view.read_with(cx, |v, _| v.vim_foot_line()), Some(String::new()));
    press(&view, cx, "backspace");
    assert_eq!(view.read_with(cx, |v, _| v.vim_foot_line()), None);
}

#[gpui::test]
fn escape_closes_the_foot_line_without_searching(cx: &mut TestAppContext) {
    let (view, cx) = note("one two", cx);
    press(&view, cx, "/ t w o escape");
    assert_eq!(view.read_with(cx, |v, _| v.vim_foot_line()), None);
    assert_eq!(caret(&view, cx), 0);
    assert_eq!(mode(&view, cx), Some(VimMode::Normal));
}

#[gpui::test]
fn modifiers_keep_the_ordinary_editor_actions(cx: &mut TestAppContext) {
    let (view, cx) = note("one two", cx);
    press(&view, cx, "shift-right");
    assert_eq!(selection(&view, cx), Some(0..1));
    press(&view, cx, "secondary-c");
    assert_eq!(clipboard(cx), "o");
    cx.write_to_clipboard(ClipboardItem::new_string("X".into()));
    press(&view, cx, "secondary-v");
    assert_eq!(text(&view, cx), "Xne two");
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), "one two");
    assert_eq!(mode(&view, cx), Some(VimMode::Normal));
}

#[gpui::test]
fn click_preserves_mode_and_drag_enters_visual(cx: &mut TestAppContext) {
    let (view, cx) = note("one two three", cx);
    let start = point_at(&view, cx, 4);
    let end = point_at(&view, cx, 7);
    cx.simulate_click(start, Modifiers::none());
    assert_eq!(caret(&view, cx), 4);
    assert_eq!(mode(&view, cx), Some(VimMode::Normal));
    cx.simulate_event(MouseDownEvent {
        position: start,
        button: MouseButton::Left,
        click_count: 1,
        ..Default::default()
    });
    cx.simulate_event(MouseMoveEvent { position: end, pressed_button: Some(MouseButton::Left), ..Default::default() });
    cx.simulate_event(MouseUpEvent { position: end, button: MouseButton::Left, click_count: 1, ..Default::default() });
    paint(&view, cx);
    assert_eq!(mode(&view, cx), Some(VimMode::Visual));
    assert_eq!(selection(&view, cx), Some(4..7));
    press(&view, cx, "y");
    assert_eq!(clipboard(cx), "two");
}

#[gpui::test]
fn normal_block_caret_matches_character_and_insert_is_thin(cx: &mut TestAppContext) {
    let (view, cx) = note("Wide", cx);
    let width =
        |cx: &mut VisualTestContext| view.read_with(cx, |v, _| v.drawn_carets.borrow().first().unwrap().size.width);
    let glyph = view.read_with(cx, |v, _| {
        let layout = v.layout.borrow();
        layout.caret(1).x - layout.caret(0).x
    });
    assert!(glyph > px(1.5));
    assert_eq!(width(cx), glyph);
    press(&view, cx, "i");
    assert_eq!(width(cx), px(1.5));
}

#[gpui::test]
fn fields_and_reading_have_no_vim_keys(cx: &mut TestAppContext) {
    let (view, cx) = note("note", cx);
    view.update(cx, |v, cx| v.set_mode(Mode::Reading, cx));
    paint(&view, cx);
    press(&view, cx, "x i");
    cx.simulate_input("X");
    assert_eq!(mode(&view, cx), None);
    assert_eq!(text(&view, cx), "note");
    view.update(cx, |v, cx| v.set_mode(Mode::Source, cx));
    paint(&view, cx);
    assert_eq!(mode(&view, cx), Some(VimMode::Normal));
    press(&view, cx, "x");
    assert_eq!(text(&view, cx), "ote");

    cx.update(|_, app| init(app));
    let (field, cx) = cx.add_window_view(|_, cx| Editor::single_line("field".into(), "", cx));
    cx.simulate_resize(size(px(800.), px(600.)));
    focus(&field, cx);
    field.update(cx, |v, cx| v.set_vim_keys(true, cx));
    assert_eq!(mode(&field, cx), None);
    cx.simulate_input("X");
    assert_eq!(text(&field, cx), "Xfield");
}

#[gpui::test]
fn folds_and_hidden_properties_stay_out_of_motion(cx: &mut TestAppContext) {
    let source = "---\nkey: value\n---\n# First\ninside\n# Second\nlast";
    let (view, cx) = note(source, cx);
    let first = source.find('#').unwrap();
    let second = source.find("# Second").unwrap();
    view.update(cx, |v, cx| {
        v.set_properties_hidden(true, cx);
        v.set_folds(&[first], cx);
    });
    paint(&view, cx);
    press(&view, cx, "g g");
    assert_eq!(caret(&view, cx), first);
    press(&view, cx, "j");
    assert_eq!(caret(&view, cx), second);
    press(&view, cx, "k");
    assert_eq!(caret(&view, cx), first);
    press(&view, cx, "V");
    assert_eq!(selection(&view, cx), Some(first..source.find("inside").unwrap()));
    press(&view, cx, "j");
    assert_eq!(selection(&view, cx), Some(first..source.find("last").unwrap()));
    assert_eq!(view.read_with(cx, |v, _| v.folds()), [first]);
    press(&view, cx, "escape");
    view.update(cx, |v, cx| v.set_folds(&[first, second], cx));
    paint(&view, cx);
    press(&view, cx, "G $ w");
    assert_eq!(caret(&view, cx), source.find("last").unwrap() - 2);
    assert_eq!(view.read_with(cx, |v, _| v.folds()), [first, second]);
}

#[gpui::test]
fn typing_at_the_end_of_a_folded_big_note_in_insert_mode(cx: &mut TestAppContext) {
    let source = crate::ui_tests::bench_note();
    assert_eq!(source.len(), 303_890);
    let (view, cx) = note(&source, cx);
    let headings: Vec<_> = source.match_indices("# A heading").map(|(at, _)| at).collect();
    view.update(cx, |v, cx| v.set_folds(&headings, cx));
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.folds()), headings);
    move_to(&view, cx, source.len().saturating_sub(2));
    press(&view, cx, "A");
    assert_eq!(mode(&view, cx), Some(VimMode::Insert));
    view.update(cx, |v, cx| v.move_to_end(cx));
    paint(&view, cx);
    crate::timing::take();
    let start = Instant::now();
    cx.simulate_input("x");
    paint(&view, cx);
    let elapsed = start.elapsed();
    let stages = crate::timing::take();
    println!(
        "editor: one character in Vim Insert at the end of {} bytes, {} headings folded, took {elapsed:?} ({:?} in layout syntax)",
        source.len(),
        headings.len(),
        crate::timing::of(&stages, "syntax")
    );
    assert_eq!(view.read_with(cx, |v, _| v.text().len()), source.len() + 1);
}

#[gpui::test]
fn text_objects_take_the_inside_or_the_around(cx: &mut TestAppContext) {
    let (view, cx) = note("one (two) three", cx);
    move_to(&view, cx, 6);
    press(&view, cx, "d i shift-9");
    assert_eq!(text(&view, cx), "one () three");
    move_to(&view, cx, 4);
    press(&view, cx, "d a shift-9");
    assert_eq!(text(&view, cx), "one  three");
    let (view, cx) = note("say \"hi there\" end", cx);
    move_to(&view, cx, 6);
    press(&view, cx, "d i shift-'");
    assert_eq!(text(&view, cx), "say \"\" end");
}

#[gpui::test]
fn find_and_till_jump_on_the_line_and_repeat(cx: &mut TestAppContext) {
    let (view, cx) = note("a,b,c,d", cx);
    press(&view, cx, "f ,");
    assert_eq!(caret(&view, cx), 1);
    press(&view, cx, ";");
    assert_eq!(caret(&view, cx), 3);
    press(&view, cx, ",");
    assert_eq!(caret(&view, cx), 1);
    press(&view, cx, "t ,");
    assert_eq!(caret(&view, cx), 2);
}

#[gpui::test]
fn percent_climbs_between_the_brackets_of_the_line(cx: &mut TestAppContext) {
    let (view, cx) = note("if (a) [b] {c}", cx);
    for (from, to) in [(3, 5), (5, 3), (9, 7), (7, 9), (11, 13), (13, 11)] {
        move_to(&view, cx, from);
        press(&view, cx, "%");
        assert_eq!(caret(&view, cx), to, "{from}");
    }
}

#[gpui::test]
fn marks_and_their_lines_come_back(cx: &mut TestAppContext) {
    let (view, cx) = note("one\ntwo\nthree", cx);
    press(&view, cx, "j m a j");
    assert_eq!(caret(&view, cx), 8);
    // The apostrophe jumps to a line. Shift-apostrophe selects a register.
    press(&view, cx, "' a");
    assert_eq!(caret(&view, cx), 4);
    press(&view, cx, "j ` a");
    assert_eq!(caret(&view, cx), 4);
}

#[gpui::test]
fn registers_carry_named_yanks_and_counts(cx: &mut TestAppContext) {
    let (view, cx) = note("one\ntwo", cx);
    press(&view, cx, "shift-' a y y");
    assert_eq!(clipboard(cx), "one\n");
    press(&view, cx, "j \" a p");
    assert_eq!(text(&view, cx), "one\ntwo\none");
    press(&view, cx, "k \" A y y");
    press(&view, cx, "j \" a p");
    assert_eq!(text(&view, cx), "one\ntwo\none\none\ntwo");
}

#[gpui::test]
fn dot_repeats_the_last_change_with_its_count(cx: &mut TestAppContext) {
    let (view, cx) = note("abcdef", cx);
    press(&view, cx, "x");
    assert_eq!(text(&view, cx), "bcdef");
    press(&view, cx, ".");
    assert_eq!(text(&view, cx), "cdef");
    assert!(view.update(cx, |v, _| v.buffer.undo()));
    assert_eq!(text(&view, cx), "bcdef");
    let (view, cx) = note("abcdef", cx);
    press(&view, cx, "2 x .");
    assert_eq!(text(&view, cx), "ef");
}

#[gpui::test]
fn macros_record_their_keys_and_play_them_back(cx: &mut TestAppContext) {
    let (view, cx) = note("one two three", cx);
    press(&view, cx, "q a d a w q");
    assert_eq!(text(&view, cx), "two three");
    assert_eq!(view.read_with(cx, |v, _| v.vim_message()), Some("recorded @a".to_owned()));
    press(&view, cx, "@ a");
    assert_eq!(text(&view, cx), "three");
    press(&view, cx, "@ @");
    assert_eq!(text(&view, cx), "");
}

#[gpui::test]
fn the_foot_line_runs_ranges_and_commands(cx: &mut TestAppContext) {
    let (view, cx) = note("a\nb\nc", cx);
    press(&view, cx, ": % s / a / x / enter");
    assert_eq!(text(&view, cx), "x\nb\nc");
    assert_eq!(caret(&view, cx), 0);
    press(&view, cx, ": n o h enter");
    assert_eq!(text(&view, cx), "x\nb\nc");
    press(&view, cx, ": 1 enter");
    assert_eq!(caret(&view, cx), 0);
    press(&view, cx, ": b o g u s enter");
    assert_eq!(view.read_with(cx, |v, _| v.vim_foot_line()).as_deref(), Some("bogus"));
    assert!(view.read_with(cx, |v, _| v.vim_line_error().is_some_and(|message| !message.is_empty())));
}

#[gpui::test]
fn a_meaningless_command_keeps_the_foot_line_open_with_the_error(cx: &mut TestAppContext) {
    let (view, cx) = note("a", cx);
    press(&view, cx, ": n o n s e n s e enter");
    assert_eq!(view.read_with(cx, |v, _| v.vim_foot_line()), Some("nonsense".to_owned()));
    press(&view, cx, "backspace backspace backspace backspace backspace backspace backspace backspace");
    assert_eq!(view.read_with(cx, |v, _| v.vim_foot_line()), Some(String::new()));
    press(&view, cx, "escape");
    assert_eq!(view.read_with(cx, |v, _| v.vim_foot_line()), None);
}
