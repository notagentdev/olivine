//! Full-text search over the notes of a vault: which notes contain the words of
//! a query, and where.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;
use std::time::SystemTime;

use olivin_core::VaultPath;

use crate::properties::{IndexedProperty, PropertyIndex, aliases};
use crate::query::{Budget, Query, Stop, TextTerm, Viewed, fold, lines};

mod boost;
mod ranking;
mod words;
pub use boost::{Boosts, Recency};
use ranking::{ALIASES, Fields, Ranked, TAGS, VocabularyMatches};

#[cfg(test)]
mod ranked_tests;

/// How many bytes of a line a [`LineHit`] keeps, from the first match onwards
/// and before it.
const CUT_AFTER: usize = 200;
const CUT_BEFORE: usize = 60;

/// The order the notes of a search come in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchSort {
    /// The exact name first, then the higher BM25F score, then the smaller path.
    #[default]
    Relevance,
    /// By file name, case ignored, then the path.
    NameAscending,
    /// By file name, case ignored, then the path, the last name first.
    NameDescending,
    /// The latest change first.
    ModifiedNewest,
    /// The latest change last.
    ModifiedOldest,
    /// The latest creation first.
    CreatedNewest,
    /// The latest creation last.
    CreatedOldest,
}

/// How a search compares terms and orders its results.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SearchOptions {
    /// Whether a term is matched with its case, unless `ignore-case:` holds it.
    pub match_case: bool,
    /// The order of the results.
    pub sort: SearchSort,
    /// Whether a word also matches its near spellings (`docs/contracts.md`, "Stage 11, second set").
    /// A word matched with its case, via `match_case` or `match-case:`, is never tolerant.
    pub typos: bool,
    /// The weight of each field in the BM25F score (`docs/contracts.md`, "Stage 11, fifth set").
    pub weights: FieldWeights,
}

/// The weight of each field of a note in the BM25F score. 0 leaves a field out of the score.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldWeights {
    pub name: u16,
    pub aliases: u16,
    pub directory: u16,
    pub heading1: u16,
    pub heading2: u16,
    /// Headings of level 3 to 6.
    pub heading3: u16,
    pub tags: u16,
    pub body: u16,
}

impl Default for FieldWeights {
    fn default() -> Self {
        Self { name: 10, aliases: 10, directory: 7, heading1: 6, heading2: 5, heading3: 4, tags: 2, body: 1 }
    }
}

/// When a note was changed and created, as the file system said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileTimes {
    pub modified: Option<SystemTime>,
    pub created: Option<SystemTime>,
}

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
    /// The lines that contain a term.
    pub lines: Vec<LineHit>,
}

/// The notes a search returns, and whether its expressions ran out of their time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchOutcome {
    pub results: Vec<SearchResult>,
    /// The regular expressions of the query ran out of their time: notes may be missing.
    pub cut_short: bool,
}

/// The text of every note, searchable by word.
#[derive(Clone, Default)]
pub struct SearchIndex {
    pub(crate) data: Arc<SearchData>,
}

#[derive(Clone, Default)]
pub(crate) struct SearchData {
    /// Sorted, so matching always visits candidates in path order.
    pub(crate) notes: BTreeMap<VaultPath, Note>,
    /// The tags of the notes that have them.
    tags: BTreeMap<VaultPath, Arc<Vec<String>>>,
    pub(crate) property_index: PropertyIndex,
    /// The times of the notes that were given them.
    times: BTreeMap<VaultPath, FileTimes>,
    ranked: Ranked,
    boosts: Boosts,
}

impl SearchData {
    fn tags_for(&self, path: &VaultPath) -> &[String] {
        self.tags.get(path).map_or(&[], |tags| tags.as_slice())
    }

    fn index_metadata(&mut self, path: &VaultPath, id: usize, add: bool) {
        if let Some(tags) = self.tags.get(path) {
            self.ranked.index_field(id, TAGS, tags.iter().map(String::as_str), add);
        }
        self.ranked.index_field(id, ALIASES, aliases(self.property_index.for_note(path)), add);
    }

