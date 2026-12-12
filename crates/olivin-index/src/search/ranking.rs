use std::collections::{BTreeMap, HashMap};

use olivin_core::VaultPath;

use super::Note;
use crate::query::{Budget, Query, TextTerm, fold, heading_ranges};

const WEIGHTS: [f64; 3] = [5.0, 2.0, 1.0];
type Lengths = [usize; 3];

/// The two text fields, separated only when there are headings.
#[derive(Clone)]
pub(super) struct Fields {
    headings: String,
    lower_headings: String,
    body: String,
    lower_body: String,
}

impl Fields {
    pub(super) fn split(text: &str, lower: &str) -> Option<Self> {
        let mut ranges = heading_ranges(text).peekable();
        ranges.peek()?;
        let mut body = String::new();
        let mut headings = String::new();
        let mut end = 0;
        for (content, line) in ranges {
            body.push_str(text.get(end..line.start).unwrap_or_default());
            // Keep the heading line's break, but not its opening marks.
            headings.push_str(text.get(content.start..line.end).unwrap_or_default());
            end = line.end;
        }
        body.push_str(text.get(end..).unwrap_or_default());
        let lower_body = if lower == text { body.clone() } else { fold(&body) };
        let lower_headings = if lower == text { headings.clone() } else { fold(&headings) };
        Some(Self { headings, lower_headings, body, lower_body })
    }

    #[cfg(test)]
    pub(super) fn bytes(&self) -> usize {
        size_of::<Self>()
            + self.headings.capacity()
            + self.lower_headings.capacity()
            + self.body.capacity()
            + self.lower_body.capacity()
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

    fn fields<'a>(&'a self, path: &'a VaultPath) -> [(&'a str, &'a str); 3] {
        let (headings, body) = self.fields.as_ref().map_or((("", ""), (&*self.text, &*self.lower)), |fields| {
            (
                (fields.headings.as_str(), fields.lower_headings.as_str()),
                (fields.body.as_str(), fields.lower_body.as_str()),
            )
        });
        [self.stems(path), headings, body]
    }

    fn frequencies<'a>(&'a self, path: &'a VaultPath) -> (Lengths, HashMap<&'a str, [u32; 4]>) {
        let mut terms = HashMap::<_, [u32; 4]>::new();
        let mut lengths = [0; 3];
        let fields = self.fields(path).map(|(_, lower)| lower);
        for (field, text) in fields.into_iter().chain([&*self.lower_path]).enumerate() {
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

fn lexical_term(term: &TextTerm) -> Option<&str> {
    match term {
        TextTerm::Text { lower, case_insensitive: true, .. }
            if !lower.is_empty() && lower.chars().all(char::is_alphanumeric) =>
        {
            Some(lower)
        }
        _ => None,
    }
}

pub(super) fn has_index_counts(terms: &[TextTerm]) -> bool {
    !terms.is_empty() && terms.iter().all(|term| lexical_term(term).is_some())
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

    /// None means every note must be tested. A bit vector makes intersecting
    /// common terms cheap; a sparse set of survivors avoids scanning the notes.
    pub(super) fn candidates<'a>(
        &self,
        query: &Query,
        notes: &'a BTreeMap<VaultPath, Note>,
    ) -> Option<Vec<(&'a VaultPath, &'a Note)>> {
        let mut literals = Vec::new();
        query.required_literals(&mut literals);
        let mut allowed: Option<Vec<bool>> = None;
        for literal in literals {
            let mut runs = words(literal).peekable();
            if runs.peek().is_none() {
                continue;
            }
            let mut fields = vec![true; self.slots.len()];
            let mut paths = fields.clone();
            for run in runs {
                let mut hits = vec![(false, false); self.slots.len()];
                for (_, postings) in self.vocabulary.iter().filter(|(word, _)| word.contains(run)) {
                    for Posting { id, counts: [name, headings, body, path] } in postings {
                        if let Some((in_fields, in_path)) = hits.get_mut(*id) {
                            *in_fields |= *name != 0 || *headings != 0 || *body != 0;
                            *in_path |= *path != 0;
                        }
                    }
                }
                for ((field, path), (in_fields, in_path)) in fields.iter_mut().zip(&mut paths).zip(hits) {
                    *field &= in_fields;
                    *path &= in_path;
                }
            }
            let allowed = allowed.get_or_insert_with(|| vec![true; self.slots.len()]);
            let whole_word = literal.chars().all(char::is_alphanumeric);
            let mut any = false;
            for (id, ((keep, in_fields), in_path)) in allowed.iter_mut().zip(fields).zip(paths).enumerate() {
                *keep &= in_fields || (in_path && (whole_word || self.path_contains(id, literal, notes)));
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

    fn path_contains(&self, id: usize, term: &str, notes: &BTreeMap<VaultPath, Note>) -> bool {
        self.slots
            .get(id)
            .and_then(Option::as_ref)
            .and_then(|slot| notes.get(&slot.path))
            .is_some_and(|note| note.lower_path.contains(term))
    }

    /// Document frequency includes notes outside the search's candidate set.
    pub(super) fn scores(&self, terms: &[TextTerm], notes: &BTreeMap<VaultPath, Note>) -> Scoring {
        let n = notes.len() as f64;
        let average = self.lengths.map(|length| length as f64 / n);
        let mut scores = vec![0.0; self.slots.len()];
        let mut counts = has_index_counts(terms).then(|| vec![0u32; self.slots.len()]);
        let mut frequencies = vec![[0u32; 3]; self.slots.len()];
        let mut touched = Vec::new();
        let budget = Budget::new();
        for term in terms {
            if let Some(lower) = lexical_term(term) {
                // Matches cannot straddle words, so lexical frequencies give
                // exactly the same non-overlapping count without a text scan.
                for (word, postings) in &self.vocabulary {
                    let occurrences = u32::try_from(word.matches(lower).count()).unwrap_or(u32::MAX);
                    if occurrences == 0 {
                        continue;
                    }
                    for Posting { id, counts: [name, headings, body, _] } in postings {
                        if (*name != 0 || *headings != 0 || *body != 0)
                            && let Some(frequency) = frequencies.get_mut(*id)
                        {
                            if *frequency == [0; 3] {
                                touched.push(*id);
                            }
                            for (total, count) in frequency.iter_mut().zip([name, headings, body]) {
                                *total = total.saturating_add(count.saturating_mul(occurrences));
                            }
                        }
                    }
                }
            } else {
                for (path, note) in notes {
                    let counts = note.fields(path).map(|(raw, lower)| term.count(raw, lower, &budget));
                    if counts != [0; 3]
                        && let Some(frequency) = frequencies.get_mut(note.id)
                    {
                        *frequency = counts;
                        touched.push(note.id);
                    }
                }
            }
            let df = touched.len() as f64;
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
                        .filter(|(((count, _), _), _)| **count != 0)
                        .map(|(((&count, length), average), weight)| {
                            let ratio = if average == 0.0 { 1.0 } else { length as f64 / average };
                            weight * f64::from(count) / (0.25 + 0.75 * ratio)
                        })
                        .sum();
                    *score += idf * tf / (1.2 + tf);
                    if let Some(count) = counts.as_mut().and_then(|counts| counts.get_mut(id)) {
                        let [_, headings, body] = *frequency;
                        *count = count.saturating_add(headings).saturating_add(body);
                    }
                    *frequency = [0; 3];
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
