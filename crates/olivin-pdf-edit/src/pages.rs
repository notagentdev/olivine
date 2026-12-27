//! W3: pages inserted, moved, turned, deleted, extracted, and files appended. The file is written anew.
//!
//! Every change first makes the page tree flat (ISO 32000-1, 7.7.3): each page gets the attributes it inherited, and
//! the root holds all pages in order. Nested nodes that are no longer used are dropped when the file is written.

use std::collections::BTreeSet;

use lopdf::xref::XrefEntry;
use lopdf::{Dictionary, EncryptionState, Object, ObjectId, Permissions, Stream, dictionary};

use crate::{Error, Pdf, Result, merge, prune, tree};

/// Where a page of the old file went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moved {
    /// Its new index in the file.
    To(usize),
    /// Its index in the extracted file.
    Extracted(usize),
    /// Deleted.
    Gone,
}

const INHERITED: [&[u8]; 4] = [b"Resources", b"MediaBox", b"CropBox", b"Rotate"];

pub(crate) fn moved(original: &[ObjectId], now: &[ObjectId], extracted: &[ObjectId]) -> Vec<Moved> {
    original
        .iter()
        .map(|id| {
            if let Some(at) = now.iter().position(|page| page == id) {
                Moved::To(at)
            } else if let Some(at) = extracted.iter().position(|page| page == id) {
                Moved::Extracted(at)
            } else {
                Moved::Gone
            }
        })
        .collect()
}

/// Gives every page the attributes it inherits and hangs all pages under the root. Gives the root and the pages.
fn flatten(doc: &mut lopdf::Document) -> Result<(ObjectId, Vec<ObjectId>)> {
    let root = doc.catalog()?.get(b"Pages")?.as_reference()?;
    let pages: Vec<_> = doc.page_iter().collect();
    for &page in &pages {
        for key in INHERITED {
            if doc.get_dictionary(page)?.has(key) {
                continue;
            }
            let mut node = doc.get_dictionary(page)?.get(b"Parent").and_then(Object::as_reference).ok();
            let mut seen = BTreeSet::new();
            let mut value = None;
            while let Some(id) = node.filter(|id| seen.insert(*id)) {
                let Ok(dict) = doc.get_dictionary(id) else { break };
                if let Ok(found) = dict.get(key) {
                    value = Some(found.clone());
                    break;
                }
                node = dict.get(b"Parent").and_then(Object::as_reference).ok();
            }
            let value = match (value, key) {
                (Some(value), _) => value,
                (None, b"MediaBox") => vec![0.into(), 0.into(), 612.into(), 792.into()].into(),
                (None, b"Resources") => Dictionary::new().into(),
                _ => continue,
            };
            doc.get_dictionary_mut(page)?.set(key, value);
        }
    }
    hang(doc, root, &pages)?;
    // Every page has its own now; a list left here would keep what only a page that left used.
    let node = doc.get_dictionary_mut(root)?;
    for key in INHERITED {
        node.remove(key);
    }
    Ok((root, pages))
}

fn hang(doc: &mut lopdf::Document, root: ObjectId, pages: &[ObjectId]) -> Result<()> {
    for &page in pages {
        doc.get_dictionary_mut(page)?.set("Parent", root);
    }
    let node = doc.get_dictionary_mut(root)?;
    node.set("Type", "Pages");
    node.set("Kids", pages.iter().map(|&id| Object::from(id)).collect::<Vec<_>>());
    node.set("Count", i64::try_from(pages.len()).unwrap_or(i64::MAX));
    node.remove(b"Parent");
    Ok(())
}

/// Writes the whole file: objects nobody uses are dropped, an encrypted file stays encrypted.
pub(crate) fn write(doc: &mut lopdf::Document, state: Option<&EncryptionState>) -> Result<Vec<u8>> {
    prune::strip(doc)?;
    doc.prune_objects();
    if let Some(state) = state {
        doc.encrypt(state)?;
    }
    let mut out = Vec::new();
    doc.save_to(&mut out)?;
    Ok(out)
}

/// Sorted page indices without repeats, all inside the file.
fn selection(pages: &[usize], count: usize) -> Result<Vec<usize>> {
    let set: BTreeSet<_> = pages.iter().copied().collect();
    if set.is_empty() {
        return Err(Error::Invalid("no page is selected".into()));
    }
    match set.iter().find(|&&page| page >= count) {
        Some(page) => Err(Error::Invalid(format!("the PDF has no page {}", page + 1))),
        None => Ok(set.into_iter().collect()),
    }
}

impl Pdf {
    fn start_pages(&mut self) -> Result<(ObjectId, Vec<ObjectId>)> {
        self.allow(Permissions::ASSEMBLABLE | Permissions::MODIFIABLE)?;
        self.rewrite = true;
        self.complete()?;
        flatten(&mut self.doc)
    }

    /// Writing the file anew drops what could not be read from it; a file with such an object is left as it is.
    fn complete(&mut self) -> Result<()> {
        let refs = self.doc.traverse_objects(|_| {});
        let lost = refs.iter().find(|id| {
            !self.doc.objects.contains_key(id)
                && self.doc.reference_table.get(id.0).is_some_and(|entry| {
                    matches!(entry, XrefEntry::Normal { generation, .. } if *generation == id.1)
                        || matches!(entry, XrefEntry::Compressed { .. })
                })
        });
        match lost {
            Some(id) => Err(Error::Damaged(format!("object {} cannot be read and would be lost", id.0))),
            None => Ok(()),
        }
    }

