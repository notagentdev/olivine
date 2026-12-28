//! `syntax`: the structure of a note, the spans in it and the cache, against `docs/contracts.md`.

use std::time::{Duration, Instant};

use olivin_markdown::{
    Alignment, CalloutKind, LineKind, Prefix, Span, SpanKind, Style, Syntax, SyntaxCache, styles, syntax,
};

/// The source text of a range; an empty string when the range is wrong.
fn slice<'a>(text: &'a str, range: &std::ops::Range<usize>) -> &'a str {
    text.get(range.clone()).unwrap_or_default()
}

/// Every line of `text` as one line of text: its kind, its prefixes and its spans.
fn render(text: &str) -> Vec<String> {
    let parsed = syntax(text);
    parsed
        .lines
        .iter()
        .map(|line| {
            let mut row = format!("{:?}", line.kind);
            for prefix in &line.prefix {
                row.push(' ');
                row.push_str(&format!("{prefix:?}"));
            }
            for span in parsed.spans.get(line.spans.clone()).unwrap_or_default() {
                row.push_str(&format!(" {:?}={:?}", span.kind, slice(text, &span.range)));
            }
            row
        })
        .collect()
}

/// The kinds of the lines of `text`.
fn kinds(text: &str) -> Vec<LineKind> {
    syntax(text).lines.into_iter().map(|line| line.kind).collect()
}

/// The prefixes of the lines of `text`.
fn prefixes(text: &str) -> Vec<Vec<Prefix>> {
    syntax(text).lines.into_iter().map(|line| line.prefix).collect()
}

/// The spans of the line that holds `needle`, with their source text.
fn spans(text: &str, needle: &str) -> Vec<(SpanKind, String)> {
    let parsed = syntax(text);
    let at = text.find(needle).unwrap_or_else(|| panic!("{needle:?} is not in {text:?}"));
    let index = parsed
        .lines
        .iter()
        .position(|line| line.range.start <= at && at < line.range.end.max(line.range.start + 1))
        .unwrap_or_default();
    let Some(line) = parsed.lines.get(index) else { return Vec::new() };
    parsed
        .spans
        .get(line.spans.clone())
        .unwrap_or_default()
        .iter()
        .map(|span| (span.kind.clone(), slice(text, &span.range).to_string()))
        .collect()
}

/// The kinds of the spans of the line that holds `needle`.
fn span_kinds(text: &str, needle: &str) -> Vec<SpanKind> {
    spans(text, needle).into_iter().map(|(kind, _)| kind).collect()
}

// ---------------------------------------------------------------- lines

/// The lines of `parsed` cover `text` without its line breaks, in order.
fn check_lines(text: &str, parsed: &Syntax) {
    assert_eq!(parsed.lines.len(), text.split('\n').count(), "{text:?}");
    let mut expected = 0;
    for line in &parsed.lines {
        assert_eq!(line.range.start, expected, "a line starts where the last one ended, in {text:?}");
        assert!(line.range.start <= line.range.end, "a line runs forwards, in {text:?}");
        assert!(line.range.end <= text.len(), "a line is inside the text, in {text:?}");
        assert!(text.is_char_boundary(line.range.start) && text.is_char_boundary(line.range.end));
        expected = line.range.end;
        let rest = text.get(expected..).unwrap_or_default();
        expected += if rest.starts_with("\r\n") {
            2
        } else if rest.starts_with('\n') {
            1
        } else {
            0
        };
    }
    assert_eq!(expected, text.len(), "{text:?}");
}

#[test]
fn lines_cover_the_text_without_the_line_breaks() {
    for text in SAMPLES {
        check_lines(text, &syntax(text));
    }
}

#[test]
fn an_empty_text_is_one_empty_line() {
    assert_eq!(kinds(""), vec![LineKind::Blank]);
    assert_eq!(syntax("").lines.first().map(|line| line.range.clone()), Some(0..0));
    assert_eq!(kinds("\n"), vec![LineKind::Blank, LineKind::Blank]);
    assert_eq!(kinds("a\r\nb"), vec![LineKind::Text, LineKind::Text]);
}

#[test]
fn text_and_blank_lines() {
    assert_eq!(
        kinds("a\n\n \n\t\nb\n"),
        vec![LineKind::Text, LineKind::Blank, LineKind::Blank, LineKind::Blank, LineKind::Text, LineKind::Blank,]
    );
}

#[test]
fn headings() {
    let text = "# One\n## Two ##\n###### Six\n";
    assert_eq!(kinds(text), vec![LineKind::Heading(1), LineKind::Heading(2), LineKind::Heading(6), LineKind::Blank,]);
    assert_eq!(render(text)[0], "Heading(1) Markup=\"# \"");
    // The closing `#`s go, with the spaces before them.
    assert_eq!(render(text)[1], "Heading(2) Markup=\"## \" Markup=\"##\"");
}

#[test]
fn setext_headings() {
    let text = "One\n===\n\nTwo\n---\n";
    assert_eq!(
        kinds(text),
        vec![
            LineKind::Heading(1),
            LineKind::HeadingUnderline(1),
            LineKind::Blank,
            LineKind::Heading(2),
            LineKind::HeadingUnderline(2),
            LineKind::Blank,
        ]
    );
    assert_eq!(render(text)[0], "Heading(1)");
    assert_eq!(render(text)[1], "HeadingUnderline(1) Markup=\"===\"");
}

#[test]
fn a_rule_is_not_a_setext_heading() {
    let text = "\n---\n\na\n\n---\n";
    assert_eq!(
        kinds(text),
        vec![
            LineKind::Blank,
            LineKind::Rule,
            LineKind::Blank,
            LineKind::Text,
            LineKind::Blank,
            LineKind::Rule,
            LineKind::Blank,
        ]
    );
    assert_eq!(render(text)[1], "Rule Markup=\"---\"");
}

#[test]
fn front_matter_only_at_the_start() {
    let text = "---\ntitle: x\n---\n\nBody\n";
    assert_eq!(
        kinds(text),
        vec![
            LineKind::FrontMatterEdge,
            LineKind::FrontMatter,
            LineKind::FrontMatterEdge,
            LineKind::Blank,
            LineKind::Text,
            LineKind::Blank,
        ]
    );
    assert_eq!(render(text)[1], "FrontMatter");

    let late = "Body\n\n---\ntitle: x\n---\n";
    // A `---` later in the note is a rule, or the underline of the line above it.
    assert_eq!(
        kinds(late),
        vec![
            LineKind::Text,
            LineKind::Blank,
            LineKind::Rule,
            LineKind::Heading(2),
            LineKind::HeadingUnderline(2),
            LineKind::Blank,
        ]
    );
}

#[test]
fn fenced_and_indented_code() {
    let text = "```rust ignore\n# not a tag\n```\n\n    indented\n";
    assert_eq!(
        kinds(text),
        vec![LineKind::Fence, LineKind::Code, LineKind::Fence, LineKind::Blank, LineKind::Code, LineKind::Blank,]
    );
    assert_eq!(render(text)[0], "Fence Info=\"rust\"");
    assert_eq!(render(text)[1], "Code");
    assert_eq!(render(text)[4], "Code");
}

#[test]
fn a_fence_that_never_closes_is_all_code() {
    let text = "~~~\nx\n";
    assert_eq!(kinds(text), vec![LineKind::Fence, LineKind::Code, LineKind::Blank]);
    // The closing line has to be a fence of the same character and at least as long.
    let text = "````\n```\n````\n";
    assert_eq!(kinds(text), vec![LineKind::Fence, LineKind::Code, LineKind::Fence, LineKind::Blank]);
}

#[test]
fn math_lines_and_spans() {
    let text = "$$\nx^2\n$$\n\n$a$\n\n$$d$$\n";
    assert_eq!(
        kinds(text),
        vec![
            LineKind::MathEdge,
            LineKind::Math,
            LineKind::MathEdge,
            LineKind::Blank,
            LineKind::Text,
            LineKind::Blank,
            LineKind::Text,
            LineKind::Blank,
        ]
    );
    assert_eq!(render(text)[4], "Text Math=\"$a$\" Markup=\"$\" Markup=\"$\"");
    assert_eq!(render(text)[6], "Text Math=\"$$d$$\" Markup=\"$$\" Markup=\"$$\"");
}

