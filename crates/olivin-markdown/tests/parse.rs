//! The behaviour `docs/contracts.md` asks for, input by input.

use std::ops::Range;

use olivin_core::{Heading, Link, LinkKind, ParsedNote};
use olivin_markdown::parse;

fn at(text: &str, needle: &str) -> usize {
    match text.find(needle) {
        Some(offset) => offset,
        None => panic!("{needle:?} is not in {text:?}"),
    }
}

fn span(text: &str, needle: &str) -> Range<usize> {
    let start = at(text, needle);
    start..start + needle.len()
}

fn h(level: u8, text: &str, offset: usize) -> Heading {
    Heading { level, text: text.to_string(), offset }
}

fn w(source: &str, target: &str, heading: Option<&str>, alias: Option<&str>, embed: bool) -> Link {
    link(LinkKind::Wiki, source, source, target, heading, alias, embed)
}

fn m(source: &str, target: &str, heading: Option<&str>, alias: Option<&str>, embed: bool) -> Link {
    link(LinkKind::Markdown, source, source, target, heading, alias, embed)
}

/// A link whose note text is longer than the link syntax; `w` and `m` cover the common case.
fn link(
    kind: LinkKind,
    note: &str,
    source: &str,
    target: &str,
    heading: Option<&str>,
    alias: Option<&str>,
    embed: bool,
) -> Link {
    Link {
        kind,
        target: target.to_string(),
        heading: heading.map(str::to_string),
        alias: alias.map(str::to_string),
        embed,
        range: span(note, source),
    }
}

fn parsed(
    title: Option<&str>,
    aliases: &[&str],
    tags: &[&str],
    links: Vec<Link>,
    headings: Vec<Heading>,
) -> ParsedNote {
    ParsedNote {
        title: title.map(str::to_string),
        aliases: aliases.iter().map(|s| s.to_string()).collect(),
        tags: tags.iter().map(|s| s.to_string()).collect(),
        links,
        headings,
    }
}

