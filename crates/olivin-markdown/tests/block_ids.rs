use std::fmt::Write as _;
use std::ops::Range;

use olivin_markdown::{BlockKind, SpanKind, SyntaxCache, blocks, id_edit, syntax};

#[test]
fn ids_belong_to_the_blocks_whose_own_text_ends_with_them() {
    type Case<'a> = (&'a str, &'a [(&'a str, &'a str)]);
    let cases: &[Case<'_>] = &[
        ("- a\n  - b ^x2\n\npara\n", &[("x2", "  - b ^x2\n")]),
        ("- a\n  - b ^x2\n- c ^x3\n\npara\n", &[("x2", "  - b ^x2\n"), ("x3", "- c ^x3\n")]),
        (
            "# H\n\n- a ^x1\n  - b ^x2\n    - c ^x3\n  - d ^x4\n- e ^x5\n\n## H2\n\n- f ^x6\n",
            &[
                ("x1", "- a ^x1\n"),
                ("x2", "  - b ^x2\n"),
                ("x3", "    - c ^x3\n"),
                ("x4", "  - d ^x4\n"),
                ("x5", "- e ^x5\n"),
                ("x6", "- f ^x6\n"),
            ],
        ),
        (
            "- parent ^abc\n  - child\n  - child2 ^c2\n- next ^n1\n\npara ^p1\n",
            &[("abc", "- parent ^abc\n"), ("c2", "  - child2 ^c2\n"), ("n1", "- next ^n1\n"), ("p1", "para ^p1\n")],
        ),
        ("- a ^x1\n", &[("x1", "- a ^x1\n")]),
        ("- a ^x1", &[("x1", "- a ^x1")]),
        ("- a\n- b ^x2\n", &[("x2", "- b ^x2\n")]),
        ("- a ^x1\n- b ^x2\n", &[("x1", "- a ^x1\n"), ("x2", "- b ^x2\n")]),
        ("- a\n  - b\n- c ^x3\n", &[("x3", "- c ^x3\n")]),
        ("- a ^x1\n\n- b ^x2\n", &[("x1", "- a ^x1\n"), ("x2", "- b ^x2\n")]),
        (
            "1. a ^x1\n2. b ^x2\n   - c ^x3\n3. d ^x4\n",
            &[("x1", "1. a ^x1\n"), ("x2", "2. b ^x2\n"), ("x3", "   - c ^x3\n"), ("x4", "3. d ^x4\n")],
        ),
        ("- [ ] task ^x1\n- [x] done ^x2\n", &[("x1", "- [ ] task ^x1\n"), ("x2", "- [x] done ^x2\n")]),
        (
            "- a\n  cont ^x1\n- b\n  cont\n  more ^x2\n",
            &[("x1", "- a\n  cont ^x1\n"), ("x2", "- b\n  cont\n  more ^x2\n")],
        ),
        ("> - a ^x1\n> - b ^x2\n", &[("x1", "> - a ^x1\n"), ("x2", "> - b ^x2\n")]),
        (
            "para one ^p1\n\npara two\nsecond line ^p2\n",
            &[("p1", "para one ^p1\n"), ("p2", "para two\nsecond line ^p2\n")],
        ),
        (
            "- a ^x1\r\n  - b ^x2\r\n- c ^x3\r\n",
            &[("x1", "- a ^x1\r\n"), ("x2", "  - b ^x2\r\n"), ("x3", "- c ^x3\r\n")],
        ),
        (
            "> - a\n>   cont ^p1\n>   - child ^p2  \n\nend\n",
            &[("p1", "> - a\n>   cont ^p1\n"), ("p2", ">   - child ^p2  \n")],
        ),
        ("> - a ^a\n>\n> - b ^b\n", &[("a", "> - a ^a\n"), ("b", "> - b ^b\n")]),
        ("- - nested ^id\n", &[("id", "- - nested ^id\n")]),
        (
            "- item ^item\n  > quote\n\nparagraph ^p\n# Heading ^h\n",
            &[("item", "- item ^item\n"), ("p", "paragraph ^p\n")],
        ),
    ];
    for (text, expected) in cases {
        let parsed = blocks(text);
        let actual: Vec<_> = parsed
            .iter()
            .filter_map(|block| {
                let id = block.id.as_deref()?;
                assert!(id_edit(text, block, "zz").is_empty(), "{text:?}: {block:?}");
                Some((id, text.get(block.own.clone()).unwrap()))
            })
            .collect();
        assert_eq!(&actual, expected, "{text:?}");
    }
}

