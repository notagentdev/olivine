use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

use olivin_core::VaultPath;

use super::words::{contains_folded, words};
use super::{Candidate, FieldWeights, Note, SearchData};
use crate::properties::aliases;
use crate::query::{Budget, Query, TextTerm, Variant, fold, heading_ranges};

const NAME: usize = 0;
pub(super) const ALIASES: usize = 1;
const DIRECTORY: usize = 2;
pub(super) const TAGS: usize = 3;
const H1: usize = 4;
const H2: usize = 5;
const H3: usize = 6;
const BODY: usize = 7;
const FILE: usize = 8; // File name including extension, only for candidate filtering.
const FIELD_COUNT: usize = 8;
type Lengths = [usize; FIELD_COUNT];
type Counts = [u32; FIELD_COUNT + 1];
type Frequencies = [f64; FIELD_COUNT];

/// Byte ranges into both versions of the text; the body is the gaps between heading lines.
pub(super) struct Fields(Box<[(usize, Range<usize>, usize)]>);

impl Fields {
    pub(super) fn split(text: &str) -> Option<Self> {
        let ranges: Box<[_]> = heading_ranges(text)
            .filter_map(|(content, line)| {
                let raw = text.get(line.start..content.start)?.trim_start_matches(' ');
                let field = match raw.bytes().take_while(|&byte| byte == b'#').count() {
                    1 => H1,
                    2 => H2,
                    _ => H3,
                };
                Some((field, content.start..line.end, line.start))
            })
            .collect();
        (!ranges.is_empty()).then_some(Self(ranges))
    }

    fn ranges(&self, len: usize) -> impl Iterator<Item = (usize, Range<usize>)> + '_ {
        self.0.iter().map(|(field, content, _)| (*field, content.clone())).chain(
            std::iter::once(0)
                .chain(self.0.iter().map(|(_, content, _)| content.end))
                .zip(self.0.iter().map(|(_, _, start)| *start).chain([len]))
                .filter_map(|(start, end)| (start < end).then_some((BODY, start..end))),
        )
    }

    #[cfg(test)]
    pub(super) fn bytes(&self) -> usize {
        size_of::<Self>() + size_of_val(self.0.as_ref())
    }
}

impl Note {
    pub(super) fn stems<'a>(&'a self, path: &'a VaultPath) -> (&'a str, &'a str) {
        let raw = path.stem();
        let start = path.as_str().len() - path.file_name().len();
        (raw, self.lower_path.get(start..start + raw.len()).unwrap_or_default())
    }

    fn fields<'a>(&'a self, path: &'a VaultPath) -> impl Iterator<Item = (usize, (&'a str, &'a str))> {
        let text_fields = self
            .fields
            .iter()
            .flat_map(|fields| fields.ranges(self.text.len()))
            .filter_map(|(field, range)| Some((field, (self.text.get(range.clone())?, self.lower.get(range)?))));
        let body = self.fields.is_none().then_some((BODY, (&*self.text, &*self.lower)));
        let directory = path
            .as_str()
            .rsplit_once('/')
            .zip(self.lower_path.rsplit_once('/'))
            .map(|((raw, _), (lower, _))| (DIRECTORY, (raw, lower)));
        std::iter::once((NAME, self.stems(path))).chain(directory).chain(text_fields).chain(body)
    }

    fn frequencies<'a>(&'a self, path: &'a VaultPath) -> (Lengths, HashMap<Cow<'a, str>, Counts>) {
        let mut terms = HashMap::<_, Counts>::new();
        let mut lengths = [0; FIELD_COUNT];
        let fields = self.fields(path).map(|(field, (_, lower))| (field, lower));
        let name = self.lower_path.rsplit('/').next().unwrap_or(&self.lower_path);
        for (field, text) in fields.chain([(FILE, name)]) {
            for word in words(text) {
                if let Some(length) = lengths.get_mut(field) {
                    *length += 1;
                }
                if let Some(count) = terms.entry(word).or_default().get_mut(field) {
                    *count = count.saturating_add(1);
                }
            }
        }
        (lengths, terms)
    }
}

/// Replacing text leaves the separately indexed metadata counts in place.
fn replace_text(counts: &mut Counts, mut text: Counts) {
    let [_, aliases, _, tags, ..] = counts;
    let [_, new_aliases, _, new_tags, ..] = &mut text;
    *new_aliases = *aliases;
    *new_tags = *tags;
    *counts = text;
}

