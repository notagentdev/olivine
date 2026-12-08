//! `styles`: the runs `docs/contracts.md` asks for, construct by construct.

use std::ops::Range;
use std::time::{Duration, Instant};

use olivin_markdown::{Style, parse, parse_and_styles, styles};

/// The source text of a range; an empty string when the range is wrong.
fn slice<'a>(text: &'a str, range: &Range<usize>) -> &'a str {
    text.get(range.clone()).unwrap_or_default()
}

/// The source text and style of every run, in the order `styles` reports them.
fn runs(text: &str) -> Vec<(&str, Style)> {
    styles(text).into_iter().map(|run| (slice(text, &run.range), run.style)).collect()
}

/// The ranges of the runs with `style`.
fn ranges(text: &str, style: Style) -> Vec<Range<usize>> {
    styles(text).into_iter().filter(|run| run.style == style).map(|run| run.range).collect()
}

/// The byte offset of `needle`, which must be in `text` exactly once.
fn at(text: &str, needle: &str) -> usize {
    text.find(needle).unwrap_or_else(|| panic!("{needle:?} is not in {text:?}"))
}

fn span(text: &str, needle: &str) -> Range<usize> {
    let start = at(text, needle);
    start..start + needle.len()
}

// ------------------------------------------------------------------ constructs

#[test]
fn a_heading_is_the_whole_line_with_its_marks() {
    assert_eq!(runs("# Title\n"), [("# Title", Style::Heading(1)), ("#", Style::Markup)]);
    assert_eq!(runs("### Deep #"), [("### Deep #", Style::Heading(3)), ("###", Style::Markup)]);
    assert_eq!(ranges("# Title", Style::Heading(6)), []);
}

#[test]
fn strong_and_emphasis_take_both_marks() {
    assert_eq!(runs("**bold**"), [("**bold**", Style::Strong), ("**", Style::Markup), ("**", Style::Markup)]);
    assert_eq!(runs("__bold__"), [("__bold__", Style::Strong), ("__", Style::Markup), ("__", Style::Markup)]);
    assert_eq!(runs("*it*"), [("*it*", Style::Emphasis), ("*", Style::Markup), ("*", Style::Markup)]);
    assert_eq!(runs("_it_"), [("_it_", Style::Emphasis), ("_", Style::Markup), ("_", Style::Markup)]);
}

#[test]
fn underscores_inside_a_word_are_not_emphasis() {
    assert_eq!(runs("snake_case_name"), []);
}

#[test]
fn a_strikethrough_takes_two_tildes() {
    assert_eq!(runs("~~gone~~"), [("~~gone~~", Style::Strikethrough), ("~~", Style::Markup), ("~~", Style::Markup)]);
    assert_eq!(runs("~one~"), []);
}

#[test]
fn an_inline_code_span_is_code_and_its_ticks_are_markup() {
    assert_eq!(runs("a `code` b"), [("`code`", Style::Code), ("`", Style::Markup), ("`", Style::Markup)]);
    // A longer run of ticks opens a span that only the same run closes.
    assert_eq!(runs("``a `b` c``"), [("``a `b` c``", Style::Code), ("``", Style::Markup), ("``", Style::Markup)]);
}

#[test]
fn nothing_inside_code_is_another_style() {
    assert_eq!(
        runs("`#tag **x** [[a]] ~y~`"),
        [("`#tag **x** [[a]] ~y~`", Style::Code), ("`", Style::Markup), ("`", Style::Markup)]
    );
    let block = "```\n#tag **x** [[a]]\n```";
    assert_eq!(runs(block), [(block, Style::CodeBlock), ("```", Style::Markup), ("```", Style::Markup)]);
}

#[test]
fn a_fence_covers_its_lines_and_marks_its_fences() {
    let text = "before\n```rust\nlet x = 1;\n```\nafter";
    assert_eq!(ranges(text, Style::CodeBlock), [span(text, "```rust\nlet x = 1;\n```")]);
    assert_eq!(ranges(text, Style::Markup).len(), 2);
    // An unclosed fence runs to the end of the text.
    let open = "```\nabc\n";
    assert_eq!(ranges(open, Style::CodeBlock), vec![0..open.len()]);
    assert_eq!(runs(open), [(open, Style::CodeBlock), ("```", Style::Markup)]);
}

