use std::time::Instant;

use super::*;

fn path(text: &str) -> VaultPath {
    VaultPath::new(text).unwrap()
}

fn index(notes: &[(&str, &str)]) -> SearchIndex {
    let mut index = SearchIndex::new();
    for (note_path, text) in notes {
        index.set(path(note_path), text);
    }
    index
}

fn texts(results: &[SearchResult]) -> Vec<&str> {
    results.iter().map(|result| result.path.as_str()).collect()
}

fn mentions(index: &SearchIndex, names: &[&str], text: &str) -> Vec<SearchResult> {
    index.unlinked_mentions(names, &path(text), 20)
}

#[test]
fn finds_a_name_as_a_whole_word_without_case() {
    let index = index(&[("target.md", "Harbor, the note itself"), ("other.md", "The Harbor is quiet. HARBOR again.")]);
    let results = mentions(&index, &["Harbor"], "target.md");
    assert_eq!(texts(&results), ["other.md"]);
    let result = results.first().unwrap();
    assert!(!result.name_match);
    assert_eq!(result.count, 2);
    let hit = result.lines.first().unwrap();
    assert_eq!(hit.line, 0);
    assert_eq!(hit.offset, 0);
    assert_eq!(hit.text, "The Harbor is quiet. HARBOR again.");
    assert_eq!(hit.matches.len(), 2);
    for range in &hit.matches {
        assert!(hit.text.get(range.clone()).is_some_and(|found| found.eq_ignore_ascii_case("harbor")));
    }
}

#[test]
fn needs_a_word_boundary_on_both_sides() {
    let index = index(&[("a.md", "Names and xHarbor and Harbor_ and Harbor.")]);
    assert_eq!(mentions(&index, &["Harbor"], "target.md").first().map(|result| result.count), Some(1));
    assert!(mentions(&index, &["Name"], "target.md").is_empty());
    assert!(mentions(&index, &["Harbors"], "target.md").is_empty());
}

#[test]
fn a_name_of_two_words_matches_across_runs_of_spaces() {
    let index = index(&[("a.md", "a narrow  harbor here"), ("b.md", "a narrowharbor here")]);
    let results = mentions(&index, &["Narrow Harbor"], "target.md");
    assert_eq!(texts(&results), ["a.md"]);
    assert_eq!(results.first().map(|result| result.count), Some(1));
}

#[test]
fn skips_mentions_inside_links_and_code() {
    let index = index(&[(
        "a.md",
        "See [[Harbor]] and [[Harbor|the harbor]].\n\
         A [the Harbor](Harbor.md) link and ![Harbor](harbor.png).\n\
         Inline `Harbor` and ``Harbor`` code.\n\
         only a Harbor here\n",
    )]);
    let results = mentions(&index, &["Harbor"], "target.md");
    assert_eq!(results.first().map(|result| result.count), Some(1));
    let hit = results.first().and_then(|result| result.lines.first()).unwrap();
    assert_eq!(hit.line, 3);
    assert_eq!(hit.text, "only a Harbor here");
    assert_eq!(hit.matches, vec![7..13]);
}

#[test]
fn only_complete_delimiters_hide_mentions() {
    let index = index(&[("a.md", "---\nHarbor\nUnclosed `Harbor\nInside ``a ` Harbor``")]);
    let hits = mentions(&index, &["Harbor"], "target.md");
    assert_eq!(hits[0].count, 2);
    assert_eq!(hits[0].lines.iter().map(|line| line.text.as_str()).collect::<Vec<_>>(), ["Harbor", "Unclosed `Harbor"]);
    assert!(mentions(&index, &["Harbor town"], "target.md").is_empty());
}

