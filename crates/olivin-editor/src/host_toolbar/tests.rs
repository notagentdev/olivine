use super::*;
use crate::{
    Mode,
    carets::Caret,
    ui_tests::{focus, open, paint, point_at},
};
use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};

fn dispatch(id: &str, cx: &mut VisualTestContext) {
    let action = format::commands().iter().find(|c| c.id == format!("editor:{id}")).unwrap().action;
    cx.update(|window, app| window.dispatch_action(action(), app));
    cx.run_until_parked();
}

fn check(editor: &mut Editor, before: &str, after: &str) {
    assert_eq!(editor.text(), after);
    assert_eq!(editor.buffer.undo_depth(), 1);
    editor.buffer.undo();
    assert_eq!(editor.text(), before);
}

#[gpui::test]
fn toolbar_commands_dispatch_and_undo(cx: &mut TestAppContext) {
    let (view, cx) = open("", cx);
    focus(&view, cx);
    for (id, before, after) in [
        ("toggle-underline", "a", "<u>a</u>"),
        ("toggle-superscript", "a", "<sup>a</sup>"),
        ("toggle-subscript", "a", "<sub>a</sub>"),
        ("insert-code-block", "a", "```\na\n```"),
        ("insert-horizontal-rule", "a", "---\na"),
        ("toggle-inline-math", "a", "$a$"),
        ("insert-math-block", "a", "$$\na\n$$"),
        ("renumber-list", "4. a\n8. b", "1. a\n2. b"),
        ("indent-list", "- a", "\t- a"),
        ("outdent-list", "  - a", "- a"),
        ("align-left", "a", "<p align=\"left\">a</p>"),
        ("align-right", "a", "<p align=\"right\">a</p>"),
        ("align-center", "a", "<center>a</center>"),
        ("align-justify", "a", "<p align=\"justify\">a</p>"),
        ("insert-table", "a", "| a |  |\n| --- | --- |\n|  |  |"),
        ("cycle-list-checklist", "a", "- a"),
        ("cycle-list-checklist", "- a", "- [ ] a"),
        ("cycle-list-checklist", "- [ ] a", "a"),
        ("insert-wikilink", "a", "[[a]]"),
        ("insert-embed", "a", "![[a]]"),
        ("insert-tag", "a", "#a"),
        ("insert-callout", "a\nb", "> [!note]\n> a\n> b"),
        (
            "clear-formatting",
            "> [!note] Title\n> **bold** <u>[[note|label]]</u> 🔴[link](url)",
            "Title\nbold label link",
        ),
    ] {
        view.update(cx, |v, cx| {
            v.set_text(before.into(), cx);
            v.buffer.select(0..before.len());
        });
        dispatch(id, cx);
        view.update(cx, |v, _| check(v, before, after));
    }
}

#[gpui::test]
fn tools_transform_and_undo(cx: &mut TestAppContext) {
    use TextTool::*;
    let (view, cx) = open("", cx);
    let table = "|  |  |\n| --- | --- |\n| A | B |\n|  | C |";
    let list = "- A\n  - B\n  - C";
    for (tool, before, after) in [
        (SmartSymbols, "中文abc,你好!", "中文 abc，你好！"),
        (InsertBlankLines, "a\nb\n\nc", "a\n\nb\n\nc"),
        (RemoveBlankLines, " a\n\n b ", "a\n b"),
        (SplitLines, "a,\"b,c\"→d", "a\n\"b,c\"\nd"),
        (MergeLines { separator: String::new() }, "a\nb\n\nc", "a b\n\nc"),
        (DedupeLines, "a\nb\na", "a\nb"),
        (AddWrap { prefix: "[".into(), suffix: "]".into() }, "a\nb", "[a]\n[b]"),
        (NumberLines { start: 2, step: 3, separator: ": ".into() }, "3. a\n\nb", "2: a\n\n5: b"),
        (TrimLines, " a \n b ", "a\nb"),
        (CompressSpaces, "a   b", "a b"),
        (RemoveWhitespace, "a \nb", "ab"),
        (ListToTable, list, table),
        (TableToList, table, list),
        (ExtractBetween { open: "(".into(), close: ")".into() }, "a(b)c(d)", "b\nd"),
    ] {
        view.update(cx, |v, cx| {
            v.set_text(before.into(), cx);
            if !matches!(tool, TableToList | AddWrap { .. } | InsertBlankLines | ExtractBetween { .. }) {
                v.buffer.select(0..before.len());
            }
            let result = v.run_text_tool(&tool, cx).unwrap();
            if tool == DedupeLines {
                assert_eq!(result, "Removed 1 duplicate lines");
            }
            check(v, before, after);
        });
    }
    view.update(cx, |v, cx| {
        v.set_text(" **a**   [[b]] ".into(), cx);
        assert!(v.run_text_tool(&TrimLines, cx).is_err());
        v.buffer.select(0..v.text().len());
        v.run_text_tool(&CopyPlainText, cx).unwrap();
        assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), "a b");
        assert_eq!(v.buffer.undo_depth(), 0);
    });
}

