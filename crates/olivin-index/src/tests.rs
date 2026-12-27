use std::time::Instant;

use super::*;
use olivin_core::{Link, LinkKind};

fn path(text: &str) -> VaultPath {
    VaultPath::new(text).unwrap()
}

fn link(target: &str) -> Link {
    Link { kind: LinkKind::Wiki, target: target.to_string(), heading: None, alias: None, embed: false, range: 0..0 }
}

fn note(links: &[&str]) -> ParsedNote {
    ParsedNote { links: links.iter().map(|target| link(target)).collect(), ..Default::default() }
}

fn note_with(aliases: &[&str], tags: &[&str], links: &[&str]) -> ParsedNote {
    ParsedNote {
        aliases: aliases.iter().map(|alias| alias.to_string()).collect(),
        tags: tags.iter().map(|tag| tag.to_string()).collect(),
        ..note(links)
    }
}

fn index_of(files: &[&str], notes: &[(&str, ParsedNote)]) -> LinkIndex {
    let mut index = LinkIndex::new();
    for file in files {
        index.add_file(path(file));
    }
    for (note_path, parsed) in notes {
        index.set_note(path(note_path), parsed.clone());
    }
    index
}

fn ids(graph: &GraphData) -> Vec<&str> {
    graph.nodes.iter().map(|node| node.id.as_str()).collect()
}

fn kind_of<'a>(graph: &'a GraphData, id: &str) -> Option<&'a GraphNode> {
    graph.nodes.iter().find(|node| node.id == id)
}

fn edge_pairs(graph: &GraphData) -> Vec<(&str, &str)> {
    graph
        .edges
        .iter()
        .map(|edge| {
            let source = graph.nodes.get(edge.source as usize).map(|node| node.id.as_str()).unwrap_or_default();
            let target = graph.nodes.get(edge.target as usize).map(|node| node.id.as_str()).unwrap_or_default();
            (source, target)
        })
        .collect()
}

fn assert_degrees(graph: &GraphData) {
    for (index, node) in graph.nodes.iter().enumerate() {
        let incident =
            graph.edges.iter().filter(|edge| edge.source as usize == index || edge.target as usize == index).count();
        assert_eq!(node.degree as usize, incident, "degree of {}", node.id);
    }
    for edge in &graph.edges {
        assert_ne!(edge.source, edge.target, "self-loop");
        assert!((edge.source as usize) < graph.nodes.len(), "dangling source");
        assert!((edge.target as usize) < graph.nodes.len(), "dangling target");
    }
}

#[test]
fn resolves_every_target_form() {
    let index = index_of(&["folder/Note.md", "img/photo.png", "Board.canvas", "start.md"], &[]);
    let from = path("start.md");
    let note = path("folder/Note.md");
    for target in
        ["Note", "Note.md", "note", "NOTE.MD", "folder/Note", "folder\\Note", "/folder/Note", "folder/note.md"]
    {
        assert_eq!(index.resolve(target, &from), Some(&note), "target {target}");
    }
    assert_eq!(index.resolve("photo.png", &from), Some(&path("img/photo.png")));
    assert_eq!(index.resolve("img/photo.png", &from), Some(&path("img/photo.png")));
    assert_eq!(index.resolve("Board.canvas", &from), Some(&path("Board.canvas")));
    assert_eq!(index.resolve("", &from), Some(&from));
}

#[test]
fn link_formats_write_their_paths_for_notes_and_attachments() {
    let from = path("area/here/From.md");
    let cases = [
        ("area/here/Same", "Same", "Same"),
        ("area/here/sub/Below", "Below", "sub/Below"),
        ("area/beside/Beside", "Beside", "../beside/Beside"),
        ("area/Above", "Above", "../Above"),
        ("Root", "Root", "../../Root"),
    ];
    let mut index = LinkIndex::new();
    index.add_file(from.clone());
    for (absolute, shortest, relative) in cases {
        for (extension, suffix) in [(".MD", ""), (".png", ".png")] {
            let to = path(&format!("{absolute}{extension}"));
            index.add_file(to.clone());
            for (format, expected) in
                [(LinkFormat::Shortest, shortest), (LinkFormat::Relative, relative), (LinkFormat::Absolute, absolute)]
            {
                let target = index.link_text_as(&to, &from, format);
                assert_eq!(target, format!("{expected}{suffix}"));
                assert_eq!(index.resolve(&target, &from), Some(&to));
            }
        }
    }
}

#[test]
fn all_link_formats_round_trip_between_files_with_shared_names() {
    let index = index_of(&["x.md", "a/x.md", "a/sub/x.md", "sub/x.md", "b/x.md", "a/x.png", "b/x.png"], &[]);
    for (to, target) in [("a/x.md", "./x"), ("a/sub/x.md", "./sub/x")] {
        assert_eq!(index.link_text_as(&path(to), &path("a/x.png"), LinkFormat::Relative), target);
    }
    for from in &index.files {
        for to in &index.files {
            for format in [LinkFormat::Shortest, LinkFormat::Relative, LinkFormat::Absolute] {
                let target = index.link_text_as(to, from, format);
                assert_eq!(index.resolve(&target, from), Some(to), "{format:?} target `{target}` from {from} to {to}");
                if format == LinkFormat::Shortest {
                    assert_eq!(index.link_text(to, from), target);
                }
            }
        }
    }
}

// ------------------------------------------------- link_markup

const FORMATS: [LinkFormat; 3] = [LinkFormat::Shortest, LinkFormat::Relative, LinkFormat::Absolute];
const STYLES: [LinkStyle; 2] = [LinkStyle::Wiki, LinkStyle::Markdown];

/// `notes/start.md` linking to `notes/sub/Target.md` and to `img/photo.png`.
fn markup_index() -> LinkIndex {
    index_of(&["notes/sub/Target.md", "img/photo.png"], &[])
}

#[test]
fn link_markup_writes_a_note_in_both_styles_and_every_format() {
    let index = markup_index();
    let from = path("notes/start.md");
    let to = path("notes/sub/Target.md");
    let wiki = &[
        (None, None, false, "[[{target}]]"),
        (Some("Some heading"), None, false, "[[{target}#Some heading]]"),
        (None, Some("Shown"), false, "[[{target}|Shown]]"),
        (Some("Some heading"), Some("Shown"), false, "[[{target}#Some heading|Shown]]"),
        (None, None, true, "![[{target}]]"),
    ];
    let markdown = &[
        (None, None, false, "[Target]({target})"),
        (Some("Some heading"), None, false, "[Target](<{target}#Some heading>)"),
        (Some("Heading"), None, false, "[Target]({target}#Heading)"),
        (None, Some("Shown"), false, "[Shown]({target})"),
        (Some("Some heading"), Some("Shown"), false, "[Shown](<{target}#Some heading>)"),
        (None, None, true, "![Target]({target})"),
    ];
    for (format, wiki_target, markdown_target) in [
        (LinkFormat::Shortest, "Target", "Target.md"),
        (LinkFormat::Relative, "sub/Target", "sub/Target.md"),
        (LinkFormat::Absolute, "notes/sub/Target", "notes/sub/Target.md"),
    ] {
        for (style, cases) in [(LinkStyle::Wiki, &wiki[..]), (LinkStyle::Markdown, &markdown[..])] {
            let target = if style == LinkStyle::Wiki { wiki_target } else { markdown_target };
            for &(heading, alias, embed, expected) in cases {
                let link = NewLink { format, style, heading, alias, embed };
                assert_eq!(index.link_markup(&to, &from, &link), expected.replace("{target}", target));
            }
        }
    }
}

