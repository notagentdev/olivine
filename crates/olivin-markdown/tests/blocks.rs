use olivin_markdown::{BlockKind, block_at, block_by_id, blocks, crumbs, id_edit, section};

#[test]
fn heading_path_disambiguates_repeated_unicode_headings() {
    let text = "# A\r\n## Café: 東京\r\nfirst\r\n# B\r\n## Café: 東京\r\nsecond\r\n";
    let parsed = blocks(text);
    let second = section(text, &parsed, "b#CAFÉ 東京").unwrap();
    assert_eq!(text.get(parsed[second].whole.clone()), Some("## Café: 東京\r\nsecond\r\n"));
}

#[test]
fn code_id_preserves_crlf_and_the_following_paragraph() {
    let text = "```\r\n🌱\r\n```\r\n\r\nnext";
    let edited = id_edit(text, &blocks(text)[0], "code-1").apply(text).unwrap();
    assert_eq!(edited, "```\r\n🌱\r\n```\r\n\r\n^code-1\r\n\r\nnext");
    let parsed = blocks(&edited);
    assert_eq!(parsed[block_by_id(&parsed, "code-1").unwrap()].kind, BlockKind::Code);
}

#[test]
fn breadcrumbs_decode_entities_once() {
    let text = "# A &amp; B\n\nbody";
    let parsed = blocks(text);
    assert_eq!(crumbs(text, &parsed, 1), ["A & B"]);
}

#[test]
fn sections_items_and_ids() {
    let text = "# A\n\n## B\n\n- one\n  - two ^id\n    - three\n\nend\n";
    let parsed = blocks(text);
    let b = section(text, &parsed, "a#b").unwrap();
    assert_eq!(parsed[b].kind, BlockKind::Heading(2));
    let two = block_by_id(&parsed, "ID").unwrap();
    assert_eq!(parsed[two].kind, BlockKind::ListItem);
    assert_eq!(block_at(&parsed, text.find("two").unwrap()), Some(two));
    let three = block_at(&parsed, text.find("three").unwrap()).unwrap();
    assert_eq!(crumbs(text, &parsed, three), ["A", "B", "one", "two"]);
}

#[test]
fn all_kinds() {
    let text = "---\na: b\n---\n# H\n## Sub\nparagraph\n\n- first\n  continuation\n  - second\n    - third\n\n  paragraph inside\n\n> quote\n\n> [!note] title\n> text\n\n```\ncode\n```\n\n| a |\n|---|\n| b |\n\n$$\nx\n$$\n\n***\n";
    let parsed = blocks(text);
    let kinds: Vec<_> = parsed.iter().map(|b| b.kind).collect();
    assert_eq!(
        kinds,
        [
            BlockKind::FrontMatter,
            BlockKind::Heading(1),
            BlockKind::Heading(2),
            BlockKind::Paragraph,
            BlockKind::ListItem,
            BlockKind::ListItem,
            BlockKind::ListItem,
            BlockKind::Paragraph,
            BlockKind::Quote,
            BlockKind::Callout,
            BlockKind::Code,
            BlockKind::Table,
            BlockKind::Math,
            BlockKind::Rule
        ],
        "{parsed:?}"
    );
}

#[test]
fn ranges_and_parents() {
    let text = "# A\n\n## B\n\n- one\n  continuation\n  - two\n    - three\n\n  paragraph\n\n## C\nend\n";
    let parsed = blocks(text);
    let rendered: Vec<_> = parsed
        .iter()
        .map(|b| (b.kind, text.get(b.own.clone()).unwrap(), text.get(b.whole.clone()).unwrap(), b.parent))
        .collect();
    assert_eq!(
        rendered,
        [
            (BlockKind::Heading(1), "# A\n", text, None),
            (
                BlockKind::Heading(2),
                "## B\n",
                "## B\n\n- one\n  continuation\n  - two\n    - three\n\n  paragraph\n",
                Some(0)
            ),
            (
                BlockKind::ListItem,
                "- one\n  continuation\n",
                "- one\n  continuation\n  - two\n    - three\n\n  paragraph\n",
                Some(1)
            ),
            (BlockKind::ListItem, "  - two\n", "  - two\n    - three\n", Some(2)),
            (BlockKind::ListItem, "    - three\n", "    - three\n", Some(3)),
            (BlockKind::Paragraph, "  paragraph\n", "  paragraph\n", Some(2)),
            (BlockKind::Heading(2), "## C\n", "## C\nend\n", Some(0)),
            (BlockKind::Paragraph, "end\n", "end\n", Some(6)),
        ]
    );
}

