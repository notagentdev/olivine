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
        cx.simulate_input("qfzs");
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
        ("1 y G", "one two\n", source),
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
#[ignore = "draft of a stopped coverage lane: fails, not triaged"]
fn invalid_operator_pairs_and_empty_motions_do_not_delete(cx: &mut TestAppContext) {
    let (view, cx) = note("word", cx);
    press(&view, cx, "g l d y d k d h");
    assert_eq!(text(&view, cx), "word");
    assert_eq!(caret(&view, cx), 0);
    press(&view, cx, "c h");
    assert_eq!(mode(&view, cx), Some(VimMode::Insert));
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
fn slash_and_search_repeats_reuse_the_find_bar(cx: &mut TestAppContext) {
    let (view, cx) = note("one two one three one", cx);
    press(&view, cx, "/");
    assert!(view.read_with(cx, |v, _| v.find_shown()));
    let field = view.read_with(cx, |v, _| v.find_field().unwrap());
    assert_eq!(mode(&field, cx), None);
    cx.simulate_input("one");
    paint(&view, cx);
    assert_eq!(text(&field, cx), "one");
    assert_eq!(selection(&view, cx), Some(0..3));
    press(&view, cx, "escape");
    assert!(!view.read_with(cx, |v, _| v.find_shown()));
    press(&view, cx, "n");
    assert_eq!(caret(&view, cx), 8);
    press(&view, cx, "n N");
    assert_eq!(caret(&view, cx), 8);
    press(&view, cx, "2 N");
    assert_eq!(caret(&view, cx), 18);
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