#[test]
fn an_item_containing_only_a_same_line_child_has_no_own_text_to_edit() {
    let text = "- - nested ^id\n";
    let parsed = blocks(text);
    assert_eq!(parsed.len(), 2);
    assert!(parsed[0].own.is_empty());
    assert!(id_edit(text, &parsed[0], "parent").is_empty());
    assert_eq!(parsed[1].parent, Some(0));
    assert_eq!(parsed[1].id.as_deref(), Some("id"));
}

#[test]
fn ids_in_the_middle_of_own_text_have_no_span() {
    for text in
        ["paragraph ^no\ncontinues\n", "- item ^no\n  continuation\n\n- sibling\n", "> - item ^no\n>   continuation\n"]
    {
        assert!(!syntax(text).spans.iter().any(|span| span.kind == SpanKind::BlockId), "{text:?}");
    }
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound as u64) as usize
    }
}

struct Note {
    text: String,
    newline: &'static str,
    ids: Vec<(String, Range<usize>)>,
}

impl Note {
    fn end(&mut self, start: usize, rng: &mut Rng) {
        if rng.below(2) == 0 {
            let id = format!("id-{}", self.ids.len());
            assert!(write!(self.text, " ^{id}").is_ok());
            self.ids.push((id, start..self.text.len() + self.newline.len()));
        }
        self.text.push_str(self.newline);
    }

    fn list(&mut self, rng: &mut Rng, quote: &str, indent: usize, depth: usize) {
        for item in 0..1 + rng.below(3) {
            if item > 0 && quote.is_empty() && rng.below(3) == 0 {
                self.text.push_str(self.newline);
            }
            let start = self.text.len();
            let marker = ["- ", "* ", "+ ", "1. "].get(rng.below(4)).copied().unwrap_or("- ");
            let task = ["", "", "[ ] ", "[x] "].get(rng.below(4)).copied().unwrap_or_default();
            let child_indent = indent + marker.len();
            assert!(write!(self.text, "{quote}{:indent$}{marker}{task}item", "").is_ok());
            for _ in 0..rng.below(3) {
                assert!(write!(self.text, "{}{quote}{:child_indent$}continuation", self.newline, "").is_ok());
            }
            self.end(start, rng);
            if depth < 4 && rng.below(2) == 0 {
                self.list(rng, quote, child_indent, depth + 1);
            }
        }
    }
}

fn generated_note(rng: &mut Rng) -> Note {
    let mut note =
        Note { text: String::new(), newline: if rng.below(4) == 0 { "\r\n" } else { "\n" }, ids: Vec::new() };
    for section in 0..2 + rng.below(3) {
        let newline = note.newline;
        assert!(write!(note.text, "## Section {section}{newline}{newline}").is_ok());
        let start = note.text.len();
        note.text.push_str("Paragraph");
        for _ in 0..rng.below(3) {
            assert!(write!(note.text, "{newline}paragraph continues").is_ok());
        }
        note.end(start, rng);
        note.text.push_str(newline);
        let quote = if rng.below(3) == 0 { "> " } else { "" };
        note.list(rng, quote, 0, 1);
        note.text.push_str(newline);
        if rng.below(4) == 0 {
            assert!(write!(note.text, "> a quote{newline}> on two lines{newline}{newline}").is_ok());
        }
    }
    note
}