#[test]
fn exact_blocks_for_small_notes() {
    use BlockKind::*;
    type Expected<'a> = (BlockKind, &'a str, &'a str, Option<usize>, Option<&'a str>);
    let cases: &[(&str, &[Expected<'_>])] = &[
        ("---\na: b\n---\n", &[(FrontMatter, "---\na: b\n---\n", "---\na: b\n---\n", None, None)]),
        ("words ^id\n", &[(Paragraph, "words ^id\n", "words ^id\n", None, Some("id"))]),
        ("***\n", &[(Rule, "***\n", "***\n", None, None)]),
        ("<div>html</div>\n", &[(Other, "<div>html</div>\n", "<div>html</div>\n", None, None)]),
        ("> quote\n\n^q\n", &[(Quote, "> quote\n", "> quote\n\n^q\n", None, Some("q"))]),
        (
            "> [!note] title\n> text\n",
            &[(Callout, "> [!note] title\n> text\n", "> [!note] title\n> text\n", None, None)],
        ),
        (
            "```\none\n\ntwo\n```\n\n^c\n",
            &[(Code, "```\none\n\ntwo\n```\n", "```\none\n\ntwo\n```\n\n^c\n", None, Some("c"))],
        ),
        (
            "| a |\n|---|\n| b |\n\n^t\n",
            &[(Table, "| a |\n|---|\n| b |\n", "| a |\n|---|\n| b |\n\n^t\n", None, Some("t"))],
        ),
        ("$$\nx\n$$\n", &[(Math, "$$\nx\n$$\n", "$$\nx\n$$\n", None, None)]),
        (
            "- a ^a\n  - b ^b\n    - c ^c\n",
            &[
                (ListItem, "- a ^a\n", "- a ^a\n  - b ^b\n    - c ^c\n", None, Some("a")),
                (ListItem, "  - b ^b\n", "  - b ^b\n    - c ^c\n", Some(0), Some("b")),
                (ListItem, "    - c ^c\n", "    - c ^c\n", Some(1), Some("c")),
            ],
        ),
        (
            "- a\n  continuation\n\n  paragraph\n",
            &[
                (ListItem, "- a\n  continuation\n", "- a\n  continuation\n\n  paragraph\n", None, None),
                (Paragraph, "  paragraph\n", "  paragraph\n", Some(0), None),
            ],
        ),
        (
            "# A\n\n## B\n\n### C\n\ntext\n\n## D\n\n",
            &[
                (Heading(1), "# A\n", "# A\n\n## B\n\n### C\n\ntext\n\n## D\n", None, None),
                (Heading(2), "## B\n", "## B\n\n### C\n\ntext\n", Some(0), None),
                (Heading(3), "### C\n", "### C\n\ntext\n", Some(1), None),
                (Paragraph, "text\n", "text\n", Some(2), None),
                (Heading(2), "## D\n", "## D\n", Some(0), None),
            ],
        ),
        (
            "# A\r\n\r\ntext\r\n\r\n",
            &[
                (Heading(1), "# A\r\n", "# A\r\n\r\ntext\r\n", None, None),
                (Paragraph, "text\r\n", "text\r\n", Some(0), None),
            ],
        ),
    ];
    for (text, expected) in cases {
        let actual: Vec<_> = blocks(text)
            .iter()
            .map(|b| {
                (
                    b.kind,
                    text.get(b.own.clone()).unwrap(),
                    text.get(b.whole.clone()).unwrap(),
                    b.parent,
                    b.id.as_deref().map(str::to_owned),
                )
            })
            .collect();
        let expected: Vec<_> = expected
            .iter()
            .map(|(kind, own, whole, parent, id)| (*kind, *own, *whole, *parent, id.map(str::to_owned)))
            .collect();
        assert_eq!(actual, expected, "{text:?}");
    }
}

#[test]
fn list_context_and_offsets() {
    let text =
        "# Heading\n\n- first\n  continuation\n\n  ```\n  code\n  ```\n\n  - nested\n\n- next\n\nparagraph\n\nlast\n";
    let parsed = blocks(text);
    let first = block_at(&parsed, text.find("first").unwrap()).unwrap();
    let continuation = block_at(&parsed, text.find("continuation").unwrap()).unwrap();
    let code = block_at(&parsed, text.find("code").unwrap()).unwrap();
    let nested = block_at(&parsed, text.find("nested").unwrap()).unwrap();
    assert_eq!(first, continuation);
    assert_eq!(parsed[code].kind, BlockKind::Code);
    assert_eq!(parsed[code].parent, Some(first));
    assert_eq!(parsed[nested].parent, Some(first));
    assert_eq!(block_at(&parsed, text.find("\n\n- next").unwrap() + 1), section(text, &parsed, "Heading"));
    assert_eq!(block_at(&parsed, text.find("\n\nlast").unwrap() + 1), section(text, &parsed, "Heading"));
}

#[test]
fn adjoining_fences_are_separate_blocks() {
    let text = "```\none\n```\n```\ntwo\n```\n";
    let parsed = blocks(text);
    assert_eq!(parsed.len(), 2, "{parsed:?}");
}

#[test]
fn ids_at_line_ends_only_and_sections_stop_at_siblings() {
    let text = "# Top\n## One\nparagraph ^yes\n\nnot ^middle here\n### Deep\ntext\n## Two\nend";
    let parsed = blocks(text);
    assert!(block_by_id(&parsed, "YES").is_some());
    assert!(block_by_id(&parsed, "middle").is_none());
    let one = section(text, &parsed, "one").unwrap();
    let deep = section(text, &parsed, "one#deep").unwrap();
    let two = section(text, &parsed, "two").unwrap();
    assert!(parsed[one].whole.contains(&parsed[deep].own.start));
    assert_eq!(parsed[one].whole.end, parsed[two].own.start);
    assert_eq!(parsed[two].whole.end, text.len());
}

#[test]
fn code_with_blank_line_is_one_block() {
    let text = "```\none\n\ntwo\n```\n";
    let parsed = blocks(text);
    assert_eq!(parsed.len(), 1, "{parsed:?}");
    assert_eq!(parsed[0].kind, BlockKind::Code);
    assert_eq!(text.get(parsed[0].whole.clone()), Some(text));
}

#[test]
fn heading_paths_and_structured_ids() {
    let text = "# A **bold** [[Note|shown]]\n\n## Child\n\n> quote\n\n^Q\n\n```\ncode\n```\n\n^C\n\n| x |\n|---|\n| y |\n\n^T\n";
    let parsed = blocks(text);
    assert!(section(text, &parsed, "a bold shown#child").is_some());
    assert!(section(text, &parsed, "missing").is_none());
    for (id, kind) in [("q", BlockKind::Quote), ("c", BlockKind::Code), ("t", BlockKind::Table)] {
        let block = &parsed[block_by_id(&parsed, id).unwrap()];
        assert_eq!(block.kind, kind);
        assert!(text.get(block.whole.clone()).unwrap().contains(&format!("^{id}").to_uppercase()));
        assert!(id_edit(text, block, "other").is_empty());
    }
}

#[test]
#[ignore = "benchmark"]
fn benchmark_blocks() {
    let text = "# Heading\n\n- item\n  - nested\nparagraph\n".repeat(1000);
    let start = std::time::Instant::now();
    let _ = blocks(&text);
    eprintln!("blocks: {:?}", start.elapsed());
    let syntax = olivin_markdown::syntax(&text);
    let start = std::time::Instant::now();
    let _ = olivin_markdown::blocks_of(&text, &syntax);
    eprintln!("blocks_of: {:?}", start.elapsed());
}

#[test]
fn generated_ranges_are_nested_and_disjoint() {
    let choices = [
        "# title\n",
        "## subtitle\n",
        "text\n",
        "\n",
        "- item\n",
        "  - nested\n",
        "> quote\n",
        "---\n",
        "```\n",
        "    code\n",
    ];
    let mut state = 0x1234_5678_u32;
    for _ in 0..1000 {
        let mut text = String::new();
        for _ in 0..40 {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            text.push_str(choices.get(state as usize % choices.len()).unwrap());
        }
        let parsed = blocks(&text);
        for (index, block) in parsed.iter().enumerate() {
            assert!(block.whole.start <= block.own.start && block.own.end <= block.whole.end, "{text:?} {parsed:?}");
            if let Some(parent) = block.parent {
                assert!(parent < index, "{text:?} {parsed:?}");
                let parent = &parsed[parent];
                assert!(
                    parent.whole.start <= block.whole.start && block.whole.end <= parent.whole.end,
                    "{text:?} {parsed:?}"
                );
            }
            if let Some(previous) = index.checked_sub(1).and_then(|i| parsed.get(i)) {
                assert!(previous.own.end <= block.own.start, "{text:?} {parsed:?}");
            }
        }
    }
}

#[test]
fn edits_round_trip() {
    for text in [
        "paragraph\n",
        "- parent\n  - child\n",
        "> quote\n",
        "> [!note] title\n> body\n",
        "```\ncode\n```\n",
        "| a |\n|---|\n| b |\n",
        "$$\nx\n$$\n",
    ] {
        let original = blocks(text);
        let block = original.first().unwrap();
        let edited = id_edit(text, block, "abc").apply(text).unwrap();
        let result = blocks(&edited);
        assert!(block_by_id(&result, "abc").is_some(), "{edited:?} {result:?}");
    }
    for text in ["---\na: b\n---\n", "***\n", "# heading\n", "<div>html</div>\n"] {
        let parsed = blocks(text);
        assert!(id_edit(text, parsed.first().unwrap(), "abc").is_empty(), "{text:?}");
    }
}

#[test]
fn section_and_crumbs_reuse_syntax() {
    let text = "# A\n## B\n- one\n  - two\n";
    let parsed = olivin_markdown::syntax(text);
    let blocks = olivin_markdown::blocks_of(text, &parsed);
    let section = section(text, &blocks, "a#b");
    assert_eq!(olivin_markdown::section_of(text, &parsed, &blocks, "a#b"), section);
    let index = blocks.len() - 1;
    assert_eq!(olivin_markdown::crumbs_of(text, &parsed, &blocks, index), crumbs(text, &blocks, index));
}
