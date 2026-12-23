//! Math in the editor: actual frames, background work, and input.

use std::time::Instant;

use gpui::{AnyView, Bounds, Entity, Keystroke, Modifiers, Pixels, TestAppContext, VisualTestContext, point, px, size};
use olivin_ui::{FONT_UI_SMALLER, ThemeMode, set_theme_mode, theme};

use crate::{Editor, Mode, init};

const NOTE: &str = "before\n$$\n\\frac{a}{b} = c\n$$\nthe value $x^2$ is\nafter";

fn open<'a>(source: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
    cx.update(init);
    let window = cx.add_window(|_, cx| Editor::new(source.to_owned(), cx));
    let view = window.root(cx).unwrap();
    let cx = VisualTestContext::from_window(*window, cx).into_mut();
    cx.simulate_resize(size(px(800.), px(600.)));
    let focus = view.read_with(cx, |editor, _| editor.focus_handle.clone());
    cx.update(|window, _| window.focus(&focus));
    (view, cx)
}

fn paint(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.), px(0.)), size(px(800.), px(600.)), |_, _| AnyView::from(view.clone()));
}

fn settle(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    paint(view, cx);
    cx.run_until_parked();
    paint(view, cx);
    // Collapsing a block may bring further formulas into the viewport.
    cx.run_until_parked();
    paint(view, cx);
}

fn go(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize) {
    view.update(cx, |editor, cx| editor.move_to(offset, cx));
    paint(view, cx);
}

fn mode(view: &Entity<Editor>, cx: &mut VisualTestContext, mode: Mode) {
    view.update(cx, |editor, cx| editor.set_mode(mode, cx));
    paint(view, cx);
}

fn counts(view: &Entity<Editor>, cx: &mut VisualTestContext) -> (usize, usize) {
    view.read_with(cx, |editor, _| {
        let state = editor.state.borrow();
        (state.math.typeset, state.math.pictures)
    })
}

fn cursor(view: &Entity<Editor>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |editor, _| editor.buffer.cursor())
}

fn span(view: &Entity<Editor>, cx: &mut VisualTestContext, row: usize) -> Option<Bounds<Pixels>> {
    view.read_with(cx, |editor, _| editor.layout.borrow().math_span_bounds(row))
}

fn block(view: &Entity<Editor>, cx: &mut VisualTestContext, row: usize) -> Option<Bounds<Pixels>> {
    view.read_with(cx, |editor, _| editor.layout.borrow().math_block_bounds(row))
}

fn click(view: &Entity<Editor>, cx: &mut VisualTestContext, bounds: Bounds<Pixels>) {
    let origin = view.read_with(cx, |editor, _| editor.text_origin(editor.column.get()));
    cx.simulate_click(origin + bounds.center(), Modifiers::none());
    paint(view, cx);
}

fn press(view: &Entity<Editor>, cx: &mut VisualTestContext, key: &str) {
    cx.simulate_keystrokes(key);
    paint(view, cx);
}

