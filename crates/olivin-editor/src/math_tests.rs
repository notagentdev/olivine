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
fn a_formula_of_more_than_16_kilobytes_is_typeset(cx: &mut TestAppContext) {
    let source = format!("before\n$$\n{}x\n$$", "x + ".repeat(4_200));
    let (view, cx) = open(&source, cx);
    settle(&view, cx);
    view.read_with(cx, |editor, _| {
        let layout = editor.layout.borrow();
        assert!(layout.math_error(3).is_none());
        assert_eq!(editor.text(), source);
    });
    assert_eq!(counts(&view, cx).0, 1);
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

fn sources(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |editor, _| {
        editor.state.borrow().math.sources().iter().map(|source| source.to_string()).collect()
    })
}

const TAGGED: &str =
    "before\n$$\nx = 1 \\tag{1}\n$$\n$$\n\\begin{align} a &= b \\tag{2} \\\\ c &= d \\tag{3} \\end{align}\n$$\nafter";

#[gpui::test]
fn tags_stand_at_the_right_edge_in_live_preview_and_reading(cx: &mut TestAppContext) {
    let (view, cx) = open(TAGGED, cx);
    settle(&view, cx);
    for variant in [Mode::LivePreview, Mode::Reading] {
        mode(&view, cx, variant);
        settle(&view, cx);
        view.read_with(cx, |editor, _| {
            let layout = editor.layout.borrow();
            let width = editor.column.get().size.width;
            for row in [1, 4] {
                let bounds = layout.math_block_bounds(row).unwrap();
                assert!(
                    (bounds.right() - width).abs() < px(0.01),
                    "{variant:?} row {row}: {bounds:?}, width {width:?}"
                );
                assert!(bounds.left() < width / 2., "the formula itself stays in the middle");
            }
        });
    }
    // One picture for each formula and one for each tag.
    assert_eq!(counts(&view, cx).0, 5);
}

#[gpui::test]
fn a_change_of_a_tag_typesets_only_the_formulas_that_refer_to_it(cx: &mut TestAppContext) {
    let note = "before\n$$\nx \\tag{1}\\label{a}\n$$\nsee $\\eqref{a}+1$ and $\\ref{a}$, not $y$ nor $z^2$\nafter";
    let (view, cx) = open(note, cx);
    settle(&view, cx);
    let (typeset, _) = counts(&view, cx);
    assert_eq!(typeset, 6);
    go(&view, cx, note.find("{1}").unwrap() + 2);
    press(&view, cx, "2");
    settle(&view, cx);
    // The new tag and the two formulas that refer to it; not the tagged formula, not `y`, not `z^2`.
    assert_eq!(counts(&view, cx).0, typeset + 3);
    let sources = sources(&view, cx);
    assert_eq!(sources[1], r"\text{(12)}+1");
    assert_eq!(sources[2], r"\text{12}");
}

#[gpui::test]
fn a_macro_holds_below_its_definition_and_not_above(cx: &mut TestAppContext) {
    let note = "before\n$\\R + 1$\n$\\newcommand{\\R}{\\mathbb{R}}$\n$\\R + 2$\n$b$\nafter";
    let (view, cx) = open(note, cx);
    settle(&view, cx);
    // TeX drops the space after a control word.
    assert_eq!(sources(&view, cx), vec![r"\R + 1", "", r"\mathbb{R}+ 2", "b"]);
    assert!(span(&view, cx, 1).is_none(), "the formula above the definition does not know the macro");
    assert!(span(&view, cx, 3).is_some());
    view.read_with(cx, |editor, cx| {
        let layout = editor.layout.borrow();
        assert!(layout.run_colours(1).unwrap().iter().all(|&colour| colour == theme(cx).error));
    });
    // A change of the definition typesets the formulas below that use it, and no others.
    let (typeset, _) = counts(&view, cx);
    go(&view, cx, note.find("{R}").unwrap() + 2);
    press(&view, cx, "c");
    settle(&view, cx);
    assert_eq!(sources(&view, cx)[2], r"\mathbb{Rc}+ 2");
    assert_eq!(counts(&view, cx).0, typeset + 1);
}

#[gpui::test]
fn a_macro_that_calls_itself_shows_an_error_and_does_not_hang(cx: &mut TestAppContext) {
    let note = "before\n$$\n\\def\\a{x\\a}\\a\n$$\nafter";
    let (view, cx) = open(note, cx);
    settle(&view, cx);
    view.read_with(cx, |editor, _| {
        let error = editor.layout.borrow().math_error(3).map(str::to_owned);
        assert!(error.as_deref().is_some_and(|error| error.contains("recursive")), "{error:?}");
    });
}

#[gpui::test]
fn chemistry_typesets_in_a_note(cx: &mut TestAppContext) {
    let note = "before\n$\\ce{2H2 + O2 -> 2H2O}$\n$\\pu{123 kJ//mol}$\nafter";
    let (view, cx) = open(note, cx);
    settle(&view, cx);
    assert!(span(&view, cx, 1).is_some());
    assert!(span(&view, cx, 2).is_some());
    assert!(sources(&view, cx).iter().all(|source| !source.contains("\\ce") && !source.contains("\\pu")));
}