#[test]
fn html_blocks_and_inline_html() {
    let text = "<div>\nhi\n</div>\n\na <b>bold</b> span\n";
    assert_eq!(
        kinds(text),
        vec![LineKind::Html, LineKind::Html, LineKind::Html, LineKind::Blank, LineKind::Text, LineKind::Blank,]
    );
    assert_eq!(span_kinds(text, "span"), vec![SpanKind::Html, SpanKind::Html,]);
}

#[test]
fn link_reference_definitions() {
    let text = "[a]: https://x.y\n[b]: <https://x.y> \"t\"\n";
    assert_eq!(kinds(text), vec![LineKind::Definition, LineKind::Definition, LineKind::Blank]);
    assert!(spans(text, "[a]:").is_empty());
}

// ---------------------------------------------------------------- prefixes

#[test]
fn quote_prefixes() {
    let text = "> a\nlazy\n> > nested\n";
    let lines = prefixes(text);
    assert_eq!(
        lines.first().and_then(|line| line.first()).cloned(),
        Some(Prefix::Quote { marker: 0..2, callout: None })
    );
    // A lazy line goes on in the quote without a marker, where its own text starts.
    assert_eq!(
        lines.get(1).and_then(|line| line.first()).cloned(),
        Some(Prefix::Quote { marker: 4..4, callout: None })
    );
    assert_eq!(lines.get(2).map(|line| line.len()), Some(2));
    assert_eq!(render(text)[2], "Text Quote { marker: 9..11, callout: None } Quote { marker: 11..13, callout: None }");
}

#[test]
fn callouts() {
    let text = "> [!tip]- Folded\n> more\n";
    assert_eq!(
        prefixes(text)[0],
        vec![Prefix::Quote {
            marker: 0..2,
            callout: Some(olivin_markdown::Callout { kind: CalloutKind::Tip, title: true, fold: Some(true) }),
        }]
    );
    assert_eq!(
        prefixes(text)[1],
        vec![Prefix::Quote {
            marker: 17..19,
            callout: Some(olivin_markdown::Callout { kind: CalloutKind::Tip, title: false, fold: Some(true) }),
        }]
    );
    assert_eq!(
        render(text)[0],
        "Text Quote { marker: 0..2, callout: Some(Callout { kind: Tip, title: true, fold: Some(true) }) } Markup=\"[!tip]- \""
    );

    for (name, kind) in [
        ("note", CalloutKind::Note),
        ("abstract", CalloutKind::Abstract),
        ("summary", CalloutKind::Abstract),
        ("tldr", CalloutKind::Abstract),
        ("info", CalloutKind::Info),
        ("todo", CalloutKind::Todo),
        ("tip", CalloutKind::Tip),
        ("hint", CalloutKind::Tip),
        ("important", CalloutKind::Tip),
        ("success", CalloutKind::Success),
        ("check", CalloutKind::Success),
        ("done", CalloutKind::Success),
        ("question", CalloutKind::Question),
        ("help", CalloutKind::Question),
        ("faq", CalloutKind::Question),
        ("warning", CalloutKind::Warning),
        ("caution", CalloutKind::Warning),
        ("attention", CalloutKind::Warning),
        ("failure", CalloutKind::Failure),
        ("fail", CalloutKind::Failure),
        ("missing", CalloutKind::Failure),
        ("danger", CalloutKind::Danger),
        ("error", CalloutKind::Danger),
        ("bug", CalloutKind::Bug),
        ("example", CalloutKind::Example),
        ("quote", CalloutKind::Quote),
        ("cite", CalloutKind::Quote),
        ("nonsense", CalloutKind::Note),
    ] {
        let text = format!("> [!{name}]\n> x\n");
        match prefixes(&text).first().and_then(|line| line.first()).cloned() {
            Some(Prefix::Quote { callout: Some(callout), .. }) => {
                assert_eq!(callout.kind, kind, "{name}");
                assert_eq!(callout.fold, None, "{name}");
                assert!(callout.title, "{name}");
            }
            other => panic!("{name}: {other:?}"),
        }
    }
    // `[!type]` alone is not enough: a space or the end of the line must follow.
    let not = "> [!tip]x\n";
    assert_eq!(prefixes(not)[0], vec![Prefix::Quote { marker: 0..2, callout: None }]);
}

#[test]
fn item_prefixes() {
    let text = "- a\n  continued\n\n* b\n\n1. one\n2) two\n10. ten\n";
    let lines = prefixes(text);
    assert_eq!(
        lines.first().and_then(|line| line.first()).cloned(),
        Some(Prefix::Item { marker: 0..2, number: None, task: None })
    );
    // A later line of an item has no marker; it lies where the line's own text starts.
    assert_eq!(
        lines.get(1).and_then(|line| line.first()).cloned(),
        Some(Prefix::Item { marker: 6..6, number: None, task: None })
    );
    assert_eq!(
        lines.get(5).and_then(|line| line.first()).cloned(),
        Some(Prefix::Item { marker: 22..25, number: Some(1), task: None })
    );
    assert_eq!(
        lines.get(6).and_then(|line| line.first()).cloned(),
        Some(Prefix::Item { marker: 29..32, number: Some(2), task: None })
    );
    assert_eq!(
        lines.get(7).and_then(|line| line.first()).cloned(),
        Some(Prefix::Item { marker: 36..40, number: Some(10), task: None })
    );
}

#[test]
fn task_boxes() {
    let text = "- [ ] open\n- [x] done\n";
    assert_eq!(
        render(text)[0],
        "Text Item { marker: 0..2, number: None, task: Some(Task { range: 2..5, symbol: ' ', done: false }) }"
    );
    assert_eq!(
        render(text)[1],
        "Text Item { marker: 11..13, number: None, task: Some(Task { range: 13..16, symbol: 'x', done: true }) }"
    );
}

#[test]
fn custom_task_boxes() {
    assert!(matches!(prefixes("  + [/] work")[0].last(), Some(Prefix::Item { task: Some(_), .. })));
    for symbol in ['/', '-', '>', '!', '🟢', 'X', '['] {
        let text = format!("> 1)  [{symbol}] work\r\n>     - [{symbol}]\r\n");
        let lines = prefixes(&text);
        for line in &lines[..2] {
            let Some(Prefix::Item { task: Some(task), .. }) = line.last() else { panic!("{line:?}") };
            assert_eq!(slice(&text, &task.range), format!("[{symbol}]"));
            assert_eq!(task.symbol, symbol);
            assert_eq!(task.done, symbol == 'X');
        }
    }
}

#[test]
fn only_a_single_status_at_the_start_of_an_item_is_a_task() {
    for text in ["- []", "- []]", "- [ab]", "- [/]text", "- [x](url)", "- text [!]", "- text\n  [>]", "-     [/] code"]
    {
        for prefix in prefixes(text).iter().flatten() {
            assert!(!matches!(prefix, Prefix::Item { task: Some(_), .. }), "{text}");
        }
    }
}

#[test]
fn nested_items_and_quotes() {
    let text = "> - a\n>   - b\n";
    assert_eq!(
        prefixes(text)[1],
        vec![
            Prefix::Quote { marker: 6..8, callout: None },
            Prefix::Item { marker: 10..10, number: None, task: None },
            Prefix::Item { marker: 10..12, number: None, task: None },
        ]
    );
}

#[test]
fn footnote_definitions_and_references() {
    let text = "a[^n]\n\n[^n]: the note\n";
    assert_eq!(prefixes(text)[2], vec![Prefix::Footnote { marker: 7..13 }]);
    assert_eq!(
        spans(text, "a[^n]"),
        vec![(SpanKind::FootnoteRef, "[^n]".to_string()), (SpanKind::Shown("[n]".to_string()), "[^n]".to_string()),]
    );
}

// ---------------------------------------------------------------- spans