#[test]
fn link_markup_writes_a_picture_in_both_styles_and_every_format() {
    let index = markup_index();
    let from = path("notes/start.md");
    let to = path("img/photo.png");
    let cases = [
        (LinkFormat::Shortest, "photo.png"),
        (LinkFormat::Relative, "../img/photo.png"),
        (LinkFormat::Absolute, "img/photo.png"),
    ];
    for (format, target) in cases {
        for (style, plain, embedded) in [
            (LinkStyle::Wiki, "[[{target}]]", "![[{target}]]"),
            (LinkStyle::Markdown, "[photo.png]({target})", "![photo.png]({target})"),
        ] {
            for (embed, expected) in [(false, plain), (true, embedded)] {
                let link = NewLink { format, style, embed, ..NewLink::default() };
                assert_eq!(index.link_markup(&to, &from, &link), expected.replace("{target}", target));
            }
        }
    }
}

#[test]
fn link_markup_writes_names_with_a_space_brackets_or_a_hash() {
    let index = index_of(&["notes/New Note.md", "notes/a [1].md", "notes/C# notes.md"], &[]);
    let from = path("notes/start.md");
    // A wikilink target is taken as written, so brackets and `#` in a file name
    // cannot be expressed in one; a Markdown destination escapes them.
    for (name, wiki, markdown) in [
        ("New Note", "[[New Note]]", "[New Note](New%20Note.md)"),
        ("a [1]", "[[a [1]]]", "[a [1]](a%20%5B1%5D.md)"),
        ("C# notes", "[[C# notes]]", "[C# notes](C%23%20notes.md)"),
    ] {
        let to = path(&format!("notes/{name}.md"));
        for (style, expected) in [(LinkStyle::Wiki, wiki), (LinkStyle::Markdown, markdown)] {
            let link = NewLink { style, ..NewLink::default() };
            assert_eq!(index.link_markup(&to, &from, &link), expected, "{name}");
        }
    }
}

