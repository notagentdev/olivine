use gpui::{AnyView, TestAppContext};

use super::*;
use crate::ui_tests::{focus, open};

#[test]
fn defaults() {
    assert_eq!(
        EditorOptions::default(),
        EditorOptions {
            readable_line_length: true,
            line_numbers: false,
            indentation_guides: true,
            pair_brackets: true,
            pair_markdown: true,
            fold_headings: true,
            fold_indent: true,
            smart_lists: true,
            indent_with_tabs: true,
        }
    );
}

#[gpui::test]
fn the_readable_column_is_capped_at_each_scale(cx: &mut TestAppContext) {
    let (view, cx) = open("some text", cx);
    cx.simulate_resize(size(px(1400.), px(600.)));
    for (scale, readable, width) in [(1., true, 700.), (1.5, true, 1050.), (1., false, 1336.), (1.5, false, 1336.)] {
        view.update(cx, |editor, cx| {
            editor.set_scale(scale, cx);
            editor.set_options(EditorOptions { readable_line_length: readable, ..editor.options() }, cx);
        });
        cx.draw(point(px(0.), px(0.)), size(px(1400.), px(600.)), |_, _| AnyView::from(view.clone()));
        let column = view.read_with(cx, |editor, _| editor.column.get());
        assert_eq!(column.size.width, px(width));
        assert_eq!(column.left(), px((1400. - width) / 2.));
    }
}

#[gpui::test]
fn tab_uses_four_spaces_when_tabs_are_off(cx: &mut TestAppContext) {
    let (view, cx) = open("text", cx);
    view.update(cx, |editor, cx| {
        editor.set_options(EditorOptions { indent_with_tabs: false, ..editor.options() }, cx);
        editor.move_to_end(cx);
    });
    focus(&view, cx);
    cx.simulate_keystrokes("tab");
    assert_eq!(view.read_with(cx, |editor, _| editor.text().to_owned()), "text    ");
    view.update(cx, |editor, cx| editor.set_options(EditorOptions { indent_with_tabs: true, ..editor.options() }, cx));
    cx.simulate_keystrokes("tab");
    assert_eq!(view.read_with(cx, |editor, _| editor.text().to_owned()), "text    \t");
    let (view, cx) = open("- a\n- b", cx);
    view.update(cx, |editor, cx| {
        editor.set_options(EditorOptions { indent_with_tabs: false, ..editor.options() }, cx);
        editor.move_to(6, cx);
    });
    focus(&view, cx);
    cx.simulate_keystrokes("tab");
    assert_eq!(view.read_with(cx, |editor, _| editor.text().to_owned()), "- a\n  - b");
}

#[gpui::test]
fn a_single_line_field_ignores_options(cx: &mut TestAppContext) {
    cx.update(init);
    let (view, cx) = cx.add_window_view(|_, cx| Editor::single_line(String::new(), "", cx));
    view.update(cx, |editor, cx| editor.set_options(EditorOptions { line_numbers: true, ..editor.options() }, cx));
    focus(&view, cx);
    cx.simulate_input("(");
    cx.simulate_input("`");
    view.read_with(cx, |editor, _| {
        assert_eq!(editor.text(), "(`");
        assert_eq!(editor.layout.borrow().gutter_width(), px(0.));
    });
}
