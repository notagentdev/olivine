use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

use olivin_core::VaultPath;

use super::{Candidate, Note};
use crate::query::{Budget, Query, TextTerm, Variant, heading_ranges};

const WEIGHTS: [f64; 3] = [5.0, 2.0, 1.0];
type Lengths = [usize; 3];

/// Byte ranges into both versions of the text; the body is the gaps between heading lines.
pub(super) struct Fields(Box<[(Range<usize>, usize)]>);

impl Fields {
    pub(super) fn split(text: &str) -> Option<Self> {
        let ranges: Box<[_]> =
            heading_ranges(text).map(|(content, line)| (content.start..line.end, line.start)).collect();
        (!ranges.is_empty()).then_some(Self(ranges))
    }

    fn ranges(&self, len: usize) -> impl Iterator<Item = (usize, Range<usize>)> + '_ {
        self.0.iter().map(|(content, _)| (1, content.clone())).chain(
            std::iter::once(0)
                .chain(self.0.iter().map(|(content, _)| content.end))
                .zip(self.0.iter().map(|(_, start)| *start).chain([len]))
                .filter_map(|(start, end)| (start < end).then_some((2, start..end))),
        )
    }

    #[cfg(test)]
    pub(super) fn bytes(&self) -> usize {
        size_of::<Self>() + size_of_val(self.0.as_ref())
    }
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty())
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
        let body = self.fields.is_none().then_some((2, (&*self.text, &*self.lower)));
        std::iter::once((0, self.stems(path))).chain(text_fields).chain(body)
    }

    fn frequencies<'a>(&'a self, path: &'a VaultPath) -> (Lengths, HashMap<&'a str, [u32; 4]>) {
        let mut terms = HashMap::<_, [u32; 4]>::new();
        let mut lengths = [0; 3];
        let fields = self.fields(path).map(|(field, (_, lower))| (field, lower));
        for (field, text) in fields.chain([(3, &*self.lower_path)]) {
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

#[derive(Clone)]
struct Slot {
    path: VaultPath,
    lengths: Lengths,
}

#[derive(Clone)]
struct Posting {
    id: usize,
    /// A fourth column indexes the full path for candidates, not for ranking.
    counts: [u32; 4],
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
        for Posting { id, counts: [name, headings, body, path] } in *postings {
            if let Some(hit) = hits.get_mut(*id) {
                *hit |= u8::from(*name != 0 || *headings != 0 || *body != 0) | (u8::from(*path != 0) << 1);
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
                    for (&run, hits) in runs.iter().zip(&mut hits) {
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

    pub(super) fn insert(&mut self, path: &VaultPath, note: &Note) {
        let (lengths, terms) = note.frequencies(path);
        let slot = Some(Slot { path: path.clone(), lengths });
        if let Some(entry) = self.slots.get_mut(note.id) {
            *entry = slot;
        } else {
            self.slots.push(slot);
        }
        for (total, length) in self.lengths.iter_mut().zip(lengths) {
            *total += length;
        }
        for (word, counts) in terms {
            let postings = match self.vocabulary.get_mut(word) {
                Some(postings) => postings,
                None => self.vocabulary.entry(word.into()).or_default(),
            };
            if let Err(pos) = postings.binary_search_by_key(&note.id, |posting| posting.id) {
                postings.insert(pos, Posting { id: note.id, counts });
            }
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
            if let Some(postings) = self.vocabulary.get_mut(word) {
                if let Ok(pos) = postings.binary_search_by_key(&note.id, |posting| posting.id) {
                    postings.remove(pos);
                }
                if postings.is_empty() {
                    self.vocabulary.remove(word);
                }
            }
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
                // The path column is for filtering; folders and extensions are not fields.
                let notes = postings
                    .iter()
                    .filter(|Posting { counts: [name, headings, body, _], .. }| {
                        *name != 0 || *headings != 0 || *body != 0
                    })
                    .count();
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
            .is_some_and(|note| note.lower_path.contains(term))
    }

    pub(super) fn scores<'a>(
        &'a self,
        terms: &'a [TextTerm],
        vocabulary: &mut VocabularyMatches<'a>,
        found: &[Candidate<'_>],
    ) -> Scoring {
        let n = (self.slots.len() - self.free.len()) as f64;
        let average = self.lengths.map(|length| length as f64 / n);
        let mut scores = vec![0.0; self.slots.len()];
        let mut counts = has_index_counts(terms).then(|| vec![0u32; self.slots.len()]);
        let mut frequencies = vec![[0.0; 3]; self.slots.len()];
        let mut touched = Vec::new();
        let budget = Budget::new();
        for term in terms {
            let df = if let Some((lower, variants)) = lexical_term(term) {
                // Alternatives share one document frequency; only their term frequencies are discounted.
                let spellings = std::iter::once((lower, 1.0))
                    .chain(variants.iter().map(|variant| (&*variant.word, 1.0 / (1.0 + f64::from(variant.distance)))));
                for (word, weight) in spellings {
                    for (occurrences, postings) in vocabulary.lookup(self, word).iter().flatten() {
                        for Posting { id, counts: [name, headings, body, _] } in *postings {
                            if (*name != 0 || *headings != 0 || *body != 0)
                                && let Some(frequency) = frequencies.get_mut(*id)
                            {
                                if *frequency == [0.0; 3] {
                                    touched.push(*id);
                                }
                                for (total, count) in frequency.iter_mut().zip([name, headings, body]) {
                                    *total += f64::from(count.saturating_mul(*occurrences)) * weight;
                                }
                                if let Some(count) = counts.as_mut().and_then(|counts| counts.get_mut(*id)) {
                                    *count = count
                                        .saturating_add(headings.saturating_add(*body).saturating_mul(*occurrences));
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
                            if let Some(count) = frequency.get_mut(field) {
                                *count += f64::from(term.count(raw, lower, &budget));
                            }
                        }
                        if *frequency != [0.0; 3] {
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
                        .zip(WEIGHTS)
                        .filter(|(((count, _), _), _)| **count != 0.0)
                        .map(|(((&count, length), average), weight)| {
                            let ratio = if average == 0.0 { 1.0 } else { length as f64 / average };
                            weight * count.min(f64::from(u32::MAX)) / (0.25 + 0.75 * ratio)
                        })
                        .sum();
                    *score += idf * tf / (1.2 + tf);
                    *frequency = [0.0; 3];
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