#[gpui::test]
fn wrap_regex_colors_and_read_only(cx: &mut TestAppContext) {
    let (view, cx) = open("a A", cx);
    let edit = RegexEdit {
        pattern: "(a)".into(),
        replacement: "$1!".into(),
        global: true,
        case_insensitive: true,
        multiline: true,
    };
    view.update(cx, |v, cx| {
        assert!(v.selection_bounds().is_none());
        assert!(v.wrap_selection("é", "!", CaretAfter::Offset { lines: 0, columns: 1 }, cx));
        assert_eq!(v.cursor(), 3);
        check(v, "a A", "éa A!");
        assert!(v.wrap_selection("(", ")", CaretAfter::NextLineStart, cx));
        assert_eq!(v.cursor(), 6);
        check(v, "a A", "(a A)\n");
        assert_eq!(v.regex_replace_selection(&edit, cx), Ok(2));
        check(v, "a A", "a! A!");
        assert!(v.regex_replace_selection(&RegexEdit { pattern: "(".into(), ..edit.clone() }, cx).is_err());
        v.buffer.set_carets(vec![Caret::new(2, 3), Caret::new(0, 1)]);
        assert!(v.wrap_selection("(", ")", CaretAfter::KeepSelection, cx));
        check(v, "a A", "(a) (A)");
        v.buffer.select(0..3);
        assert!(v.set_text_color(true, Some("#123456"), cx));
        assert_eq!(v.text(), "<font color=\"#123456\">a A</font>");
        assert!(v.set_text_color(true, None, cx));
        assert_eq!(v.text(), "a A");
    });
    paint(&view, cx);
    view.update(cx, |v, cx| {
        assert!(v.selection_bounds().is_some());
        v.set_mode(Mode::Reading, cx);
        assert!(!v.wrap_selection("(", ")", CaretAfter::NextLineStart, cx));
        assert_eq!(v.regex_replace_selection(&edit, cx), Ok(0));
        assert!(!v.set_text_color(false, Some("#ffffff"), cx));
        assert!(!v.set_color_brush(true, Some("#aaaaaa"), cx));
        assert!(v.run_text_tool(&TextTool::RemoveWhitespace, cx).is_err());
        v.command(Cmd::Cycle, cx);
        assert_eq!(v.text(), "a A");
    });
}

fn drag(view: &Entity<Editor>, cx: &mut VisualTestContext, range: Range<usize>) {
    paint(view, cx);
    let start = point_at(view, cx, range.start);
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.read_with(cx, |v, _| assert_eq!((v.selection(), v.selecting), (range.start..range.start, true)));
    let end = point_at(view, cx, range.end);
    cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    view.read_with(cx, |v, _| assert_eq!(v.selection(), range));
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    view.read_with(cx, |v, _| assert!(!v.selecting));
    paint(view, cx);
}

#[gpui::test]
fn brush_samples_paints_and_cancels(cx: &mut TestAppContext) {
    let (view, cx) = open("bold\n**a**", cx);
    focus(&view, cx);
    view.update(cx, |v, cx| {
        v.set_mode(Mode::Source, cx);
        v.buffer.select(7..8);
    });
    dispatch("format-brush", cx);
    view.read_with(cx, |v, _| assert_eq!(v.brush, Some(Brush::Command(Cmd::Mark(crate::format::Mark::Bold)))));
    drag(&view, cx, 0..4);
    view.update(cx, |v, _| {
        assert!(v.brush_active());
        check(v, "bold\n**a**", "**bold**\n**a**");
    });
    for button in [MouseButton::Right, MouseButton::Middle] {
        let at = point_at(&view, cx, 0);
        cx.simulate_mouse_down(at, button, Modifiers::none());
        cx.simulate_mouse_up(at, button, Modifiers::none());
        view.update(cx, |v, cx| {
            assert!(!v.brush_active());
            v.set_text("abc".into(), cx);
            assert!(v.set_color_brush(false, Some("#123456"), cx));
        });
    }
    drag(&view, cx, 0..3);
    view.update(cx, |v, _| {
        assert_eq!(v.color_brush(), Some((false, "#123456")));
        check(v, "abc", "<mark style=\"background-color: #123456\">abc</mark>");
    });
    paint(&view, cx);
    cx.simulate_keystrokes("secondary-a");
    view.update(cx, |v, cx| {
        check(v, "abc", "<mark style=\"background-color: #123456\">abc</mark>");
        assert!(v.set_color_brush(false, None, cx));
        assert!(!v.brush_active());
    });
}