#[test]
fn emphasis_kinds() {
    let text = "**b** *i* ~~s~~ ==h== `c`\n";
    assert_eq!(
        render(text)[0],
        concat!(
            "Text Strong=\"**b**\" Markup=\"**\" Markup=\"**\"",
            " Emphasis=\"*i*\" Markup=\"*\" Markup=\"*\"",
            " Strikethrough=\"~~s~~\" Markup=\"~~\" Markup=\"~~\"",
            " Highlight=\"==h==\" Markup=\"==\" Markup=\"==\"",
            " Code=\"`c`\" Markup=\"`\" Markup=\"`\"",
        )
    );
}

#[test]
fn markup_spans_cover_the_whole_delimiters() {
    let text = "***a***\n";
    assert_eq!(
        render(text)[0],
        "Text Emphasis=\"***a***\" Markup=\"*\" Strong=\"**a**\" Markup=\"**\" Markup=\"**\" Markup=\"*\""
    );

    let mixed = "**a *b* c**\n";
    assert!(render(mixed)[0].contains("Emphasis=\"*b*\""), "{:?}", render(mixed));
}

#[test]
fn twelve_underscore_pairs_nest_twelve_spans_deep() {
    // The view draws emphasis from these spans, so the depth the editor shows is pinned here too:
    // a dozen marks open, a word sits in the middle and a dozen close, and all twelve levels come
    // back. The spans and `styles` read such a note the same way, so the two paths agree.
    let text = format!("{}core{}", "_a ".repeat(12), " b_".repeat(12));
    assert_eq!(text.len(), 76);

    let mut emphasis: Vec<(usize, usize)> = syntax(&text)
        .spans
        .iter()
        .filter(|span| span.kind == SpanKind::Emphasis)
        .map(|span| (span.range.start, span.range.end))
        .collect();
    emphasis.sort_unstable_by(|one, other| one.0.cmp(&other.0).then(other.1.cmp(&one.1)));

    assert_eq!(
        emphasis,
        [
            (0, 76),
            (3, 73),
            (6, 70),
            (9, 67),
            (12, 64),
            (15, 61),
            (18, 58),
            (21, 55),
            (24, 52),
            (27, 49),
            (30, 46),
            (33, 43),
        ]
    );
    assert_eq!(slice(&text, &(33..43)), "_a core b_");

    let styled: Vec<(usize, usize)> = styles(&text)
        .into_iter()
        .filter(|run| run.style == Style::Emphasis)
        .map(|run| (run.range.start, run.range.end))
        .collect();
    assert_eq!(styled, emphasis, "the editor and the spans read the note the same way");
}

#[test]
fn links_into_and_out_of_the_vault() {
    let text = "[in](note.md) [out](https://x.y) <https://x.y> http://bare\n";
    let kinds = span_kinds(text, "in");
    assert_eq!(kinds.first(), Some(&SpanKind::Link { url: None }));
    assert!(matches!(kinds.get(3), Some(SpanKind::Link { url: Some(url) }) if url == "https://x.y"));
    assert!(
        matches!(span_kinds("http://bare\n", "http").first(), Some(SpanKind::Link { url: Some(url) }) if url == "http://bare")
    );
    assert_eq!(
        render(text)[0],
        concat!(
            "Text Link { url: None }=\"[in](note.md)\" Markup=\"[\" Markup=\"](note.md)\"",
            " Link { url: Some(\"https://x.y\") }=\"[out](https://x.y)\" Markup=\"[\" Markup=\"](https://x.y)\"",
            " Link { url: Some(\"https://x.y\") }=\"<https://x.y>\" Markup=\"<\" Markup=\">\"",
            " Link { url: Some(\"http://bare\") }=\"http://bare\"",
        )
    );
}

#[test]
fn wikilinks() {
    let text = "[[a]] [[b|text]] [[c#h]] [[#h]]\n";
    assert_eq!(
        render(text)[0],
        concat!(
            "Text Link { url: None }=\"[[a]]\" Markup=\"[[\" Markup=\"]]\"",
            " Link { url: None }=\"[[b|text]]\" Markup=\"[[b|\" Markup=\"]]\"",
            " Link { url: None }=\"[[c#h]]\" Markup=\"[[\" Shown(\"c > h\")=\"c#h\" Markup=\"]]\"",
            " Link { url: None }=\"[[#h]]\" Markup=\"[[\" Shown(\"h\")=\"#h\" Markup=\"]]\"",
        )
    );
}

#[test]
fn images_carry_their_size() {
    let text = "![alt](p.png) ![[f.png]] ![[g.png|300]] ![[h.png|300x200]]\n";
    assert_eq!(
        render(text)[0],
        concat!(
            "Text Image { target: \"p.png\", width: None, height: None }=\"![alt](p.png)\" Markup=\"![\" Markup=\"](p.png)\"",
            " Image { target: \"f.png\", width: None, height: None }=\"![[f.png]]\" Markup=\"![[\" Markup=\"]]\"",
            " Image { target: \"g.png\", width: Some(300), height: None }=\"![[g.png|300]]\" Markup=\"![[g.png|\" Markup=\"]]\"",
            " Image { target: \"h.png\", width: Some(300), height: Some(200) }=\"![[h.png|300x200]]\" Markup=\"![[h.png|\" Markup=\"]]\"",
        )
    );
}

#[test]
fn obsidians_own_syntax() {
    let text = "#tag ==hl== %%c%% ^id\n";
    assert_eq!(
        render(text)[0],
        concat!(
            "Text Tag=\"#tag\" Highlight=\"==hl==\" Markup=\"==\" Markup=\"==\"",
            " Comment=\"%%c%%\" BlockId=\"^id\"",
        )
    );
    assert_eq!(
        rendered_kinds(text),
        vec![
            SpanKind::Tag,
            SpanKind::Highlight,
            SpanKind::Markup,
            SpanKind::Markup,
            SpanKind::Comment,
            SpanKind::BlockId,
        ]
    );
}

/// The kinds of every span of `text`, in order.
fn rendered_kinds(text: &str) -> Vec<SpanKind> {
    syntax(text).spans.into_iter().map(|span| span.kind).collect()
}

#[test]
fn tags_need_the_start_of_a_line_or_whitespace() {
    assert_eq!(spans("a#nope", "a#nope"), Vec::<(SpanKind, String)>::new());
    assert_eq!(spans("# Heading", "# Heading"), vec![(SpanKind::Markup, "# ".to_string())]);
    assert_eq!(spans("#tag", "#tag"), vec![(SpanKind::Tag, "#tag".to_string())]);
    assert_eq!(spans("a #tag", "#tag"), vec![(SpanKind::Tag, "#tag".to_string())]);
    // A tag needs one character that is not a digit.
    assert_eq!(spans("#123", "#123"), Vec::<(SpanKind, String)>::new());
}

#[test]
fn a_block_id_ends_its_block() {
    let text = "text ^abc-1\n\nnot ^id here\n";
    assert_eq!(spans(text, "^abc-1"), vec![(SpanKind::BlockId, "^abc-1".to_string())]);
    assert!(spans(text, "^id").is_empty());
}

#[test]
fn ids_on_items_before_nested_items() {
    for text in [
        "- parent ^id\n  - child\n",
        "- parent\n  continuation ^id\n  - child\n",
        "- parent\n  - child ^id\n    - grandchild\n",
        "- parent\n  - child ^id\n",
        "- first ^id\n- second\n",
    ] {
        assert!(
            spans(text, "^id").iter().any(|(kind, value)| *kind == SpanKind::BlockId && value == "^id"),
            "{text:?}"
        );
    }
    assert!(spans("- item ^id\n  continuation\n", "^id").is_empty());
}

#[test]
fn comments_run_over_lines() {
    let text = "a %%one\ntwo\nthree%% b\n";
    assert_eq!(
        render(text),
        vec![
            "Text Comment=\"%%one\"".to_string(),
            "Text Comment=\"two\"".to_string(),
            "Text Comment=\"three%%\"".to_string(),
            "Blank".to_string(),
        ]
    );
}

#[test]
fn entities_and_escapes() {
    let text = "&amp; &#65; \\* \\\\\n";
    assert_eq!(
        spans(text, "&amp;").into_iter().map(|(kind, _)| kind).collect::<Vec<_>>(),
        vec![SpanKind::Shown("&".to_string()), SpanKind::Shown("A".to_string()), SpanKind::Markup, SpanKind::Markup]
    );
}

