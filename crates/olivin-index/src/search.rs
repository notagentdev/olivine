//! Full-text search over the notes of a vault: which notes contain the words of
//! a query, and where.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use olivin_core::VaultPath;

use crate::properties::PropertyIndex;
use crate::query::{Query, fold};

/// How many bytes of a line a [`LineHit`] keeps, from the first match onwards
/// and before it.
const CUT_AFTER: usize = 200;
const CUT_BEFORE: usize = 60;
/// At most this many lines of one note are reported.
pub(crate) const MAX_LINES: usize = 5;

/// One line of a note that contains a term of the query.
#[derive(Clone, Debug, PartialEq)]
pub struct LineHit {
    /// The line number in the note, counting from 0.
    pub line: u32,
    /// The byte offset of the line's start in the note.
    pub offset: usize,
    /// The line without its line break, cut to about 200 bytes around the first match.
    pub text: String,
    /// The term occurrences in `text`, as byte ranges.
    pub matches: Vec<Range<usize>>,
}

/// A note the query matches.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchResult {
    /// The note that matches.
    pub path: VaultPath,
    /// Whether every term occurs in the path.
    pub name_match: bool,
    /// How often the terms occur in the text.
    pub count: u32,
    /// The first lines that contain a term, at most five.
    pub lines: Vec<LineHit>,
}

/// The text of every note, searchable by word.
#[derive(Clone, Default)]
pub struct SearchIndex {
    /// Sorted, so equal matches come out in path order.
    pub(crate) notes: BTreeMap<VaultPath, Note>,
    /// The tags of the notes that have them.
    tags: BTreeMap<VaultPath, Arc<Vec<String>>>,
    pub(crate) property_index: PropertyIndex,
}

/// What the index keeps per note.
#[derive(Clone)]
pub(crate) struct Note {
    /// The text as it was given, for display.
    pub(crate) text: Arc<str>,
    /// `text` lower-cased. Same bytes and same length, so an offset in one is an
    /// offset in the other.
    pub(crate) lower: Arc<str>,
    /// The path lower-cased, for name matches.
    lower_path: Arc<str>,
}

impl SearchIndex {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets or replaces the text of a note.
    pub fn set(&mut self, path: VaultPath, text: &str) {
        let index = Note { lower: fold(text).into(), text: text.into(), lower_path: fold(path.as_str()).into() };
        self.notes.insert(path, index);
    }

    /// Forgets a note.
    pub fn remove(&mut self, path: &VaultPath) {
        self.notes.remove(path);
        self.tags.remove(path);
        self.property_index.remove(path);
    }

    /// Sets or replaces the tags of a note, as `parse` found them.
    pub fn set_tags(&mut self, path: &VaultPath, tags: Vec<String>) {
        if tags.is_empty() {
            self.tags.remove(path);
        } else {
            self.tags.insert(path.clone(), Arc::new(tags));
        }
    }

    /// Every note `query` matches, sorted by path.
    pub fn matching(&self, query: &Query) -> Vec<VaultPath> {
        self.notes
            .iter()
            .filter(|(path, note)| {
                let tags = self.tags.get(*path).map_or(&[][..], |tags| tags.as_slice());
                query.matches_folded(&note.lower_path, Some(&note.lower), tags, self.property_index.for_note(path))
            })
            .map(|(path, _)| path.clone())
            .collect()
    }

