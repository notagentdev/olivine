//! Name trees and number trees (ISO 32000-1, 7.9.6, 7.9.7), and dictionaries that hang under others.

use std::collections::BTreeSet;

use lopdf::{Dictionary, Document, Object, ObjectId};

use crate::Result;

/// The dictionary `key` of the dictionary `parent`, as an object of its own, so that it can be changed. `None` when
/// there is none and `make` is off.
pub(crate) fn child(doc: &mut Document, parent: ObjectId, key: &[u8], make: bool) -> Result<Option<ObjectId>> {
    let dict = match doc.get_dictionary(parent)?.get(key) {
        Ok(Object::Reference(id)) if doc.get_dictionary(*id).is_ok() => return Ok(Some(*id)),
        Ok(Object::Dictionary(dict)) => dict.clone(),
        _ if make => Dictionary::new(),
        _ => return Ok(None),
    };
    let id = doc.add_object(dict);
    doc.get_dictionary_mut(parent)?.set(key, id);
    Ok(Some(id))
}

/// The pairs of a tree whose leaves hold `key` (`Names` or `Nums`). Cycles of a broken tree are ignored.
pub(crate) fn pairs(doc: &Document, root: &Object, key: &[u8]) -> Vec<(Object, Object)> {
    let mut pending = vec![root.clone()];
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    let mut next = 0;
    while let Some(node) = pending.get(next).cloned() {
        next += 1;
        if let Object::Reference(id) = node
            && !seen.insert(id)
        {
            continue;
        }
        let Ok(node) = doc.dereference(&node).and_then(|(_, node)| node.as_dict()) else { continue };
        if let Ok(kids) = node.get_deref(b"Kids", doc).and_then(Object::as_array) {
            pending.extend(kids.iter().cloned());
        }
        if let Ok(items) = node.get_deref(key, doc).and_then(Object::as_array) {
            out.extend(items.as_chunks::<2>().0.iter().map(|[k, v]| (k.clone(), v.clone())));
        }
    }
    out
}

/// A tree of one node; the pairs must be in the order of their keys.
pub(crate) fn flat(pairs: Vec<(Object, Object)>, key: &str) -> Dictionary {
    let mut node = Dictionary::new();
    node.set(key, pairs.into_iter().flat_map(|(k, v)| [k, v]).collect::<Vec<_>>());
    node
}

/// The bytes of a key of a name tree.
pub(crate) fn name(key: &Object) -> Option<&[u8]> {
    match key {
        Object::String(bytes, _) | Object::Name(bytes) => Some(bytes),
        _ => None,
    }
}

/// The entries of the name tree `tree` of the catalog's `Names`.
pub(crate) fn names(doc: &Document, tree: &[u8]) -> Vec<(Object, Object)> {
    let Ok(catalog) = doc.catalog() else { return Vec::new() };
    let root = catalog.get_deref(b"Names", doc).and_then(Object::as_dict).and_then(|names| names.get(tree));
    root.map_or_else(|_| Vec::new(), |root| pairs(doc, root, b"Names"))
}

/// Writes the name tree `tree` of the catalog's `Names`; no entries takes it away.
pub(crate) fn set_names(doc: &mut Document, tree: &str, mut entries: Vec<(Object, Object)>) -> Result<()> {
    let catalog = doc.trailer.get(b"Root")?.as_reference()?;
    let Some(holder) = child(doc, catalog, b"Names", !entries.is_empty())? else { return Ok(()) };
    if entries.is_empty() {
        doc.get_dictionary_mut(holder)?.remove(tree.as_bytes());
    } else {
        entries.sort_by(|a, b| name(&a.0).cmp(&name(&b.0)));
        let id = doc.add_object(flat(entries, "Names"));
        doc.get_dictionary_mut(holder)?.set(tree, id);
    }
    Ok(())
}

/// The named destinations of the file, of both forms: the name tree and the old `Dests` dictionary.
pub(crate) fn destinations(doc: &Document) -> Vec<(Object, Object)> {
    let mut entries = names(doc, b"Dests");
    let old = doc.catalog().and_then(|c| c.get_deref(b"Dests", doc)).and_then(Object::as_dict);
    if let Ok(old) = old {
        for (key, value) in old.iter() {
            if !entries.iter().any(|(known, _)| name(known) == Some(key)) {
                entries.push((Object::string_literal(key.clone()), value.clone()));
            }
        }
    }
    entries
}

/// The page a destination goes to: an array, a dictionary with `D`, or a name of `named`.
pub(crate) fn page_of(doc: &Document, value: &Object, named: &[(Object, Object)]) -> Option<ObjectId> {
    let value = match value {
        Object::String(..) | Object::Name(_) => {
            let wanted = name(value)?;
            &named.iter().find(|(key, _)| name(key) == Some(wanted))?.1
        }
        value => value,
    };
    let (_, value) = doc.dereference(value).ok()?;
    let value = match value {
        Object::Dictionary(dict) => dict.get_deref(b"D", doc).ok()?,
        value => value,
    };
    value.as_array().ok()?.first()?.as_reference().ok()
}

/// The destination of an annotation or an outline entry: its `Dest`, or the `D` of its `GoTo` action.
pub(crate) fn target<'a>(doc: &'a Document, dict: &'a Dictionary) -> Option<&'a Object> {
    if let Ok(dest) = dict.get_deref(b"Dest", doc) {
        return Some(dest);
    }
    let action = dict.get_deref(b"A", doc).and_then(Object::as_dict).ok()?;
    let go_to = action.get(b"S").and_then(Object::as_name).is_ok_and(|s| s == b"GoTo");
    go_to.then(|| action.get_deref(b"D", doc).ok()).flatten()
}