#[test]
fn a_backslash_before_a_break_is_its_own_markup() {
    let text = "a\\\nb\n";
    assert_eq!(render(text)[0], "Text Markup=\"\\\\\"");
}

#[test]
fn inline_code_hides_its_insides() {
    let text = "`#tag ==x==`\n";
    assert_eq!(render(text)[0], "Text Code=\"`#tag ==x==`\" Markup=\"`\" Markup=\"`\"");
}

// ---------------------------------------------------------------- tables

#[test]
fn tables() {
    let text = "| a | b |\n|:--|--:|\n| 1 | 2 |\n| 3 |\n";
    let parsed = syntax(text);
    assert_eq!(parsed.tables.len(), 1);
    let table = parsed.tables.first().unwrap();
    assert_eq!(table.lines, 0..4);
    assert_eq!(table.alignments, vec![Alignment::Left, Alignment::Right]);
    assert_eq!(table.rows.len(), 3);
    assert_eq!(table.rows.first().map(|row| row.len()), Some(2));
    assert_eq!(table.rows.get(1).map(|row| row.len()), Some(2));
    // A row with fewer cells than the head is padded at its end.
    assert_eq!(table.rows.get(2).map(|row| row.len()), Some(2));
    assert_eq!(slice(text, &table.rows[0][0]), "a");
    assert_eq!(slice(text, &table.rows[1][1]), "2");
    assert_eq!(slice(text, &table.rows[2][0]), "3");
    assert_eq!(slice(text, &table.rows[2][1]), "");
    assert_eq!(
        kinds(text),
        vec![
            LineKind::TableHead(0),
            LineKind::TableDelimiter(0),
            LineKind::TableRow(0),
            LineKind::TableRow(0),
            LineKind::Blank,
        ]
    );
}

#[test]
fn table_cells_keep_escapes_and_inline_markup() {
    let text = "| a\\|b | *c* |\n| --- | --- |\n| 1 | 2 | 3 |\n";
    let parsed = syntax(text);
    let table = parsed.tables.first().unwrap();
    assert_eq!(slice(text, &table.rows[0][0]), "a\\|b");
    assert_eq!(slice(text, &table.rows[0][1]), "*c*");
    // More cells than the head are dropped.
    assert_eq!(table.rows.get(1).map(|row| row.len()), Some(2));
    assert!(span_kinds(text, "*c*").contains(&SpanKind::Emphasis));
}

#[test]
fn a_table_inside_a_quote() {
    let text = "> | a | b |\n> | - | - |\n> | 1 | 2 |\n";
    let parsed = syntax(text);
    assert_eq!(parsed.tables.len(), 1);
    let table = parsed.tables.first().unwrap();
    assert_eq!(slice(text, &table.rows[0][0]), "a");
    assert_eq!(slice(text, &table.rows[1][1]), "2");
    assert_eq!(render(text)[2], "TableRow(0) Quote { marker: 24..26, callout: None }");
}

// ---------------------------------------------------------------- invariants

/// A batch of notes that between them hold everything the reader knows.
const SAMPLES: &[&str] = &[
    "",
    "\n",
    "\n\n\n",
    "a",
    "a\n",
    "a\n\nb\n",
    "# Title\n",
    "###### Six ######\n",
    "One\n===\n",
    "Two\n---\n",
    "---\ntitle: \"x\"\ntags: [a, b]\n---\n\nBody\n",
    "---\n--\n---\n",
    "> a\nlazy\n> > nested\n",
    "> [!tip]- Folded\n> more **b**\n",
    "> [!nonsense]+\n> x\n",
    "- a\n  continued\n\n* b\n",
    "1. one\n2) two\n10. ten\n",
    "- [ ] open\n- [x] done\n- [🟢] custom\n",
    "- a\n  - b\n    - c\n",
    "```rust ignore\n# not a tag\n```\n",
    "~~~\nnever closed\n",
    "    indented\n    code\n",
    "| a | b |\n|:--|--:|\n| 1 | 2 |\n| 3 |\n",
    "| a\\|b | *c* |\n| - | - |\n| 1 | 2 | 3 |\n",
    "> | a | b |\n> | - | - |\n> | 1 | 2 |\n",
    "$$\nx^2\n$$\n",
    "$a$ and $$d$$\n",
    "<div>\nhi\n</div>\n",
    "a <b>bold</b> span\n",
    "[a]: https://x.y\n",
    "text[^1]\n\n[^1]: the note\n",
    "**b** *i* ~~s~~ ==h== `c`\n",
    "***a*** **a *b* c**\n",
    "[in](note.md) [out](https://x.y) <https://x.y> http://bare\n",
    "[[a]] [[b|text]] [[c#h]] [[#h]]\n",
    "![alt](p.png) ![[f.png]] ![[g.png|300]] ![[h.png|300x200]]\n",
    "#tag ==hl== %%c%% ^id\n",
    "a %%one\ntwo\nthree%% b\n",
    "&amp; &#65; \\* \\\\\n",
    "a\\\nb\n",
    "`#tag ==x==`\n",
    "\u{1f600} emoji **\u{4e2d}\u{6587}** #tag\u{4e2d}\n",
    "a\r\nb\r\n\r\n# t\r\n",
    "\ta\n\t\tb\n",
    "> - [ ] a\n>   continued\n>\n> ```\n> x\n> ```\n",
    "| a |\n| - |\n| `|` |\n",
    "**unclosed *a\n",
    "[a](b",
    "[[a",
    "%%unclosed\n",
    "$$unclosed\n",
];

/// The spans of `parsed` are sorted inside their line, lie in it, and belong to a line.
fn check_spans(text: &str, parsed: &Syntax) {
    for line in &parsed.lines {
        let spans = parsed.spans.get(line.spans.clone()).unwrap_or_default();
        let mut seen: Option<&Span> = None;
        for span in spans {
            assert!(span.range.start < span.range.end, "{:?} in {text:?}", span.range);
            assert!(
                line.range.start <= span.range.start && span.range.end <= line.range.end,
                "{:?} lies inside its line in {text:?}",
                span.range
            );
            assert!(text.is_char_boundary(span.range.start) && text.is_char_boundary(span.range.end));
            if let Some(above) = seen {
                assert!(above.range.start <= span.range.start, "spans are sorted in {text:?}");
                if above.range.start == span.range.start {
                    assert!(above.range.end >= span.range.end, "the longer span comes first in {text:?}");
                }
                let overlap = above.range.start < span.range.end && span.range.start < above.range.end;
                let nested = (above.range.start <= span.range.start && span.range.end <= above.range.end)
                    || (span.range.start <= above.range.start && above.range.end <= span.range.end);
                let adjacent = above.range.end <= span.range.start || span.range.end <= above.range.start;
                assert!(
                    !overlap || nested || adjacent,
                    "{:?} and {:?} overlap partly in {text:?}",
                    above.range,
                    span.range
                );
            }
            seen = Some(span);
        }
    }
    for (index, spans) in parsed.spans.iter().enumerate() {
        assert!(
            parsed.lines.iter().any(|line| line.spans.contains(&index)),
            "span {spans:?} belongs to no line in {text:?}"
        );
    }
}

#[test]
fn spans_are_sorted_inside_their_line_and_never_overlap_partly() {
    for text in SAMPLES {
        check_spans(text, &syntax(text));
    }
}

/// Every table of `parsed` holds its lines, its cells and its rows.
fn check_tables(text: &str, parsed: &Syntax) {
    for (index, table) in parsed.tables.iter().enumerate() {
        assert!(table.lines.start < table.lines.end, "{text:?}");
        assert!(table.lines.end <= parsed.lines.len(), "{text:?}");
        let width = table.rows.first().map_or(0, |row| row.len());
        assert_eq!(table.alignments.len(), width, "{text:?}");
        for row in &table.rows {
            assert_eq!(row.len(), width, "every row has as many cells as the head in {text:?}");
            for cell in row {
                assert!(cell.start <= cell.end, "{text:?}");
            }
        }
        let head = parsed.lines.get(table.lines.start).map(|line| line.kind);
        assert_eq!(head, Some(LineKind::TableHead(index)), "{text:?}");
        assert_eq!(
            parsed.lines.get(table.lines.start + 1).map(|line| line.kind),
            Some(LineKind::TableDelimiter(index)),
            "{text:?}"
        );
    }
    for line in &parsed.lines {
        if let LineKind::TableRow(index) | LineKind::TableHead(index) | LineKind::TableDelimiter(index) = line.kind {
            assert!(index < parsed.tables.len(), "table {index} exists in {text:?}");
        }
    }
}