#[derive(Clone)]
struct Slot {
    path: VaultPath,
    lengths: Lengths,
}

#[derive(Clone)]
struct Posting {
    id: usize,
    counts: Counts,
}

impl Posting {
    fn text_count(&self) -> u32 {
        let [_, _, _, _, h1, h2, h3, body, _] = self.counts;
        h1.saturating_add(h2).saturating_add(h3).saturating_add(body)
    }

    fn matches_name_or_text(&self) -> bool {
        let [name, _, _, _, h1, h2, h3, body, _] = self.counts;
        name | h1 | h2 | h3 | body != 0
    }
}

pub(super) struct Scoring {
    pub(super) scores: Vec<f64>,
    /// Original text counts, when every term is a folded alphanumeric run.
    pub(super) counts: Option<Vec<u32>>,
}

fn lexical_term(term: &TextTerm) -> Option<(&str, &[Variant])> {
    match term {
        TextTerm::Text { lower, case_insensitive: true, variants, .. }
            if !lower.is_empty() && lower.chars().all(char::is_alphanumeric) =>
        {
            Some((lower, variants))
        }
        _ => None,
    }
}

pub(super) fn has_index_counts(terms: &[TextTerm]) -> bool {
    !terms.is_empty() && terms.iter().all(|term| lexical_term(term).is_some())
}

type WordHits<'a> = Vec<(u32, &'a [Posting])>;

fn mark_hits(hits: &mut [u8], run: &WordHits<'_>) {
    for (_, postings) in run {
        for posting in *postings {
            let [_, _, directory, _, _, _, _, _, name] = posting.counts;
            if let Some(hit) = hits.get_mut(posting.id) {
                *hit |= u8::from(posting.matches_name_or_text()) | (u8::from(directory | name != 0) << 1);
            }
        }
    }
}

/// The first unequal characters admit a substitution or a deletion on either side.
fn within_distance(left: &str, right: &str, limit: u8) -> bool {
    if limit == 0 {
        return left == right;
    }
    let (mut left, mut right) = (left.chars(), right.chars());
    loop {
        let (before_left, before_right) = (left.as_str(), right.as_str());
        match (left.next(), right.next()) {
            (Some(a), Some(b)) if a == b => {}
            (Some(_), Some(_)) => {
                let (after_left, after_right) = (left.as_str(), right.as_str());
                return within_distance(after_left, after_right, limit - 1)
                    || within_distance(before_left, after_right, limit - 1)
                    || within_distance(after_left, before_right, limit - 1);
            }
            _ => return left.count() + right.count() < usize::from(limit),
        }
    }
}

/// The posting lists for each run of a folded literal, shared by filtering and scoring.
#[derive(Default)]
pub(super) struct VocabularyMatches<'a>(HashMap<&'a str, Vec<WordHits<'a>>>);

impl<'a> VocabularyMatches<'a> {
    fn lookup(&mut self, ranked: &'a Ranked, literal: &'a str) -> &[WordHits<'a>] {
        self.0.entry(literal).or_insert_with(|| {
            let runs: Vec<_> = words(literal).collect();
            let mut hits = vec![Vec::new(); runs.len()];
            if !runs.is_empty() {
                for (word, postings) in &ranked.vocabulary {
                    for (run, hits) in runs.iter().zip(&mut hits) {
                        let run = &**run;
                        if word.len() >= run.len() && word.contains(run) {
                            let count = if word.len() / 2 < run.len() {
                                1
                            } else {
                                u32::try_from(word.matches(run).count()).unwrap_or(u32::MAX)
                            };
                            hits.push((count, postings.as_slice()));
                        }
                    }
                }
            }
            hits
        })
    }
}

#[derive(Clone, Default)]
pub(super) struct Ranked {
    vocabulary: BTreeMap<Box<str>, Vec<Posting>>,
    slots: Vec<Option<Slot>>,
    free: Vec<usize>,
    lengths: Lengths,
}

impl Ranked {
    pub(super) fn next_id(&mut self) -> usize {
        self.free.pop().unwrap_or(self.slots.len())
    }