#[test]
fn table_of_small_inputs() {
    let cases: Vec<(&str, ParsedNote)> = vec![
        ("", parsed(None, &[], &[], vec![], vec![])),
        ("---", parsed(None, &[], &[], vec![], vec![])),
        ("---\ntitle: x\n", parsed(None, &[], &[], vec![], vec![])),
        ("# Title", parsed(Some("Title"), &[], &[], vec![], vec![h(1, "Title", 0)])),
        ("## Closing ##", parsed(None, &[], &[], vec![], vec![h(2, "Closing", 0)])),
        ("#", parsed(None, &[], &[], vec![], vec![])),
        ("####### seven", parsed(None, &[], &[], vec![], vec![])),
        ("#nospace", parsed(None, &[], &["nospace"], vec![], vec![])),
        (
            "# Heading with #tag",
            parsed(Some("Heading with #tag"), &[], &["tag"], vec![], vec![h(1, "Heading with #tag", 0)]),
        ),
        ("text #tag and #2024-plan and #a/b and #123", parsed(None, &[], &["tag", "2024-plan", "a/b"], vec![], vec![])),
        ("(#tag) #tag", parsed(None, &[], &["tag"], vec![], vec![])),
        ("`#notag` #tag", parsed(None, &[], &["tag"], vec![], vec![])),
        ("[[Note]]", parsed(None, &[], &[], vec![w("[[Note]]", "Note", None, None, false)], vec![])),
        (
            "[[Note|Alias]]",
            parsed(None, &[], &[], vec![w("[[Note|Alias]]", "Note", None, Some("Alias"), false)], vec![]),
        ),
        (
            "[[Note#Section]]",
            parsed(None, &[], &[], vec![w("[[Note#Section]]", "Note", Some("Section"), None, false)], vec![]),
        ),
        (
            "[[ Note #Section | Alias ]]",
            parsed(
                None,
                &[],
                &[],
                vec![w("[[ Note #Section | Alias ]]", "Note", Some("Section"), Some("Alias"), false)],
                vec![],
            ),
        ),
        ("[[#Heading]]", parsed(None, &[], &[], vec![w("[[#Heading]]", "", Some("Heading"), None, false)], vec![])),
        ("![[image.png]]", parsed(None, &[], &[], vec![w("![[image.png]]", "image.png", None, None, true)], vec![])),
        (
            "[[a]] and [[b]]",
            parsed(
                None,
                &[],
                &[],
                vec![
                    link(LinkKind::Wiki, "[[a]] and [[b]]", "[[a]]", "a", None, None, false),
                    link(LinkKind::Wiki, "[[a]] and [[b]]", "[[b]]", "b", None, None, false),
                ],
                vec![],
            ),
        ),
        ("[[]]", parsed(None, &[], &[], vec![], vec![])),
        ("[[|]]", parsed(None, &[], &[], vec![], vec![])),
        (
            "[text](note.md)",
            parsed(None, &[], &[], vec![m("[text](note.md)", "note.md", None, Some("text"), false)], vec![]),
        ),
        (
            "![alt](pic.png)",
            parsed(None, &[], &[], vec![m("![alt](pic.png)", "pic.png", None, Some("alt"), true)], vec![]),
        ),
        (
            "[t](note.md#sec)",
            parsed(None, &[], &[], vec![m("[t](note.md#sec)", "note.md", Some("sec"), Some("t"), false)], vec![]),
        ),
        ("[t](#anchor)", parsed(None, &[], &[], vec![m("[t](#anchor)", "", Some("anchor"), Some("t"), false)], vec![])),
        (
            "[t](<my note.md>)",
            parsed(None, &[], &[], vec![m("[t](<my note.md>)", "my note.md", None, Some("t"), false)], vec![]),
        ),
        (
            "[t](a.md \"a title\")",
            parsed(None, &[], &[], vec![m("[t](a.md \"a title\")", "a.md", None, Some("t"), false)], vec![]),
        ),
        (
            "[t](some%20note.md)",
            parsed(None, &[], &[], vec![m("[t](some%20note.md)", "some note.md", None, Some("t"), false)], vec![]),
        ),
        ("[t](https://example.com/a)", parsed(None, &[], &[], vec![], vec![])),
        ("[t](mailto:a@b.c)", parsed(None, &[], &[], vec![], vec![])),
        // A picture may be a file with a full path of Windows; a link there stays out of the vault's links.
        (
            "![t](C:/plots/a.png)",
            parsed(None, &[], &[], vec![m("![t](C:/plots/a.png)", "C:/plots/a.png", None, Some("t"), true)], vec![]),
        ),
        ("[t](C:/plots/a.md)", parsed(None, &[], &[], vec![], vec![])),
        ("![t](data:image/png;base64,AA)", parsed(None, &[], &[], vec![], vec![])),
        ("[t](./a.md)", parsed(None, &[], &[], vec![m("[t](./a.md)", "./a.md", None, Some("t"), false)], vec![])),
        ("[a](", parsed(None, &[], &[], vec![], vec![])),
        ("[]( ", parsed(None, &[], &[], vec![], vec![])),
        (
            "`[[no]]` [yes](a.md)",
            parsed(
                None,
                &[],
                &[],
                vec![link(LinkKind::Markdown, "`[[no]]` [yes](a.md)", "[yes](a.md)", "a.md", None, Some("yes"), false)],
                vec![],
            ),
        ),
        ("``a ` [[no]]``", parsed(None, &[], &[], vec![], vec![])),
        (
            "```\n[[no]]\n# no\n```\n[[yes]]",
            parsed(
                None,
                &[],
                &[],
                vec![link(LinkKind::Wiki, "```\n[[no]]\n# no\n```\n[[yes]]", "[[yes]]", "yes", None, None, false)],
                vec![],
            ),
        ),
        ("~~~\n[[no]]\n~~~\n", parsed(None, &[], &[], vec![], vec![])),
        ("```\nunclosed [[no]]\n# no\n", parsed(None, &[], &[], vec![], vec![])),
        ("---\ntitle: My Note\naliases:\n  - First\n  - 'Second'\ntags: [alpha, \"#beta\"]\n---\n# Heading\n", {
            let text =
                "---\ntitle: My Note\naliases:\n  - First\n  - 'Second'\ntags: [alpha, \"#beta\"]\n---\n# Heading\n";
            parsed(
                Some("My Note"),
                &["First", "Second"],
                &["alpha", "beta"],
                vec![],
                vec![h(1, "Heading", at(text, "# Heading"))],
            )
        }),
        (
            "---\ntags: a b, #c\nalias: Other\n---\nbody #body",
            parsed(None, &["Other"], &["a", "b", "c", "body"], vec![], vec![]),
        ),
        ("---\ntags:\n  - one\n  - two\n  - one\n---\n", parsed(None, &[], &["one", "two"], vec![], vec![])),
        ("---\n# not a heading\n[[no]]\ntags: [t]\n---\n", parsed(None, &[], &["t"], vec![], vec![])),
        ("---\ntitle: From Matter\n---\n# First\n# Second", {
            let text = "---\ntitle: From Matter\n---\n# First\n# Second";
            parsed(
                Some("From Matter"),
                &[],
                &[],
                vec![],
                vec![h(1, "First", at(text, "# First")), h(1, "Second", at(text, "# Second"))],
            )
        }),
        ("### three\n# one\n# two", {
            let text = "### three\n# one\n# two";
            parsed(
                Some("one"),
                &[],
                &[],
                vec![],
                vec![h(3, "three", 0), h(1, "one", at(text, "# one")), h(1, "two", at(text, "# two"))],
            )
        }),
        ("#\tTabbed", parsed(Some("Tabbed"), &[], &[], vec![], vec![h(1, "Tabbed", 0)])),
        ("# Heading #real", parsed(Some("Heading #real"), &[], &["real"], vec![], vec![h(1, "Heading #real", 0)])),
        ("# Heading #2024", parsed(Some("Heading #2024"), &[], &[], vec![], vec![h(1, "Heading #2024", 0)])),
    ];

    for (text, expected) in cases {
        assert_eq!(parse(text), expected, "input {text:?}");
    }
}