#[test]
fn tables_hold_their_lines_and_cells() {
    for text in SAMPLES {
        check_tables(text, &syntax(text));
    }
}

#[test]
fn every_prefix_cut_and_every_removed_line_is_read_without_a_panic() {
    for text in SAMPLES {
        for (at, _) in text.char_indices() {
            let head = text.get(..at).unwrap_or_default();
            let rest = text.get(at..).unwrap_or_default();
            syntax(head);
            syntax(rest);
        }
        for line in text.split('\n') {
            let rest = text.replacen(line, "", 1);
            syntax(&rest);
        }
    }
}

// ---------------------------------------------------------------- the cache

/// What `update` gives must be what `syntax` gives, every step of the way.
fn check(cache: &mut SyntaxCache, text: &str) {
    let got = cache.update(text).clone();
    assert_eq!(got, syntax(text), "the cache differs for {text:?}");
}

const QUOTED_FENCES: [&str; 4] = [
    "> ```rust\n> let x = 1;\n> ```\n> after",
    "> [!note]\n> ```rust\n> let x = 1;\n> ```\n> after",
    "> > ```rust\n> > let x = 1;\n> > ```\n> > after",
    "> - ```rust\n>   let x = 1;\n>   ```\n>   after",
];

#[test]
fn quoted_fences_name_their_language_and_stop_at_the_closing_fence() {
    for (text, start) in QUOTED_FENCES.into_iter().zip([0, 1, 0, 0]) {
        let parsed = syntax(text);
        assert_eq!(
            &kinds(text)[start..],
            &[LineKind::Fence, LineKind::Code, LineKind::Fence, LineKind::Text],
            "{text}"
        );
        let opening = &parsed.lines[start];
        let spans = &parsed.spans[opening.spans.clone()];
        assert_eq!(
            spans
                .iter()
                .filter(|span| span.kind == SpanKind::Info)
                .map(|span| slice(text, &span.range))
                .collect::<Vec<_>>(),
            ["rust"]
        );
    }
}

#[test]
fn the_cache_agrees_after_edits_in_a_quoted_fence() {
    for quoted in QUOTED_FENCES {
        let text = format!("Before\n\n{quoted}\n\nAfter\n");
        for (needle, character) in [("let x", 'y'), ("```rust", '`'), ("```\n", 'x')] {
            let mut cache = SyntaxCache::new();
            check(&mut cache, &text);
            let mut changed = text.clone();
            let at = text.find(needle).unwrap() + needle.len() - 1;
            changed.insert(at, character);
            check(&mut cache, &changed);
        }
    }
}

#[test]
fn the_cache_hands_out_its_last_read_without_the_text() {
    let mut cache = SyntaxCache::new();
    assert!(cache.syntax().lines.is_empty(), "a cache that read nothing holds no lines");
    let text = "# Title\ntext with **bold**\n";
    assert_eq!(&cache.update(text).clone(), cache.syntax(), "the reader disagrees with update's own answer");
    assert_eq!(cache.syntax(), &syntax(text));
    let changed = "# Title\ntext with **bold** and more\n";
    cache.update(changed);
    assert_eq!(cache.syntax(), &syntax(changed));
}

#[test]
fn the_cache_types_a_note_character_by_character() {
    let notes = [
        "# Title\n\nSome **bold** and `code` and [[note|alias]].\n\n- [x] done\n- item\n",
        "| a | b |\n|:--|--:|\n| 1 | 2 |\n\n> [!tip]- Folded\n> quoted\n\n```rust\nx\n```\n",
        "a %%comment\nover lines%% b\n\nfoot[^1]\n\n[^1]: note\n",
    ];
    for note in notes {
        let mut cache = SyntaxCache::new();
        let mut typed = String::new();
        for ch in note.chars() {
            typed.push(ch);
            check(&mut cache, &typed);
        }
    }
}

#[test]
fn the_cache_keeps_table_indices_in_step_when_a_table_follows_the_window() {
    // The window holds the first table, the tail only moves: the second table's index must not move with it.
    let note = "# Title\n\n| a |\n| - |\n| 1 |\n\n| b |\n| - |\n| 2 |\n";
    let mut cache = SyntaxCache::new();
    check(&mut cache, note);
    check(&mut cache, &note.replace("| 1 |", "| 3 |"));
}

#[test]
fn try_update_with_the_widest_bound_gives_what_update_gives() {
    let note = "# Title\n\nA **bold** paragraph.\n\n| a | b |\n| - | - |\n| 1 | 2 |\n\n- [ ] task\n- item\n";
    let mut exact = SyntaxCache::new();
    let mut bounded = SyntaxCache::new();
    let mut typed = String::new();
    for character in note.chars() {
        typed.push(character);
        assert_eq!(bounded.try_update(&typed, usize::MAX), Some(exact.update(&typed)));
    }
    while !typed.is_empty() {
        let at = typed.len() / 2;
        let at = (0..=at).rev().find(|at| typed.is_char_boundary(*at)).unwrap_or(0);
        typed.replace_range(at..at + 1, "");
        assert_eq!(bounded.try_update(&typed, usize::MAX), Some(exact.update(&typed)));
    }
}

#[test]
fn try_update_with_no_room_reads_nothing_and_changes_nothing() {
    let note = "# Title\n\ntext\n";
    let mut cache = SyntaxCache::new();
    assert_eq!(cache.try_update(note, 0), None, "nothing to reuse and no room to read the note");
    assert!(cache.syntax().lines.is_empty(), "a refused update leaves the cache empty");
    cache.update(note);
    let wider = "# Title\n\ntext and **more**\n";
    assert_eq!(cache.try_update(wider, 0), None);
    assert_eq!(cache.syntax(), &syntax(note), "a refused update leaves the cache as it was");
    // Not even the remembered text moved: the next update is the one that changed nothing.
    assert_eq!(cache.update(wider), &syntax(wider));
}

#[test]
fn try_update_reads_only_the_window_when_the_bound_allows_it() {
    let note = "first\n\nsecond line\n\nthird\n";
    let mut cache = SyntaxCache::new();
    cache.update(note);
    let changed = note.replace("second line", "second xline");
    // The window is the changed line; the note is bigger than it.
    let bound = 20;
    assert!(changed.len() > bound);
    assert_eq!(cache.try_update(&changed, bound), Some(&syntax(&changed)));
    assert_eq!(cache.syntax(), &syntax(&changed));
}

#[test]
fn try_update_does_not_cut_a_note_it_cannot_cut() {
    let note = "text[^1]\n\n[^1]: the note\n";
    let mut cache = SyntaxCache::new();
    cache.update(note);
    let changed = note.replace("the note", "another note");
    assert_eq!(cache.try_update(&changed, changed.len() - 1), None, "a note that needs a whole read");
    assert_eq!(cache.syntax(), &syntax(note));
    assert_eq!(cache.try_update(&changed, changed.len()), Some(&syntax(&changed)));
}

#[test]
fn try_update_counts_the_window_it_refused_towards_the_bound() {
    let note = "first\n\nsecond\n\nthird\n\nfourth\n";
    let mut cache = SyntaxCache::new();
    cache.update(note);
    // A fence typed before the third line opens a code block over the end of the window, so the
    // window reads back differently, is refused, and the whole note has to be read instead.
    let changed = note.replace("third", "```\nthird");
    let window = 11;
    assert_eq!(changed.len(), 33);
    assert_eq!(cache.try_update(&changed, changed.len()), None, "the refused window is spent too");
    assert_eq!(cache.syntax(), &syntax(note), "a refused update leaves the cache as it was");
    let bound = changed.len() + window;
    assert_eq!(cache.try_update(&changed, bound), Some(&syntax(&changed)));
    assert_eq!(cache.syntax(), &syntax(&changed));
}