#[test]
fn generated_ids_read_and_write_on_exactly_their_own_blocks() {
    let mut rng = Rng(0xd23a_731d_c03c_270b);
    for case in 0..2_000 {
        let Note { text, ids, .. } = generated_note(&mut rng);
        let parsed = blocks(&text);
        let actual: Vec<_> = parsed.iter().filter_map(|block| Some((block.id.clone()?, block.own.clone()))).collect();
        assert_eq!(actual, ids, "case {case}: {text:?}");
        for (index, block) in parsed.iter().enumerate().filter(|(_, block)| block.id.is_none()) {
            if matches!(block.kind, BlockKind::Heading(_) | BlockKind::Rule | BlockKind::FrontMatter | BlockKind::Other)
            {
                continue;
            }
            let edit = id_edit(&text, block, "new");
            let edited = edit.apply(&text).unwrap();
            let actual: Vec<_> = blocks(&edited)
                .into_iter()
                .filter_map(|block| Some((block.id?, block.kind, block.own.start)))
                .collect();
            let expected: Vec<_> = parsed
                .iter()
                .enumerate()
                .filter_map(|(i, b)| {
                    let id = if i == index { "new" } else { b.id.as_deref()? };
                    let shift = if b.own.start >= edit.range.start && i != index { edit.text.len() } else { 0 };
                    Some((id.to_owned(), b.kind, b.own.start + shift))
                })
                .collect();
            assert_eq!(actual, expected, "case {case}: {block:?} in {text:?}, edited to {edited:?}");
        }
    }
}

fn check(cache: &mut SyntaxCache, bounded: &mut SyntaxCache, text: &str) {
    let expected = syntax(text);
    assert_eq!(cache.update(text), &expected, "cache differs for {text:?}");
    assert_eq!(bounded.try_update(text, usize::MAX), Some(&expected), "bounded cache differs for {text:?}");
}

#[test]
fn both_cache_reads_match_after_edits_to_generated_notes() {
    let mut notes = Rng(0xd23a_731d_c03c_270b);
    let mut edits = Rng(0x5eed_1234_9abc_def0);
    for _ in 0..2_000 {
        let Note { mut text, newline, .. } = generated_note(&mut notes);
        let mut cache = SyntaxCache::new();
        let mut bounded = SyntaxCache::new();
        check(&mut cache, &mut bounded, &text);
        let at = edits.below(text.len());
        if edits.below(2) == 0 {
            text.insert(at, ['é', 'x', '>', '#', ' ', '^'][edits.below(6)]);
        } else {
            text.remove(at);
        }
        check(&mut cache, &mut bounded, &text);
        let boundaries: Vec<_> = text.char_indices().map(|(i, _)| i).collect();
        text.insert_str(boundaries[edits.below(boundaries.len())], newline);
        check(&mut cache, &mut bounded, &text);
        let blank = newline.repeat(2);
        let blanks: Vec<_> = text.match_indices(&blank).map(|(i, _)| i).collect();
        if !blanks.is_empty() && edits.below(2) == 0 {
            let at = blanks[edits.below(blanks.len())];
            text.replace_range(at..at + newline.len(), "");
        } else {
            let starts: Vec<_> = text.match_indices('\n').map(|(i, _)| i + 1).collect();
            text.insert_str(starts[edits.below(starts.len())], newline);
        }
        check(&mut cache, &mut bounded, &text);
    }
}

#[test]
fn editing_the_next_line_adds_and_removes_ids() {
    let mut cache = SyntaxCache::new();
    let mut bounded = SyntaxCache::new();
    for (text, has_id) in [
        ("# H\n\n- a ^id\n  continuation\n\nlast\n", false),
        ("# H\n\n- a ^id\n\n  continuation\n\nlast\n", true),
        ("# H\n\n- a ^id\n  continuation\n\nlast\n", false),
        ("# H\n\n- a ^id\n# Heading\n\nlast\n", true),
        ("# H\n\n- a ^id\nHeading\n\nlast\n", false),
    ] {
        check(&mut cache, &mut bounded, text);
        assert_eq!(cache.syntax().spans.iter().any(|span| span.kind == SpanKind::BlockId), has_id, "{text:?}");
    }
}