    /// The notes `query` matches, best first, at most `limit`.
    ///
    /// A note matches when every term occurs in its text or its path. Notes
    /// whose path contains every term come first, then the higher occurrence
    /// count, then the smaller path. An empty query matches nothing.
    pub fn search(&self, query: &str, limit: usize) -> Vec<SearchResult> {
        let query = Query::parse(query);
        if query.is_empty() || limit == 0 {
            return Vec::new();
        }
        // Only the terms that can be shown in a note's text give lines and a
        // count; a note that matches by `path:`, `file:` or `tag:` only has none.
        let terms = query.text_terms();

        // (name match, count, path) instead of a whole result: the lines are
        // only worth building for the notes that are returned.
        let mut found: Vec<(bool, u32, &VaultPath)> = Vec::new();
        for (path, note) in &self.notes {
            let tags = self.tags.get(path).map_or(&[][..], |tags| tags.as_slice());
            if !query.matches_folded(&note.lower_path, Some(&note.lower), tags, self.property_index.for_note(path)) {
                continue;
            }
            let name_match = terms.iter().all(|term| note.lower_path.contains(term.as_str()));
            let count = terms.iter().fold(0u32, |count, term| {
                let occurrences = note.lower.matches(term.as_str()).count();
                count.saturating_add(u32::try_from(occurrences).unwrap_or(u32::MAX))
            });
            found.push((name_match, count, path));
        }

        // Stable: equal pairs keep the path order of the map.
        found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        found.truncate(limit);
        found
            .into_iter()
            .map(|(name_match, count, path)| SearchResult {
                path: path.clone(),
                name_match,
                count,
                lines: self.notes.get(path).map_or_else(Vec::new, |note| hits(note, &terms)),
            })
            .collect()
    }
}

/// The first lines of `note` that contain a term.
fn hits(note: &Note, terms: &[String]) -> Vec<LineHit> {
    if terms.is_empty() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    let mut offset = 0;
    for (line, raw) in note.text.split('\n').enumerate() {
        let start = offset;
        offset += raw.len() + 1;
        let Some(lower) = note.lower.get(start..start + raw.len()) else {
            continue;
        };
        if !terms.iter().any(|term| lower.contains(term.as_str())) {
            continue;
        }
        // A line break is `\n`, and `\r\n` on Windows; neither belongs to the text.
        let text = raw.strip_suffix('\r').unwrap_or(raw);
        let lower = lower.get(..text.len()).unwrap_or(lower);
        if let Some(hit) = line_hit(u32::try_from(line).unwrap_or(u32::MAX), start, text, lower, terms) {
            hits.push(hit);
            if hits.len() >= MAX_LINES {
                break;
            }
        }
    }
    hits
}

/// One line of a note as a [`LineHit`], cut around the first match.
fn line_hit(line: u32, offset: usize, text: &str, lower: &str, terms: &[String]) -> Option<LineHit> {
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for term in terms {
        for (start, found) in lower.match_indices(term.as_str()) {
            ranges.push(start..start + found.len());
        }
    }
    line_hit_from(line, offset, text, lower, ranges)
}

/// [`line_hit`] for byte ranges that are already found in `lower`.
pub(crate) fn line_hit_from(
    line: u32,
    offset: usize,
    text: &str,
    lower: &str,
    mut ranges: Vec<Range<usize>>,
) -> Option<LineHit> {
    ranges.sort_by_key(|range| (range.start, range.end));
    let first = ranges.first()?.start;
    let from = boundary_down(lower, first.saturating_sub(CUT_BEFORE));
    let to = boundary_up(lower, first.saturating_add(CUT_AFTER).min(lower.len()));
    let matches = ranges
        .iter()
        .filter(|range| range.start >= from && range.end <= to)
        .map(|range| (range.start - from)..(range.end - from))
        .collect();
    let text = text.get(from..to).unwrap_or_default().to_string();
    Some(LineHit { line, offset, text, matches })
}