#[test]
fn wiki_embeds_keep_aliases_and_local_fragments() {
    for (source, target, heading, alias) in [
        ("![[图.png|300x200]]", "图.png", None, Some("300x200")),
        ("![[书#章节]]", "书", Some("章节"), None),
        ("![[ 书 # ^a-2 | 📚 ]]", "书", Some("^a-2"), Some("📚")),
        ("![[#本页]]", "", Some("本页"), None),
        ("![[#^local|这里]]", "", Some("^local"), Some("这里")),
    ] {
        assert_eq!(parse(source).links, [w(source, target, heading, alias, true)]);
    }
}

#[test]
fn markdown_embeds_split_fragments_before_decoding_literal_hashes() {
    let source = r#"![图 [1]](<%E4%B9%A6%23 1.png#Part A> "title")"#;
    assert_eq!(parse(source).links, [m(source, "书# 1.png", Some("Part A"), Some("图 [1]"), true)]);
    let local = "![](#^here)";
    assert_eq!(parse(local).links, [m(local, "", Some("^here"), None, true)]);
    assert!(parse("![remote](<git+ssh://server/a b>)").links.is_empty());
}

#[test]
fn escaped_closing_brackets_do_not_end_a_markdown_link() {
    let source = r"[a\]b](doc\).md)";
    assert_eq!(parse(source).links, [m(source, r"doc\).md", None, Some(r"a\]b"), false)]);
}

#[test]
fn shorter_or_mismatched_fences_do_not_reveal_links() {
    let text = "````md\r\n```\r\n![[hidden]]\r\n~~~~\r\n[x](y)\r\n```` tail\r\n# hidden #tag\r\n`````\r\n[[shown]]";
    let visible = link(LinkKind::Wiki, text, "[[shown]]", "shown", None, None, false);
    assert_eq!(parse(text), parsed(None, &[], &[], vec![visible], vec![]));
}

#[test]
fn unterminated_front_matter_cannot_override_the_body_title() {
    let text = "---\r\ntitle: wrong\r\naliases: [bad\r\n# C# 与 😀 ###  \r\n[[书]] #记";
    let visible = link(LinkKind::Wiki, text, "[[书]]", "书", None, None, false);
    let heading = h(1, "C# 与 😀", at(text, "# C#"));
    assert_eq!(parse(text), parsed(Some("C# 与 😀"), &[], &["记"], vec![visible], vec![heading]));
}

