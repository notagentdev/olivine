use std::time::Instant;

use super::*;
use olivin_core::Heading;

fn path(text: &str) -> VaultPath {
    VaultPath::new(text).unwrap()
}

fn note_with(tags: &[&str]) -> ParsedNote {
    ParsedNote { tags: tags.iter().map(|tag| tag.to_string()).collect(), ..Default::default() }
}

fn index_of(notes: &[(&str, ParsedNote)]) -> LinkIndex {
    let mut index = LinkIndex::new();
    for (note_path, parsed) in notes {
        index.set_note(path(note_path), parsed.clone());
    }
    index
}

fn counts(index: &LinkIndex) -> Vec<(String, u32)> {
    index.tags().into_iter().map(|tag| (tag.tag, tag.notes)).collect()
}

fn tagged(index: &LinkIndex, tag: &str) -> Vec<String> {
    index.tagged(tag).iter().map(|path| path.as_str().to_string()).collect()
}

fn vault() -> LinkIndex {
    index_of(&[
        ("a.md", note_with(&["a"])),
        ("b.md", note_with(&["a/b"])),
        ("c.md", note_with(&["a/b/c"])),
        ("d.md", note_with(&["A"])),
        ("e.md", note_with(&["x"])),
    ])
}

#[test]
fn counts_a_tag_with_every_note_below_it() {
    let index = vault();
    assert_eq!(
        counts(&index),
        vec![("a".to_string(), 4), ("a/b".to_string(), 2), ("a/b/c".to_string(), 1), ("x".to_string(), 1),]
    );
}

#[test]
fn a_note_written_with_the_same_tag_twice_counts_once() {
    let index = index_of(&[("a.md", note_with(&["a", "a"])), ("b.md", note_with(&["a"]))]);
    assert_eq!(counts(&index), vec![("a".to_string(), 2)]);
}

#[test]
fn tags_are_sorted_by_name_without_case_and_keep_the_first_spelling() {
    let index =
        index_of(&[("a.md", note_with(&["Beta"])), ("b.md", note_with(&["alpha"])), ("c.md", note_with(&["BETA"]))]);
    assert_eq!(counts(&index), vec![("alpha".to_string(), 1), ("Beta".to_string(), 2)]);
}

#[test]
fn a_parent_tag_is_spelled_as_the_first_note_writes_it() {
    let index = index_of(&[("a.md", note_with(&["Work/Idea"]))]);
    assert_eq!(counts(&index), vec![("Work".to_string(), 1), ("Work/Idea".to_string(), 1)]);
}

#[test]
fn tagged_finds_a_tag_and_everything_below_it() {
    let index = vault();
    assert_eq!(tagged(&index, "a"), ["a.md", "b.md", "c.md", "d.md"]);
    assert_eq!(tagged(&index, "a/b"), ["b.md", "c.md"]);
    assert_eq!(tagged(&index, "#A/B/C"), ["c.md"]);
    assert!(tagged(&index, "nope").is_empty());
    assert!(tagged(&index, "").is_empty());
    assert!(tagged(&index, "#").is_empty());
}

#[test]
fn set_note_and_remove_keep_the_tags_in_step() {
    let mut index = vault();
    index.set_note(path("a.md"), note_with(&["other"]));
    assert_eq!(tagged(&index, "a"), ["b.md", "c.md", "d.md"]);
    assert_eq!(tagged(&index, "other"), ["a.md"]);
    assert!(counts(&index).iter().all(|(tag, notes)| tag != "a" || *notes == 3));

    index.set_note(path("b.md"), ParsedNote::default());
    assert_eq!(tagged(&index, "a/b"), ["c.md"]);

    index.remove(&path("c.md"));
    assert_eq!(tagged(&index, "a"), ["d.md"]);
    // With `a.md` and `b.md` out, `A` of `d.md` is the first spelling left.
    assert_eq!(counts(&index), vec![("A".to_string(), 1), ("other".to_string(), 1), ("x".to_string(), 1)]);
}

#[test]
fn a_tag_from_the_front_matter_counts_like_a_written_one() {
    let index = index_of(&[
        ("a.md", olivin_markdown::parse("---\ntags: [Idea]\n---\ntext\n")),
        ("b.md", olivin_markdown::parse("#idea and #Idea here\n")),
    ]);
    assert_eq!(counts(&index), vec![("Idea".to_string(), 2)]);
    assert_eq!(tagged(&index, "idea"), ["a.md", "b.md"]);
}

fn described() -> ParsedNote {
    ParsedNote {
        title: Some("Read me".to_string()),
        aliases: vec!["There".to_string(), "Here".to_string()],
        headings: vec![
            Heading { level: 1, text: "Read me".to_string(), offset: 0 },
            Heading { level: 2, text: "Details".to_string(), offset: 12 },
        ],
        ..Default::default()
    }
}

