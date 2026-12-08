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
fn offsets_are_byte_offsets_of_the_original_text() {
    let text = "äöü [[Note]]";
    let note = parse(text);
    assert_eq!(note.links[0].range, 7..15);
    assert_eq!(&text[note.links[0].range.clone()], "[[Note]]");

    let text = "😀 ![[pic.png]]";
    let note = parse(text);
    assert_eq!(note.links[0].range, 5..17);
    assert_eq!(&text[note.links[0].range.clone()], "![[pic.png]]");

    let text = "## Überschrift 中文";
    let note = parse(text);
    assert_eq!(note.headings[0].offset, 0);
    assert_eq!(note.headings[0].text, "Überschrift 中文");
    assert_eq!(note.title, None);

    let text = "eins\r\n[[zwei]]\r\n# drei\r\n";
    let note = parse(text);
    assert_eq!(note.links[0].range, 6..14);
    assert_eq!(&text[note.links[0].range.clone()], "[[zwei]]");
    assert_eq!(note.headings[0].offset, 16);
    assert_eq!(&text[note.headings[0].offset..], "# drei\r\n");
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
    let sources: Vec<&str> = note.links.iter().map(|l| &SAMPLE[l.range.clone()]).collect();
    assert_eq!(sources, sample_sources());

    assert_eq!(note.title.as_deref(), Some("Sample note"));
    assert_eq!(note.aliases, vec!["Sample", "Beispiel"]);
    assert_eq!(note.tags, vec!["alpha", "beta", "2024-plan"]);

    let headings: Vec<(u8, &str)> = note.headings.iter().map(|h| (h.level, h.text.as_str())).collect();
    assert_eq!(headings, vec![(1, "Sample note"), (2, "Sub heading"), (4, "Deeper")]);
    for heading in &note.headings {
        assert!(SAMPLE[heading.offset..].starts_with('#'), "heading offset {heading:?}");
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

    let sources: Vec<&str> = crlf.links.iter().map(|l| &crlf_text[l.range.clone()]).collect();
    assert_eq!(sources, sample_sources());

    let shape = |note: &ParsedNote| -> Vec<Shape> {
        note.links.iter().map(|l| (l.kind, l.target.clone(), l.heading.clone(), l.alias.clone(), l.embed)).collect()
    };
    assert_eq!(shape(&lf), shape(&crlf));

    let headings =
        |note: &ParsedNote| -> Vec<(u8, String)> { note.headings.iter().map(|h| (h.level, h.text.clone())).collect() };
    assert_eq!(headings(&lf), headings(&crlf));
    for heading in &crlf.headings {
        assert!(crlf_text[heading.offset..].starts_with('#'), "heading offset {heading:?}");
    }
    assert!(crlf.headings[1].offset > lf.headings[1].offset);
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
            if text.is_char_boundary(i) {
                let _ = parse(&text[..i]);
            }
        }
        let crlf = text.replace('\n', "\r\n");
        for i in 0..=crlf.len() {
            if crlf.is_char_boundary(i) {
                let _ = parse(&crlf[..i]);
            }
        }
    }
    for text in NASTY {
        let _ = parse(text);
    }
}