    pub(crate) fn update_ranked_aliases(&mut self, path: &VaultPath, facts: &[IndexedProperty]) {
        let Some(note) = self.notes.get(path) else { return };
        let old = self.property_index.for_note(path);
        if !aliases(old).eq(aliases(facts)) {
            self.ranked.index_field(note.id, ALIASES, aliases(old), false);
            self.ranked.index_field(note.id, ALIASES, aliases(facts), true);
        }
    }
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
    id: usize,
    fields: Option<Arc<Fields>>,
}

impl SearchIndex {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets or replaces the text of a note.
    pub fn set(&mut self, path: VaultPath, text: &str) {
        if self.data.notes.get(&path).is_some_and(|note| &*note.text == text) {
            return;
        }
        let data = Arc::make_mut(&mut self.data);
        let previous = data.notes.get(&path);
        let lower = fold(text);
        let note = Note {
            fields: Fields::split(text).map(Arc::new),
            lower: lower.into(),
            text: text.into(),
            lower_path: fold(path.as_str()).into(),
            id: previous.map_or_else(|| data.ranked.next_id(), |note| note.id),
        };
        data.ranked.insert(&path, &note, previous);
        if previous.is_none() {
            data.index_metadata(&path, note.id, true);
        }
        data.notes.insert(path, note);
    }

    /// The text of a note, as [`SearchIndex::set`] gave it.
    pub fn text(&self, path: &VaultPath) -> Option<Arc<str>> {
        self.data.notes.get(path).map(|note| note.text.clone())
    }

    /// Forgets a note.
    pub fn remove(&mut self, path: &VaultPath) {
        let data = Arc::make_mut(&mut self.data);
        if let Some(note) = data.notes.remove(path) {
            data.index_metadata(path, note.id, false);
            data.ranked.remove(path, &note);
        }
        data.tags.remove(path);
        data.property_index.remove(path);
        data.times.remove(path);
    }

    /// Sets or replaces when a note was changed and created. Forgets it with
    /// the note on [`SearchIndex::remove`].
    pub fn set_times(&mut self, path: &VaultPath, times: FileTimes) {
        Arc::make_mut(&mut self.data).times.insert(path.clone(), times);
    }

    /// Sets the score factors of age and folder for every later search.
    pub fn set_boosts(&mut self, boosts: Boosts) {
        if self.data.boosts != boosts {
            Arc::make_mut(&mut self.data).boosts = boosts;
        }
    }

    /// Sets or replaces the tags of a note, as `parse` found them.
    pub fn set_tags(&mut self, path: &VaultPath, tags: Vec<String>) {
        if self.data.tags_for(path) == tags {
            return;
        }
        let data = Arc::make_mut(&mut self.data);
        if let Some(note) = data.notes.get(path) {
            if let Some(old) = data.tags.get(path) {
                data.ranked.index_field(note.id, TAGS, old.iter().map(String::as_str), false);
            }
            data.ranked.index_field(note.id, TAGS, tags.iter().map(String::as_str), true);
        }
        if tags.is_empty() {
            data.tags.remove(path);
        } else {
            data.tags.insert(path.clone(), Arc::new(tags));
        }
    }

