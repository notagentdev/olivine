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
    let index = index_of(&["img/photo.png", "unlinked.png"], &[("a.md", note(&["photo.png"])), ("b.md", note(&[]))]);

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
    let options = GraphOptions { unresolved: true, tags: true, attachments: true, orphans: true };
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

    let options = GraphOptions { unresolved: true, tags: true, attachments: true, orphans: true };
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