    pub(super) fn insert(&mut self, path: &VaultPath, note: &Note, previous: Option<&Note>) {
        let (mut lengths, terms) = note.frequencies(path);
        if let Some(previous) = previous {
            // Updating shared postings in place avoids moving a full list for a common word.
            for word in previous.frequencies(path).1.into_keys().filter(|word| !terms.contains_key(word)) {
                self.clear_word(&word, note.id, |counts| replace_text(counts, Counts::default()));
            }
        }
        if let Some(entry) = self.slots.get_mut(note.id) {
            if let Some(slot) = entry {
                let [_, aliases, _, tags, ..] = slot.lengths;
                let [_, new_aliases, _, new_tags, ..] = &mut lengths;
                *new_aliases = aliases;
                *new_tags = tags;
                for (total, previous) in self.lengths.iter_mut().zip(slot.lengths) {
                    *total -= previous;
                }
                slot.lengths = lengths;
            } else {
                *entry = Some(Slot { path: path.clone(), lengths });
            }
        } else {
            self.slots.push(Some(Slot { path: path.clone(), lengths }));
        }
        for (total, length) in self.lengths.iter_mut().zip(lengths) {
            *total += length;
        }
        for (word, counts) in terms {
            self.write_word(&word, note.id, |previous| replace_text(previous, counts));
        }
    }

    fn write_word(&mut self, word: &str, id: usize, edit: impl FnOnce(&mut Counts)) {
        let postings = match self.vocabulary.get_mut(word) {
            Some(postings) => postings,
            None => self.vocabulary.entry(Box::from(word)).or_default(),
        };
        match postings.binary_search_by_key(&id, |posting| posting.id) {
            Ok(pos) => {
                if let Some(posting) = postings.get_mut(pos) {
                    edit(&mut posting.counts);
                }
            }
            Err(pos) => {
                let mut counts = Counts::default();
                edit(&mut counts);
                postings.insert(pos, Posting { id, counts });
            }
        }
    }

    fn clear_word(&mut self, word: &str, id: usize, edit: impl FnOnce(&mut Counts)) {
        if let Some(postings) = self.vocabulary.get_mut(word) {
            if let Ok(pos) = postings.binary_search_by_key(&id, |posting| posting.id)
                && let Some(posting) = postings.get_mut(pos)
            {
                edit(&mut posting.counts);
                if posting.counts == Counts::default() {
                    postings.remove(pos);
                }
            }
            if postings.is_empty() {
                self.vocabulary.remove(word);
            }
        }
    }