#[test]
fn a_quote_line_and_its_arrows() {
    assert_eq!(runs("> quoted"), [("> quoted", Style::Quote), (">", Style::Markup)]);
    assert_eq!(runs(">> deep"), [(">> deep", Style::Quote), (">", Style::Markup), (">", Style::Markup)]);
}

#[test]
fn list_markers_and_task_boxes() {
    assert_eq!(runs("- one"), [("-", Style::ListMarker)]);
    assert_eq!(runs("* one"), [("*", Style::ListMarker)]);
    assert_eq!(runs("+ one"), [("+", Style::ListMarker)]);
    assert_eq!(runs("1. one"), [("1.", Style::ListMarker)]);
    assert_eq!(runs("12. one"), [("12.", Style::ListMarker)]);
    assert_eq!(runs("- [ ] todo"), [("-", Style::ListMarker), ("[ ]", Style::ListMarker)]);
    assert_eq!(runs("- [x] done"), [("-", Style::ListMarker), ("[x]", Style::ListMarker)]);
    assert_eq!(runs("- [X] done"), [("-", Style::ListMarker), ("[X]", Style::ListMarker)]);
    // No space after the marker: not a list item.
    assert_eq!(runs("-one"), []);
    assert_eq!(runs("1.one"), []);
}

#[test]
fn the_front_matter_block_is_one_run() {
    let text = "---\ntitle: A\n---\nbody";
    assert_eq!(
        runs(text),
        [("---\ntitle: A\n---", Style::FrontMatter), ("---", Style::Markup), ("---", Style::Markup)]
    );
    assert_eq!(runs("---\ntitle: A\n---\nbody").iter().filter(|(_, style)| *style == Style::Tag).count(), 0);
    // A lone `---` opens nothing.
    assert_eq!(runs("---"), []);
}

#[test]
fn links_and_tags() {
    assert_eq!(runs("[[a]]"), [("[[a]]", Style::Link)]);
    assert_eq!(runs("![[a.png]]"), [("![[a.png]]", Style::Link)]);
    assert_eq!(runs("see [a](b.md)"), [("[a](b.md)", Style::Link)]);
    assert_eq!(runs("a #tag b"), [("#tag", Style::Tag)]);
    assert_eq!(runs("中文 #标签"), [("#标签", Style::Tag)]);
    // A `#` after a word is not a tag.
    assert_eq!(runs("a#tag"), []);
}

// ------------------------------------------------------------------ nesting

#[test]
fn runs_nest_and_never_partly_overlap() {
    assert_eq!(
        runs("# A **bold** title"),
        [
            ("# A **bold** title", Style::Heading(1)),
            ("#", Style::Markup),
            ("**bold**", Style::Strong),
            ("**", Style::Markup),
            ("**", Style::Markup),
        ]
    );
    assert_eq!(
        runs("**a *b* c**"),
        [
            ("**a *b* c**", Style::Strong),
            ("**", Style::Markup),
            ("*b*", Style::Emphasis),
            ("*", Style::Markup),
            ("*", Style::Markup),
            ("**", Style::Markup),
        ]
    );
    assert_eq!(
        runs("*em with **strong** inside*"),
        [
            ("*em with **strong** inside*", Style::Emphasis),
            ("*", Style::Markup),
            ("**strong**", Style::Strong),
            ("**", Style::Markup),
            ("**", Style::Markup),
            ("*", Style::Markup),
        ]
    );
    assert_eq!(
        runs("**[[a]]**"),
        [("**[[a]]**", Style::Strong), ("**", Style::Markup), ("[[a]]", Style::Link), ("**", Style::Markup),]
    );
    assert_eq!(
        runs("> **quoted**"),
        [
            ("> **quoted**", Style::Quote),
            (">", Style::Markup),
            ("**quoted**", Style::Strong),
            ("**", Style::Markup),
            ("**", Style::Markup)
        ]
    );
}