#[gpui::test]
fn math_follows_mode_and_caret_without_changing_source(cx: &mut TestAppContext) {
    let (view, cx) = open(NOTE, cx);
    paint(&view, cx);
    assert!(block(&view, cx, 1).is_none());
    settle(&view, cx);
    for variant in [Mode::LivePreview, Mode::Reading] {
        mode(&view, cx, variant);
        assert!(span(&view, cx, 4).is_some());
        view.read_with(cx, |editor, _| {
            let layout = editor.layout.borrow();
            let picture = layout.math_block_bounds(1).unwrap();
            assert!((picture.center().x - editor.column.get().size.width / 2.).abs() < px(0.01));
            for row in 1..=3 {
                assert_eq!(layout.paragraph_text(row), None);
            }
        });
    }
    mode(&view, cx, Mode::Source);
    assert!(span(&view, cx, 4).is_none());
    assert!(block(&view, cx, 1).is_none());
    view.read_with(cx, |editor, _| assert_eq!(editor.layout.borrow().paragraph_text(4), Some("the value $x^2$ is")));

    mode(&view, cx, Mode::LivePreview);
    let kept = counts(&view, cx);
    go(&view, cx, NOTE.find("x^2").unwrap());
    assert!(span(&view, cx, 4).is_none());
    view.read_with(cx, |editor, _| assert_eq!(editor.layout.borrow().paragraph_text(4), Some("the value $x^2$ is")));
    go(&view, cx, NOTE.find('\\').unwrap());
    assert!(block(&view, cx, 1).is_none());
    view.read_with(cx, |editor, _| {
        let layout = editor.layout.borrow();
        assert_eq!(layout.paragraph_text(2), Some(r"\frac{a}{b} = c"));
        assert_eq!(layout.paragraph_text(3), Some("$$"));
        assert!(layout.math_block_bounds(3).unwrap().top() > layout.caret(NOTE.rfind("$$").unwrap()).y);
    });
    go(&view, cx, 0);
    settle(&view, cx);
    assert!(block(&view, cx, 1).is_some());
    assert!(span(&view, cx, 4).is_some());
    assert_eq!(counts(&view, cx), kept);

    for variant in [Mode::LivePreview, Mode::Source, Mode::Reading] {
        mode(&view, cx, variant);
        view.update(cx, |editor, cx| editor.select_all(cx));
        press(&view, cx, "secondary-c");
        assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some(NOTE));
        view.read_with(cx, |editor, _| assert_eq!(editor.text(), NOTE));
    }
}

#[gpui::test]
fn math_clicks_and_arrows_reveal_the_source(cx: &mut TestAppContext) {
    let (view, cx) = open(NOTE, cx);
    settle(&view, cx);
    let body = NOTE.find('\\').unwrap();
    let picture = block(&view, cx, 1).unwrap();
    click(&view, cx, picture);
    assert_eq!(cursor(&view, cx), body);
    assert!(block(&view, cx, 3).is_some());
    go(&view, cx, 0);
    press(&view, cx, "down");
    assert_eq!(cursor(&view, cx), body);
    go(&view, cx, NOTE.find("the value").unwrap());
    press(&view, cx, "up");
    assert_eq!(cursor(&view, cx), body);

    let start = NOTE.find("$x^2$").unwrap();
    let end = start + "$x^2$".len();
    let picture = span(&view, cx, 4).unwrap();
    click(&view, cx, picture);
    assert_eq!(cursor(&view, cx), start);
    assert!(span(&view, cx, 4).is_none());
    go(&view, cx, end + 1);
    assert!(span(&view, cx, 4).is_some());
    press(&view, cx, "left");
    assert_eq!(cursor(&view, cx), end);
    assert!(span(&view, cx, 4).is_none());
    go(&view, cx, start - 1);
    press(&view, cx, "right");
    assert_eq!(cursor(&view, cx), start);
    assert!(span(&view, cx, 4).is_none());
}

#[gpui::test]
fn math_next_to_small_html_keeps_its_width_and_click_target(cx: &mut TestAppContext) {
    let source = "before\na <small>small</small> $x^2$ after";
    let (view, cx) = open(source, cx);
    settle(&view, cx);
    let start = source.find('$').unwrap();
    let end = start + "$x^2$".len();
    let picture = span(&view, cx, 1).unwrap();
    view.read_with(cx, |editor, _| {
        let layout = editor.layout.borrow();
        let sizes = layout.html_font_sizes(1).unwrap();
        assert!(sizes.contains(&(layout.font_size() * 0.8)));
        assert!((layout.caret(end).x - picture.right()).abs() < px(0.01));
    });
    click(&view, cx, picture);
    assert_eq!(cursor(&view, cx), start);
    for offset in [source.find("a <").unwrap(), source.find(">small").unwrap() + 3, start - 1, start + 2, end + 2] {
        go(&view, cx, offset);
        view.read_with(cx, |editor, _| {
            let layout = editor.layout.borrow();
            assert_eq!(layout.index_for_point(layout.caret(offset)), offset);
        });
    }
}