    fn candidates<'a>(
        &'a self,
        query: &'a Query,
        vocabulary: &mut VocabularyMatches<'a>,
    ) -> impl Iterator<Item = (&'a VaultPath, &'a Note)> + use<'a> {
        let notes = &self.data.notes;
        let selected = self.data.ranked.candidates(query, notes, vocabulary);
        let all = selected.is_none().then(|| notes.iter());
        all.into_iter().flatten().chain(selected.into_iter().flatten())
    }

    fn viewed<'a>(&'a self, path: &'a VaultPath, note: &'a Note, budget: &'a Budget) -> Viewed<'a> {
        Viewed::new(
            Some((path.as_str(), &note.lower_path)),
            Some((&note.text, &note.lower)),
            self.data.tags_for(path),
            self.data.property_index.for_note(path),
        )
        .within(budget)
    }

    /// Every note `query` matches, sorted by path.
    pub fn matching(&self, query: &Query) -> Vec<VaultPath> {
        self.matching_within(query, &Budget::new())
    }

    /// As [`SearchIndex::matching`], for another thread than the main one: a
    /// regular expression has the time it needs, until `stop` ends the call.
    pub fn matching_until(&self, query: &Query, stop: &Stop) -> Vec<VaultPath> {
        self.matching_within(query, &Budget::until(stop))
    }

    fn matching_within(&self, query: &Query, budget: &Budget) -> Vec<VaultPath> {
        self.candidates(query, &mut VocabularyMatches::default())
            .filter(|(path, note)| query.matches_viewed(&self.viewed(path, note, budget)))
            .map(|(path, _)| path.clone())
            .collect()
    }

    /// The notes `query` matches, best first, at most `limit`.
    ///
    /// Notes named exactly as the query come first, then higher BM25F scores,
    /// then smaller paths. An empty query matches nothing.
    pub fn search(&self, query: &str, limit: usize) -> Vec<SearchResult> {
        self.search_with(query, SearchOptions::default(), limit).results
    }

    /// As [`SearchIndex::search`], comparing and ordering with `options`.
    pub fn search_with(&self, query: &str, options: SearchOptions, limit: usize) -> SearchOutcome {
        self.search_within(query, options, limit, &Budget::new())
    }

    /// As [`SearchIndex::search_with`], for another thread than the main one: a
    /// regular expression has the time it needs, until `stop` ends the search.
    pub fn search_until(&self, query: &str, options: SearchOptions, limit: usize, stop: &Stop) -> SearchOutcome {
        self.search_within(query, options, limit, &Budget::until(stop))
    }

    fn search_within(&self, query: &str, options: SearchOptions, limit: usize, budget: &Budget) -> SearchOutcome {
        let mut query = Query::parse_with(query, options.match_case);
        if query.is_empty() || limit == 0 {
            return SearchOutcome::default();
        }
        if options.typos {
            query.expand_typos(&|word| self.data.ranked.variants(word));
        }
        // Only the terms that can be shown in a note's text give lines and a
        // count; a note that matches by `path:`, `file:` or `tag:` only has none.
        let terms = query.text_terms();
        // The file name is only worth reading for an order that uses it.
        let by_name = matches!(options.sort, SearchSort::NameAscending | SearchSort::NameDescending);
        let relevance = options.sort == SearchSort::Relevance && !terms.is_empty();
        let mut vocabulary = VocabularyMatches::default();
        let mut candidates = self.candidates(&query, &mut vocabulary).peekable();
        let scoring = (relevance && candidates.peek().is_some() && ranking::has_index_counts(&terms))
            .then(|| self.data.ranked.scores(&terms, &mut vocabulary, &[], &self.data, options.weights, budget));

        // A candidate instead of a whole result: the lines are only worth
        // building for the notes that are returned.
        let mut found: Vec<Candidate<'_>> = Vec::new();
        for (path, note) in candidates {
            if !query.matches_viewed(&self.viewed(path, note, budget)) {
                continue;
            }
            let name_match = terms.iter().all(|term| term.in_path(path.as_str(), &note.lower_path, budget));
            let count = scoring
                .as_ref()
                .and_then(|scoring| scoring.counts.as_ref())
                .and_then(|counts| counts.get(note.id))
                .copied()
                .unwrap_or_else(|| {
                    terms
                        .iter()
                        .fold(0u32, |count, term| count.saturating_add(term.count(&note.text, &note.lower, budget)))
                });
            let name = if by_name { fold(name_of(path.as_str())) } else { String::new() };
            let times = self.data.times.get(path).copied().unwrap_or_default();
            found.push(Candidate { path, note, name, name_match, count, times, exact_name: false, score: 0.0 });
        }

        if relevance && !found.is_empty() {
            budget.pause(|| {
                let scores = scoring
                    .unwrap_or_else(|| {
                        self.data.ranked.scores(&terms, &mut vocabulary, &found, &self.data, options.weights, budget)
                    })
                    .scores;
                let literals: Vec<_> = terms
                    .iter()
                    .filter_map(|term| match term {
                        TextTerm::Text { lower, .. } => Some(lower.as_str()),
                        TextTerm::Regex(_) => None,
                    })
                    .collect();
                let name = literals.join(" ");
                let now = SystemTime::now();
                for candidate in &mut found {
                    candidate.exact_name = !literals.is_empty()
                        && (words::eq_folded(candidate.note.stems(candidate.path).1, &name)
                            || aliases(self.data.property_index.for_note(candidate.path))
                                .any(|alias| words::eq_folded(&fold(alias), &name)));
                    candidate.score = scores.get(candidate.note.id).copied().unwrap_or_default()
                        * boost::factor(candidate.path, candidate.times, &self.data.boosts, now);
                }
            });
        }
        let order = |a: &Candidate<'_>, b: &Candidate<'_>| compare(options.sort, a, b);
        if limit < found.len() {
            found.select_nth_unstable_by(limit, order);
            found.truncate(limit);
        }
        found.sort_unstable_by(order);
        let results = found
            .into_iter()
            .map(|candidate| SearchResult {
                path: candidate.path.clone(),
                name_match: candidate.name_match,
                count: candidate.count,
                lines: hits(candidate.note, &terms, budget),
            })
            .collect();
        SearchOutcome { results, cut_short: budget.cut_short() }
    }
}