#[test]
fn title_aliases_and_headings_are_what_the_note_said() {
    let mut index = index_of(&[("a.md", described())]);
    assert_eq!(index.title(&path("a.md")), Some("Read me"));
    assert_eq!(index.aliases(&path("a.md")), ["There", "Here"]);
    assert_eq!(
        index.headings(&path("a.md")).iter().map(|heading| heading.text.as_str()).collect::<Vec<_>>(),
        ["Read me", "Details"]
    );

    index.set_note(path("a.md"), ParsedNote { title: Some("Later".to_string()), ..Default::default() });
    assert_eq!(index.title(&path("a.md")), Some("Later"));
    assert!(index.aliases(&path("a.md")).is_empty());
    assert!(index.headings(&path("a.md")).is_empty());

    index.add_file(path("img/photo.png"));
    for other in ["img/photo.png", "unknown.md"] {
        assert_eq!(index.title(&path(other)), None);
        assert!(index.aliases(&path(other)).is_empty());
        assert!(index.headings(&path(other)).is_empty());
    }
}

fn link_vault() -> LinkIndex {
    index_of(&[
        ("a/Harbor.md", ParsedNote::default()),
        ("b/Harbor.md", ParsedNote::default()),
        ("c/Other.md", ParsedNote::default()),
        ("img/photo.png", ParsedNote::default()),
    ])
}

#[test]
fn link_text_is_the_bare_name_when_that_is_enough() {
    let index = link_vault();
    let from = path("c/Other.md");
    assert_eq!(index.link_text(&path("a/Harbor.md"), &from), "Harbor");
    assert_eq!(index.link_text(&path("img/photo.png"), &from), "photo.png");
}

#[test]
fn link_text_is_the_path_when_the_bare_name_is_ambiguous() {
    let index = link_vault();
    let from = path("c/Other.md");
    assert_eq!(index.resolve("Harbor", &from), Some(&path("a/Harbor.md")));
    assert_eq!(index.link_text(&path("b/Harbor.md"), &from), "b/Harbor");
    assert_eq!(index.link_text(&path("c/Other.md"), &from), "Other");
}

#[test]
fn link_text_always_resolves_to_the_file_it_was_made_for() {
    let adjectives = ["Quiet", "Hidden", "Golden", "Broken", "Slow", "Bright", "Narrow", "Distant"];
    let nouns = ["Harbor", "Meridian", "Lighthouse", "Orchard", "Furnace", "Compass", "Lantern", "Terrace"];
    let mut index = LinkIndex::new();
    let mut paths = Vec::new();
    for (step, adjective) in adjectives.iter().enumerate() {
        for (place, noun) in nouns.iter().enumerate() {
            for folder in ["notes", "notes/nested"] {
                let note_path = path(&format!("{folder}/{}/{adjective} {noun}.md", step + place));
                index.add_file(note_path.clone());
                paths.push(note_path);
            }
        }
    }
    assert_eq!(paths.len(), 128);
    let from = path("notes/elsewhere.md");
    index.add_file(from.clone());
    for to in &paths {
        let text = index.link_text(to, &from);
        assert_eq!(index.resolve(&text, &from), Some(to), "`{text}` for {to}");
    }
}

// ------------------------------------------------------------ benchmarks

/// xorshift64: the benchmark input is the same on every run.
struct Rng(u64);

impl Rng {
    fn below(&mut self, limit: usize) -> usize {
        if limit == 0 {
            return 0;
        }
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x % limit as u64) as usize
    }

    fn pick(&mut self, items: &[&'static str]) -> &'static str {
        items.get(self.below(items.len())).copied().unwrap_or_default()
    }
}

const AREAS: &[&str] =
    &["work", "home", "ideas", "reading", "people", "places", "projects", "archive", "inbox", "journal"];

const TOPICS: &[&str] =
    &["rust", "gpui", "design", "notes", "graph", "search", "tags", "links", "canvas", "theme", "layout", "code"];

#[test]
#[ignore = "benchmark: prints the time"]
fn benchmark_tags_over_ten_thousand_notes() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let mut index = LinkIndex::new();
    for number in 0..10_000 {
        let area = rng.pick(AREAS);
        let topic = rng.pick(TOPICS);
        let mut tags = vec![format!("{area}/{topic}")];
        for _ in 0..rng.below(4) {
            tags.push(format!("{}/{}/{}", rng.pick(AREAS), rng.pick(TOPICS), number % 97));
        }
        let parsed = ParsedNote { tags, ..Default::default() };
        index.set_note(path(&format!("notes/{area}/{topic}/{number}.md")), parsed);
    }
    let start = Instant::now();
    let all = index.tags();
    println!("tags over 10,000 notes: {:?}, {} tags", start.elapsed(), all.len());
    assert!(!all.is_empty());
    let start = Instant::now();
    let tagged = index.tagged("work/rust");
    println!("tagged `work/rust`: {:?}, {} notes", start.elapsed(), tagged.len());
    assert!(!tagged.is_empty());
}