#[gpui::test]
fn math_after_a_line_break_reserves_its_width_on_the_new_row(cx: &mut TestAppContext) {
    let source = "before\nfirst<br>then $x^2$ after";
    let (view, cx) = open(source, cx);
    settle(&view, cx);
    let picture = span(&view, cx, 1).unwrap();
    let start = source.find('$').unwrap();
    view.read_with(cx, |editor, _| {
        let layout = editor.layout.borrow();
        assert!(layout.caret(start).y > layout.caret(source.find("first").unwrap()).y);
        assert!((layout.caret(start + "$x^2$".len()).x - picture.right()).abs() < px(0.01));
    });
    click(&view, cx, picture);
    assert_eq!(cursor(&view, cx), start);
}

#[gpui::test]
fn oversized_formulas_show_an_error_without_typesetting(cx: &mut TestAppContext) {
    let source = format!("before\n$$\n{}\n$$", "x".repeat(16_385));
    let (view, cx) = open(&source, cx);
    settle(&view, cx);
    view.read_with(cx, |editor, _| {
        let layout = editor.layout.borrow();
        assert_eq!(layout.math_error(3).unwrap(), "Formula is too long to typeset");
        assert_eq!(editor.text(), source);
    });
    assert_eq!(counts(&view, cx), (0, 0));
}

#[gpui::test]
fn a_rectangle_skips_formula_rows_but_includes_wrapped_text(cx: &mut TestAppContext) {
    let source = format!("before\n$x$ {}\n$$\ny\n$$\nafter", "longword".repeat(100));
    let (view, cx) = open(&source, cx);
    settle(&view, cx);
    let inline = span(&view, cx, 1).unwrap();
    view.read_with(cx, |editor, _| {
        let layout = editor.layout.borrow();
        assert!(layout.blocks_extra_caret(inline.center()));
        assert!(layout.rectangle(inline.center(), inline.center()).is_empty());
        let from = layout.caret(0);
        let to = layout.caret(source.len());
        assert!(layout.rectangle(from, to).len() > 2);
    });
}

#[gpui::test]
fn math_errors_keep_the_source_and_report_the_block_error(cx: &mut TestAppContext) {
    let (view, cx) = open("before\n$\\frac{a}$\n$$\n\\notacommand\n$$", cx);
    settle(&view, cx);
    view.read_with(cx, |editor, cx| {
        let layout = editor.layout.borrow();
        assert_eq!(layout.paragraph_text(1), Some(r"$\frac{a}$"));
        assert_eq!(layout.paragraph_text(3), Some(r"\notacommand"));
        for row in [1, 3] {
            let colours = layout.run_colours(row).unwrap();
            assert!(
                colours.iter().all(|&colour| colour == theme(cx).error),
                "row {row}: {colours:?}, faces {:?}",
                layout.faces(row)
            );
        }
        assert!(!layout.math_error(4).unwrap().is_empty());
    });
}

#[gpui::test]
fn math_collapsed_block_has_equal_padding_above_and_below(cx: &mut TestAppContext) {
    let (view, cx) = open(NOTE, cx);
    for scale in [1., 2.] {
        view.update(cx, |editor, cx| editor.set_scale(scale, cx));
        settle(&view, cx);
        view.read_with(cx, |editor, _| {
            let layout = editor.layout.borrow();
            let picture = layout.math_block_bounds(1).unwrap();
            let heights = layout.paragraph_heights();
            let gap = px(8.) * scale;
            assert!((picture.top() - heights[0] - gap).abs() < px(0.01));
            assert!((heights[0] + heights[1] - picture.bottom() - gap).abs() < px(0.01));
        });
    }
}

#[gpui::test]
fn math_revealed_block_has_padding_only_above_the_picture(cx: &mut TestAppContext) {
    let (view, cx) = open(NOTE, cx);
    view.update(cx, |editor, cx| editor.set_scale(2., cx));
    go(&view, cx, NOTE.find('\\').unwrap());
    assert!(block(&view, cx, 3).is_none());
    let next_line = NOTE.find("the value").unwrap();
    let source_bottom = view.read_with(cx, |editor, _| editor.layout.borrow().caret(next_line).y);
    settle(&view, cx);
    view.read_with(cx, |editor, _| {
        let layout = editor.layout.borrow();
        let picture = layout.math_block_bounds(3).unwrap();
        let block_bottom = layout.caret(next_line).y;
        assert!((picture.top() - source_bottom - px(16.)).abs() < px(0.01));
        assert!((block_bottom - picture.bottom()).abs() < px(0.01));
    });
}