#[test]
fn the_cache_takes_characters_away_from_the_middle_outwards() {
    let note = "# Title\n\nA paragraph with **bold**, `code`, [[link]] and a #tag.\n\n- a\n- b\n\n> quote\n\n| a | b |\n| - | - |\n| 1 | 2 |\n";
    let mut cache = SyntaxCache::new();
    check(&mut cache, note);
    let mut text = note.to_string();
    while !text.is_empty() {
        let middle = text.len() / 2;
        let at = (0..middle).rev().find(|at| text.is_char_boundary(*at)).unwrap_or(0);
        text.replace_range(at..at + 1, "");
        check(&mut cache, &text);
    }
}

#[test]
fn the_cache_replaces_a_middle_line_without_reading_the_rest_again() {
    let note = "# Title\n\nfirst\n\nsecond\n\nthird\n\n- a\n- b\n\n> quote\n\nlast\n";
    let mut cache = SyntaxCache::new();
    check(&mut cache, note);
    for replacement in ["changed", "a much longer line than before", "", "**bold**", "| a | b |"] {
        let text = note.replacen("second", replacement, 1);
        check(&mut cache, &text);
    }
    // Changing the line that holds the whole document still reads the same.
    let text = note.replacen("# Title", "## Other", 1);
    check(&mut cache, &text);
}

#[test]
fn the_cache_keeps_up_with_shifting_offsets() {
    // Inserting a block moves everything after it; the cache must follow.
    let note = "one\n\ntwo\n\nthree\n\nfour\n";
    let mut cache = SyntaxCache::new();
    check(&mut cache, note);
    check(&mut cache, "one\n\nnew line\n\ntwo\n\nthree\n\nfour\n");
    check(&mut cache, "one\n\ntwo\n\nthree\n\nfour\n");
    check(&mut cache, "one\n\ntwo\n\nthree\n\nfour\n\nfive\n");
    check(&mut cache, "zero\n\none\n\ntwo\n\nthree\n\nfour\n");
}

#[test]
fn the_cache_follows_headings_that_appear_and_go() {
    let mut cache = SyntaxCache::new();
    check(&mut cache, "prose one\nprose two\nprose three\n");
    // A `#` typed at the start of a line, then a space: the line is a heading, a place to cut at.
    check(&mut cache, "# prose one\nprose two\nprose three\n");
    check(&mut cache, "# prose one\n# prose two\nprose three\n");
    // The `#` taken away again, and the whole note read anew.
    check(&mut cache, "prose one\n# prose two\nprose three\n");
    // A fence above a heading makes it code, where no cut may be taken.
    check(&mut cache, "```\n# prose two\nprose three\n");
    check(&mut cache, "```\n# prose two\n```\nprose three\n");
    // An indent of four spaces does the same.
    check(&mut cache, "```\n    # prose two\n```\nprose three\n");
}

#[test]
fn the_cache_leaves_a_heading_it_cannot_cut_at_alone() {
    let mut cache = SyntaxCache::new();
    // A heading in a quote, and in a list item, is behind a prefix and no place to cut at.
    check(&mut cache, "first\n> # in a quote\n> quoted\nlast\n");
    check(&mut cache, "first\n- item\n  # in an item\n- item\nlast\n");
    // The text line of a setext heading needs its underline, so it is no place to cut at either.
    check(&mut cache, "a setext heading\n===\nafter\n");
    check(&mut cache, "a setext **heading**\n===\nafter\n");
    // A table row and a table's delimiter are no place to cut at.
    check(&mut cache, "| a | b |\n| - | - |\n| c | d |\nafter\n");
}

#[test]
fn the_cache_keeps_up_with_every_edit_in_a_note_without_blank_lines() {
    let notes = [
        "# One\nfirst\n# Two\nsecond with **bold** and `code`\n# Three\nthird\n",
        "# One\n- item\n> quote\n# Two\n| a | b |\n| - | - |\n| 1 | 2 |\n# Three\nprose\n",
        "# One\n```\ncode\n```\n# Two\nprose\n",
        "# One\na #tag and a [[link]]\n# Two\nan item [^1] here\n# Three\n[^1]: a note\n",
    ];
    for note in notes {
        let mut cache = SyntaxCache::new();
        check(&mut cache, note);
        for (at, _) in note.char_indices() {
            let typed = format!("{}{}{}", note.get(..at).unwrap_or_default(), "x", note.get(at..).unwrap_or_default());
            check(&mut cache, &typed);
            check(&mut cache, note);
            let rest = format!("{}{}", note.get(..at).unwrap_or_default(), note.get(at + 1..).unwrap_or_default());
            check(&mut cache, &rest);
            check(&mut cache, note);
        }
    }
}

/// A note of about 300,000 bytes, with blank lines between its blocks.
fn big_note(blocks: usize) -> String {
    let mut text = String::with_capacity(blocks * 180);
    for index in 0..blocks {
        text.push_str(&format!("## Block {index}\n\n"));
        text.push_str("Some **bold**, *emphasis* and `code` with a [[link]] and #tag.\n\n");
        text.push_str("- [x] done\n- an item with ==highlight==\n\n");
        text.push_str("> a quote\n> over two lines\n\n");
        text.push_str("| a | b |\n| - | - |\n| 1 | 2 |\n\n");
    }
    text
}

#[test]
#[ignore = "benchmark: 300,000 bytes take a moment to read"]
fn a_big_note_is_read_and_updated_fast() {
    let text = big_note(1800);
    assert!(text.len() > 300_000, "the note is {} bytes", text.len());
    let mut best = Duration::MAX;
    for _ in 0..5 {
        let start = Instant::now();
        let parsed = syntax(&text);
        best = best.min(start.elapsed());
        assert!(!parsed.lines.is_empty());
    }
    println!("syntax: {} bytes read in {best:?}", text.len());

    let mut cache = SyntaxCache::new();
    cache.update(&text);
    let middle = text.len() / 2;
    let at = (0..middle).next_back().filter(|at| text.is_char_boundary(*at)).unwrap_or(middle);
    let mut times = Vec::new();
    for step in 0..15 {
        let ch = char::from(b'a' + step as u8);
        let changed = format!("{}{}{}", text.get(..at).unwrap_or_default(), ch, text.get(at..).unwrap_or_default());
        let start = Instant::now();
        let updated = cache.update(&changed);
        times.push(start.elapsed());
        // The clone is the test's own: it keeps `updated` from being skipped, and compares all of it.
        assert_eq!(updated.clone().lines.len(), syntax(&changed).lines.len());
    }
    times.sort();
    let median = times.get(times.len() / 2).copied().unwrap_or_default();
    println!("update: {} bytes updated in {median:?}", text.len());
    // An update reads one window; it must stay far cheaper than a read of the whole note.
    assert!(median * 4 < best, "an update of {} bytes took {median:?}, a read {best:?}", text.len());
}

/// A note of about 300,000 bytes with no blank line at all: a read can only be cut at its headings.
fn editor_note(blocks: usize) -> String {
    (0..blocks)
        .map(|index| match index % 5 {
            0 => format!("# A heading of some considerable length, number {index}\n"),
            1 => format!("- a list item with **strong** text and a #tag numbered {index}\n"),
            2 => format!("> a quote with *emphasis* and ~~struck~~ text, number {index}\n"),
            3 => format!("A paragraph with `code` and a [[Link]] in it, number {index}\n"),
            _ => format!("Just some plain prose of the length that an ordinary note has, number {index}\n"),
        })
        .collect()
}

/// The fastest of `rounds` reads of `text`.
fn fastest_read(text: &str, rounds: usize) -> Duration {
    let mut best = Duration::MAX;
    for _ in 0..rounds {
        let start = Instant::now();
        let parsed = syntax(text);
        best = best.min(start.elapsed());
        assert!(!parsed.lines.is_empty());
    }
    best
}