#[test]
fn offsets_are_byte_offsets_of_the_original_text() {
    let text = "äöü [[Note]]";
    let note = parse(text);
    let link = note.links.first().unwrap();
    assert_eq!(link.range, 7..15);
    assert_eq!(text.get(link.range.clone()), Some("[[Note]]"));

    let text = "😀 ![[pic.png]]";
    let note = parse(text);
    let link = note.links.first().unwrap();
    assert_eq!(link.range, 5..17);
    assert_eq!(text.get(link.range.clone()), Some("![[pic.png]]"));

    let text = "## Überschrift 中文";
    let note = parse(text);
    let heading = note.headings.first().unwrap();
    assert_eq!(heading.offset, 0);
    assert_eq!(heading.text, "Überschrift 中文");
    assert_eq!(note.title, None);

    let text = "eins\r\n[[zwei]]\r\n# drei\r\n";
    let note = parse(text);
    let link = note.links.first().unwrap();
    assert_eq!(link.range, 6..14);
    assert_eq!(text.get(link.range.clone()), Some("[[zwei]]"));
    let heading = note.headings.first().unwrap();
    assert_eq!(heading.offset, 16);
    assert_eq!(text.get(heading.offset..), Some("# drei\r\n"));
}

/// The parts of a link, borrowed from the note text.
type Parts<'a> = (LinkKind, &'a str, Option<&'a str>, Option<&'a str>, bool);
/// The parts of a link, owned.
type Shape = (LinkKind, String, Option<String>, Option<String>, bool);

