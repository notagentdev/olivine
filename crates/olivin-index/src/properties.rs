use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use olivin_core::VaultPath;

use crate::SearchIndex;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PropertyKind {
    Text,
    List,
    Number,
    Checkbox,
    Date,
    DateTime,
    Other,
}

/// One property of one note, as plain data: the index does not read Markdown.
#[derive(Clone, Debug, PartialEq)]
pub struct PropertyFact {
    pub key: String,
    pub kind: PropertyKind,
    pub values: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PropertyCount {
    pub key: String,
    /// `None` when the notes do not agree.
    pub kind: Option<PropertyKind>,
    pub notes: u32,
}

#[derive(PartialEq)]
pub(crate) struct IndexedProperty {
    pub(crate) key: String,
    pub(crate) lower: String,
    pub(crate) kind: PropertyKind,
    /// The values as they were given.
    pub(crate) values: Vec<String>,
    /// The same values lower-cased.
    pub(crate) lower_values: Vec<String>,
}

pub(crate) fn aliases(facts: &[IndexedProperty]) -> impl Iterator<Item = &str> {
    facts.iter().filter(|fact| fact.lower == "aliases").flat_map(|fact| fact.values.iter().map(String::as_str))
}

#[derive(Clone, Default)]
pub(crate) struct PropertyIndex {
    by_note: BTreeMap<VaultPath, Arc<Vec<IndexedProperty>>>,
    by_key: Arc<BTreeMap<String, KeyCount>>,
    revision: u64,
}

#[derive(Clone, Default)]
struct KeyCount {
    spellings: BTreeMap<VaultPath, String>,
    kinds: HashMap<PropertyKind, usize>,
}

impl PropertyIndex {
    pub(crate) fn for_note(&self, path: &VaultPath) -> &[IndexedProperty] {
        self.by_note.get(path).map_or(&[], |facts| facts.as_slice())
    }

    pub(crate) fn remove(&mut self, path: &VaultPath) {
        let Some(old) = self.by_note.remove(path) else { return };
        let by_key = Arc::make_mut(&mut self.by_key);
        for fact in old.iter() {
            let Some(count) = by_key.get_mut(&fact.lower) else { continue };
            count.spellings.remove(path);
            if count.spellings.is_empty() {
                by_key.remove(&fact.lower);
            } else if let Some(n) = count.kinds.get_mut(&fact.kind) {
                *n -= 1;
                if *n == 0 {
                    count.kinds.remove(&fact.kind);
                }
            }
        }
        self.revision += 1;
    }
}

impl SearchIndex {
    /// Sets or replaces the property facts of one note.
    pub fn set_properties(&mut self, path: &VaultPath, properties: Vec<PropertyFact>) {
        let facts: Vec<_> = properties
            .into_iter()
            .map(|fact| IndexedProperty {
                lower: fact.key.to_lowercase(),
                key: fact.key,
                kind: fact.kind,
                lower_values: fact.values.iter().map(|value| value.to_lowercase()).collect(),
                values: fact.values,
            })
            .collect();
        if facts == self.data.property_index.for_note(path) {
            return;
        }
        let data = Arc::make_mut(&mut self.data);
        data.update_ranked_aliases(path, &facts);
        let index = &mut data.property_index;
        index.remove(path);
        if facts.is_empty() {
            return;
        }
        let by_key = Arc::make_mut(&mut index.by_key);
        for fact in &facts {
            let count = by_key.entry(fact.lower.clone()).or_default();
            count.spellings.entry(path.clone()).or_insert_with(|| fact.key.clone());
            *count.kinds.entry(fact.kind).or_default() += 1;
        }
        index.by_note.insert(path.clone(), Arc::new(facts));
        index.revision += 1;
    }

    /// Every property of the vault, sorted by name without case.
    pub fn properties(&self) -> Vec<PropertyCount> {
        self.data
            .property_index
            .by_key
            .values()
            .filter_map(|count| {
                let (_, key) = count.spellings.first_key_value()?;
                let kind = if count.kinds.len() == 1 { count.kinds.keys().next().copied() } else { None };
                Some(PropertyCount {
                    key: key.clone(),
                    kind,
                    notes: u32::try_from(count.spellings.len()).unwrap_or(u32::MAX),
                })
            })
            .collect()
    }

    /// The paths of the notes with `key`, sorted by path.
    pub fn with_property(&self, key: &str) -> Vec<VaultPath> {
        self.data
            .property_index
            .by_key
            .get(&key.to_lowercase())
            .map_or_else(Vec::new, |count| count.spellings.keys().cloned().collect())
    }

    /// Changes when the property facts do, for consumers caching the counts.
    pub fn property_revision(&self) -> u64 {
        self.data.property_index.revision
    }
}