#[test]
fn skips_front_matter_and_fenced_code() {
    let text = "---\ntitle: Harbor\n---\nbody Harbor\n```\nHarbor\n```\nend Harbor\n";
    let index = index(&[("a.md", text)]);
    let result = mentions(&index, &["Harbor"], "target.md").first().cloned().unwrap();
    assert_eq!(result.count, 2);
    assert_eq!(result.lines.iter().map(|hit| hit.line).collect::<Vec<_>>(), [3, 7]);
    for hit in &result.lines {
        assert!(text.get(hit.offset..).is_some_and(|rest| rest.starts_with(&hit.text)), "line {}", hit.line);
    }
}

#[test]
fn reports_aliases_and_paths_in_order_with_a_limit() {
    let index = index(&[("z.md", "the quiet place"), ("a.md", "the quiet place too"), ("m.md", "elsewhere")]);
    let results = mentions(&index, &["Harbor", "Quiet Place"], "target.md");
    assert_eq!(texts(&results), ["a.md", "z.md"]);
    let limited = index.unlinked_mentions(&["Harbor", "quiet place"], &path("target.md"), 1);
    assert_eq!(texts(&limited), ["a.md"]);
}

#[test]
fn reports_at_most_five_lines_but_counts_them_all() {
    let mut text = String::new();
    for line in 0..10 {
        text.push_str(&format!("line {line} Harbor\n"));
    }
    let index = index(&[("a.md", &text)]);
    let result = mentions(&index, &["Harbor"], "target.md").first().cloned().unwrap();
    assert_eq!(result.count, 10);
    assert_eq!(result.lines.len(), 5);
    assert_eq!(result.lines.iter().map(|hit| hit.line).collect::<Vec<_>>(), [0, 1, 2, 3, 4]);
    for hit in &result.lines {
        let range = hit.matches.first().cloned().unwrap();
        assert_eq!(hit.text.get(range), Some("Harbor"));
    }
}

#[test]
fn nothing_to_look_for_finds_nothing() {
    let index = index(&[("a.md", "Harbor")]);
    assert!(index.unlinked_mentions(&[], &path("target.md"), 10).is_empty());
    assert!(index.unlinked_mentions(&["  "], &path("target.md"), 10).is_empty());
    assert!(index.unlinked_mentions(&["Harbor"], &path("target.md"), 0).is_empty());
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
}

const WORDS: &[&str] = &[
    "the",
    "note",
    "idea",
    "thread",
    "sketch",
    "problem",
    "answer",
    "question",
    "later",
    "mostly",
    "because",
    "and",
    "with",
    "from",
    "into",
    "quiet",
    "hidden",
    "golden",
    "narrow",
    "distant",
    "carefully",
    "carefully",
];

const LINKS: &[&str] = &["[[Harbor]]", "[[Quiet Place|there]]", "[the Harbor](Harbor.md)", "`Harbor`"];

#[test]
#[ignore = "benchmark: prints the time"]
fn benchmark_mentions_over_ten_thousand_notes() {
    let mut rng = Rng(0x853c_49e6_748f_ea9b);
    let mut index = SearchIndex::new();
    for number in 0..10_000 {
        let mut text = String::with_capacity(2048);
        while text.len() < 2048 {
            for word in 0..12 {
                if word > 0 {
                    text.push(' ');
                }
                text.push_str(WORDS.get(rng.below(WORDS.len())).copied().unwrap_or_default());
                if rng.below(60) == 0 {
                    text.push(' ');
                    text.push_str(LINKS.get(rng.below(LINKS.len())).copied().unwrap_or_default());
                }
                if rng.below(2400) == 0 {
                    text.push_str(" Quiet Harbor");
                }
            }
            text.push('\n');
        }
        index.set(path(&format!("notes/{}/{number}.md", rng.below(50))), &text);
    }
    index.set(path("notes/Harbor.md"), "the note itself");
    let start = Instant::now();
    let results = index.unlinked_mentions(&["Quiet Harbor"], &path("notes/Harbor.md"), 5000);
    let elapsed = start.elapsed();
    println!("mentions over 10,000 notes: {elapsed:?}, {} notes", results.len());
    assert!(results.len() > 100);
}