#[gpui::test]
fn a_key_outside_every_formula_typesets_nothing_in_a_note_with_1000_formulas(cx: &mut TestAppContext) {
    let mut note = String::from("before\n$\\newcommand{\\v}[1]{\\vec{#1}}$\n");
    for n in 0..500 {
        note.push_str(&format!(
            "line {n}: $\\v{{x}}_{{{n}}} \\eqref{{e{n}}}$\n$$\ny_{{{n}}} \\tag{{{n}}}\\label{{e{n}}}\n$$\n"
        ));
    }
    let (view, cx) = open(&note, cx);
    settle(&view, cx);
    assert_eq!(sources(&view, cx).len(), 1_001);
    let before = counts(&view, cx);
    assert!(before.0 > 0);
    go(&view, cx, 2);
    for key in ["z", "x", "backspace"] {
        press(&view, cx, key);
        settle(&view, cx);
    }
    assert_eq!(counts(&view, cx).0, before.0);
}

#[gpui::test]
fn drawn_at_gives_the_formula_as_svg_in_the_colour_of_the_theme(cx: &mut TestAppContext) {
    let (view, cx) = open(NOTE, cx);
    cx.update(|_, cx| set_theme_mode(ThemeMode::Dark, cx));
    settle(&view, cx);
    for offset in [NOTE.find("\\frac").unwrap(), NOTE.find("x^2").unwrap(), NOTE.find("$$").unwrap()] {
        let drawn = view.read_with(cx, |editor, _| editor.drawn_at(offset)).unwrap();
        assert!(drawn.svg.contains("<path"), "{offset}");
        assert!(!drawn.svg.contains("<g fill=\"#000000\">"), "{offset}: drawn in the theme's colour, not black");
    }
    assert!(view.read_with(cx, |editor, _| editor.drawn_at(1)).is_none());
}

fn paint_at(view: &Entity<Editor>, cx: &mut VisualTestContext, width: f32) -> Vec<crate::blocks::math::Painted> {
    cx.simulate_resize(size(px(width), px(600.)));
    let draw = |cx: &mut VisualTestContext| {
        cx.draw(point(px(0.), px(0.)), size(px(width), px(600.)), |_, _| AnyView::from(view.clone()));
    };
    draw(cx);
    cx.run_until_parked();
    draw(cx);
    cx.run_until_parked();
    crate::blocks::math::PAINTED.with(|painted| painted.borrow_mut().clear());
    draw(cx);
    crate::blocks::math::PAINTED.with(|painted| painted.borrow().clone())
}

#[gpui::test]
fn a_number_goes_under_its_line_in_a_narrow_column_and_back_beside_it_in_a_wide_one(cx: &mut TestAppContext) {
    let note = "before\n$$\na+b+c+d+e+f+g+h+i \\tag{1}\n$$\nafter";
    let (view, cx) = open(note, cx);
    for variant in [Mode::LivePreview, Mode::Reading] {
        mode(&view, cx, variant);
        let mut heights = Vec::new();
        for width in [800., 260., 800.] {
            // The window paints its editor, and the test draws it once more.
            let painted = paint_at(&view, cx, width);
            let drawn = painted.last().unwrap();
            assert_eq!(drawn.tags.len(), 1);
            let tag = drawn.tags[0];
            // Painted in the window: the column's right edge.
            let column = view.read_with(cx, |editor, _| editor.column.get().right());
            assert!((tag.right() - column).abs() < px(0.5), "{variant:?} {width}: the number at the right edge");
            if width < 400. {
                // Under the line, in the room the picture has for it: not over the formula.
                assert_eq!(drawn.under.len(), 1, "{variant:?}: {drawn:?}");
                assert!(tag.top() >= drawn.under[0] && tag.bottom() <= drawn.under[0] + drawn.room, "{drawn:?}");
            } else {
                assert!(drawn.under.is_empty(), "{variant:?} {width}: {drawn:?}");
                assert!(tag.left() > drawn.picture.right(), "{variant:?} {width}: beside the formula {drawn:?}");
                assert!(tag.top() < drawn.picture.bottom() && tag.bottom() > drawn.picture.top(), "on its line");
            }
            let row = view.read_with(cx, |editor, _| editor.layout.borrow().math_block_bounds(1)).unwrap();
            heights.push(row.size.height);
        }
        // The row grows for the room under the line, and shrinks again.
        assert!(heights[1] > heights[0] + px(10.), "{variant:?}: {heights:?}");
        assert!((heights[2] - heights[0]).abs() < px(0.5), "{variant:?}: {heights:?}");
    }
}

/// The em of a painted formula: its height in pixels over its height in em.
fn scale(view: &Entity<Editor>, cx: &mut VisualTestContext, row: usize, source: &str) -> f32 {
    let bounds = block(view, cx, row).unwrap_or_else(|| panic!("row {row} is no display formula"));
    f32::from(bounds.size.height) / crate::math::height_em(source)
}

