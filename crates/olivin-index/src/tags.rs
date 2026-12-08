//! The tags of a vault: which tags exist, how many notes carry each, and which
//! notes carry one. See `docs/contracts.md`.

use olivin_core::VaultPath;

use super::LinkIndex;

/// A tag of the vault and how many notes carry it.
#[derive(Clone, Debug, PartialEq)]
pub struct TagCount {
    /// The tag without its `#`.
    pub tag: String,
    /// The notes that carry the tag or a tag below it, each note once.
    pub notes: u32,
}

impl LinkIndex {
    /// Every tag of the vault and every parent of a nested tag (`a` for `a/b`),
    /// sorted by name without case.
    pub fn tags(&self) -> Vec<TagCount> {
        let mut keys: Vec<&String> = self.by_tag.keys().collect();
        // The keys are stored lower-cased, so this is the order without case.
        keys.sort();
        keys.into_iter()
            .filter_map(|key| {
                let notes = u32::try_from(self.by_tag.get(key)?.len()).unwrap_or(u32::MAX);
                Some(TagCount { tag: self.tag_spelling(key).unwrap_or(key).to_string(), notes })
            })
            .collect()
    }

    /// The notes that carry `tag` or a tag below it, sorted.
    pub fn tagged(&self, tag: &str) -> Vec<&VaultPath> {
        self.by_tag.get(&tag_key(tag)).map_or_else(Vec::new, |paths| paths.iter().collect())
    }

    /// How the vault first spells `tag` in path order, for a `tag` as
    /// [`tags`](LinkIndex::tags) keys it: without `#` and lower-cased. `None`
    /// for a tag no note carries.
    pub(crate) fn tag_spelling<'a>(&'a self, tag: &str) -> Option<&'a str> {
        let first = self.by_tag.get(tag)?.iter().next()?;
        self.notes
            .get(first)?
            .tags
            .iter()
            .find_map(|written| tag_prefixes(written).find(|prefix| prefix.to_lowercase() == tag))
    }
}

/// The key [`LinkIndex::tags`] holds a tag under: without `#`, lower-cased.
fn tag_key(tag: &str) -> String {
    tag.trim().trim_start_matches('#').to_lowercase()
}

/// A tag and every parent of it: `a/b/c` gives `a`, `a/b` and `a/b/c`.
pub(crate) fn tag_prefixes(tag: &str) -> impl Iterator<Item = &str> {
    let tag = tag.trim();
    let ends = tag.match_indices('/').map(|(index, _)| index).chain(std::iter::once(tag.len()));
    ends.filter_map(move |end| tag.get(..end).filter(|prefix| !prefix.is_empty()))
}
