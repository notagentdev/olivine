//! A byte order mark in front of a note, and flow lists over several lines.

use olivin_core::Edit;
use olivin_markdown::{
    PropertyValue as V, SpanKind, block_at, blocks, parse, properties, remove_property, remove_tag, rename_property,
    rename_tag, set_property, styles, syntax,
};

const BOM: &str = "\u{feff}";

fn apply(text: &str, edits: Vec<Edit>) -> String {
    assert!(edits.iter().zip(edits.iter().skip(1)).all(|(a, b)| a.range.end <= b.range.start));
    edits
        .into_iter()
        .rev()
        .fold(text.to_owned(), |text, edit| edit.apply(&text).unwrap_or_else(|| panic!("Invalid edit: {edit:?}")))
}

#[test]
fn a_byte_order_mark_is_not_there_for_every_reader() {
    for nl in ["\n", "\r\n"] {
        let plain = format!("---{nl}title: T{nl}tags: [a]{nl}aliases: [x]{nl}---{nl}# H{nl}#body [[n]]");
        let marked = format!("{BOM}{plain}");
        let (p, m) = (parse(&plain), parse(&marked));
        assert_eq!((m.title.as_deref(), &m.tags, &m.aliases), (Some("T"), &p.tags, &p.aliases));
        assert_eq!(m.headings.len(), 1);
        assert_eq!(m.headings[0].offset, p.headings[0].offset + 3);
        assert_eq!(m.links[0].range.start, p.links[0].range.start + 3);

        let props = properties(&marked);
        assert_eq!(props.iter().map(|p| p.key.as_str()).collect::<Vec<_>>(), ["title", "tags", "aliases"]);
        assert_eq!(props[0].range.start, 3 + 3 + nl.len());
        assert_eq!(props[1].value, V::List(vec!["a".into()]));

        // Every edit lands in the same place of the text without the mark, and keeps the mark.
        assert_eq!(apply(&marked, rename_tag(&marked, "a", "z")), format!("{BOM}{}", plain.replace("[a]", "[z]")));
        assert_eq!(apply(&marked, remove_tag(&marked, "body")), format!("{BOM}{}", plain.replace("#body ", "")));
        let set = set_property(&marked, "title", &V::Text("U".into())).apply(&marked).expect("set");
        assert_eq!(set, format!("{BOM}{}", plain.replace("title: T", "title: U")));
        let renamed = rename_property(&marked, "title", "name").expect("rename").apply(&marked).expect("apply");
        assert_eq!(renamed, format!("{BOM}{}", plain.replace("title", "name")));
        assert!(remove_property(&marked, "title").expect("remove").apply(&marked).expect("apply").starts_with(BOM));

        let runs = styles(&marked);
        assert_eq!(
            runs.iter().find(|r| r.style == olivin_markdown::Style::FrontMatter).map(|r| r.range.start),
            Some(3)
        );
        let tree = syntax(&marked);
        assert_eq!(tree.lines.first().map(|l| l.range.start), Some(3));
        assert!(tree.spans.iter().any(|s| s.kind == SpanKind::Tag));
        assert_eq!(blocks(&marked).first().map(|b| b.own.start), Some(3));
        assert_eq!(block_at(&blocks(&marked), 3), Some(0));
    }
}

#[test]
fn a_first_heading_after_a_byte_order_mark_is_a_heading() {
    let text = format!("{BOM}# H\n#body [[x]]");
    let note = parse(&text);
    assert_eq!((note.title.as_deref(), note.headings.len(), &note.tags), (Some("H"), 1, &vec!["body".to_owned()]));
    assert_eq!(note.headings[0].offset, 3);
    assert!(matches!(syntax(&text).lines.first().map(|l| l.kind), Some(olivin_markdown::LineKind::Heading(1))));
}

#[test]
fn setting_into_a_note_without_front_matter_writes_after_the_mark() {
    let text = format!("{BOM}body");
    let set = set_property(&text, "a", &V::Checkbox(true)).apply(&text).expect("set");
    assert_eq!(set, format!("{BOM}---\na: true\n---\nbody"));
    let only = format!("{BOM}---\na: 1\n---\nbody");
    assert_eq!(remove_property(&only, "a").expect("remove").apply(&only).expect("apply"), format!("{BOM}body"));
}

#[test]
fn a_flow_list_over_several_lines_is_read_like_one_line() {
    let lists = ["[a,\n  b]", "[\n  a,\n  b\n]", "[a, # first\n  # a comment\n  \"b\"\n]", "[ 'a',\n\n  \"b\" ] "];
    for list in lists {
        for nl in ["\n", "\r\n"] {
            let list = list.replace('\n', nl);
            let text = format!("---{nl}tags: {list}{nl}aliases: {list}{nl}title: T{nl}---{nl}");
            let note = parse(&text);
            assert_eq!((&note.tags, &note.aliases), (&vec!["a".into(), "b".into()], &vec!["a".into(), "b".into()]));
            assert_eq!(note.title.as_deref(), Some("T"));
            let props = properties(&text);
            assert_eq!(props[0].value, V::List(vec!["a".into(), "b".into()]), "{list:?}");
            assert_eq!(props.len(), 3);
        }
    }
}

#[test]
fn an_unclosed_flow_list_has_no_junk_tags() {
    for text in ["---\ntags: [a,\n---\n", "---\ntags: [a,\n  b\n---\n", "---\ntags: [\ntitle: T\n---\n"] {
        assert!(parse(text).tags.is_empty(), "{text:?}");
        assert!(rename_tag(text, "a", "z").is_empty());
        assert!(remove_tag(text, "a").is_empty());
    }
}

#[test]
fn rename_and_remove_work_inside_a_flow_list_over_several_lines() {
    for nl in ["\n", "\r\n"] {
        for lead in ["", BOM] {
            let text = format!("{lead}---{nl}tags: [a, # c ]{nl}  \"b\",{nl}  'c'{nl}]{nl}x: 1{nl}---{nl}#b");
            let edits = rename_tag(&text, "b", "z");
            assert_eq!(edits[0].range.len(), 1);
            assert_eq!(text.get(edits[0].range.clone()), Some("b"));
            assert_eq!(
                apply(&text, edits),
                format!("{lead}---{nl}tags: [a, # c ]{nl}  \"z\",{nl}  'c'{nl}]{nl}x: 1{nl}---{nl}#z")
            );
            assert_eq!(
                apply(&text, remove_tag(&text, "b")),
                format!("{lead}---{nl}tags: [a, # c ]{nl}  'c'{nl}]{nl}x: 1{nl}---{nl}")
            );
            assert_eq!(
                apply(&text, remove_tag(&text, "c")),
                format!("{lead}---{nl}tags: [a, # c ]{nl}  \"b\"{nl}]{nl}x: 1{nl}---{nl}#b")
            );
        }
    }
    let all = "---\ntags: [\n  a\n]\n---\n";
    assert_eq!(apply(all, remove_tag(all, "a")), "---\ntags: [\n  ]\n---\n");
}