    /// Add or clear one metadata field without reindexing the note text.
    pub(super) fn index_field<'a>(
        &mut self,
        id: usize,
        field: usize,
        values: impl Iterator<Item = &'a str>,
        add: bool,
    ) {
        let mut length = 0;
        for value in values {
            let lower = fold(value);
            for word in words(&lower) {
                if add {
                    self.write_word(&word, id, |counts| {
                        if let Some(count) = counts.get_mut(field) {
                            *count = count.saturating_add(1);
                        }
                    });
                    length += 1;
                } else {
                    self.clear_word(&word, id, |counts| {
                        if let Some(count) = counts.get_mut(field) {
                            *count = 0;
                        }
                    });
                }
            }
        }
        if let Some(Some(slot)) = self.slots.get_mut(id)
            && let (Some(previous), Some(total)) = (slot.lengths.get_mut(field), self.lengths.get_mut(field))
        {
            *total = *total - *previous + length;
            *previous = length;
        }
    }

    pub(super) fn remove(&mut self, path: &VaultPath, note: &Note) {
        let Some(slot) = self.slots.get_mut(note.id).and_then(Option::take) else { return };
        self.free.push(note.id);
        for (total, length) in self.lengths.iter_mut().zip(slot.lengths) {
            *total -= length;
        }
        let (_, terms) = note.frequencies(path);
        for word in terms.into_keys() {
            self.clear_word(&word, note.id, |counts| *counts = Counts::default());
        }
    }

    pub(super) fn variants(&self, lower: &str) -> Vec<Variant> {
        const MAX_VARIANTS: usize = 32;
        let length = lower.chars().count();
        let limit = match length {
            0..=5 => return Vec::new(),
            6..=14 => 1u8,
            _ => 2,
        };
        let mut variants: Vec<_> = self
            .vocabulary
            .iter()
            .filter_map(|(word, postings)| {
                if word.as_ref() == lower || word.len().abs_diff(lower.len()) > 4 * usize::from(limit) {
                    return None;
                }
                let difference = u8::try_from(word.chars().count().abs_diff(length)).ok()?;
                let distance = (difference.max(1)..=limit).find(|&distance| within_distance(lower, word, distance))?;
                // Keep the same typo vocabulary: words only in metadata or folders never add variants.
                let notes = postings.iter().filter(|posting| posting.matches_name_or_text()).count();
                (notes > 0).then_some((distance, Reverse(notes), word))
            })
            .collect();
        if variants.len() > MAX_VARIANTS {
            variants.select_nth_unstable(MAX_VARIANTS);
            variants.truncate(MAX_VARIANTS);
        }
        variants.sort_unstable();
        variants.into_iter().map(|(distance, _, word)| Variant { word: word.clone(), distance }).collect()
    }

    /// None means every note must be tested. A bit vector makes intersecting
    /// common terms cheap; a sparse set of survivors avoids scanning the notes.
    pub(super) fn candidates<'a>(
        &'a self,
        query: &'a Query,
        notes: &'a BTreeMap<VaultPath, Note>,
        vocabulary: &mut VocabularyMatches<'a>,
    ) -> Option<Vec<(&'a VaultPath, &'a Note)>> {
        let mut literals = Vec::new();
        query.required_literals(&mut literals);
        let mut allowed: Option<Vec<bool>> = None;
        for (literal, variants) in literals {
            let Some(mut hits) = self.literal_hits(vocabulary.lookup(self, literal)) else { continue };
            for variant in variants {
                for run in vocabulary.lookup(self, &variant.word) {
                    mark_hits(&mut hits, run);
                }
            }
            let allowed = allowed.get_or_insert_with(|| vec![true; self.slots.len()]);
            let whole_word = literal.chars().all(char::is_alphanumeric);
            let mut any = false;
            for (id, (keep, hit)) in allowed.iter_mut().zip(hits).enumerate() {
                *keep &= hit & 1 != 0 || (hit & 2 != 0 && (whole_word || self.path_contains(id, literal, notes)));
                any |= *keep;
            }
            if !any {
                return Some(Vec::new());
            }
        }
        let allowed = allowed?;
        let count = allowed.iter().filter(|&&keep| keep).count();
        if count == notes.len() {
            return None;
        }
        if count > notes.len() / 4 {
            return Some(notes.iter().filter(|(_, note)| allowed.get(note.id) == Some(&true)).collect());
        }
        let mut selected: Vec<_> = allowed
            .into_iter()
            .zip(&self.slots)
            .filter_map(|(keep, slot)| keep.then_some(slot.as_ref()?).and_then(|slot| notes.get_key_value(&slot.path)))
            .collect();
        selected.sort_unstable_by_key(|(path, _)| *path);
        Some(selected)
    }

    fn literal_hits(&self, runs: &[WordHits<'_>]) -> Option<Vec<u8>> {
        // Keep field hits and path hits separate until every run is present.
        let mut runs = runs.iter().map(|run| {
            let mut hits = vec![0; self.slots.len()];
            mark_hits(&mut hits, run);
            hits
        });
        let mut hits = runs.next()?;
        for run in runs {
            for (hit, run) in hits.iter_mut().zip(run) {
                *hit &= run;
            }
        }
        Some(hits)
    }

    fn path_contains(&self, id: usize, term: &str, notes: &BTreeMap<VaultPath, Note>) -> bool {
        self.slots
            .get(id)
            .and_then(Option::as_ref)
            .and_then(|slot| notes.get(&slot.path))
            .is_some_and(|note| contains_folded(&note.lower_path, term))
    }

    pub(super) fn scores<'a>(
        &'a self,
        terms: &'a [TextTerm],
        vocabulary: &mut VocabularyMatches<'a>,
        found: &[Candidate<'_>],
        data: &SearchData,
        weights: FieldWeights,
        budget: &Budget,
    ) -> Scoring {
        let FieldWeights { name, aliases: alias_weight, directory, tags, heading1, heading2, heading3, body } = weights;
        let weights = [name, alias_weight, directory, tags, heading1, heading2, heading3, body].map(f64::from);
        let n = (self.slots.len() - self.free.len()) as f64;
        let average = self.lengths.map(|length| length as f64 / n);
        let mut scores = vec![0.0; self.slots.len()];
        let mut counts = has_index_counts(terms).then(|| vec![0u32; self.slots.len()]);
        let mut frequencies = vec![Frequencies::default(); self.slots.len()];
        let mut touched = Vec::new();
        let budget = budget.fresh();
        for term in terms {
            let df = if let Some((lower, variants)) = lexical_term(term) {
                // Alternatives share one document frequency; only their term frequencies are discounted.
                let spellings = std::iter::once((lower, 1.0))
                    .chain(variants.iter().map(|variant| (&*variant.word, 1.0 / (1.0 + f64::from(variant.distance)))));
                for (word, weight) in spellings {
                    for (occurrences, postings) in vocabulary.lookup(self, word).iter().flatten() {
                        for posting in *postings {
                            let [field_counts @ .., _] = posting.counts;
                            if field_counts != [0; FIELD_COUNT]
                                && let Some(frequency) = frequencies.get_mut(posting.id)
                            {
                                if *frequency == Frequencies::default() {
                                    touched.push(posting.id);
                                }
                                for (total, count) in frequency.iter_mut().zip(field_counts) {
                                    *total += f64::from(count.saturating_mul(*occurrences)) * weight;
                                }
                                if let Some(count) = counts.as_mut().and_then(|counts| counts.get_mut(posting.id)) {
                                    *count = count.saturating_add(posting.text_count().saturating_mul(*occurrences));
                                }
                            }
                        }
                    }
                }
                touched.len()
            } else {
                for candidate in found {
                    if let Some(frequency) = frequencies.get_mut(candidate.note.id) {
                        for (field, (raw, lower)) in candidate.note.fields(candidate.path) {
                            if let Some(count) = frequency.get_mut(field)
                                && weights.get(field).is_some_and(|weight| *weight != 0.0)
                            {
                                *count += f64::from(term.count(raw, lower, &budget));
                            }
                        }
                        if tags != 0
                            && let Some(count) = frequency.get_mut(TAGS)
                        {
                            for tag in data.tags_for(candidate.path) {
                                *count += f64::from(term.count(tag, &fold(tag), &budget));
                            }
                        }
                        if alias_weight != 0
                            && let Some(count) = frequency.get_mut(ALIASES)
                        {
                            for alias in aliases(data.property_index.for_note(candidate.path)) {
                                *count += f64::from(term.count(alias, &fold(alias), &budget));
                            }
                        }
                        if *frequency != Frequencies::default() {
                            touched.push(candidate.note.id);
                        }
                    }
                }
                found.len()
            } as f64;
            let idf = ((n - df + 0.5) / (df + 0.5)).ln_1p();
            for id in touched.drain(..) {
                if let (Some(Some(slot)), Some(frequency), Some(score)) =
                    (self.slots.get(id), frequencies.get_mut(id), scores.get_mut(id))
                {
                    let tf: f64 = frequency
                        .iter()
                        .zip(slot.lengths)
                        .zip(average)
                        .zip(weights)
                        .filter(|(((count, _), _), weight)| **count != 0.0 && *weight != 0.0)
                        .map(|(((&count, length), average), weight)| {
                            let ratio = if average == 0.0 { 1.0 } else { length as f64 / average };
                            weight * count.min(f64::from(u32::MAX)) / (0.25 + 0.75 * ratio)
                        })
                        .sum();
                    *score += idf * tf / (1.2 + tf);
                    *frequency = Frequencies::default();
                }
            }
        }
        Scoring { scores, counts }
    }

    #[cfg(test)]
    pub(super) fn bytes(&self) -> usize {
        size_of::<Self>()
            + self.slots.capacity() * size_of::<Option<Slot>>()
            + self.slots.iter().flatten().map(|slot| slot.path.as_str().len()).sum::<usize>()
            + self.free.capacity() * size_of::<usize>()
            + self
                .vocabulary
                .iter()
                .map(|(word, postings)| {
                    size_of::<(Box<str>, Vec<Posting>)>() + word.len() + postings.capacity() * size_of::<Posting>()
                })
                .sum::<usize>()
    }
}