/// `offset`, moved back to the nearest character boundary of `text`.
fn boundary_down(text: &str, mut offset: usize) -> usize {
    while offset > 0 && !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

/// `offset`, moved forward to the nearest character boundary of `text`.
fn boundary_up(text: &str, mut offset: usize) -> usize {
    while offset < text.len() && !text.is_char_boundary(offset) {
        offset += 1;
    }
    offset
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::time::{Duration, Instant};

    fn path(text: &str) -> VaultPath {
        VaultPath::new(text).unwrap()
    }

    fn index(notes: &[(&str, &str)]) -> SearchIndex {
        let mut index = SearchIndex::new();
        for (path_text, text) in notes {
            index.set(path(path_text), text);
        }
        index
    }

    fn paths(results: &[SearchResult]) -> Vec<&str> {
        results.iter().map(|result| result.path.as_str()).collect()
    }

    #[test]
    fn finds_a_note_by_a_word_in_its_text() {
        let index = index(&[("quiet.md", "The Harbor is quiet.\nAnother line."), ("other.md", "Nothing here.")]);
        let results = index.search("harbor", 10);
        assert_eq!(paths(&results), ["quiet.md"]);
        let result = results.first().unwrap();
        assert!(!result.name_match);
        assert_eq!(result.count, 1);
        let hit = result.lines.first().cloned().unwrap();
        assert_eq!(result.lines.len(), 1);
        assert_eq!(hit.line, 0);
        assert_eq!(hit.offset, 0);
        assert_eq!(hit.text, "The Harbor is quiet.");
        assert_eq!(hit.matches.first(), Some(&(4..10)));
        assert_eq!(hit.matches.len(), 1);
    }

    #[test]
    fn ignores_case_in_text_path_and_query() {
        let index = index(&[("Harbor.md", "nothing"), ("else.md", "A HARBOR at last")]);
        assert_eq!(paths(&index.search("harbor", 10)), ["Harbor.md", "else.md"]);
        assert!(index.search("HARBOR", 10).iter().all(|result| result.count == 0 || result.count == 1));
    }

    #[test]
    fn every_term_must_occur() {
        let index = index(&[("a.md", "alpha beta"), ("b.md", "alpha only"), ("c.md", "beta only")]);
        let results = index.search("alpha beta", 10);
        assert_eq!(paths(&results), ["a.md"]);
        assert_eq!(results.first().map(|result| result.count), Some(2));
    }

    #[test]
    fn a_term_may_be_in_the_path_instead_of_the_text() {
        let index = index(&[("solo/harbor.md", "a quiet place"), ("other.md", "harbor solo")]);
        let results = index.search("solo harbor", 10);
        assert_eq!(paths(&results), ["solo/harbor.md", "other.md"]);
        let first = results.first().unwrap();
        assert!(first.name_match);
        assert_eq!(first.count, 0);
        assert_eq!(first.lines.len(), 0);
    }

    #[test]
    fn name_matches_come_first_then_count_then_path() {
        let index = index(&[
            ("zzz/harbor.md", "nothing"),
            ("b.md", "harbor harbor"),
            ("a.md", "harbor harbor"),
            ("c.md", "harbor"),
        ]);
        assert_eq!(paths(&index.search("harbor", 10)), ["zzz/harbor.md", "a.md", "b.md", "c.md"]);
    }

    #[test]
    fn limit_caps_the_result_but_not_the_order() {
        let index = index(&[("a.md", "harbor"), ("b.md", "harbor harbor")]);
        assert_eq!(paths(&index.search("harbor", 1)), ["b.md"]);
        assert_eq!(index.search("harbor", 0).len(), 0);
    }

    #[test]
    fn quotes_keep_spaces_inside_a_term() {
        let index = index(&[("a.md", "a narrow harbor here"), ("b.md", "quiet but no")]);
        assert_eq!(paths(&index.search("\"narrow harbor\"", 10)), ["a.md"]);
        assert_eq!(paths(&index.search("narrow \"harbor here\"", 10)), ["a.md"]);
        assert_eq!(paths(&index.search("\"narrow", 10)), ["a.md"]);
    }

    #[test]
    fn empty_query_has_no_results() {
        let index = index(&[("a.md", "harbor")]);
        assert!(index.search("", 10).is_empty());
        assert!(index.search(" \t\n ", 10).is_empty());
        assert!(index.search("\"\"", 10).is_empty());
    }

    #[test]
    fn reports_at_most_five_lines_with_their_offsets() {
        let mut text = String::new();
        for line in 0..10 {
            text.push_str(&format!("line {line} harbor\n"));
        }
        let index = index(&[("a.md", &text)]);
        let result = index.search("harbor", 10).first().cloned().unwrap();
        assert_eq!(result.count, 10);
        assert_eq!(result.lines.len(), 5);
        assert_eq!(result.lines.iter().map(|hit| hit.line).collect::<Vec<_>>(), [0, 1, 2, 3, 4]);
        for hit in &result.lines {
            assert_eq!(text.get(hit.offset..).map(|rest| rest.starts_with(&hit.text)), Some(true));
            assert_eq!(hit.text.get(hit.matches.first().map_or(0, |range| range.start)..).map(|_| ()), Some(()));
            for range in &hit.matches {
                assert!(hit.text.get(range.clone()).is_some_and(|found| found.eq_ignore_ascii_case("harbor")));
            }
        }
    }

    #[test]
    fn long_lines_are_cut_on_a_character_boundary() {
        let filler = "ä".repeat(400);
        let text = format!("{filler} harbor {filler}");
        let index = index(&[("a.md", &text)]);
        let hit = index.search("harbor", 10).first().and_then(|result| result.lines.first()).cloned().unwrap();
        assert!(hit.text.len() < text.len());
        assert!(hit.text.chars().count() > 0);
        assert!(hit.text.len() <= CUT_BEFORE + CUT_AFTER + 2, "cut to {} bytes", hit.text.len());
        let range = hit.matches.first().cloned().unwrap();
        assert_eq!(hit.text.get(range).map(|found| found.to_string()), Some("harbor".to_string()));
    }

    #[test]
    fn every_occurrence_on_a_line_is_a_match() {
        let index = index(&[("a.md", "harbor and Harbor and HARBOR")]);
        let hit = index.search("harbor", 10).first().and_then(|result| result.lines.first()).cloned().unwrap();
        assert_eq!(hit.matches.len(), 3);
        assert_eq!(hit.matches.iter().map(|range| range.start).collect::<Vec<_>>(), [0, 11, 22]);
    }

    #[test]
    fn crlf_lines_lose_the_carriage_return() {
        let index = index(&[("a.md", "first\r\na harbor\r\n")]);
        let hit = index.search("harbor", 10).first().and_then(|result| result.lines.first()).cloned().unwrap();
        assert_eq!(hit.line, 1);
        assert_eq!(hit.text, "a harbor");
        assert_eq!(hit.offset, 7);
    }

    #[test]
    fn set_replaces_and_remove_forgets() {
        let mut index = index(&[("a.md", "harbor")]);
        index.set(path("a.md"), "nothing");
        assert!(index.search("harbor", 10).is_empty());
        index.set(path("a.md"), "harbor");
        index.remove(&path("a.md"));
        assert!(index.search("harbor", 10).is_empty());
    }

    fn matching(index: &SearchIndex, query: &str) -> Vec<String> {
        index.matching(&Query::parse(query)).iter().map(|path| path.as_str().to_string()).collect()
    }

    #[test]
    fn matching_is_sorted_by_path() {
        let index = index(&[("b.md", "alpha"), ("a.md", "alpha"), ("c.md", "nothing")]);
        assert_eq!(matching(&index, "alpha"), ["a.md", "b.md"]);
    }

    #[test]
    fn matching_reads_tags_replaces_them_and_forgets_them_with_the_note() {
        let mut index = index(&[("a.md", "alpha")]);
        index.set_tags(&path("a.md"), vec!["idea/olive".to_string()]);
        assert_eq!(matching(&index, "tag:idea"), ["a.md"]);
        assert_eq!(matching(&index, "tag:#idea/olive"), ["a.md"]);
        assert_eq!(matching(&index, "tag:olive"), Vec::<String>::new());
        index.set_tags(&path("a.md"), vec!["later".to_string()]);
        assert_eq!(matching(&index, "tag:idea"), Vec::<String>::new());
        assert_eq!(matching(&index, "tag:later"), ["a.md"]);
        index.remove(&path("a.md"));
        assert_eq!(matching(&index, "tag:later"), Vec::<String>::new());
    }

    #[test]
    fn a_note_that_matches_by_path_or_tag_has_no_lines() {
        let mut index = index(&[("solo/harbor.md", "a quiet place")]);
        index.set_tags(&path("solo/harbor.md"), vec!["place".to_string()]);
        for query in ["path:solo", "file:harbor", "tag:place"] {
            let results = index.search(query, 10);
            assert_eq!(paths(&results), ["solo/harbor.md"], "`{query}`");
            let result = results.first().unwrap();
            assert_eq!(result.count, 0, "`{query}`");
            assert_eq!(result.lines.len(), 0, "`{query}`");
        }
        // A text term next to them is counted and shown again.
        let results = index.search("path:solo quiet", 10);
        assert_eq!(paths(&results), ["solo/harbor.md"]);
        assert_eq!(results.first().map(|result| (result.count, result.lines.len())), Some((1, 1)));
    }

    #[test]
    fn search_negates_terms_and_reads_or() {
        let index = index(&[("a.md", "harbor alpha"), ("b.md", "harbor beta"), ("c.md", "alpha beta")]);
        assert_eq!(paths(&index.search("harbor -beta", 10)), ["a.md"]);
        assert!(index.search("-beta -harbor", 10).is_empty());
        assert_eq!(paths(&index.search("alpha OR beta", 10)), ["c.md", "a.md", "b.md"]);
        assert_eq!(paths(&index.search("harbor alpha OR harbor beta", 10)), ["a.md", "b.md"]);
    }

    #[test]
    fn non_ascii_text_keeps_its_offsets() {
        let text = "Über den Wolken\nzweite Zeile";
        let index = index(&[("a.md", text)]);
        let hit = index.search("wolken", 10).first().and_then(|result| result.lines.first()).cloned().unwrap();
        assert_eq!(hit.text, "Über den Wolken");
        assert_eq!(hit.matches.first(), Some(&(10..16)));
        assert_eq!(hit.matches.len(), 1);
        assert_eq!(text.get(10..16), Some("Wolken"));
    }

    #[test]
    fn clone_is_an_independent_snapshot() {
        fn send_sync<T: Send + Sync>() {}
        send_sync::<SearchIndex>();
        let mut original = index(&[("a.md", "alpha Harbor"), ("b.md", "beta Harbor"), ("c.md", "gamma")]);
        original.set_tags(&path("a.md"), vec!["old".into()]);
        let mut snapshot = original.clone();
        let original_note = original.notes.get(&path("a.md")).unwrap();
        let snapshot_note = snapshot.notes.get(&path("a.md")).unwrap();
        assert!(Arc::ptr_eq(&original_note.text, &snapshot_note.text));
        assert!(Arc::ptr_eq(&original_note.lower, &snapshot_note.lower));
        assert!(Arc::ptr_eq(&original_note.lower_path, &snapshot_note.lower_path));
        for query in ["alpha", "beta", "tag:old"] {
            assert_eq!(original.search(query, 10), snapshot.search(query, 10));
            assert_eq!(original.matching(&Query::parse(query)), snapshot.matching(&Query::parse(query)));
        }
        for name in ["alpha", "Harbor", "gamma"] {
            assert_eq!(
                original.unlinked_mentions(&[name], &path("target.md"), 10),
                snapshot.unlinked_mentions(&[name], &path("target.md"), 10)
            );
        }
        original.set(path("a.md"), "delta");
        original.remove(&path("b.md"));
        original.set_tags(&path("a.md"), vec!["new".into()]);
        assert_eq!(paths(&snapshot.search("alpha", 10)), ["a.md"]);
        assert_eq!(paths(&snapshot.search("beta", 10)), ["b.md"]);
        assert_eq!(matching(&snapshot, "tag:old"), ["a.md"]);
        assert!(original.search("alpha OR beta", 10).is_empty());
        assert_eq!(paths(&original.search("delta", 10)), ["a.md"]);
        assert_eq!(matching(&original, "tag:new"), ["a.md"]);
        assert_eq!(paths(&snapshot.unlinked_mentions(&["Harbor"], &path("target.md"), 10)), ["a.md", "b.md"]);
        assert!(original.unlinked_mentions(&["Harbor"], &path("target.md"), 10).is_empty());
        snapshot.set(path("a.md"), "epsilon");
        snapshot.remove(&path("c.md"));
        snapshot.set_tags(&path("a.md"), vec!["snapshot".into()]);
        assert_eq!(paths(&original.search("delta", 10)), ["a.md"]);
        assert_eq!(paths(&original.search("gamma", 10)), ["c.md"]);
        assert_eq!(matching(&original, "tag:new"), ["a.md"]);
        assert_eq!(paths(&snapshot.search("epsilon", 10)), ["a.md"]);
        assert!(snapshot.search("gamma", 10).is_empty());
        assert_eq!(matching(&snapshot, "tag:snapshot"), ["a.md"]);
        assert_eq!(paths(&original.unlinked_mentions(&["gamma"], &path("target.md"), 10)), ["c.md"]);
        assert!(snapshot.unlinked_mentions(&["gamma"], &path("target.md"), 10).is_empty());
    }

    #[test]
    fn snapshot_can_search_on_another_thread_during_changes() {
        let mut original = index(&[("a.md", "alpha")]);
        let snapshot = original.clone();
        let barrier = Arc::new(std::sync::Barrier::new(2));
        let other_barrier = Arc::clone(&barrier);
        let thread = std::thread::spawn(move || {
            other_barrier.wait();
            snapshot.search("alpha", 10)
        });
        barrier.wait();
        original.set(path("a.md"), "beta");
        assert_eq!(paths(&thread.join().unwrap()), ["a.md"]);
        assert!(original.search("alpha", 10).is_empty());
        assert_eq!(paths(&original.search("beta", 10)), ["a.md"]);
    }

    #[test]
    #[ignore = "benchmark: clone and updates"]
    fn benchmark_clone_and_updates() {
        let notes = benchmark_notes(10_000);
        let mut index = SearchIndex::new();
        for (path, text) in &notes {
            index.set(path.clone(), text);
            index.set_tags(path, vec!["bench".into()]);
        }
        let (snapshot, elapsed) = timed(|| index.clone());
        println!("clone 10,000 tagged notes: {elapsed:?}");
        assert!(elapsed < Duration::from_millis(2), "clone took {elapsed:?}");
        drop(snapshot);
        let (_, without) = timed(|| {
            for (path, text) in notes.iter().take(1000) {
                index.set(path.clone(), text);
            }
        });
        let snapshot = index.clone();
        let (_, with) = timed(|| {
            for (path, text) in notes.iter().take(1000) {
                index.set(path.clone(), text);
            }
        });
        println!("1,000 sets without clone: {without:?}; with clone: {with:?}");
        let (_, remove) = timed(|| {
            for (path, _) in notes.iter().take(1000) {
                index.remove(path);
            }
        });
        println!("1,000 removes with clone: {remove:?}");
        assert_eq!(snapshot.matching(&Query::parse("tag:bench")).len(), 10_000);
        drop(snapshot);
        for (path, text) in notes.iter().take(1000) {
            index.set(path.clone(), text);
            index.set_tags(path, vec!["bench".into()]);
        }
        let (_, remove_without) = timed(|| {
            for (path, _) in notes.iter().take(1000) {
                index.remove(path);
            }
        });
        println!("1,000 removes without clone: {remove_without:?}");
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

    const ADJECTIVES: &[&str] = &[
        "Quiet",
        "Hidden",
        "Golden",
        "Broken",
        "Slow",
        "Bright",
        "Forgotten",
        "Narrow",
        "Distant",
        "Common",
        "Gentle",
        "Rough",
        "Patient",
        "Restless",
        "Ancient",
    ];

    const NOUNS: &[&str] = &[
        "Harbor",
        "Meridian",
        "Lighthouse",
        "Orchard",
        "Furnace",
        "Compass",
        "Lantern",
        "Terrace",
        "Wanderer",
        "Bastion",
        "Current",
        "Anchor",
        "Marble",
        "Verdict",
        "Pilot",
        "Archive",
        "Threshold",
        "Chorus",
        "Meadow",
        "Anvil",
        "Sparrow",
        "Quarry",
        "Signal",
        "Vellum",
    ];

    const PLACES: &[&str] = &[
        "Über den Wolken",
        "Café Kränzchen",
        "České Budějovice",
        "Naïve Bayes",
        "東京の夜",
        "Привет из Москвы",
        "Señor y Señora",
    ];

    const FILLER: &[&str] = &[
        "the",
        "a",
        "this",
        "note",
        "idea",
        "thread",
        "sketch",
        "draft",
        "problem",
        "answer",
        "question",
        "later",
        "still",
        "again",
        "mostly",
        "maybe",
        "because",
        "and",
        "but",
        "so",
        "with",
        "from",
        "into",
        "over",
        "under",
        "between",
        "around",
        "carefully",
        "quickly",
        "slowly",
        "some",
        "every",
        "few",
        "many",
        "other",
        "same",
        "next",
        "old",
        "new",
        "small",
        "long",
        "short",
        "clear",
    ];

    const HEADINGS: &[&str] = &["Background", "Details", "Open questions", "Notes", "Sources", "Next steps", "Context"];

    /// A vault of `count` notes of about two kilobytes each, and a path of
    /// about forty bytes per note.
    fn benchmark_notes(count: usize) -> Vec<(VaultPath, String)> {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        (0..count)
            .map(|index| {
                let place = rng.pick(PLACES);
                let adjective = rng.pick(ADJECTIVES);
                let noun = rng.pick(NOUNS);
                let other = rng.pick(NOUNS);
                let name = format!("notes/{place}/{adjective} {noun}/{other} {index}.md");
                let mut text = String::with_capacity(2048);
                while text.len() < 2048 {
                    if rng.below(8) == 0 {
                        text.push_str("## ");
                        text.push_str(rng.pick(HEADINGS));
                        text.push_str("\n\n");
                    }
                    for word in 0..rng.below(12) + 4 {
                        if word > 0 {
                            text.push(' ');
                        }
                        text.push_str(rng.pick(FILLER));
                        if rng.below(6) == 0 {
                            text.push(' ');
                            text.push_str(rng.pick(NOUNS));
                        }
                    }
                    text.push_str("\n\n");
                }
                (path(&name), text)
            })
            .collect()
    }

    fn timed<T>(run: impl FnOnce() -> T) -> (T, Duration) {
        let start = Instant::now();
        let value = run();
        (value, start.elapsed())
    }

    #[test]
    #[ignore = "benchmark: prints the time and asserts the target"]
    fn benchmark_set_ten_thousand_notes() {
        let notes = benchmark_notes(10_000);
        let bytes: usize = notes.iter().map(|(_, text)| text.len()).sum();
        let mut index = SearchIndex::new();
        let (_, elapsed) = timed(|| {
            for (path, text) in &notes {
                index.set(path.clone(), text);
            }
        });
        println!("set 10,000 notes ({:.1} MB): {elapsed:?}", bytes as f64 / 1e6);
        assert_eq!(index.search("Harbor", 0).len(), 0);
    }

    #[test]
    #[ignore = "benchmark: prints the time and asserts the target"]
    fn benchmark_two_terms_over_ten_thousand_notes() {
        let mut index = SearchIndex::new();
        for (path, text) in benchmark_notes(10_000) {
            index.set(path, &text);
        }
        // One term in the path of a seventh of the notes, one in every text:
        // a few hundred notes match, and each of those is counted.
        let (results, elapsed) = timed(|| index.search("東京 sketch", 20));
        println!("search two terms over 10,000 notes: {elapsed:?}, {} results", results.len());
        assert!(!results.is_empty(), "the query matches nothing");
        assert!(elapsed < Duration::from_millis(15), "two-term search took {elapsed:?}");
    }

    #[test]
    #[ignore = "benchmark: prints the time and asserts the target"]
    fn benchmark_term_everywhere_over_ten_thousand_notes() {
        let mut index = SearchIndex::new();
        for (path, text) in benchmark_notes(10_000) {
            index.set(path, &text);
        }
        // `the` is in nearly every line, so the count is large everywhere.
        let (results, elapsed) = timed(|| index.search("the", 50));
        let total: u32 = results.iter().map(|result| result.count).sum();
        println!(
            "search a term everywhere over 10,000 notes: {elapsed:?}, {} results, {total} occurrences",
            results.len()
        );
        assert!(elapsed < Duration::from_millis(30), "everywhere search took {elapsed:?}");
    }

    #[test]
    #[ignore = "benchmark: prints the time and asserts the target"]
    fn benchmark_matching_over_ten_thousand_notes() {
        let mut index = SearchIndex::new();
        // Every note carries a tag, so the `tag:` term has something to find.
        let tags = vec!["bench".to_string()];
        for (path, text) in benchmark_notes(10_000) {
            index.set(path.clone(), &text);
            index.set_tags(&path, tags.clone());
        }
        for query in ["path:東京", "tag:bench", "sketch"] {
            let (found, elapsed) = timed(|| index.matching(&Query::parse(query)));
            println!("matching `{query}` over 10,000 notes: {elapsed:?}, {} results", found.len());
            // No time limit: the other benchmark here show how much the machine's
            // load moves the number.
            assert!(!found.is_empty(), "`{query}` matches nothing");
        }
    }
}
