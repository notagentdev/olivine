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
fn toolbar_commands_on_a_blank_line_and_at_the_last_word(cx: &mut TestAppContext) {
    let (view, cx) = open("", cx);
    focus(&view, cx);
    for (id, blank, end) in [
        ("toggle-underline", "<u></u>", "<u>字</u>"),
        ("toggle-superscript", "<sup></sup>", "<sup>字</sup>"),
        ("toggle-subscript", "<sub></sub>", "<sub>字</sub>"),
        ("toggle-inline-math", "$$", "$字$"),
        ("align-left", "<p align=\"left\"></p>", "<p align=\"left\">字</p>"),
        ("align-right", "<p align=\"right\"></p>", "<p align=\"right\">字</p>"),
        ("align-center", "<center></center>", "<center>字</center>"),
        ("align-justify", "<p align=\"justify\"></p>", "<p align=\"justify\">字</p>"),
        ("insert-code-block", "```\n\n```", "字\n```\n\n```"),
        ("insert-horizontal-rule", "---\n", "字\n---\n"),
        ("insert-math-block", "$$\n\n$$", "字\n$$\n\n$$"),
        ("insert-callout", "> [!note]\n> ", "字\n> [!note]\n> "),
        ("insert-table", "|  |  |\n| --- | --- |\n|  |  |", "字\n|  |  |\n| --- | --- |\n|  |  |"),
        ("insert-wikilink", "[[]]", "字[[]]"),
        ("insert-embed", "![[]]", "字![[]]"),
        ("insert-tag", "#", "字#"),
        ("cycle-list-checklist", "- ", "- 字"),
        ("indent-list", "\t", "\t字"),
        ("outdent-list", "", "字"),
        ("renumber-list", "", "字"),
        ("clear-formatting", "", "字"),
    ] {
        for (before, at, expected) in [("\n字", 0, format!("{blank}\n字")), ("字", "字".len(), end.to_owned())] {
            view.update(cx, |v, cx| {
                v.set_text(before.into(), cx);
                v.buffer.select(at..at);
            });
            paint(&view, cx);
            dispatch(id, cx);
            paint(&view, cx);
            view.read_with(cx, |v, _| {
                assert_eq!(v.text(), expected, "{id} at {at}");
                assert_eq!(v.buffer.undo_depth(), usize::from(before != expected), "{id}");
            });
        }
    }
}

#[gpui::test]
fn inserting_a_table_converts_whole_crlf_breaks_to_html(cx: &mut TestAppContext) {
    let (view, cx) = open("文\r\n🦦", cx);
    view.update(cx, |v, cx| v.set_mode(Mode::Source, cx));
    focus(&view, cx);
    cx.simulate_keystrokes("secondary-a");
    paint(&view, cx);
    dispatch("insert-table", cx);
    paint(&view, cx);
    view.read_with(cx, |v, _| {
        assert_eq!(v.text(), "| 文<br>🦦 |  |\r\n| --- | --- |\r\n|  |  |");
        assert_eq!(v.text().get(v.selection()), Some("文<br>🦦"));
    });
}