#[test]
fn link_markup_round_trips_through_the_parser_for_every_style_and_format() {
    let index = index_of(&["x.md", "a/x.md", "a/sub/x.md", "sub/x.md", "a/x.png", "b/x.png"], &[]);
    let from = path("sub/x.md");
    for to in &index.files {
        for style in STYLES {
            for format in FORMATS {
                for heading in [None, Some("Some heading"), Some("^block-id")] {
                    for alias in [None, Some("Shown")] {
                        for embed in [false, true] {
                            let link = NewLink { format, style, heading, alias, embed };
                            let markup = index.link_markup(to, &from, &link);
                            let parsed = olivin_markdown::parse(&markup);
                            assert_eq!(parsed.links.len(), 1, "{markup}");
                            let found = &parsed.links[0];
                            let kind = if style == LinkStyle::Wiki { LinkKind::Wiki } else { LinkKind::Markdown };
                            assert_eq!(found.kind, kind, "{markup}");
                            assert_eq!(found.heading.as_deref(), heading, "{markup}");
                            assert_eq!(found.embed, embed, "{markup}");
                            assert_eq!(found.range, 0..markup.len(), "{markup}");
                            let shown = match (style, alias) {
                                // Without an alias a Markdown link shows the file
                                // name, without a note's `.md`.
                                (LinkStyle::Markdown, None) => {
                                    Some(to.file_name().strip_suffix(".md").unwrap_or(to.file_name()))
                                }
                                _ => alias,
                            };
                            assert_eq!(found.alias.as_deref(), shown, "{markup}");
                            assert_eq!(index.resolve(&found.target, &from), Some(to), "{markup}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn explicit_relative_targets_prefer_local_paths_and_keep_the_old_fallback() {
    let index = index_of(
        &["x.md", "a/x.md", "a/b/x.md", "c/Fallback.md", "deep/a/b/Loose.md", "a/b/start.md"],
        &[("alias.md", note_with(&["../Alias"], &[], &[]))],
    );
    let from = path("a/b/start.md");
    for (target, expected) in [
        ("./x", "a/b/x.md"),
        ("../x", "a/x.md"),
        ("../../x", "x.md"),
        (" .\\sub\\..\\X.MD ", "a/b/x.md"),
        ("./Fallback", "c/Fallback.md"),
        ("../Alias", "alias.md"),
        ("x", "x.md"),
    ] {
        assert_eq!(index.resolve(target, &from), Some(&path(expected)), "target {target}");
    }
    for target in ["../../../x", "../b/Loose", "./Missing", "c/../x"] {
        assert_eq!(index.resolve(target, &from), None, "target {target}");
    }
}

#[test]
fn relative_resolution_uses_both_paths_after_a_move() {
    let index = index_of(&["x.md", "a/x.md", "a/start.md", "b/old.md"], &[]);
    let moves = Moves::new(&index, &path_moves(&[("a/start.md", "c/start.md"), ("b/old.md", "c/x.md")]));
    let from = path("a/start.md");
    assert_eq!(index.resolve_with("./x", &from, Some(&moves)), Some(&path("c/x.md")));
    assert_eq!(index.resolve_with("../a/x", &from, Some(&moves)), Some(&path("a/x.md")));
    assert_eq!(index.resolve_with("./x", &path("b/start.md"), Some(&moves)), Some(&path("x.md")));
}

#[test]
fn attachments_need_their_extension_and_canvases_need_theirs() {
    let index = index_of(&["img/photo.png", "Board.canvas", "start.md"], &[]);
    let from = path("start.md");
    assert_eq!(index.resolve("photo", &from), None);
    assert_eq!(index.resolve("Board", &from), None);
    assert_eq!(index.resolve("missing", &from), None);
    assert_eq!(index.resolve("other/photo.png", &from), None);
}

#[test]
fn a_heading_plays_no_role_in_resolution() {
    let mut index = LinkIndex::new();
    index.set_note(
        path("a.md"),
        ParsedNote { links: vec![Link { heading: Some("Some heading".into()), ..link("b") }], ..Default::default() },
    );
    index.add_file(path("b.md"));
    assert_eq!(index.outgoing(&path("a.md")), vec![&path("b.md")]);
}

#[test]
fn ambiguity_prefers_the_exact_path() {
    let index = index_of(&["a/Note.md", "b/Note.md", "b/x.md"], &[]);
    assert_eq!(index.resolve("a/Note", &path("b/x.md")), Some(&path("a/Note.md")));
    assert_eq!(index.resolve("Note", &path("b/x.md")), Some(&path("b/Note.md")));
}

#[test]
fn ambiguity_falls_back_to_shortest_then_sort_order() {
    let index = index_of(&["notes/deep/Note.md", "b/Note.md", "x.md"], &[]);
    assert_eq!(index.resolve("Note", &path("x.md")), Some(&path("b/Note.md")));

    let index = index_of(&["bb/Note.md", "aa/Note.md", "x.md"], &[]);
    assert_eq!(index.resolve("Note", &path("x.md")), Some(&path("aa/Note.md")));
}

#[test]
fn aliases_only_resolve_when_no_file_matches() {
    let index = index_of(&["far.md"], &[("a/N.md", note_with(&["Alpha", "Day One"], &[], &[]))]);
    let from = path("far.md");
    assert_eq!(index.resolve("alpha", &from), Some(&path("a/N.md")));
    assert_eq!(index.resolve("Day one", &from), Some(&path("a/N.md")));
    assert_eq!(index.resolve("n", &from), Some(&path("a/N.md")));

    let with_file = index_of(&["far.md", "Alpha.md"], &[("a/N.md", note_with(&["Alpha"], &[], &[]))]);
    assert_eq!(with_file.resolve("Alpha", &from), Some(&path("Alpha.md")));
}

#[test]
fn replacing_a_note_forgets_its_old_aliases() {
    let mut index = index_of(&["far.md"], &[("a/N.md", note_with(&["Alpha"], &[], &[]))]);
    assert_eq!(index.resolve("alpha", &path("far.md")), Some(&path("a/N.md")));
    index.set_note(path("a/N.md"), note_with(&["Beta"], &[], &[]));
    assert_eq!(index.resolve("alpha", &path("far.md")), None);
    assert_eq!(index.resolve("beta", &path("far.md")), Some(&path("a/N.md")));
}

#[test]
fn alias_ambiguity_prefers_the_same_folder() {
    let index = index_of(
        &[],
        &[
            ("a/N.md", note_with(&["Same"], &[], &[])),
            ("b/M.md", note_with(&["Same"], &[], &[])),
            ("a/z.md", note_with(&[], &[], &[])),
        ],
    );
    assert_eq!(index.resolve("same", &path("a/z.md")), Some(&path("a/N.md")));
}

#[test]
fn outgoing_is_resolved_deduplicated_sorted_and_without_itself() {
    let index = index_of(
        &[],
        &[
            ("a.md", note(&["z", "b", "b", "b.md", "a", "", "#heading", "missing"])),
            ("b.md", note(&["a"])),
            ("z.md", note(&[])),
        ],
    );
    assert_eq!(index.outgoing(&path("a.md")), vec![&path("b.md"), &path("z.md")]);
    assert_eq!(index.outgoing(&path("b.md")), vec![&path("a.md")]);
    assert_eq!(index.outgoing(&path("unknown.md")), Vec::<&VaultPath>::new());
}

#[test]
fn backlinks_are_the_notes_linking_here_sorted() {
    let index = index_of(
        &[],
        &[
            ("a.md", note(&["c", "c.md"])),
            ("b.md", note(&["c"])),
            ("c.md", note(&["c", "a"])),
            ("d.md", note(&["missing"])),
        ],
    );
    assert_eq!(index.backlinks(&path("c.md")), vec![&path("a.md"), &path("b.md")]);
    assert_eq!(index.backlinks(&path("a.md")), vec![&path("c.md")]);
    assert_eq!(index.backlinks(&path("missing.md")), Vec::<&VaultPath>::new());
}

#[test]
fn graph_has_one_edge_per_linked_pair() {
    let index = index_of(
        &["Board.canvas"],
        &[("a.md", note(&["b", "b.md", "Board.canvas"])), ("b.md", note(&["a"])), ("c.md", note(&[]))],
    );
    let graph = index.graph(&GraphOptions::default());
    assert_eq!(ids(&graph), ["Board.canvas", "a.md", "b.md", "c.md"]);
    assert_eq!(edge_pairs(&graph), [("Board.canvas", "a.md"), ("a.md", "b.md")]);
    assert_eq!(kind_of(&graph, "Board.canvas").map(|node| node.kind), Some(NodeKind::Canvas));
    assert_eq!(kind_of(&graph, "a.md").map(|node| node.label.as_str()), Some("a"));
    assert_eq!(kind_of(&graph, "a.md").map(|node| node.degree), Some(2));
    assert_eq!(kind_of(&graph, "c.md").map(|node| node.degree), Some(0));
    assert_degrees(&graph);
}

#[test]
fn relative_links_agree_in_graphs_and_backlinks() {
    let index = index_of(&["x.md", "a/x.md"], &[("a/start.md", note(&["./x", "../x"]))]);
    let options = GraphOptions::default();
    let from = path("a/start.md");
    assert_eq!(index.outgoing(&from), [&path("a/x.md"), &path("x.md")]);
    assert_eq!(index.backlinks(&path("a/x.md")), [&from]);
    assert_eq!(edge_pairs(&index.graph(&options)), [("a/start.md", "a/x.md"), ("a/start.md", "x.md")]);
    assert_eq!(edge_pairs(&index.local_graph(&path("a/x.md"), 1, &options)), [("a/start.md", "a/x.md")]);
}

#[test]
fn graph_keeps_unresolved_targets_when_asked() {
    let index = index_of(&[], &[("a.md", note(&["Missing"]))]);

    let with = index.graph(&GraphOptions::default());
    assert_eq!(ids(&with), ["?missing", "a.md"]);
    assert_eq!(kind_of(&with, "?missing").map(|node| node.kind), Some(NodeKind::Unresolved));
    assert_eq!(kind_of(&with, "?missing").map(|node| node.label.as_str()), Some("Missing"));
    assert_eq!(edge_pairs(&with), [("?missing", "a.md")]);
    assert_degrees(&with);

    let without = index.graph(&GraphOptions { unresolved: false, ..GraphOptions::default() });
    assert_eq!(ids(&without), ["a.md"]);
    assert!(without.edges.is_empty());
}

#[test]
fn unresolved_targets_fold_by_case_and_keep_the_first_spelling() {
    let index = index_of(&[], &[("a.md", note(&["Missing"])), ("b.md", note(&["missing", "MISSING"]))]);
    let graph = index.graph(&GraphOptions::default());
    assert_eq!(ids(&graph), ["?missing", "a.md", "b.md"]);
    assert_eq!(kind_of(&graph, "?missing").map(|node| node.label.as_str()), Some("Missing"));
    assert_eq!(kind_of(&graph, "?missing").map(|node| node.degree), Some(2));
    assert_degrees(&graph);
}

#[test]
fn graph_keeps_tags_when_asked() {
    let index =
        index_of(&[], &[("a.md", note_with(&[], &["rust", "gpui"], &[])), ("b.md", note_with(&[], &["rust"], &[]))]);

    let with = index.graph(&GraphOptions { tags: true, ..GraphOptions::default() });
    assert_eq!(ids(&with), ["#gpui", "#rust", "a.md", "b.md"]);
    assert_eq!(kind_of(&with, "#rust").map(|node| node.kind), Some(NodeKind::Tag));
    assert_eq!(kind_of(&with, "#rust").map(|node| node.label.as_str()), Some("#rust"));
    assert_eq!(edge_pairs(&with), [("#gpui", "a.md"), ("#rust", "a.md"), ("#rust", "b.md")]);
    assert_degrees(&with);

    let without = index.graph(&GraphOptions::default());
    assert_eq!(ids(&without), ["a.md", "b.md"]);
    assert!(without.edges.is_empty());
}

#[test]
fn graph_keeps_linked_attachments_when_asked() {
    let index =
        index_of(&["img/photo.png", "unlinked.png"], &[("a.md", note(&["", "photo.png"])), ("b.md", note(&[]))]);
    assert!(index.local_graph(&path("img/photo.png"), 2, &GraphOptions::default()).nodes.is_empty());

    let with = index.graph(&GraphOptions { attachments: true, ..GraphOptions::default() });
    assert_eq!(ids(&with), ["a.md", "b.md", "img/photo.png"]);
    assert_eq!(kind_of(&with, "img/photo.png").map(|node| node.kind), Some(NodeKind::Attachment));
    assert_eq!(kind_of(&with, "img/photo.png").map(|node| node.label.as_str()), Some("photo.png"));
    assert_eq!(edge_pairs(&with), [("a.md", "img/photo.png")]);
    assert_degrees(&with);

    let without = index.graph(&GraphOptions::default());
    assert_eq!(ids(&without), ["a.md", "b.md"]);
    assert!(without.edges.is_empty());
}

#[test]
fn graph_drops_orphans_when_asked() {
    let index = index_of(&[], &[("a.md", note(&["b"])), ("b.md", note(&["a"])), ("c.md", note(&[]))]);

    let with = index.graph(&GraphOptions::default());
    assert_eq!(ids(&with), ["a.md", "b.md", "c.md"]);

    let without = index.graph(&GraphOptions { orphans: false, ..GraphOptions::default() });
    assert_eq!(ids(&without), ["a.md", "b.md"]);
    assert_eq!(edge_pairs(&without), [("a.md", "b.md")]);
    assert_degrees(&without);
}

#[test]
fn graph_is_the_same_every_time() {
    let index = index_of(
        &["img/photo.png", "Board.canvas"],
        &[
            ("a.md", note_with(&["Alpha"], &["rust"], &["b", "Board", "missing", "photo.png"])),
            ("b.md", note(&["a", "img/photo.png"])),
            ("c.md", note(&[])),
        ],
    );
    let options =
        GraphOptions { unresolved: true, tags: true, attachments: true, orphans: true, ..GraphOptions::default() };
    assert_eq!(index.graph(&options), index.graph(&options));
}

#[test]
fn incremental_updates_agree_with_a_fresh_index() {
    let a = path("a.md");
    let b = path("b.md");
    let mut index = LinkIndex::new();
    index.set_note(a.clone(), note(&["b", "img.png"]));
    index.add_file(path("c.md"));
    assert_eq!(index.resolve("b", &a), None);
    index.set_note(b.clone(), note(&["a"]));
    assert_eq!(index.resolve("b", &a), Some(&b));
    index.remove(&b);
    assert_eq!(index.resolve("b", &a), None);
    assert_eq!(index.outgoing(&a), Vec::<&VaultPath>::new());
    index.add_file(b.clone());
    index.set_note(b.clone(), note(&["a"]));
    assert_eq!(index.resolve("b", &a), Some(&b));
    index.set_note(a.clone(), note_with(&["One"], &[], &["b"]));
    index.add_file(path("img.png"));
    index.set_note(a.clone(), note_with(&[], &["rust"], &["b", "c"]));
    assert_eq!(index.resolve("one", &a), None);

    let fresh =
        index_of(&["c.md", "img.png"], &[("a.md", note_with(&[], &["rust"], &["b", "c"])), ("b.md", note(&["a"]))]);

    let options =
        GraphOptions { unresolved: true, tags: true, attachments: true, orphans: true, ..GraphOptions::default() };
    assert_eq!(index.graph(&options), fresh.graph(&options));
    assert_eq!(index.graph(&GraphOptions::default()), fresh.graph(&GraphOptions::default()));
    for target in ["a", "b", "c", "img.png", "img", "missing", "", "One", "A.md"] {
        assert_eq!(index.resolve(target, &a), fresh.resolve(target, &a), "target {target}");
    }
    for target in ["a.md", "b.md", "c.md", "img.png"] {
        let target = path(target);
        assert_eq!(index.backlinks(&target), fresh.backlinks(&target));
        assert_eq!(index.outgoing(&target), fresh.outgoing(&target));
    }
}

#[test]
fn graph_of_ten_thousand_notes_is_fast() {
    let count = 10_000;
    let mut index = LinkIndex::new();
    for i in 0..count {
        let links: Vec<String> = (1..=5).map(|step| format!("n{}", (i + step * 7) % count)).collect();
        index.set_note(path(&format!("notes/n{i}.md")), note(&links.iter().map(String::as_str).collect::<Vec<_>>()));
    }

    let start = Instant::now();
    let graph = index.graph(&GraphOptions::default());
    let elapsed = start.elapsed();
    println!("graph() of {count} notes with 5 links each took {elapsed:?}");

    assert_eq!(graph.nodes.len(), count);
    assert!(!graph.edges.is_empty());
    assert!(elapsed.as_millis() < 1000, "graph() took {elapsed:?}");
    assert_degrees(&graph);
}

// ------------------------------------------------- rename_edits

fn vault_index(notes: &[(&str, &str)], files: &[&str]) -> LinkIndex {
    let mut index = LinkIndex::new();
    for file in files {
        index.add_file(path(file));
    }
    for (note_path, text) in notes {
        index.set_note(path(note_path), olivin_markdown::parse(text));
    }
    index
}

fn path_moves(moves: &[(&str, &str)]) -> Vec<(VaultPath, VaultPath)> {
    moves.iter().map(|(old, new)| (path(old), path(new))).collect()
}

/// The texts the edits of one note put in place of its links.
fn edit_texts(edits: &[(VaultPath, Vec<LinkEdit>)], note: &str) -> Vec<String> {
    edits
        .iter()
        .find(|(edited, _)| *edited == path(note))
        .map(|(_, list)| list.iter().map(|edit| edit.text.clone()).collect())
        .unwrap_or_default()
}

/// The bytes the edits of one note put in place of its links.
fn edit_ranges(edits: &[(VaultPath, Vec<LinkEdit>)], note: &str) -> Vec<std::ops::Range<usize>> {
    edits
        .iter()
        .find(|(edited, _)| *edited == path(note))
        .map(|(_, list)| list.iter().map(|edit| edit.range.clone()).collect())
        .unwrap_or_default()
}

fn apply_edits(text: &str, edits: &[LinkEdit]) -> String {
    let mut out = String::new();
    let mut at = 0;
    for edit in edits {
        out.push_str(text.get(at..edit.range.start).unwrap_or_default());
        out.push_str(&edit.text);
        at = edit.range.end;
    }
    out.push_str(text.get(at..).unwrap_or_default());
    out
}

fn move_path(plan: &[(VaultPath, VaultPath)], file: &VaultPath) -> VaultPath {
    plan.iter().find(|(old, _)| old == file).map_or_else(|| file.clone(), |(_, new)| new.clone())
}

/// Moves files of a vault of note texts and checks that every link still means
/// the file it meant before: the edits are applied, the texts parsed again, and
/// a fresh index built with the moved paths.
fn check_rename(notes: &[(&str, &str)], files: &[&str], moves: &[(&str, &str)]) {
    let index = vault_index(notes, files);
    let plan = path_moves(moves);
    let edits = index.rename_edits(&plan);

    assert!(edits.windows(2).all(|pair| pair.first().zip(pair.get(1)).is_some_and(|((a, _), (b, _))| a < b)));
    for (note_path, list) in &edits {
        assert!(
            list.windows(2)
                .all(|pair| pair.first().zip(pair.get(1)).is_some_and(|(a, b)| a.range.end <= b.range.start)),
            "overlapping edits in {note_path}"
        );
        assert!(list.iter().all(|edit| edit.range.start < edit.range.end && !edit.text.is_empty()));
    }

    let mut after = LinkIndex::new();
    let mut notes_after = Vec::new();
    for (note_path, text) in notes {
        let old_path = path(note_path);
        let new_path = move_path(&plan, &old_path);
        let new_text = match edits.iter().find(|(edited, _)| *edited == old_path) {
            Some((_, list)) => apply_edits(text, list),
            None => (*text).to_string(),
        };
        let before = olivin_markdown::parse(text);
        let reparsed = olivin_markdown::parse(&new_text);
        after.set_note(new_path.clone(), reparsed.clone());
        notes_after.push((old_path, new_path, before, reparsed));
    }
    for file in files {
        after.add_file(move_path(&plan, &path(file)));
    }

    for (old_path, new_path, before, reparsed) in &notes_after {
        assert_eq!(before.links.len(), reparsed.links.len(), "link count in {new_path}");
        for (old, new) in before.links.iter().zip(&reparsed.links) {
            assert_eq!(
                (&old.kind, old.embed, &old.heading, &old.alias),
                (&new.kind, new.embed, &new.heading, &new.alias),
                "form of the link from {} in {new_path}",
                old.target
            );
            let expected = index.resolve(&old.target, old_path).map(|file| move_path(&plan, file));
            assert_eq!(
                after.resolve(&new.target, new_path),
                expected.as_ref(),
                "{} became {} in {new_path}",
                old.target,
                new.target
            );
            if expected.is_none() {
                assert_eq!(old.target, new.target, "an unresolved link was edited in {new_path}");
            }
        }
    }
}

const PARTS: &str = "[[Old]] [[Old|alias]] [[Old#Heading]] [[Old#Heading|alias]] ![[Old]] [[Old#Some heading|a]] \
     [[sub/Old]] [[Old.md]] [text](Old) [](<Old#Some heading>)";

#[test]
fn moving_a_note_leaves_a_missing_link_alone() {
    let index = vault_index(&[("a.md", "[[missing]]")], &[]);
    assert!(index.rename_edits(&path_moves(&[("a.md", "b.md")])).is_empty());
}

#[test]
fn rename_edits_keep_what_a_link_keeps() {
    let notes = [("a.md", PARTS)];
    let files = ["sub/Old.md"];
    let moves = [("sub/Old.md", "other/New.md")];
    check_rename(&notes, &files, &moves);

    let index = vault_index(&notes, &files);
    let edits = index.rename_edits(&path_moves(&moves));
    assert_eq!(
        edit_texts(&edits, "a.md"),
        [
            "[[New]]",
            "[[New|alias]]",
            "[[New#Heading]]",
            "[[New#Heading|alias]]",
            "![[New]]",
            "[[New#Some heading|a]]",
            "[[other/New]]",
            "[[New.md]]",
            "[text](New)",
            "[](<New#Some heading>)",
        ]
    );
}

#[test]
fn rename_edits_escape_a_space_in_a_markdown_destination() {
    let notes = [("a.md", "[see it](Old) and [[Old]] and [ok](Old)")];
    let files = ["space/Old.md"];
    let moves = [("space/Old.md", "space/New Note.md")];
    check_rename(&notes, &files, &moves);

    let index = vault_index(&notes, &files);
    let edits = index.rename_edits(&path_moves(&moves));
    assert_eq!(edit_texts(&edits, "a.md"), ["[see it](New%20Note)", "[[New Note]]", "[ok](New%20Note)"]);
}

#[test]
fn rename_edits_leave_a_bare_name_alone_when_only_the_folder_changes() {
    let notes = [("notes/b.md", "[[a]] and [[notes/a]]"), ("notes/a.md", "no links")];
    let moves = [("notes/a.md", "other/a.md")];
    check_rename(&notes, &[], &moves);

    let index = vault_index(&notes, &[]);
    let edits = index.rename_edits(&path_moves(&moves));
    assert_eq!(edit_texts(&edits, "notes/b.md"), ["[[other/a]]"]);
}

#[test]
fn rename_edits_write_a_path_when_a_bare_name_becomes_ambiguous() {
    let notes = [("x/x.md", "[[Note]]"), ("a/Note.md", "a"), ("c/Note.md", "c")];
    let moves = [("a/Note.md", "z/Note.md")];
    check_rename(&notes, &[], &moves);

    let index = vault_index(&notes, &[]);
    let edits = index.rename_edits(&path_moves(&moves));
    assert_eq!(edit_texts(&edits, "x/x.md"), ["[[z/Note]]"]);
}

#[test]
fn rename_edits_leave_links_that_still_mean_the_same_file() {
    let notes = [("x.md", "[[missing]] and [[Note]]"), ("c/Note.md", "c"), ("deep/Note.md", "deep")];
    let moves = [("deep/Note.md", "z/Note.md")];
    check_rename(&notes, &[], &moves);

    let index = vault_index(&notes, &[]);
    assert!(index.rename_edits(&path_moves(&moves)).is_empty());
}

#[test]
fn rename_edits_leave_a_link_through_an_alias_alone() {
    let notes = [("x.md", "[[Alpha]]"), ("a/N.md", "---\naliases: [Alpha, Beta]\n---\n")];
    let moves = [("a/N.md", "b/N.md")];
    check_rename(&notes, &[], &moves);

    let index = vault_index(&notes, &[]);
    assert!(index.rename_edits(&path_moves(&moves)).is_empty());
}

#[test]
fn renaming_a_file_to_an_alias_keeps_embeds_on_the_original_note() {
    let source = "😀 ![[GUIDE#^part|例]]\r\n![例](guide#^part)\r\n[[missing]]";
    let notes = [("start.md", source), ("Manual.md", "---\naliases: [Guide]\n---\n")];
    let index = vault_index(&notes, &["Other.md"]);
    let edits = index.rename_edits(&path_moves(&[("Other.md", "Guide.md")]));
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0].0, path("start.md"));
    assert_eq!(apply_edits(source, &edits[0].1), "😀 ![[Manual#^part|例]]\r\n![例](Manual#^part)\r\n[[missing]]");
}

#[test]
fn rename_escapes_literal_percent_and_hash_before_the_fragment() {
    let notes = [("start.md", "![图](Old.png#part)")];
    let files = ["Old.png"];
    let moves = [("Old.png", "图 10%#(2).png")];
    check_rename(&notes, &files, &moves);
    let edits = vault_index(&notes, &files).rename_edits(&path_moves(&moves));
    assert_eq!(edit_texts(&edits, "start.md"), ["![图](图%2010%25%23%282%29.png#part)"]);
}

#[test]
fn rename_edits_of_a_note_that_links_to_itself() {
    let notes = [("a.md", "self [[a]] and [[a|me]]")];
    let moves = [("a.md", "b.md")];
    check_rename(&notes, &[], &moves);

    let index = vault_index(&notes, &[]);
    let edits = index.rename_edits(&path_moves(&moves));
    assert_eq!(edit_texts(&edits, "a.md"), ["[[b]]", "[[b|me]]"]);
}

#[test]
fn rename_edits_of_a_note_that_was_resolved_by_its_folder() {
    let notes = [("notes/Index.md", "[[Note]]"), ("notes/Note.md", "one"), ("deep/Note.md", "two")];
    let moves = [("notes/Index.md", "other/Index.md")];
    check_rename(&notes, &[], &moves);

    let index = vault_index(&notes, &[]);
    let edits = index.rename_edits(&path_moves(&moves));
    assert_eq!(edit_texts(&edits, "notes/Index.md"), ["[[notes/Note]]"]);
}

#[test]
fn rename_edits_of_a_moved_folder() {
    let notes = [
        ("folder/a.md", "[[b]] and [[c]]"),
        ("folder/b.md", "[[a]]"),
        ("folder/c.md", "[[folder/a]]"),
        ("out.md", "[[folder/a]] and [[folder/b]]"),
    ];
    let moves = [("folder/a.md", "moved/a.md"), ("folder/b.md", "moved/b.md"), ("folder/c.md", "moved/c.md")];
    check_rename(&notes, &[], &moves);

    let index = vault_index(&notes, &[]);
    let edits = index.rename_edits(&path_moves(&moves));
    assert!(edit_texts(&edits, "folder/a.md").is_empty());
    assert!(edit_texts(&edits, "folder/b.md").is_empty());
    assert_eq!(edit_texts(&edits, "folder/c.md"), ["[[moved/a]]"]);
    assert_eq!(edit_texts(&edits, "out.md"), ["[[moved/a]]", "[[moved/b]]"]);
}

#[test]
fn rename_edits_are_sorted_and_only_for_notes_that_change() {
    let notes = [("x.md", "first [[One]] then [[Two]]"), ("keep.md", "[[Keep me]]"), ("z.md", "[[One]]")];
    let files = ["name/One.md", "name/Two.md", "name/Keep me.md"];
    let moves = [("name/One.md", "name/Renamed.md"), ("name/Two.md", "name/Also.md")];
    check_rename(&notes, &files, &moves);

    let index = vault_index(&notes, &files);
    let edits = index.rename_edits(&path_moves(&moves));
    assert_eq!(edits.iter().map(|(note_path, _)| note_path.as_str()).collect::<Vec<_>>(), ["x.md", "z.md"]);
    assert_eq!(edit_texts(&edits, "x.md"), ["[[Renamed]]", "[[Also]]"]);
    assert_eq!(edit_ranges(&edits, "x.md"), [6..13, 19..26]);
}

#[test]
fn rename_edits_still_write_a_vault_root_path_for_a_relative_path_that_breaks() {
    let notes = [("a/b/Start.md", "[[../X]]")];
    let files = ["a/X.md"];
    let moves = [("a/X.md", "new/X.md")];
    check_rename(&notes, &files, &moves);

    let index = vault_index(&notes, &files);
    let edits = index.rename_edits(&path_moves(&moves));
    assert_eq!(edit_texts(&edits, "a/b/Start.md"), ["[[new/X]]"]);
}

#[test]
fn rename_edits_of_nothing_are_empty() {
    let index = vault_index(&[("a.md", "[[b]]"), ("b.md", "no links")], &[]);
    assert!(index.rename_edits(&[]).is_empty());
    assert!(index.rename_edits(&path_moves(&[("ghost.md", "moved/ghost.md")])).is_empty());
}

// ------------------------------------------------- rename_edits_in

const CARD: &str = "[[Alpha]] [[notes/Alpha]] [[Alpha|shown]] [[Alpha#Heading]] [[notes/Alpha#Heading|alias]] \
     ![[notes/Alpha]] [[notes/Alpha.md]] [text](Alpha) [[Beta]] [[image/pic.png]]";

#[test]
fn rename_edits_in_a_text_that_is_not_a_note_keep_what_a_link_keeps() {
    let index = vault_index(&[("notes/Alpha.md", "one"), ("notes/Beta.md", "two")], &["image/pic.png"]);
    let moves = path_moves(&[("notes/Alpha.md", "other/Alpha.md"), ("image/pic.png", "photo/pic.png")]);

    let edits = index.rename_edits_in(&path("board.canvas"), &olivin_markdown::parse(CARD).links, &moves);
    assert_eq!(
        edits.iter().map(|edit| edit.text.as_str()).collect::<Vec<_>>(),
        [
            "[[other/Alpha]]",
            "[[other/Alpha#Heading|alias]]",
            "![[other/Alpha]]",
            "[[other/Alpha.md]]",
            "[[photo/pic.png]]",
        ]
    );
    // A bare name that still means the same file, and a file that did not
    // move, keep their links as they are.
    assert_eq!(
        apply_edits(CARD, &edits),
        "[[Alpha]] [[other/Alpha]] [[Alpha|shown]] [[Alpha#Heading]] [[other/Alpha#Heading|alias]] \
         ![[other/Alpha]] [[other/Alpha.md]] [text](Alpha) [[Beta]] [[photo/pic.png]]"
    );
}

#[test]
fn rename_edits_in_of_a_text_below_a_moved_folder_checks_every_link() {
    let index = vault_index(&[("notes/a.md", "a"), ("notes/b.md", "b"), ("out/a.md", "other")], &[]);
    let moves = path_moves(&[("notes/a.md", "moved/a.md"), ("notes/b.md", "moved/b.md")]);
    let from = path("notes/board.canvas");

    // The board moved with its folder.
    let card = "[[b]]";
    let edits = index.rename_edits_in(&from, &olivin_markdown::parse(card).links, &moves);
    assert_eq!(apply_edits(card, &edits), "[[b]]", "the bare name still means notes/b.md");

    assert!(index.rename_edits_in(&from, &[], &moves).is_empty());
    assert!(index.rename_edits_in(&from, &olivin_markdown::parse(card).links, &[]).is_empty());
}

// ------------------------------------------------- local_graph

fn chain_index() -> LinkIndex {
    index_of(&[], &[("a.md", note(&["b"])), ("b.md", note(&["c"])), ("c.md", note(&["d"])), ("d.md", note(&[]))])
}

fn star_index() -> LinkIndex {
    index_of(
        &[],
        &[
            ("hub.md", note(&["one", "two", "three"])),
            ("one.md", note(&[])),
            ("two.md", note(&[])),
            ("three.md", note(&[])),
        ],
    )
}

#[test]
fn local_graph_of_a_chain_grows_with_the_depth() {
    let index = chain_index();
    let options = GraphOptions::default();
    assert_eq!(ids(&index.local_graph(&path("b.md"), 0, &options)), ["b.md"]);
    assert_eq!(ids(&index.local_graph(&path("b.md"), 1, &options)), ["a.md", "b.md", "c.md"]);
    assert_eq!(ids(&index.local_graph(&path("b.md"), 2, &options)), ["a.md", "b.md", "c.md", "d.md"]);
    assert_eq!(ids(&index.local_graph(&path("b.md"), 9, &options)), ["a.md", "b.md", "c.md", "d.md"]);
}

#[test]
fn local_graph_of_a_star_takes_edges_in_both_directions() {
    let index = star_index();
    let options = GraphOptions::default();
    let centre = index.local_graph(&path("hub.md"), 1, &options);
    assert_eq!(ids(&centre), ["hub.md", "one.md", "three.md", "two.md"]);
    assert_eq!(edge_pairs(&centre), [("hub.md", "one.md"), ("hub.md", "three.md"), ("hub.md", "two.md")]);
    assert_eq!(kind_of(&centre, "hub.md").map(|node| node.degree), Some(3));
    assert_degrees(&centre);

    // A leaf only sees the hub one edge away; the other leaves are two away.
    let leaf = index.local_graph(&path("one.md"), 1, &options);
    assert_eq!(ids(&leaf), ["hub.md", "one.md"]);
    assert_eq!(kind_of(&leaf, "hub.md").map(|node| node.degree), Some(1));
    assert_degrees(&leaf);

    let leaf = index.local_graph(&path("one.md"), 2, &options);
    assert_eq!(ids(&leaf), ["hub.md", "one.md", "three.md", "two.md"]);
    assert_eq!(kind_of(&leaf, "hub.md").map(|node| node.degree), Some(3));
    assert_degrees(&leaf);
}

#[test]
fn deleting_an_alias_owner_connects_notes_through_one_unresolved_target() {
    let mut index = vault_index(&[("a.md", "[[ÜBER]]"), ("b.md", "[[über]]"), ("c.md", "---\nalias: Über\n---")], &[]);
    let center = path("a.md");
    let options = GraphOptions::default();
    assert_eq!(ids(&index.local_graph(&center, 1, &options)), ["a.md", "c.md"]);
    index.remove(&path("c.md"));
    let graph = index.local_graph(&center, 2, &options);
    assert_eq!(edge_pairs(&graph), [("?über", "a.md"), ("?über", "b.md")]);
    assert_degrees(&graph);
    assert_eq!(ids(&index.local_graph(&center, 2, &GraphOptions { unresolved: false, ..options })), ["a.md"]);
    index.set_note(path("Über.md"), note(&[]));
    assert_eq!(ids(&index.local_graph(&center, 2, &options)), ["a.md", "b.md", "Über.md"]);
}

#[test]
fn local_graph_keeps_edges_between_neighbours_at_the_depth_limit() {
    let index = vault_index(&[("a.md", "[[b]]"), ("b.md", "[[c]] [[d]]"), ("c.md", "[[a]]"), ("d.md", "")], &[]);
    let graph = index.local_graph(&path("a.md"), 1, &GraphOptions::default());
    assert_eq!(edge_pairs(&graph), [("a.md", "b.md"), ("a.md", "c.md"), ("b.md", "c.md")]);
    assert_degrees(&graph);
}

#[test]
fn local_graph_of_an_unknown_centre_is_empty() {
    let index = chain_index();
    let local = index.local_graph(&path("missing.md"), 2, &GraphOptions::default());
    assert!(local.nodes.is_empty());
    assert!(local.edges.is_empty());
}

#[test]
fn local_graph_follows_the_options() {
    let index = index_of(
        &["img/photo.png"],
        &[("a.md", note_with(&["Alpha"], &["rust"], &["b", "missing", "photo.png"])), ("b.md", note(&["a"]))],
    );

    let defaults = index.local_graph(&path("b.md"), 1, &GraphOptions::default());
    assert_eq!(ids(&defaults), ["a.md", "b.md"]);

    let unresolved = index.local_graph(&path("a.md"), 1, &GraphOptions::default());
    assert_eq!(ids(&unresolved), ["?missing", "a.md", "b.md"]);

    let without = index.local_graph(&path("a.md"), 1, &GraphOptions { unresolved: false, ..GraphOptions::default() });
    assert_eq!(ids(&without), ["a.md", "b.md"]);

    let tagged = index.local_graph(&path("a.md"), 1, &GraphOptions { tags: true, ..GraphOptions::default() });
    assert_eq!(ids(&tagged), ["#rust", "?missing", "a.md", "b.md"]);
    assert_eq!(kind_of(&tagged, "#rust").map(|node| node.degree), Some(1));

    let attached = index.local_graph(&path("a.md"), 1, &GraphOptions { attachments: true, ..GraphOptions::default() });
    assert_eq!(ids(&attached), ["?missing", "a.md", "b.md", "img/photo.png"]);
    assert_eq!(kind_of(&attached, "img/photo.png").map(|node| node.kind), Some(NodeKind::Attachment));

    // As in `graph`, a node without an edge is dropped when orphans are not wanted.
    let orphans = index.local_graph(&path("a.md"), 0, &GraphOptions { orphans: false, ..GraphOptions::default() });
    assert!(orphans.nodes.is_empty());
}

/// The local graph must be the part of the whole graph around `center`.
fn local_agrees_with_graph(index: &LinkIndex, center: &str, depth: u32, options: &GraphOptions) {
    let graph = index.graph(options);
    let local = index.local_graph(&path(center), depth, options);
    let nodes = ids(&local);
    assert_eq!(nodes, ids(&graph).into_iter().filter(|id| nodes.contains(id)).collect::<Vec<_>>(), "{center}");
    for node in &local.nodes {
        let whole = graph.nodes.iter().find(|other| other.id == node.id);
        assert_eq!(whole.map(|other| (&other.label, other.kind)), Some((&node.label, node.kind)), "node {}", node.id);
    }
    let edges: Vec<(&str, &str)> =
        edge_pairs(&graph).into_iter().filter(|(a, b)| nodes.contains(a) && nodes.contains(b)).collect();
    assert_eq!(edge_pairs(&local), edges, "edges around {center}");
    assert_degrees(&local);
}

#[test]
fn local_graph_agrees_with_the_whole_graph() {
    let index = index_of(
        &["img/photo.png", "Board.canvas"],
        &[
            ("a.md", note_with(&["Alpha"], &["rust"], &["b", "Board", "missing", "photo.png"])),
            ("b.md", note(&["a", "c"])),
            ("c.md", note(&["d", "rust"])),
            ("d.md", note(&[])),
            ("e.md", note(&["missing"])),
        ],
    );
    for options in [
        GraphOptions::default(),
        GraphOptions { unresolved: true, tags: true, attachments: true, orphans: true, ..GraphOptions::default() },
        GraphOptions { unresolved: false, tags: false, attachments: false, orphans: false, ..GraphOptions::default() },
    ] {
        for center in ["a.md", "b.md", "c.md", "e.md"] {
            for depth in 0..4 {
                local_agrees_with_graph(&index, center, depth, &options);
            }
        }
    }
}

#[test]
fn local_graph_is_the_same_every_time() {
    let index = star_index();
    let options = GraphOptions::default();
    assert_eq!(index.local_graph(&path("one.md"), 2, &options), index.local_graph(&path("one.md"), 2, &options));
}

/// `c` in the middle: `a` and `x` lead to it (`x` through `a`), it leads to `b` and on to `y`,
/// and `a` links to `b`, a link that is on no way from `c` and none to it.
fn directions_index() -> LinkIndex {
    index_of(
        &[],
        &[
            ("a.md", note(&["c", "b"])),
            ("b.md", note(&["y"])),
            ("c.md", note(&["b"])),
            ("x.md", note(&["a"])),
            ("y.md", note(&[])),
        ],
    )
}

fn directions(incoming: bool, outgoing: bool, neighbours: bool) -> GraphData {
    let options = GraphOptions { incoming, outgoing, neighbours, ..GraphOptions::default() };
    directions_index().local_graph(&path("c.md"), 2, &options)
}

#[test]
fn local_graph_with_every_switch_on_is_the_graph_of_before() {
    let graph = directions(true, true, true);
    assert_eq!(ids(&graph), ["a.md", "b.md", "c.md", "x.md", "y.md"]);
    assert_eq!(
        edge_pairs(&graph),
        [("a.md", "b.md"), ("a.md", "c.md"), ("a.md", "x.md"), ("b.md", "c.md"), ("b.md", "y.md")]
    );
    assert_degrees(&graph);
}

#[test]
fn local_graph_incoming_links_alone() {
    let graph = directions(true, false, false);
    assert_eq!(ids(&graph), ["a.md", "c.md", "x.md"]);
    assert_eq!(edge_pairs(&graph), [("a.md", "c.md"), ("a.md", "x.md")]);
    assert_degrees(&graph);
}

#[test]
fn local_graph_outgoing_links_alone() {
    let graph = directions(false, true, false);
    assert_eq!(ids(&graph), ["b.md", "c.md", "y.md"]);
    assert_eq!(edge_pairs(&graph), [("b.md", "c.md"), ("b.md", "y.md")]);
    assert_degrees(&graph);
}

#[test]
fn local_graph_neighbour_links_need_a_way_from_the_centre() {
    // Alone they reach nothing from the centre.
    assert_eq!(ids(&directions(false, false, true)), ["c.md"]);
    assert_eq!(ids(&directions(false, false, false)), ["c.md"]);

    let with_incoming = directions(true, false, true);
    assert_eq!(ids(&with_incoming), ["a.md", "b.md", "c.md", "x.md"]);
    assert_eq!(edge_pairs(&with_incoming), [("a.md", "b.md"), ("a.md", "c.md"), ("a.md", "x.md")]);

    let with_outgoing = directions(false, true, true);
    assert_eq!(ids(&with_outgoing), ["a.md", "b.md", "c.md", "y.md"]);
    assert_eq!(edge_pairs(&with_outgoing), [("a.md", "b.md"), ("b.md", "c.md"), ("b.md", "y.md")]);

    let without = directions(true, true, false);
    assert_eq!(edge_pairs(&without), [("a.md", "c.md"), ("a.md", "x.md"), ("b.md", "c.md"), ("b.md", "y.md")]);
    assert_degrees(&without);
}

#[test]
fn local_graph_without_links_keeps_the_centre_only_while_orphans_are_wanted() {
    let options = GraphOptions { incoming: false, outgoing: false, neighbours: false, ..GraphOptions::default() };
    assert_eq!(ids(&directions_index().local_graph(&path("c.md"), 2, &options)), ["c.md"]);
    let none = GraphOptions { orphans: false, ..options };
    assert!(directions_index().local_graph(&path("c.md"), 2, &none).nodes.is_empty());
}

// ------------------------------------------------- benchmarks

/// 10,000 notes with 44,000 links, `n<number>` naming the file it points at.
fn bench_index() -> LinkIndex {
    let count = 10_000;
    let mut index = LinkIndex::new();
    for i in 0..count {
        let links: Vec<String> =
            (1..=if i < 4000 { 5 } else { 4 }).map(|step| format!("n{}", (i + step * 7) % count)).collect();
        index.set_note(path(&format!("notes/n{i}.md")), note(&links.iter().map(String::as_str).collect::<Vec<_>>()));
    }
    index
}

#[test]
#[ignore = "benchmark: cargo test -p olivin-index -- --ignored --nocapture"]
fn bench_rename_edits_one_move() {
    let index = bench_index();
    let moves = [(path("notes/n42.md"), path("archive/renamed.md"))];
    index.rename_edits(&moves);

    let started = Instant::now();
    let edits = index.rename_edits(&moves);
    let millis = started.elapsed().as_secs_f64() * 1000.0;
    println!("bench_rename_edits_one_move: {millis:.3} ms on 10,000 notes and 44,000 links");

    assert!(!edits.is_empty());
    assert!(millis < 20.0, "rename_edits took {millis:.3} ms");
}

#[test]
#[ignore = "benchmark: cargo test -p olivin-index -- --ignored --nocapture"]
fn bench_local_graph_depth_2() {
    let index = bench_index();
    let options = GraphOptions::default();
    index.local_graph(&path("notes/n0.md"), 2, &options);

    let started = Instant::now();
    let local = index.local_graph(&path("notes/n0.md"), 2, &options);
    let millis = started.elapsed().as_secs_f64() * 1000.0;
    println!("bench_local_graph_depth_2: {millis:.3} ms on 10,000 notes and 44,000 links");

    assert!(!local.nodes.is_empty() && !local.edges.is_empty());
    assert!(millis < 5.0, "local_graph took {millis:.3} ms");
}

#[test]
fn the_links_of_a_note_are_those_it_was_last_given_with() {
    let mut index = index_of(&["a.md", "b.md", "pic.png"], &[("a.md", note(&["b", "pic.png"]))]);
    let targets = |index: &LinkIndex, of: &str| -> Vec<String> {
        index.links(&path(of)).iter().map(|link| link.target.clone()).collect()
    };
    assert_eq!(targets(&index, "a.md"), ["b", "pic.png"]);
    assert!(index.links(&path("b.md")).is_empty());
    assert!(index.links(&path("pic.png")).is_empty());

    index.set_note(path("a.md"), note(&["b"]));
    assert_eq!(targets(&index, "a.md"), ["b"]);
    index.remove(&path("a.md"));
    assert!(index.links(&path("a.md")).is_empty());
}

#[test]
fn rename_edits_keep_the_escaped_bar_of_a_link_in_a_table() {
    let notes = [("a.md", "| a | b |\n| --- | --- |\n| [[Old\\|Name]] | [[Old#Part\\|Name]] |")];
    let index = vault_index(&notes, &["Old.md"]);
    let edits = index.rename_edits(&path_moves(&[("Old.md", "New.md")]));
    assert_eq!(edit_texts(&edits, "a.md"), ["[[New\\|Name]]", "[[New#Part\\|Name]]"]);
}