#[test]
fn runs_are_sorted_inside_and_on_character_boundaries() {
    let text =
        "# Head **strong _em_ ~~gone~~** `code` [[a]] #tag\n> quote with [m](n.md) and ![e](f.png)\n---\nx\n---\n";
    let runs = styles(text);
    for run in &runs {
        assert!(text.is_char_boundary(run.range.start), "{run:?} does not start on a boundary");
        assert!(text.is_char_boundary(run.range.end), "{run:?} does not end on a boundary");
        assert!(run.range.start < run.range.end, "{run:?} is empty");
        assert!(run.range.end <= text.len(), "{run:?} is past the end");
    }
    for pair in runs.windows(2) {
        let (one, other) = (&pair[0], &pair[1]);
        assert!(
            one.range.start < other.range.start || one.range.end >= other.range.end,
            "{one:?} and {other:?} are out of order"
        );
        assert!(
            one.range.start >= other.range.end
                || one.range.end <= other.range.start
                || one.range.start <= other.range.start && other.range.end <= one.range.end,
            "{one:?} and {other:?} overlap partly"
        );
    }
}

#[test]
fn every_mark_is_inside_the_run_it_belongs_to() {
    let text = "---\ntitle: A\n---\n# Head\n> **quote** and `code`\n```\nfence\n```\n- [ ] ~~task~~ [[a]]\n";
    let runs = styles(text);
    for mark in runs.iter().filter(|run| run.style == Style::Markup) {
        let inside = runs.iter().any(|outer| {
            outer.style != Style::Markup && outer.range.start <= mark.range.start && mark.range.end <= outer.range.end
        });
        assert!(inside, "{mark:?} is not inside a run");
    }
}

// ------------------------------------------------------------------ parity with parse