#[gpui::test]
fn a_line_with_only_a_display_formula_is_a_display_formula(cx: &mut TestAppContext) {
    let lone = r"\ce{^{227}_{90}Th+ ->[\text{heat}][H2O] Zn^2+ + 2H+}";
    let note = format!("before\n\n$${lone}$$\n\n$$\n{lone}\n$$\n\n  $$y = 1 \\tag{{4}}$$  \n\nafter");
    let (view, cx) = open(&note, cx);
    settle(&view, cx);
    // As large as the same formula in a block: before, the line was a formula in the text, fitted into the line.
    let block_scale = scale(&view, cx, 4, lone);
    let lone_scale = scale(&view, cx, 2, lone);
    assert!((lone_scale - block_scale).abs() < block_scale * 0.02, "{lone_scale} {block_scale}");
    assert!(lone_scale > 10., "{lone_scale}");
    view.read_with(cx, |editor, _| {
        let layout = editor.layout.borrow();
        let width = editor.column.get().size.width;
        // Centred, and its number at the right edge.
        let formula = layout.math_block_bounds(2).unwrap();
        assert!((formula.center().x - width / 2.).abs() < px(1.), "{formula:?} in {width:?}");
        let tagged = layout.math_block_bounds(8).unwrap();
        assert!((tagged.right() - width).abs() < px(0.5), "{tagged:?}");
        assert!(layout.math_span_bounds(2).is_none());
    });
    // The caret on the line shows its source, as in a block.
    go(&view, cx, note.find("Th+").unwrap());
    settle(&view, cx);
    view.read_with(cx, |editor, _| assert_eq!(editor.text(), note));
}

#[gpui::test]
fn a_display_formula_with_text_beside_it_or_in_a_list_quote_or_table_stays_in_the_line(cx: &mut TestAppContext) {
    let note = "before\n- $$a$$\n> $$b$$\n| $$c$$ | d |\n|---|---|\n| $$e$$ | f |\n$$g$$ $$h$$\ntext $$i$$\n$$j$$ text\n\n$$k$$\n\nafter\n$$l$$";
    let (view, cx) = open(note, cx);
    settle(&view, cx);
    view.read_with(cx, |editor, _| {
        let layout = editor.layout.borrow();
        for row in [1, 2, 3, 5, 6, 7, 8] {
            assert!(layout.math_block_bounds(row).is_none(), "row {row} is no display formula");
        }
        for row in [1, 2, 6, 7, 8] {
            assert!(layout.math_span_bounds(row).is_some(), "row {row} keeps its formula in the line");
        }
        // Alone between empty lines it is a display formula; under a line of text it belongs to the paragraph.
        assert!(layout.math_block_bounds(10).is_some());
        assert!(layout.math_block_bounds(13).is_none());
    });
}

#[gpui::test]
fn the_svg_of_a_formula_with_a_number_holds_the_number(cx: &mut TestAppContext) {
    let (view, cx) = open(TAGGED, cx);
    settle(&view, cx);
    let svg = |offset: usize, cx: &mut VisualTestContext| {
        view.read_with(cx, |editor, _| editor.drawn_at(offset)).unwrap().svg.to_string()
    };
    let one = svg(TAGGED.find("x = 1").unwrap(), cx);
    let align = svg(TAGGED.find("a &= b").unwrap(), cx);
    // The formula and one group for each number, side by side in one SVG.
    assert_eq!(one.matches("<g transform=\"translate(").count(), 2, "{one}");
    assert_eq!(align.matches("<g transform=\"translate(").count(), 3, "{align}");
    for svg in [&one, &align] {
        let tree = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default()).unwrap();
        // usvg puts everything in one group that scales the view box to the size.
        let [resvg::usvg::Node::Group(all)] = tree.root().children() else { panic!("{svg}") };
        let formula = all.children().first().map(|node| node.abs_bounding_box()).unwrap();
        let number = all.children().last().map(|node| node.abs_bounding_box()).unwrap();
        assert!(all.children().len() > 1);
        assert!(number.left() > formula.right(), "{svg}");
        assert!(!svg.contains("<g fill=\"#000000\">"));
    }
}

#[gpui::test]
fn the_svg_of_a_formula_is_as_large_as_the_formula_in_the_note(cx: &mut TestAppContext) {
    let (view, cx) = open("before\n$$\nx = 1\n$$\nafter", cx);
    settle(&view, cx);
    let svg = view.read_with(cx, |editor, _| editor.drawn_at(10)).unwrap().svg;
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).unwrap();
    let shown = view.read_with(cx, |editor, _| editor.layout.borrow().math_block_bounds(1)).unwrap().size;
    assert!((tree.size().width() - f32::from(shown.width)).abs() < 2., "{:?} {shown:?}", tree.size());
    assert!((tree.size().height() - f32::from(shown.height)).abs() < 2., "{:?} {shown:?}", tree.size());
}