/// The fastest of `rounds` updates after one character typed in the middle of `text`.
fn fastest_update(cache: &mut SyntaxCache, text: &str, rounds: usize) -> Duration {
    let mut best = Duration::MAX;
    for step in 0..rounds {
        let middle = text.len() / 2;
        let at = (0..middle).next_back().filter(|at| text.is_char_boundary(*at)).unwrap_or(0);
        let ch = char::from(b'a' + step as u8);
        let changed = format!("{}{}{}", text.get(..at).unwrap_or_default(), ch, text.get(at..).unwrap_or_default());
        let start = Instant::now();
        cache.update(&changed);
        best = best.min(start.elapsed());
    }
    best
}

#[test]
#[ignore = "benchmark: 300,000 bytes take a moment to read"]
fn a_note_without_blank_lines_is_read_and_updated_fast() {
    let text = editor_note(5000);
    assert!(text.len() > 300_000, "the note is {} bytes", text.len());
    let mut best = Duration::MAX;
    for _ in 0..5 {
        let start = Instant::now();
        let parsed = syntax(&text);
        best = best.min(start.elapsed());
        assert_eq!(parsed.lines.len(), 5001, "5000 lines and the empty one after the last newline");
    }
    println!("syntax: {} bytes without a blank line read in {best:?}", text.len());

    let mut cache = SyntaxCache::new();
    cache.update(&text);
    let middle = text.len() / 2;
    let at = (0..middle).next_back().filter(|at| text.is_char_boundary(*at)).unwrap_or(middle);
    let mut times = Vec::new();
    for step in 0..15 {
        let ch = char::from(b'a' + step as u8);
        let changed = format!("{}{}{}", text.get(..at).unwrap_or_default(), ch, text.get(at..).unwrap_or_default());
        let start = Instant::now();
        let updated = cache.update(&changed);
        times.push(start.elapsed());
        assert_eq!(updated.clone(), syntax(&changed));
    }
    times.sort();
    let median = times.get(times.len() / 2).copied().unwrap_or_default();
    println!("update: {} bytes without a blank line updated in {median:?}", text.len());
    // Cutting at headings keeps an update far cheaper than a read even without a blank line.
    assert!(median * 4 < best, "an update of {} bytes took {median:?}, a read {best:?}", text.len());

    // The worst case: one paragraph, where there is no line at all to cut a read at.
    let paragraph = text.replace('\n', " ");
    let mut cache = SyntaxCache::new();
    cache.update(&paragraph);
    let middle = paragraph.len() / 2;
    let at = (0..middle).next_back().filter(|at| paragraph.is_char_boundary(*at)).unwrap_or(middle);
    let start = Instant::now();
    let parsed = syntax(&paragraph);
    println!("syntax: {} bytes in one paragraph read in {:?}", paragraph.len(), start.elapsed());
    assert_eq!(parsed.lines.len(), 1);
    let mut times = Vec::new();
    for step in 0..3 {
        let ch = char::from(b'a' + step as u8);
        let changed =
            format!("{}{}{}", paragraph.get(..at).unwrap_or_default(), ch, paragraph.get(at..).unwrap_or_default());
        let start = Instant::now();
        cache.update(&changed);
        times.push(start.elapsed());
    }
    times.sort();
    println!(
        "update: {} bytes in one paragraph updated in {:?}",
        paragraph.len(),
        times.first().copied().unwrap_or_default()
    );

    // The same line as a paragraph rather than a heading: a `# ` at its start makes it a heading.
    let prose = format!("Text {paragraph}");
    println!("syntax: {} bytes in one paragraph line read in {:?}", prose.len(), fastest_read(&prose, 5));
    let mut cache = SyntaxCache::new();
    cache.update(&prose);
    println!(
        "update: {} bytes in one paragraph line updated in {:?}",
        prose.len(),
        fastest_update(&mut cache, &prose, 3)
    );

    // A quarter of the line: a read that grows with the length of the line takes about 4 times as
    // long for 4 times the length, a quadratic one about 16 times.
    let quarter = editor_note(1250).replace('\n', " ");
    let one_line = fastest_read(&paragraph, 5);
    let quarter_time = fastest_read(&quarter, 5);
    println!("syntax: {} bytes in one line read in {quarter_time:?}", quarter.len());
    println!("syntax: {} bytes in one line read in {one_line:?}", paragraph.len());
    let growth = one_line.as_secs_f64() / quarter_time.as_secs_f64();
    println!("a line 4 times as long is read in {growth:.1} times the time");

    // Ratios, so that a loaded machine does not break it.
    assert!(one_line < best * 4, "one line of {} bytes took {one_line:?}, {best:?} in 5,000 lines", paragraph.len());
    assert!(
        one_line < quarter_time * 8,
        "{one_line:?} for {} bytes, {quarter_time:?} for {}",
        paragraph.len(),
        quarter.len()
    );
}

#[test]
fn the_cache_keeps_up_with_edits_in_one_very_long_line() {
    // 2,000 lines of each kind of the benchmark pattern, as one line.
    let line = editor_note(10_000).replace('\n', " ");
    assert_eq!(syntax(&line).lines.len(), 1, "the note is one line of {} bytes", line.len());
    let mut cache = SyntaxCache::new();
    check(&mut cache, &line);
    for at in [0, line.len() / 2, line.len()] {
        let at = (0..=at).next_back().filter(|at| line.is_char_boundary(*at)).unwrap_or(0);
        let typed = format!("{}{}{}", line.get(..at).unwrap_or_default(), 'x', line.get(at..).unwrap_or_default());
        check(&mut cache, &typed);
        check(&mut cache, &line);
    }
}

// ---------------------------------------------------------------- the stand-in

/// The byte at `at`, moved left to the start of its character when it lands inside one.
fn boundary(text: &str, at: usize) -> usize {
    let at = at.min(text.len());
    (0..=at).rev().find(|at| text.is_char_boundary(*at)).unwrap_or(0)
}

/// A small generator, so a case that fails is found again on the next run.
struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        let bound = u64::try_from(bound.max(1)).unwrap_or(u64::MAX);
        usize::try_from(self.0 % bound).unwrap_or_default()
    }
}

/// The end of the character at `at`.
fn end_of(text: &str, at: usize) -> usize {
    text.get(at..).and_then(|rest| rest.chars().next()).map_or(at, |ch| at.saturating_add(ch.len_utf8()))
}

#[test]
fn a_stand_in_holds_the_lines_spans_and_tables_of_every_edit() {
    // Typed pieces: text, a line break, a blank line, the bytes markup is made of, wide characters.
    let pieces = ["", "x", " ", "\n", "\n\n", "**", "|", "# ", "- ", "`", "é", "→", "😀"];
    let mut rng = Rng(0x5eed_1234_9abc_def0);
    let mut cache = SyntaxCache::new();
    let mut edits = 0;
    for _ in 0..50 {
        let sample = SAMPLES.get(rng.below(SAMPLES.len())).copied().unwrap_or_default();
        let mut text = sample.to_string();
        cache.update(&text);
        for _ in 0..50 {
            let at = boundary(&text, rng.below(text.len().saturating_add(1)));
            let piece = pieces.get(rng.below(pieces.len())).copied().unwrap_or_default();
            let end = end_of(&text, at);
            match rng.below(3) {
                0 => text.insert_str(at, piece),
                1 => text.replace_range(at..end, ""),
                _ => text.replace_range(at..end, piece),
            }
            let guessed = cache.stand_in(&text).clone();
            // A stand-in is not exact, but the editor leans on these three all the same.
            check_lines(&text, &guessed);
            check_spans(&text, &guessed);
            check_tables(&text, &guessed);
            edits += 1;
        }
    }
    assert!(edits >= 2000, "{edits} edits");
}