const SAMPLE: &str = "\
---
title: Sample note
aliases: [\"Sample\", 'Beispiel']
tags: [alpha, \"#beta\"]
---
# Sample note

A paragraph with [[Note A]] and [[folder/Note B#Section|the B note]], plus
![[image.png]], an inline `[[not a link]]` code span and `#notatag`.

Eine Übersicht: [[Übersicht|die Übersicht]], 中文 and 😀.

## Sub heading ##

A [markdown link](other.md), an ![embed](pic.png) and
[with title](<my note.md> \"a title\"), plus an [url](https://example.com/x) that
is not a link. Percent: [pct](some%20note.md).

#alpha #2024-plan #123

```rust
# not a heading
[[not a link]] #notatag
```

~~~~
[[not a link either]]
#notatag
~~~~

#### Deeper

[[#Local heading]], [[Note#^block-id|alias]] and [](#only-anchor).
";

fn sample_sources() -> Vec<&'static str> {
    vec![
        "[[Note A]]",
        "[[folder/Note B#Section|the B note]]",
        "![[image.png]]",
        "[[Übersicht|die Übersicht]]",
        "[markdown link](other.md)",
        "![embed](pic.png)",
        "[with title](<my note.md> \"a title\")",
        "[pct](some%20note.md)",
        "[[#Local heading]]",
        "[[Note#^block-id|alias]]",
        "[](#only-anchor)",
    ]
}

#[test]
fn sample_note_links_slice_back_to_their_source() {
    let note = parse(SAMPLE);
    let sources: Vec<&str> = note.links.iter().map(|l| SAMPLE.get(l.range.clone()).unwrap()).collect();
    assert_eq!(sources, sample_sources());

    assert_eq!(note.title.as_deref(), Some("Sample note"));
    assert_eq!(note.aliases, vec!["Sample", "Beispiel"]);
    assert_eq!(note.tags, vec!["alpha", "beta", "2024-plan"]);

    let headings: Vec<(u8, &str)> = note.headings.iter().map(|h| (h.level, h.text.as_str())).collect();
    assert_eq!(headings, vec![(1, "Sample note"), (2, "Sub heading"), (4, "Deeper")]);
    for heading in &note.headings {
        assert!(SAMPLE.get(heading.offset..).is_some_and(|rest| rest.starts_with('#')), "heading offset {heading:?}");
    }

    let parts: Vec<Parts> = note
        .links
        .iter()
        .map(|l| (l.kind, l.target.as_str(), l.heading.as_deref(), l.alias.as_deref(), l.embed))
        .collect();
    assert_eq!(
        parts,
        vec![
            (LinkKind::Wiki, "Note A", None, None, false),
            (LinkKind::Wiki, "folder/Note B", Some("Section"), Some("the B note"), false),
            (LinkKind::Wiki, "image.png", None, None, true),
            (LinkKind::Wiki, "Übersicht", None, Some("die Übersicht"), false),
            (LinkKind::Markdown, "other.md", None, Some("markdown link"), false),
            (LinkKind::Markdown, "pic.png", None, Some("embed"), true),
            (LinkKind::Markdown, "my note.md", None, Some("with title"), false),
            (LinkKind::Markdown, "some note.md", None, Some("pct"), false),
            (LinkKind::Wiki, "", Some("Local heading"), None, false),
            (LinkKind::Wiki, "Note", Some("^block-id"), Some("alias"), false),
            (LinkKind::Markdown, "", Some("only-anchor"), None, false),
        ]
    );
}

#[test]
fn crlf_gives_the_same_note_with_shifted_offsets() {
    let crlf_text = SAMPLE.replace('\n', "\r\n");
    let lf = parse(SAMPLE);
    let crlf = parse(&crlf_text);

    assert_eq!(lf.title, crlf.title);
    assert_eq!(lf.aliases, crlf.aliases);
    assert_eq!(lf.tags, crlf.tags);

    let sources: Vec<&str> = crlf.links.iter().map(|l| crlf_text.get(l.range.clone()).unwrap()).collect();
    assert_eq!(sources, sample_sources());

    let shape = |note: &ParsedNote| -> Vec<Shape> {
        note.links.iter().map(|l| (l.kind, l.target.clone(), l.heading.clone(), l.alias.clone(), l.embed)).collect()
    };
    assert_eq!(shape(&lf), shape(&crlf));

    let headings =
        |note: &ParsedNote| -> Vec<(u8, String)> { note.headings.iter().map(|h| (h.level, h.text.clone())).collect() };
    assert_eq!(headings(&lf), headings(&crlf));
    for heading in &crlf.headings {
        assert!(
            crlf_text.get(heading.offset..).is_some_and(|rest| rest.starts_with('#')),
            "heading offset {heading:?}"
        );
    }
    assert!(crlf.headings.get(1).unwrap().offset > lf.headings.get(1).unwrap().offset);
}

const NASTY: &[&str] = &[
    "",
    "-",
    "--",
    "---",
    "---\n",
    "---\n---",
    "---\n---\n",
    "---\n---\n---\n",
    "---\ntitle: x",
    "\u{feff}---\n---\n",
    "[",
    "]",
    "[[",
    "]]",
    "[[|]]",
    "[[#]]",
    "[[#|]]",
    "[[[[a]]]]",
    "[[a|]]",
    "[[a#]]",
    "[[a#|b]]",
    "[[a\nb]]",
    "[[]]",
    "[]( ",
    "[]()",
    "[](#)",
    "[a](",
    "[a](b",
    "[a](<>)",
    "[a](%zz)",
    "[a](%2)",
    "[a](())",
    "[a] [[b]](c)",
    "[a](b \"unclosed)",
    "`",
    "``",
    "```",
    "```rust",
    "```rust\nnever closed",
    "~~~\n[[a]]",
    "````\n```\n````",
    "`[[a]]`",
    "``[[a]]`",
    "``a ` b``",
    "#",
    "# ",
    "######",
    "#######",
    "#\t",
    "!\u{0}",
    "!!",
    "![[",
    "![",
    "![a]",
    "![](",
    "#tag",
    "#_",
    "#-",
    "#/",
    "#123",
    "#1a",
    "\r",
    "\r\n",
    "\r\n\r\n",
    "\n\n\n",
    "äöü😀\r\n[[ä]]\r\n#tag\r\n",
    "😀[[a]]😀",
    "😀`😀`😀",
    "中文 [[中文]] #中文",
    "%",
    "%2",
    "\\",
    "\\[a](b)",
    "[[a]]](b)",
    "[[a]] [b](c) #d",
];

const BUILT: &str = "\
---
title: Alles
tags: [x, '#y']
---
# Alles

[[a]] ![[b]] [c](d.md) ![e](f.png) [[a#h|al]] [](#x) [g](<h i.md> \"t\")
`code` ``co`de`` #tag #123 中文 [[中文]] 😀
";

#[test]
fn parse_never_panics() {
    for text in [SAMPLE, BUILT] {
        for i in 0..=text.len() {
            if let Some(prefix) = text.get(..i) {
                let _ = parse(prefix);
            }
        }
        let crlf = text.replace('\n', "\r\n");
        for i in 0..=crlf.len() {
            if let Some(prefix) = crlf.get(..i) {
                let _ = parse(prefix);
            }
        }
    }
    for text in NASTY {
        let _ = parse(text);
    }
}

/// A note that uses every construct the parser knows, each with umlauts, Cyrillic,
/// CJK, an emoji or a combining mark right before it, inside it and right after it.
const MIXED: &str = "\
---
title: \"Über 東京 🎉\"
aliases: [Café Kränzchen, Привет из Москвы, 東京の夜]
tags: [naïve, 标签, тег]
---
# Überschrift 🎉e\u{0301}

Ein #tag-ümlaut, ein #标签, ein abgebrochenes #tag🎉 und #2024-plan am Ende.

- Punkt mit einem [[Café Kränzchen]] Wikilink
- [[東京の夜#見出し|別名 エイリアス]], [[Naïve Bayes#Naïve]], [[Über den Wolken#^ä]]
- ein Embed ![[Привет из Москвы]] und ![[Ελληνικά|griechisch]] und ![[😀]]
- verschachtelt [[ä [[b]] c]], offen [[д, und [eckig] ohne Link.

Ein [Markdown](<Ærøskøbing.md>) Link, ein [Alias テキスト](Bächle%20und%20Brunnen.md#Über),
ein ![Embed](東京.md), ein [Schema](https://例子.example), ein [kaputt( und [](#見出し).

Inline `code #keinTag [[kein Link]] 😀` und ``ein `Tick` naïve`` und ein offenes `x #tag.

```rust
# keine Überschrift #keinTag [[kein Link]] 🎉
```

~~~~
## 見出し im Zaun ## #trotzdem
~~~~

###### sechs 見出し ######
####### sieben #tag
#nospace🙂 und ##  #tag  und ein Ende без Нового года 😀👍🏽
";

/// Cutting a note anywhere, including inside a multi-byte character's worth of bytes,
/// must never panic, and every range the parser reports must be a range of whole
/// characters inside the text it was given.
#[test]
fn every_prefix_of_a_mixed_note_parses_on_character_boundaries() {
    for cut in (0..=MIXED.len()).filter(|cut| MIXED.is_char_boundary(*cut)) {
        let Some(prefix) = MIXED.get(..cut) else { continue };
        let note = parse(prefix);
        for link in &note.links {
            let range = link.range.clone();
            assert!(prefix.get(range.clone()).is_some(), "cut {cut}: {link:?} is not a range of {prefix:?}");
        }
        for heading in &note.headings {
            assert!(prefix.is_char_boundary(heading.offset), "cut {cut}: {heading:?} starts inside a character");
            assert!(prefix.get(heading.offset..).is_some(), "cut {cut}: {heading:?} starts past the end of the text");
        }
    }
}

#[test]
fn code_in_a_line_and_code_in_a_list_item_end_where_they_end() {
    let targets = |text: &str| parse(text).links.into_iter().map(|link| link.target).collect::<Vec<_>>();
    assert_eq!(targets("```code``` and [[a]]\n[[b]]"), ["a", "b"]);
    assert_eq!(targets("- ```rust\n  [[no]]\n  ```\n- [[a]]\n\n[[b]]"), ["a", "b"]);
    assert_eq!(targets("1. ~~~\n   [[no]]\n\n   [[no]]\n   ~~~\n[[a]]"), ["a"]);
    // The code ends with its list item, also without a closing fence.
    assert_eq!(targets("- ```\n  [[no]]\n[[a]]"), ["a"]);
    // A tab is as wide as the marker and more.
    assert_eq!(targets("- ```\n\t[[no]]\n\t```\n[[a]]"), ["a"]);
    assert_eq!(targets("1. ```\n\t[[no]]\n\t```\n[[a]]"), ["a"]);
    assert_eq!(targets("-\t```\n    [[no]]\n    ```\n[[a]]"), ["a"]);
}