    /// Inserts an empty page before page `at` (at the end for the page count), as large as the page next to it.
    pub fn insert_blank_page(&mut self, at: usize) -> Result<()> {
        let (root, mut pages) = self.start_pages()?;
        if at > pages.len() {
            return Err(Error::Invalid(format!("the PDF has no page {}", at + 1)));
        }
        let neighbour = pages.get(at.min(pages.len().saturating_sub(1))).copied();
        let mut page = dictionary! { "Type" => "Page", "Parent" => root, "Resources" => Dictionary::new() };
        if let Some(neighbour) = neighbour {
            let dict = self.doc.get_dictionary(neighbour)?;
            for key in [b"MediaBox".as_slice(), b"CropBox", b"Rotate"] {
                if let Ok(value) = dict.get(key) {
                    page.set(key, value.clone());
                }
            }
        }
        page.set("Contents", self.doc.add_object(Stream::new(Dictionary::new(), Vec::new())));
        pages.insert(at, self.doc.add_object(page));
        hang(&mut self.doc, root, &pages)
    }

    /// Inserts all pages of another PDF before page `at` (at the end for the page count).
    pub fn insert_pages(&mut self, at: usize, bytes: &[u8]) -> Result<()> {
        let (root, mut pages) = self.start_pages()?;
        if at > pages.len() {
            return Err(Error::Invalid(format!("the PDF has no page {}", at + 1)));
        }
        let mut other = lopdf::Document::load_mem(bytes).map_err(|error| match error {
            lopdf::Error::Decryption(_) | lopdf::Error::InvalidPassword => Error::Encrypted,
            error => Error::Damaged(error.to_string()),
        })?;
        if other.is_encrypted() {
            return Err(Error::Encrypted);
        }
        flatten(&mut other)?;
        other.renumber_objects_with(self.doc.max_id + 1);
        let inserted: Vec<_> = other.page_iter().collect();
        if inserted.is_empty() {
            return Err(Error::Damaged("the other PDF has no pages".into()));
        }
        merge::absorb(&mut self.doc, other)?;
        let tail = pages.split_off(at);
        pages.extend(inserted);
        pages.extend(tail);
        hang(&mut self.doc, root, &pages)
    }

    /// Appends all pages of another PDF.
    pub fn append_file(&mut self, bytes: &[u8]) -> Result<()> {
        let count = self.original.len();
        self.insert_pages(count, bytes)
    }

    /// Moves `pages` together, in their order, to the place before page `to` of the old order (the page count: to the end).
    pub fn move_pages(&mut self, pages: &[usize], to: usize) -> Result<()> {
        let (root, order) = self.start_pages()?;
        let selected = selection(pages, order.len())?;
        if to > order.len() {
            return Err(Error::Invalid(format!("the PDF has no page {}", to + 1)));
        }
        let (moving, mut rest): (Vec<_>, Vec<_>) =
            order.iter().enumerate().partition(|(index, _)| selected.binary_search(index).is_ok());
        let at = rest.iter().filter(|(index, _)| *index < to).count();
        let tail = rest.split_off(at);
        let order: Vec<_> = rest.into_iter().chain(moving).chain(tail).map(|(_, &id)| id).collect();
        hang(&mut self.doc, root, &order)
    }

    /// Turns pages clockwise by a multiple of 90 degrees.
    pub fn rotate_pages(&mut self, pages: &[usize], degrees: i64) -> Result<()> {
        if degrees % 90 != 0 {
            return Err(Error::Invalid("a page turns by a multiple of 90 degrees".into()));
        }
        let (_, order) = self.start_pages()?;
        for index in selection(pages, order.len())? {
            let Some(&page) = order.get(index) else { continue };
            let dict = self.doc.get_dictionary_mut(page)?;
            let now = dict.get(b"Rotate").and_then(Object::as_i64).unwrap_or_default();
            dict.set("Rotate", (now + degrees).rem_euclid(360));
        }
        Ok(())
    }

    /// Deletes pages; at least one page stays.
    pub fn delete_pages(&mut self, pages: &[usize]) -> Result<()> {
        let (root, order) = self.start_pages()?;
        let selected = selection(pages, order.len())?;
        if selected.len() >= order.len() {
            return Err(Error::Invalid("a PDF keeps at least one page".into()));
        }
        let rest: Vec<_> = order
            .iter()
            .enumerate()
            .filter(|(index, _)| selected.binary_search(index).is_err())
            .map(|(_, &id)| id)
            .collect();
        hang(&mut self.doc, root, &rest)
    }

    /// Takes pages out into a new file ([`crate::Saved::extracted`]); at least one page stays.
    pub fn extract_pages(&mut self, pages: &[usize]) -> Result<()> {
        let (root, order) = self.start_pages()?;
        let selected = selection(pages, order.len())?;
        let taken: Vec<_> = selected.iter().filter_map(|&index| order.get(index).copied()).collect();
        let mut copy = self.doc.clone();
        hang(&mut copy, root, &taken)?;
        // The labels count the pages of the old file, and the attachments are its own, not those of a page.
        let catalog = copy.catalog_mut()?;
        catalog.remove(b"PageLabels");
        catalog.remove(b"AF");
        tree::set_names(&mut copy, "EmbeddedFiles", Vec::new())?;
        self.extracted = Some(copy);
        self.extracted_pages = taken;
        self.delete_pages(pages)
    }
}