#[test]
fn link_runs_are_the_ranges_parse_reports() {
    let sample = "Empty vault, one folder and a note.

# Start here

A note with a [[First note]] and an [[Alias|aliased one]], plus a [markdown link](docs/second.md).
An embed ![[image.png]] and one with a heading [[#Start here]] and `[[not a link]]` in a code span.

> A quote with [[linked]] inside it.

- a list item with [a link](third.md)
- [ ] a task that links to [[Fourth note]]
- [x] a task with **strong** and *emphasis*

**strong [[inside]] bold** and *emphasis with [[inside]] a link*.

```
[[not a link either]]
```

```
unclosed fence with [[text]]
```";

    let mut from_parse: Vec<Range<usize>> = parse(sample).links.into_iter().map(|link| link.range).collect();
    from_parse.sort_by_key(|range| range.start);
    let mut from_styles = ranges(sample, Style::Link);
    from_styles.sort_by_key(|range| range.start);
    assert_eq!(from_styles, from_parse);
}

#[test]
fn link_ranges_are_the_parse_ranges_in_small_inputs() {
    let inputs = [
        "[[a]] [[b|c]] [[d#e]] [[#f]] ![[g.png]]",
        "[a](b.md) ![c](d.png) [e](https://x) [f](#g)",
        "**[[a]]** *[[b]]* ~~[[c]]~~",
        "- [[a]] and [[b]]\n> [[c]]",
        "# [[a]]\n## [[b]]",
        "`[[a]]` [[b]]",
        "text [[a\nb]] more [c](d",
        "[[a]] [b](c) [[d](e)]",
    ];
    for input in inputs {
        let mut from_parse: Vec<Range<usize>> = parse(input).links.into_iter().map(|link| link.range).collect();
        from_parse.sort_by_key(|range| range.start);
        let mut from_styles = ranges(input, Style::Link);
        from_styles.sort_by_key(|range| range.start);
        assert_eq!(from_styles, from_parse, "in {input:?}");
    }
}

// ------------------------------------------------------------------ half-typed input

#[test]
fn half_typed_markup_stays_plain() {
    let inputs = [
        "#", "# ", "##", "###### ", "#######", "*", "**", "***", "~~", "~", "`", "``", "```", "```a", "~~~", "-", "- ",
        "- [", "- [x", "- [x]", "1", "1.", "1. ", "[", "[[", "[[a", "![[", "![[a", "[](", "[a](", ">", "> ", "---",
        "---\n", "---\n---", "_", "__", "a_", "_a", "**a", "a**", "*a", "a*", "~~a", "`a", "`a`", "*a**", "**a*",
        "*a **b**", "**a *b", "# #", "# ##", "[ ]", "[x]", "- [ ](", "[ ](x)",
    ];
    for input in inputs {
        let runs = styles(input);
        for run in &runs {
            assert!(input.is_char_boundary(run.range.start), "{input:?}: {run:?}");
            assert!(input.is_char_boundary(run.range.end), "{input:?}: {run:?}");
            assert!(run.range.end <= input.len(), "{input:?}: {run:?}");
            assert!(run.range.start < run.range.end, "{input:?}: {run:?} is empty");
        }
        assert_eq!(runs, {
            let mut sorted = runs.clone();
            sorted.sort_by(|one, other| {
                one.range.start.cmp(&other.range.start).then(other.range.end.cmp(&one.range.end))
            });
            sorted
        });
    }
}

#[test]
fn styles_never_panic() {
    let inputs = [
        "",
        "\n",
        "\r\n",
        "---",
        "---\n---",
        "---\r\ntitle: A\r\n---\r\n# A **b**\r\n",
        "# 中文 [[中文]] #标签 ~~删除~~ **粗体** `代码`",
        "😀😀 **😀** 😀",
        "`` ` `` ``` ``",
        "a\n\n\nb",
        "\u{feff}---\ntitle: x\n---",
        "> > > a",
        "***",
        "~~~~",
        "×",
    ];
    for input in inputs {
        let _ = styles(input);
    }
}

#[test]
fn every_prefix_of_a_multibyte_sample_is_styled_on_character_boundaries() {
    let sample = "---\ntitle: 标题\ntags: [标签]\n---\n# 标题 **粗体** _斜体_ ~~删除~~ `代码` #标签\n\
                  > 引用 [[链接]] 和 [链接](目标.md)\n- [x] 任务 😀\n```\n代码 [[不是链接]]\n```\n";
    for (end, _) in sample.char_indices().chain([(sample.len(), ' ')]) {
        let prefix = sample.get(..end).unwrap_or_default();
        let runs = styles(prefix);
        for run in &runs {
            assert!(prefix.is_char_boundary(run.range.start), "{prefix:?}: {run:?}");
            assert!(prefix.is_char_boundary(run.range.end), "{prefix:?}: {run:?}");
            assert!(run.range.end <= prefix.len(), "{prefix:?}: {run:?}");
        }
        let mut links: Vec<Range<usize>> = parse(prefix).links.into_iter().map(|link| link.range).collect();
        links.sort_by_key(|range| range.start);
        let mut styled = ranges(prefix, Style::Link);
        styled.sort_by_key(|range| range.start);
        assert_eq!(styled, links, "in {prefix:?}");
    }
}

// ------------------------------------------------------------------ benchmark

/// A note of about 300 KB with every construct in it, for the benchmark below.
fn big_note(lines: usize) -> String {
    let mut text = String::with_capacity(lines * 80);
    for i in 0..lines {
        let line = match i % 8 {
            0 => format!("## Heading number {i} with a few more words in it\n"),
            1 => format!("A paragraph with **strong** and *emphasis* and `code` and a [[note {i}]] link.\n"),
            2 => format!("- a list item with ~~struck~~ text and #tag{i} and trailing words\n"),
            3 => format!("> a quote line that is long enough to matter, number {i}\n"),
            4 => format!("Plain text without any markup at all, just words in a sentence, number {i}.\n"),
            5 => format!("- [x] a task that is done, and [a link](note-{i}.md) in it\n"),
            6 => "Text with [markdown](dest.md) and _underscored emphasis_ here.\n".to_string(),
            _ => format!("```\na fenced line number {i}\n```\n"),
        };
        text.push_str(&line);
    }
    text
}

#[test]
fn one_pass_gives_what_parse_and_styles_give() {
    let text = big_note(200);
    let (note, runs) = parse_and_styles(&text);
    assert_eq!(note, parse(&text));
    assert_eq!(runs, styles(&text));
}

#[test]
#[ignore = "benchmark: 5000 lines take a moment to build"]
fn a_big_note_is_styled_fast() {
    let text = big_note(5000);
    assert!(text.len() > 300_000, "the note is {} bytes", text.len());
    let mut best = Duration::MAX;
    for _ in 0..5 {
        let start = Instant::now();
        let runs = styles(&text);
        best = best.min(start.elapsed());
        assert!(!runs.is_empty());
    }
    println!("styles: {} bytes of note styled in {best:?}", text.len());
    assert!(best < Duration::from_millis(2), "styles of {} bytes took {best:?}", text.len());
}