/// A note the query matches, before its lines are built.
struct Candidate<'a> {
    path: &'a VaultPath,
    note: &'a Note,
    exact_name: bool,
    score: f64,
    /// The file name lower-cased, for an order by name.
    name: String,
    name_match: bool,
    count: u32,
    times: FileTimes,
}

/// The file name of `path`: its last segment.
fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// How `a` and `b` come in the order `sort`.
fn compare(sort: SearchSort, a: &Candidate<'_>, b: &Candidate<'_>) -> Ordering {
    match sort {
        SearchSort::Relevance => {
            b.exact_name.cmp(&a.exact_name).then_with(|| b.score.total_cmp(&a.score)).then_with(|| a.path.cmp(b.path))
        }
        SearchSort::NameAscending => a.name.cmp(&b.name).then_with(|| a.path.cmp(b.path)),
        SearchSort::NameDescending => b.name.cmp(&a.name).then_with(|| a.path.cmp(b.path)),
        SearchSort::ModifiedNewest => by_time(a.times.modified, b.times.modified, true, a.path, b.path),
        SearchSort::ModifiedOldest => by_time(a.times.modified, b.times.modified, false, a.path, b.path),
        SearchSort::CreatedNewest => by_time(a.times.created, b.times.created, true, a.path, b.path),
        SearchSort::CreatedOldest => by_time(a.times.created, b.times.created, false, a.path, b.path),
    }
}

/// Two times, newest or oldest first, a missing time after every time, equal
/// times by path.
fn by_time(
    a: Option<SystemTime>,
    b: Option<SystemTime>,
    newest: bool,
    path_a: &VaultPath,
    path_b: &VaultPath,
) -> Ordering {
    let order = match (a, b) {
        (Some(a), Some(b)) => {
            if newest {
                b.cmp(&a)
            } else {
                a.cmp(&b)
            }
        }
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    };
    order.then_with(|| path_a.cmp(path_b))
}