#[test]
fn a_stand_in_leaves_the_lines_and_tables_away_from_the_edit_alone() {
    let note = "# Title\n\nA **bold** paragraph.\n\n| a | b |\n| - | - |\n| 1 | 2 |\n\n> quote\n\nlast\n";
    let mut cache = SyntaxCache::new();
    cache.update(note);
    let changed = note.replace("A **bold** paragraph.", "A **bold** paragraph with more words.");
    let guessed = cache.stand_in(&changed).clone();
    let read = syntax(&changed);
    assert_eq!(guessed.lines.len(), read.lines.len());
    for (index, (guess, exact)) in guessed.lines.iter().zip(read.lines.iter()).enumerate() {
        if index == 2 {
            continue; // the line that was typed in
        }
        assert_eq!(guess.range, exact.range, "line {index} moved when it should have stayed");
        assert_eq!(guess.kind, exact.kind, "line {index} changed kind");
        assert_eq!(guess.prefix, exact.prefix, "line {index} changed prefix");
        assert_eq!(
            guessed.spans.get(guess.spans.clone()),
            read.spans.get(exact.spans.clone()),
            "the spans of line {index} moved when they should have stayed"
        );
    }
    assert_eq!(guessed.tables, read.tables);
}

#[test]
fn a_multiline_replacement_moves_the_following_table_and_its_cells() {
    let note = "one\n\n| a | b |\n| - | - |\n| x |\n";
    let mut cache = SyntaxCache::new();
    cache.update(note);
    let changed = note.replace("one", "é\n東京");
    let guessed = cache.stand_in(&changed);
    assert!(!guessed.tables.is_empty());
    assert_eq!(guessed.tables, syntax(&changed).tables);
    assert!(cache.is_stand_in());
    check(&mut cache, &changed);
    assert!(!cache.is_stand_in());
}

#[test]
fn replacements_crossing_markup_and_shared_utf8_suffixes_keep_valid_ranges() {
    for (before, after) in [
        ("[^id]: café", "[^id]: cafĩ"),
        ("a **bold** word", "a fresh word"),
        ("a **bold** word", "a newld** word"),
        ("| abc | def |\n| - | - |", "| xyf |\n| - | - |"),
        ("é", "ĩ"),
    ] {
        let mut cache = SyntaxCache::new();
        cache.update(before);
        let guessed = cache.stand_in(after);
        check_lines(after, guessed);
        check_spans(after, guessed);
        check(&mut cache, after);
    }
}

#[test]
fn a_stand_in_keeps_the_kind_and_the_prefix_of_the_line_it_types_in() {
    let cases = [
        ("## Heading\n\nbody\n", "## Headxng\n\nbody\n"),
        ("- [ ] a task\n\nbody\n", "- [ ] a taskx\n\nbody\n"),
        ("> [!note] title\n\nbody\n", "> [!note] titlx\n\nbody\n"),
        ("| a | b |\n| - | - |\n| 1 | 2 |\n", "| a | b |\n| - | - |\n| 1x | 2 |\n"),
        ("A **bold** word\n\nbody\n", "A **bolxd** word\n\nbody\n"),
        ("a #tag and a [[link]]\n\nbody\n", "a #tag and a [[linked]]\n\nbody\n"),
    ];
    for (note, changed) in cases {
        let mut cache = SyntaxCache::new();
        cache.update(note);
        assert_eq!(cache.stand_in(changed), &syntax(changed), "{changed:?}");
    }
}

#[test]
fn a_stand_in_says_so_until_a_read_replaces_it() {
    let mut cache = SyntaxCache::new();
    assert!(!cache.is_stand_in(), "a cache that read nothing is no stand-in");
    let note = "# Title\n\nfirst\n";
    cache.update(note);
    assert!(!cache.is_stand_in(), "an exact read is no stand-in");
    let changed = "# Title\n\nfirst and more\n";
    cache.stand_in(changed);
    assert!(cache.is_stand_in());
    assert_eq!(cache.update(changed), &syntax(changed), "the read the stand-in stood in for");
    assert!(!cache.is_stand_in());
}

#[test]
fn a_stand_in_with_the_text_the_cache_holds_changes_nothing() {
    let note = "# Title\n\n**bold**\n";
    let mut cache = SyntaxCache::new();
    cache.update(note);
    let read = cache.syntax().clone();
    cache.stand_in(note);
    assert_eq!(cache.syntax(), &read, "nothing changed, so nothing moved");
    assert!(!cache.is_stand_in(), "and the syntax is still the one that was read");
    // From a stand-in, the same text stays that stand-in.
    cache.stand_in("# Title\n\n**bold** and more\n");
    assert!(cache.is_stand_in());
    let text = cache.syntax().clone();
    cache.stand_in("# Title\n\n**bold** and more\n");
    assert_eq!(cache.syntax(), &text);
    assert!(cache.is_stand_in());
}

#[test]
fn a_set_syntax_stands_for_the_note_it_was_read_for() {
    let mut cache = SyntaxCache::new();
    // A stand-in on a cache that read nothing yet: guessed lines, and nothing else.
    cache.stand_in("# Title\n\nbody\n");
    assert!(cache.is_stand_in());
    assert_eq!(cache.syntax().lines.len(), 4);
    assert!(cache.syntax().spans.is_empty() && cache.syntax().tables.is_empty());
    // Several stand-ins on top of each other, then the syntax a read elsewhere gives.
    let text = "# Title\n\nbody and more again\n";
    cache.stand_in("# Title\n\nbody and more\n");
    cache.stand_in(text);
    assert!(cache.is_stand_in());
    cache.set(text, syntax(text));
    assert!(!cache.is_stand_in());
    assert_eq!(cache.syntax(), &syntax(text));
    // And the cache carries on from there, exact.
    let changed = "# Title\n\nbody and more again, twice\n";
    assert_eq!(cache.update(changed), &syntax(changed));
    check(&mut cache, text);
    check(&mut cache, changed);
}

#[test]
fn a_stand_in_holds_at_the_edges_of_the_text_and_on_every_line() {
    for sample in SAMPLES {
        let mut cache = SyntaxCache::new();
        cache.update(sample);
        let lines = cache.syntax().lines.clone();
        let places = std::iter::once(0)
            .chain(lines.iter().flat_map(|line| [line.range.start, line.range.end]))
            .chain(std::iter::once(sample.len()));
        for at in places {
            for piece in ["x", "\n"] {
                let mut text = sample.to_string();
                text.insert_str(at, piece);
                let guessed = cache.stand_in(&text).clone();
                check_lines(&text, &guessed);
                check_spans(&text, &guessed);
                check_tables(&text, &guessed);
                // And a character taken away there again.
                let mut taken = text.clone();
                taken.replace_range(at..end_of(&taken, at), "");
                let guessed = cache.stand_in(&taken).clone();
                check_lines(&taken, &guessed);
                check_spans(&taken, &guessed);
                check_tables(&taken, &guessed);
            }
        }
    }
}

// ---------------------------------------------------------------- the stand-in benchmark

/// The fastest of `rounds` stand-ins after `piece` typed in the middle of `text`.
fn fastest_stand_in(cache: &mut SyntaxCache, text: &str, piece: &str, rounds: usize) -> Duration {
    let mut best = Duration::MAX;
    for _ in 0..rounds {
        let middle = text.len() / 2;
        let at = (0..middle).next_back().filter(|at| text.is_char_boundary(*at)).unwrap_or(0);
        let changed = format!("{}{}{}", text.get(..at).unwrap_or_default(), piece, text.get(at..).unwrap_or_default());
        let start = Instant::now();
        cache.stand_in(&changed);
        best = best.min(start.elapsed());
    }
    best
}

#[test]
#[ignore = "benchmark: 300,000 bytes take a moment to read"]
fn a_stand_in_is_far_cheaper_than_a_read() {
    let notes = [
        ("with blank lines", big_note(1800)),
        ("without blank lines", editor_note(5000)),
        ("in one line", editor_note(5000).replace('\n', " ")),
    ];
    for (name, text) in notes {
        let read = fastest_read(&text, 5);
        let mut cache = SyntaxCache::new();
        cache.update(&text);
        let typed = fastest_stand_in(&mut cache, &text, "x", 15);
        let broken = fastest_stand_in(&mut cache, &text, "\n", 15);
        println!(
            "stand_in: {} bytes {name} in {typed:?} after a character and {broken:?} after a line break, a read {read:?}",
            text.len()
        );
        // A quarter of a read, so that a loaded machine does not break it.
        assert!(typed * 4 < read, "a character in {name} took {typed:?}, a read {read:?}");
        assert!(broken * 4 < read, "a line break in {name} took {broken:?}, a read {read:?}");
    }
}