#[gpui::test]
fn tools_transform_and_undo(cx: &mut TestAppContext) {
    use TextTool::*;
    let (view, cx) = open("", cx);
    let table = "|  |  |\n| --- | --- |\n| A | B |\n|  | C |";
    let list = "- A\n  - B\n  - C";
    for (tool, before, after) in [
        (SmartSymbols, "中文abc,你好!", "中文 abc，你好！"),
        (SmartSymbols, "\"中文\"'你好' `a,b` 3.14", "“中文”‘你好’ `a,b` 3.14"),
        (SmartSymbols, "“one”、‘two’", "\"one\",'two'"),
        (MergeLines { separator: " / ".into() }, "字\r\n文", "字 / 文"),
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
fn selection_only_tools_reject_a_blank_line_and_document_end_without_editing(cx: &mut TestAppContext) {
    use TextTool::*;
    let note = "字\n\n🦦";
    let (view, cx) = open(note, cx);
    focus(&view, cx);
    for at in ["字\n".len(), note.len()] {
        crate::ui_tests::move_caret(&view, cx, at);
        paint(&view, cx);
        for tool in [
            CopyPlainText,
            SmartSymbols,
            RemoveBlankLines,
            SplitLines,
            MergeLines { separator: " / ".into() },
            DedupeLines,
            NumberLines { start: 1, step: 1, separator: ". ".into() },
            TrimLines,
            CompressSpaces,
            RemoveWhitespace,
            ListToTable,
            TableToList,
        ] {
            view.update(cx, |v, cx| {
                assert_eq!(v.run_text_tool(&tool, cx), Err("Select text first".into()), "{tool:?}");
                assert_eq!(v.text(), note);
                assert_eq!(v.buffer.undo_depth(), 0);
            });
        }
    }
}

#[gpui::test]
fn whole_note_tools_respect_their_scope_with_and_without_a_selection(cx: &mut TestAppContext) {
    use TextTool::*;
    let note = "[字]\n\n[é]\n終";
    let (view, cx) = open(note, cx);
    focus(&view, cx);
    let blank = "[字]\n".len();
    for range in [0.."[字]".len(), blank..blank, note.len()..note.len()] {
        let wrapped = if range.is_empty() { "([字])\n()\n([é])\n(終)" } else { "([字])\n\n[é]\n終" };
        for (tool, expected) in [
            (InsertBlankLines, "[字]\n\n[é]\n\n終"),
            (ExtractBetween { open: "[".into(), close: "]".into() }, "字\né"),
            (AddWrap { prefix: "(".into(), suffix: ")".into() }, wrapped),
        ] {
            view.update(cx, |v, cx| {
                v.set_text(note.into(), cx);
                v.buffer.select(range.clone());
                v.run_text_tool(&tool, cx).unwrap();
                check(v, note, expected);
            });
            paint(&view, cx);
        }
    }
}

#[gpui::test]
fn list_with_pipes_round_trips_through_the_table_at_document_end(cx: &mut TestAppContext) {
    let note = "Intro\r\n\r\n- A|B\r\n  - 雪\r\n  - 🦦";
    let (view, cx) = open(note, cx);
    focus(&view, cx);
    view.update(cx, |v, cx| {
        v.set_mode(Mode::Source, cx);
        v.buffer.select("Intro\r\n\r\n".len()..note.len());
        v.run_text_tool(&TextTool::ListToTable, cx).unwrap();
        assert_eq!(v.text(), "Intro\r\n\r\n|  |  |\r\n| --- | --- |\r\n| A\\|B | 雪 |\r\n|  | 🦦 |");
    });
    paint(&view, cx);
    cx.simulate_keystrokes("secondary-a");
    paint(&view, cx);
    view.update(cx, |v, cx| {
        assert_eq!(v.run_text_tool(&TextTool::TableToList, cx), Err("Select just one table".into()));
        assert_eq!(v.buffer.undo_depth(), 1);
    });
    cx.simulate_keystrokes("secondary-down");
    paint(&view, cx);
    view.update(cx, |v, cx| {
        assert_eq!(v.selection(), v.text().len()..v.text().len());
        v.run_text_tool(&TextTool::TableToList, cx).unwrap();
        assert_eq!(v.text(), note);
    });
    paint(&view, cx);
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
        v.buffer.set_carets(vec![Caret::new(0, 0), Caret::new(2, 2)]);
        assert!(v.wrap_selection("(", ")", CaretAfter::KeepSelection, cx));
        check(v, "a A", "(a A)");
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

#[test]
fn invalid_tool_inputs_explain_what_to_select() {
    for input in [" \n", "- one\ntwo"] {
        assert_eq!(tools::transform(&TextTool::ListToTable, input).unwrap_err(), "Select a list");
    }
    for (open, error) in [("", "Enter both delimiters"), ("[", "No matching text")] {
        let tool = TextTool::ExtractBetween { open: open.into(), close: "]".into() };
        assert_eq!(tools::transform(&tool, "[unfinished").unwrap_err(), error);
    }
}

#[gpui::test]
fn wrapping_moves_to_existing_or_inserted_lines(cx: &mut TestAppContext) {
    let (view, cx) = open("", cx);
    view.update(cx, |v, cx| {
        for (suffix, caret, expected) in [
            (")", CaretAfter::NextLineStart, 8),
            (")\n", CaretAfter::NextLineStart, 8),
            (")", CaretAfter::Offset { lines: -2, columns: 0 }, 1),
            (")", CaretAfter::Offset { lines: 2, columns: 0 }, 9),
        ] {
            v.set_text("a\n字\nb".into(), cx);
            v.buffer.select(2..2);
            assert!(v.wrap_selection("(", suffix, caret, cx));
            assert_eq!(v.text(), format!("a\n(字{suffix}\nb"));
            assert_eq!(v.cursor(), expected);
        }
    });
}

#[gpui::test]
fn brush_repeats_last_wrap_or_regex_only_on_selected_text(cx: &mut TestAppContext) {
    let (view, cx) = open("ab ab", cx);
    focus(&view, cx);
    for regex in [false, true] {
        view.update(cx, |v, cx| {
            v.set_mode(Mode::Source, cx);
            v.set_text("ab ab".into(), cx);
            v.buffer.select(3..5);
            if regex {
                v.buffer.set_carets(vec![Caret::new(0, 0), Caret::new(3, 5)]);
                let edit = RegexEdit {
                    pattern: "b".into(),
                    replacement: "!".into(),
                    global: true,
                    case_insensitive: false,
                    multiline: false,
                };
                assert_eq!(v.regex_replace_selection(&edit, cx), Ok(1));
            } else {
                assert!(v.wrap_selection("(", ")", CaretAfter::KeepSelection, cx));
            }
            v.buffer.select(0..0);
        });
        dispatch("format-brush", cx);
        drag(&view, cx, 0..2);
        assert_eq!(view.read_with(cx, |v, _| v.text().to_owned()), if regex { "a! a!" } else { "(ab) (ab)" });
        dispatch("format-brush", cx);
        assert!(!view.read_with(cx, |v, _| v.brush_active()));
    }
}

#[gpui::test]
fn brush_preserves_callout_kind_and_does_not_duplicate_a_heading(cx: &mut TestAppContext) {
    let (view, cx) = open("", cx);
    focus(&view, cx);
    for (before, range, after) in
        [("word\n> [!tip]\n> x", 0..4, "> [!tip]\n> word\n> [!tip]\n> x"), ("## word\n## x", 3..7, "## word\n## x")]
    {
        view.update(cx, |v, cx| {
            v.set_mode(Mode::Source, cx);
            v.set_text(before.into(), cx);
            v.buffer.select(before.len() - 1..before.len());
        });
        dispatch("format-brush", cx);
        drag(&view, cx, range);
        assert_eq!(view.read_with(cx, |v, _| v.text().to_owned()), after);
        dispatch("format-brush", cx);
    }
}

#[gpui::test]
fn clear_removes_nested_marks_and_color_around_selection(cx: &mut TestAppContext) {
    let source = "<font color=\"#123456\">**word**</font>";
    let (view, cx) = open(source, cx);
    focus(&view, cx);
    view.update(cx, |v, cx| {
        assert!(!v.set_text_color(true, Some("red"), cx));
        v.buffer.select(0..source.len());
    });
    dispatch("format-brush", cx);
    assert!(view.read_with(cx, |v, _| v.color_brush() == Some((true, "#123456"))));
    dispatch("format-brush", cx);
    let start = source.find("word").unwrap();
    view.update(cx, |v, _| v.buffer.select(start..start + 4));
    dispatch("clear-formatting", cx);
    view.update(cx, |v, _| check(v, source, "word"));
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

#[test]
fn a_table_with_a_cell_past_its_head_is_not_turned_into_a_list() {
    let text = "| a | b |\n| --- | --- |\n| 1 | 2 | extra |";
    assert!(tools::transform(&TextTool::TableToList, text).is_err_and(|error| error.contains("more cells")));
}