/// The lines of `note` that contain a term.
fn hits(note: &Note, terms: &[TextTerm], budget: &Budget) -> Vec<LineHit> {
    if terms.is_empty() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for (index, range) in lines(&note.text).into_iter().enumerate() {
        let offset = range.start;
        let (Some(text), Some(lower)) = (note.text.get(range.clone()), note.lower.get(range)) else {
            continue;
        };
        let mut ranges: Vec<Range<usize>> = Vec::new();
        for term in terms {
            term.push_ranges(text, lower, &mut ranges, budget);
        }
        let Some(hit) = line_hit_from(u32::try_from(index).unwrap_or(u32::MAX), offset, text, lower, ranges) else {
            continue;
        };
        hits.push(hit);
    }
    hits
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

    use crate::{PropertyFact, PropertyKind};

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
        let path_only = results.first().unwrap();
        assert!(path_only.name_match);
        assert_eq!(path_only.count, 0);
        assert!(path_only.lines.is_empty());
    }

    #[test]
    fn exact_names_come_first_then_score_then_path() {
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
    fn reports_every_line_with_its_offset() {
        let mut text = String::new();
        for line in 0..10 {
            text.push_str(&format!("line {line} harbor\n"));
        }
        let index = index(&[("a.md", &text)]);
        let result = index.search("harbor", 10).first().cloned().unwrap();
        assert_eq!(result.count, 10);
        assert_eq!(result.lines.iter().map(|hit| hit.line).collect::<Vec<_>>(), (0..10).collect::<Vec<_>>());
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

    #[test]
    fn text_gives_what_set_was_given_and_forgets_it_with_the_note() {
        let mut index = index(&[("a.md", "harbor")]);
        assert_eq!(index.text(&path("a.md")).as_deref(), Some("harbor"));
        assert_eq!(index.text(&path("b.md")), None);
        index.remove(&path("a.md"));
        assert_eq!(index.text(&path("a.md")), None);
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
        let original_note = original.data.notes.get(&path("a.md")).unwrap();
        let snapshot_note = snapshot.data.notes.get(&path("a.md")).unwrap();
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
    fn regular_expressions_give_lines_and_a_count() {
        let text = "plan for 2026-04-01 and 2026-04-02\ndate 2026-05-01\nno date here\n";
        let index = index(&[("a.md", text), ("b.md", "nothing")]);
        let results = index.search(r"/\d{4}-\d{2}-\d{2}/", 10);
        assert_eq!(paths(&results), ["a.md"]);
        let result = results.first().unwrap();
        assert_eq!(result.count, 3);
        assert_eq!(result.lines.len(), 2);
        assert_eq!(result.lines.iter().map(|hit| hit.line).collect::<Vec<_>>(), [0, 1]);
        assert_eq!(result.lines.first().map(|hit| hit.matches.len()), Some(2));
        assert_eq!(result.lines.get(1).and_then(|hit| hit.matches.first()).cloned(), Some(5..15));
        let first = result.lines.first().and_then(|hit| hit.matches.first()).cloned().unwrap();
        assert_eq!(result.lines.first().and_then(|hit| hit.text.get(first)), Some("2026-04-01"));
    }

    #[test]
    fn a_scope_counts_and_shows_only_its_own_lines_of_the_note() {
        let text = "# First\nharbor here\n\n# Second\nnothing\n\n# Third\nharbor there\n";
        let index = index(&[("a.md", text)]);
        let results = index.search("section:harbor", 10);
        assert_eq!(paths(&results), ["a.md"]);
        let result = results.first().unwrap();
        assert_eq!(result.count, 2);
        assert_eq!(result.lines.iter().map(|hit| hit.line).collect::<Vec<_>>(), [1, 7]);
        assert_eq!(result.lines.first().map(|hit| hit.text.as_str()), Some("harbor here"));
        // A word next to a scope is still a term of the whole text.
        assert_eq!(paths(&index.search("section:(second nothing)", 10)), ["a.md"]);
        assert!(index.search("section:(second harbor)", 10).is_empty());
    }

    #[test]
    fn a_property_term_has_no_lines_and_no_count() {
        let mut index = index(&[("a.md", "harbor"), ("b.md", "harbor")]);
        index.set_properties(
            &path("a.md"),
            vec![PropertyFact { key: "status".into(), kind: PropertyKind::Text, values: vec!["Draft".into()] }],
        );
        let results = index.search("[status:draft]", 10);
        assert_eq!(paths(&results), ["a.md"]);
        let result = results.first().unwrap();
        assert_eq!(result.count, 0);
        assert!(result.lines.is_empty());
        // A property next to a word still shows that word.
        let results = index.search("[status:draft] harbor", 10);
        assert_eq!(paths(&results), ["a.md"]);
        assert_eq!(results.first().map(|result| (result.count, result.lines.len())), Some((1, 1)));
    }

    #[test]
    fn a_group_and_a_scope_give_lines() {
        let index = index(&[("a.md", "- [ ] buy milk\n- [x] sell milk\n"), ("b.md", "milk")]);
        let results = index.search("(buy OR sell)", 10);
        assert_eq!(paths(&results), ["a.md"]);
        assert_eq!(results.first().map(|result| result.count), Some(2));
        assert_eq!(results.first().map(|result| result.lines.len()), Some(2));
        let results = index.search("task-todo:milk", 10);
        assert_eq!(paths(&results), ["a.md"]);
        // The lines of a search are all the lines of the text that hold the term.
        assert_eq!(results.first().map(|result| (result.count, result.lines.len())), Some((2, 2)));
        assert_eq!(paths(&index.search("task-done:buy", 10)), Vec::<&str>::new());
        assert_eq!(paths(&index.search("task-done:sell", 10)), ["a.md"]);
        assert_eq!(paths(&index.search("task:buy", 10)), ["a.md"]);
    }

    #[test]
    fn a_negated_term_gives_no_lines() {
        let index = index(&[("a.md", "harbor quiet"), ("b.md", "harbor loud")]);
        let results = index.search("harbor -loud", 10);
        assert_eq!(paths(&results), ["a.md"]);
        assert_eq!(results.first().map(|result| result.count), Some(1));
        assert_eq!(results.first().map(|result| result.lines.len()), Some(1));
        assert_eq!(paths(&index.search("harbor -loud", 10)), ["a.md"]);
    }

    fn time(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
    }

    fn sorted(index: &SearchIndex, sort: SearchSort, limit: usize) -> Vec<String> {
        let options = SearchOptions { match_case: false, sort, ..SearchOptions::default() };
        index
            .search_with("harbor", options, limit)
            .results
            .iter()
            .map(|result| result.path.as_str().to_string())
            .collect()
    }

    #[test]
    fn every_order_comes_before_the_limit() {
        let mut index = index(&[
            ("b/Alpha.md", "harbor"),
            ("a/zulu.md", "harbor"),
            ("c/Mike.md", "harbor"),
            ("d/bare.md", "harbor"),
            ("e/none.md", "harbor"),
        ]);
        for (name, modified, created) in [
            ("b/Alpha.md", Some(100), Some(50)),
            ("a/zulu.md", Some(200), Some(100)),
            ("c/Mike.md", Some(300), None),
            ("d/bare.md", Some(100), None),
            ("e/none.md", None, None),
        ] {
            index.set_times(&path(name), FileTimes { modified: modified.map(time), created: created.map(time) });
        }
        assert_eq!(
            sorted(&index, SearchSort::Relevance, 10),
            ["a/zulu.md", "b/Alpha.md", "c/Mike.md", "d/bare.md", "e/none.md"]
        );
        assert_eq!(
            sorted(&index, SearchSort::NameAscending, 10),
            ["b/Alpha.md", "d/bare.md", "c/Mike.md", "e/none.md", "a/zulu.md"]
        );
        assert_eq!(
            sorted(&index, SearchSort::NameDescending, 10),
            ["a/zulu.md", "e/none.md", "c/Mike.md", "d/bare.md", "b/Alpha.md"]
        );
        assert_eq!(
            sorted(&index, SearchSort::ModifiedNewest, 10),
            ["c/Mike.md", "a/zulu.md", "b/Alpha.md", "d/bare.md", "e/none.md"]
        );
        assert_eq!(
            sorted(&index, SearchSort::ModifiedOldest, 10),
            ["b/Alpha.md", "d/bare.md", "a/zulu.md", "c/Mike.md", "e/none.md"]
        );
        assert_eq!(
            sorted(&index, SearchSort::CreatedNewest, 10),
            ["a/zulu.md", "b/Alpha.md", "c/Mike.md", "d/bare.md", "e/none.md"]
        );
        assert_eq!(
            sorted(&index, SearchSort::CreatedOldest, 10),
            ["b/Alpha.md", "a/zulu.md", "c/Mike.md", "d/bare.md", "e/none.md"]
        );
        // The order is made before `limit` cuts.
        assert_eq!(sorted(&index, SearchSort::NameDescending, 1), ["a/zulu.md"]);
        assert_eq!(sorted(&index, SearchSort::ModifiedNewest, 2), ["c/Mike.md", "a/zulu.md"]);
        assert!(sorted(&index, SearchSort::ModifiedNewest, 0).is_empty());
    }

    #[test]
    fn times_go_with_the_note() {
        let mut index = index(&[("a.md", "harbor"), ("b.md", "harbor")]);
        let old = FileTimes { modified: Some(time(1)), created: None };
        index.set_times(&path("a.md"), FileTimes { modified: Some(time(100)), created: None });
        index.set_times(&path("b.md"), old);
        assert_eq!(sorted(&index, SearchSort::ModifiedNewest, 10), ["a.md", "b.md"]);
        index.remove(&path("a.md"));
        index.set(path("a.md"), "harbor");
        // The time is gone with the note, so it comes after the one that has a time.
        assert_eq!(sorted(&index, SearchSort::ModifiedNewest, 10), ["b.md", "a.md"]);
        index.remove(&path("b.md"));
        index.set(path("b.md"), "harbor");
        assert_eq!(sorted(&index, SearchSort::ModifiedNewest, 10), ["a.md", "b.md"]);
    }

    #[test]
    fn match_case_is_the_argument_and_the_operator() {
        let index = index(&[("a.md", "Harbor and harbor"), ("b.md", "HARBOR only")]);
        let options = SearchOptions { match_case: true, sort: SearchSort::Relevance, ..SearchOptions::default() };
        let results = index.search_with("harbor", options, 10).results;
        assert_eq!(paths(&results), ["a.md"]);
        assert_eq!(results.first().map(|result| result.count), Some(1));
        assert_eq!(paths(&index.search_with("Harbor", options, 10).results), ["a.md"]);
        assert_eq!(paths(&index.search_with("ignore-case:harbor", options, 10).results), ["a.md", "b.md"]);
        let results = index.search_with("match-case:harbor", SearchOptions::default(), 10).results;
        assert_eq!(paths(&results), ["a.md"]);
        assert_eq!(results.first().map(|result| result.count), Some(1));
        let hit = results.first().and_then(|result| result.lines.first()).cloned().unwrap();
        assert_eq!(hit.text.get(hit.matches.first().cloned().unwrap_or_default()), Some("harbor"));
    }

    /// 300 notes of 2,000 bytes, hard for an expression that backtracks.
    fn slow_notes() -> SearchIndex {
        let mut index = SearchIndex::new();
        let filler = "a".repeat(1990);
        for number in 0..300 {
            index.set(path(&format!("note{number}.md")), &format!("{filler}b\n"));
        }
        index
    }

    fn timed_search(index: &SearchIndex, query: &str) -> (Duration, SearchOutcome) {
        let start = Instant::now();
        let outcome = index.search_with(query, SearchOptions::default(), 50);
        (start.elapsed(), outcome)
    }

    #[test]
    fn an_expression_that_stays_in_its_time_is_not_cut_short() {
        let index = slow_notes();
        let (elapsed, outcome) = timed_search(&index, "/(a+)+$/");
        assert!(elapsed < Duration::from_secs(1), "took {elapsed:?}");
        assert!(!outcome.cut_short);
        assert!(outcome.results.is_empty());
    }

    #[test]
    fn an_expression_that_runs_out_of_its_time_is_cut_short() {
        let index = slow_notes();
        for query in ["/((a+)\\2?)+$/", "/^(a|aa)+\\1$/", "/(?<!x)(a+)+c/", "content:/((a+)\\2?)+$/"] {
            let (elapsed, outcome) = timed_search(&index, query);
            assert!(elapsed < Duration::from_secs(1), "{query} took {elapsed:?}");
            assert!(outcome.cut_short, "{query} was not cut short");
            assert!(outcome.results.is_empty(), "{query} matched");
        }
    }

    #[test]
    fn matching_stops_its_expressions_after_their_time() {
        let index = slow_notes();
        let start = Instant::now();
        let found = index.matching(&Query::parse("/((a+)\\2?)+$/"));
        let elapsed = start.elapsed();
        assert!(elapsed < Duration::from_secs(1), "took {elapsed:?}");
        assert!(found.is_empty());
    }

    #[test]
    fn a_query_without_an_expression_is_never_cut_short() {
        let index = index(&[("dated.md", "written 2026-02-03"), ("other.md", "nothing")]);
        let words = index.search_with("harbor", SearchOptions::default(), 10);
        assert!(!words.cut_short);
        assert!(words.results.is_empty());
        let dates = index.search_with("harbor OR /\\d{4}-\\d{2}-\\d{2}/", SearchOptions::default(), 10);
        assert!(!dates.cut_short);
        assert_eq!(paths(&dates.results), ["dated.md"]);
        assert_eq!(dates.results.first().map(|result| result.count), Some(1));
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

    /// The notes of [`benchmark_notes`] with a task to do, a task done and a
    /// date, and a number as the property `key` of every fourth note.
    fn benchmark_units_notes(count: usize) -> Vec<(VaultPath, String)> {
        benchmark_notes(count)
            .into_iter()
            .enumerate()
            .map(|(number, (path, mut text))| {
                text.push_str(&format!("- [ ] x todo {number}\n- [x] done sketch 2026-04-0{}\n", number % 9 + 1));
                (path, text)
            })
            .collect()
    }

    fn set_units_notes(index: &mut SearchIndex, notes: &[(VaultPath, String)]) {
        for (number, (path, text)) in notes.iter().enumerate() {
            index.set(path.clone(), text);
            index.set_properties(
                path,
                vec![PropertyFact {
                    key: "key".into(),
                    kind: PropertyKind::Number,
                    values: vec![format!("{}", number % 10)],
                }],
            );
        }
    }

    #[test]
    #[ignore = "benchmark: prints the time and asserts the target"]
    fn benchmark_section_over_ten_thousand_notes() {
        let notes = benchmark_units_notes(10_000);
        let mut index = SearchIndex::new();
        set_units_notes(&mut index, &notes);
        let (results, elapsed) = timed(|| index.search("section:(a b)", 50));
        println!("search `section:(a b)` over 10,000 notes: {elapsed:?}, {} results", results.len());
        assert!(!results.is_empty(), "the query matches nothing");
    }

    #[test]
    #[ignore = "benchmark: prints the time and asserts the target"]
    fn benchmark_task_todo_over_ten_thousand_notes() {
        let notes = benchmark_units_notes(10_000);
        let mut index = SearchIndex::new();
        set_units_notes(&mut index, &notes);
        let (results, elapsed) = timed(|| index.search("task-todo:x", 50));
        println!("search `task-todo:x` over 10,000 notes: {elapsed:?}, {} results", results.len());
        assert_eq!(results.len(), 50, "the query matches a note of every ten thousand");
    }

    #[test]
    #[ignore = "benchmark: prints the time and asserts the target"]
    fn benchmark_regular_expression_over_ten_thousand_notes() {
        let notes = benchmark_units_notes(10_000);
        let mut index = SearchIndex::new();
        set_units_notes(&mut index, &notes);
        let (results, elapsed) = timed(|| index.search(r"/\d{4}-\d{2}-\d{2}/", 50));
        println!("search `/\\d{{4}}-\\d{{2}}-\\d{{2}}/` over 10,000 notes: {elapsed:?}, {} results", results.len());
        assert_eq!(results.len(), 50, "every note has a date");
    }

    #[test]
    #[ignore = "benchmark: prints the time and asserts the target"]
    fn benchmark_property_over_ten_thousand_notes() {
        let notes = benchmark_units_notes(10_000);
        let mut index = SearchIndex::new();
        set_units_notes(&mut index, &notes);
        let (results, elapsed) = timed(|| index.search("[key:>5]", 50));
        println!("search `[key:>5]` over 10,000 notes: {elapsed:?}, {} results", results.len());
        assert_eq!(results.len(), 50, "four of every ten notes have a number above 5");
    }
}