#[gpui::test]
fn math_error_message_uses_code_label_size_at_editor_zoom(cx: &mut TestAppContext) {
    let (view, cx) = open("before\n$$\n\\notacommand\n$$", cx);
    view.update(cx, |editor, cx| editor.set_scale(2., cx));
    settle(&view, cx);
    cx.update(|window, cx| {
        let layout = view.read(cx).layout.borrow();
        assert_eq!(layout.math_error_font_size(3, window), Some(FONT_UI_SMALLER));
    });
}

#[gpui::test]
fn math_fits_the_column_and_scales_with_the_line(cx: &mut TestAppContext) {
    let source = format!("before\n$x^2$\n# $x^2$\n$$\n{}\n$$", "a+".repeat(150) + "a");
    let (view, cx) = open(&source, cx);
    settle(&view, cx);
    let plain = span(&view, cx, 1).unwrap().size;
    let heading = span(&view, cx, 2).unwrap().size;
    assert!(heading.width > plain.width && heading.height > plain.height, "heading {heading:?}, body {plain:?}");
    view.read_with(cx, |editor, _| {
        let width = editor.layout.borrow().math_block_bounds(3).unwrap().size.width;
        assert!((width - editor.column.get().size.width).abs() < px(0.1));
    });
    view.update(cx, |editor, cx| editor.set_scale(2., cx));
    settle(&view, cx);
    let scaled = span(&view, cx, 1).unwrap().size;
    assert!((scaled.width - plain.width * 2.).abs() < px(0.1));
    assert!((scaled.height - plain.height * 2.).abs() < px(0.1));
}

#[gpui::test]
fn math_only_rebuilds_what_changed(cx: &mut TestAppContext) {
    let (view, cx) = open(NOTE, cx);
    cx.update(|_, cx| set_theme_mode(ThemeMode::Dark, cx));
    settle(&view, cx);
    let initial = counts(&view, cx);
    assert_eq!(initial, (2, 2));
    for _ in 0..20 {
        paint(&view, cx);
    }
    assert_eq!(counts(&view, cx), initial);
    press(&view, cx, "z");
    settle(&view, cx);
    assert_eq!(counts(&view, cx), initial);
    cx.update(|_, cx| set_theme_mode(ThemeMode::Light, cx));
    settle(&view, cx);
    assert_eq!(counts(&view, cx), (2, 4));
    go(&view, cx, NOTE.find(" = c").unwrap() + 1);
    press(&view, cx, "d");
    settle(&view, cx);
    assert_eq!(counts(&view, cx), (3, 5));
}

#[gpui::test]
#[ignore]
fn benchmark_math_on_screen(cx: &mut TestAppContext) {
    let mut source = String::new();
    for n in 0..200 {
        source.push_str(&format!("paragraph {n}: $x_{n}$ and $y_{n}$\n$$\n\\frac{{{n}}}{{x}}\n$$\n"));
    }
    let (view, cx) = open(&source, cx);
    go(&view, cx, 0);
    // A fresh cache, with input and focus registered, but no formulas kept.
    view.update(cx, |editor, cx| editor.set_text(source, cx));
    let first = Instant::now();
    paint(&view, cx);
    let first_frame = first.elapsed();
    settle(&view, cx);
    let until_pictures = first.elapsed();
    assert!(block(&view, cx, 1).is_some());
    let (typeset, _) = counts(&view, cx);
    assert!(typeset > 1 && typeset < 600);
    let key = Instant::now();
    cx.update(|window, cx| window.dispatch_keystroke(Keystroke::parse("z").unwrap(), cx));
    paint(&view, cx);
    let key = key.elapsed();
    let frame = Instant::now();
    paint(&view, cx);
    let frame = frame.elapsed();
    assert_eq!(counts(&view, cx).0, typeset);
    eprintln!(
        "math (200 blocks, 400 spans): first frame {first_frame:?}, pictures {until_pictures:?}, key {key:?}, unchanged {frame:?} ({typeset} formulas)"
    );
}
