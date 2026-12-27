//! What leaves with a page (F1): a file that lost pages holds nothing of them. Named destinations, targets of links,
//! outline entries, form fields, the structure tree, article threads and resources that only they used go with them;
//! what belongs to the pages that stay is kept.

use std::collections::BTreeSet;

use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId};

use crate::{Result, outline, tree};

type Ids = BTreeSet<ObjectId>;

fn annots(doc: &Document, page: ObjectId) -> Vec<Object> {
    let annots = doc.get_dictionary(page).and_then(|p| p.get_deref(b"Annots", doc)).and_then(Object::as_array);
    annots.cloned().unwrap_or_default()
}

fn refs(items: &[Object]) -> impl Iterator<Item = ObjectId> + '_ {
    items.iter().filter_map(|item| item.as_reference().ok())
}

/// Takes out of `doc` everything that belongs to a page that is not in its page tree.
pub(crate) fn strip(doc: &mut Document) -> Result<()> {
    let kept: Ids = doc.page_iter().collect();
    let mut dead: Ids = doc
        .objects
        .iter()
        .filter(|(id, object)| !kept.contains(id) && object.as_dict().is_ok_and(|dict| dict.has_type(b"Page")))
        .map(|(&id, _)| id)
        .collect();
    if dead.is_empty() {
        return Ok(());
    }
    let pages = dead.clone();
    let shown: Ids = kept.iter().flat_map(|&page| refs(&annots(doc, page)).collect::<Vec<_>>()).collect();
    for &page in &pages {
        dead.extend(refs(&annots(doc, page)).filter(|id| !shown.contains(id)));
    }
    let catalog = doc.trailer.get(b"Root")?.as_reference()?;
    let named = tree::destinations(doc);
    targets(doc, &kept, &pages, &named)?;
    if let Some(root) = tree::child(doc, catalog, b"Outlines", false)? {
        outline::strip(doc, root, &pages, &named, &mut dead)?;
    }
    fields(doc, catalog, &pages, &shown, &mut dead)?;
    threads(doc, catalog, &mut dead)?;
    structure(doc, catalog, &pages, &mut dead)?;

    // The named destinations of the pages that left.
    let stays: Vec<_> = named
        .iter()
        .filter(|(_, value)| tree::page_of(doc, value, &[]).is_none_or(|page| !pages.contains(&page)))
        .cloned()
        .collect();
    for (_, value) in &named {
        if let Object::Reference(id) = value
            && tree::page_of(doc, value, &[]).is_some_and(|page| pages.contains(&page))
        {
            dead.insert(*id);
        }
    }
    if !named.is_empty() {
        doc.get_dictionary_mut(catalog)?.remove(b"Dests");
        tree::set_names(doc, "Dests", stays)?;
    }

    for id in &dead {
        doc.objects.remove(id);
    }
    for object in doc.objects.values_mut() {
        forget(object, &dead);
    }
    for &page in &kept {
        resources(doc, page)?;
    }
    Ok(())
}

/// Every reference to an object that is gone: a key of a dictionary goes, a place of an array is `null`.
fn forget(object: &mut Object, dead: &Ids) {
    let gone = |object: &Object| matches!(object, Object::Reference(id) if dead.contains(id));
    let dict = match object {
        Object::Array(items) => {
            for item in items {
                if gone(item) {
                    *item = Object::Null;
                } else {
                    forget(item, dead);
                }
            }
            return;
        }
        Object::Dictionary(dict) => dict,
        Object::Stream(stream) => &mut stream.dict,
        _ => return,
    };
    let keys: Vec<_> = dict.iter().filter(|(_, value)| gone(value)).map(|(key, _)| key.clone()).collect();
    for key in keys {
        dict.remove(&key);
    }
    for (_, value) in dict.iter_mut() {
        forget(value, dead);
    }
}

/// Links of the pages that stay, and the action of opening, that went to a page that left have no target any more.
fn targets(doc: &mut Document, kept: &Ids, pages: &Ids, named: &[(Object, Object)]) -> Result<()> {
    let goes = |doc: &Document, dict: &Dictionary| {
        tree::target(doc, dict).and_then(|d| tree::page_of(doc, d, named)).is_some_and(|page| pages.contains(&page))
    };
    for &page in kept {
        for (index, item) in annots(doc, page).into_iter().enumerate() {
            let Ok((id, dict)) = doc.dereference(&item).and_then(|(id, o)| Ok((id, o.as_dict()?))) else { continue };
            if !goes(doc, dict) {
                continue;
            }
            let dict = match id {
                Some(id) => doc.get_dictionary_mut(id)?,
                None => {
                    let holder = doc.get_dictionary(page)?.get(b"Annots").and_then(Object::as_reference);
                    let items = match holder {
                        Ok(holder) => doc.get_object_mut(holder)?.as_array_mut()?,
                        Err(_) => doc.get_dictionary_mut(page)?.get_mut(b"Annots")?.as_array_mut()?,
                    };
                    let Some(Object::Dictionary(dict)) = items.get_mut(index) else { continue };
                    dict
                }
            };
            dict.remove(b"Dest");
            dict.remove(b"A");
        }
    }
    let catalog = doc.trailer.get(b"Root")?.as_reference()?;
    let open = doc.get_dictionary(catalog)?.get_deref(b"OpenAction", doc).ok().is_some_and(|action| {
        let page = match action {
            Object::Dictionary(dict) => tree::target(doc, dict).and_then(|d| tree::page_of(doc, d, named)),
            dest => tree::page_of(doc, dest, named),
        };
        page.is_some_and(|page| pages.contains(&page))
    });
    if open {
        doc.get_dictionary_mut(catalog)?.remove(b"OpenAction");
    }
    Ok(())
}

/// Form fields whose every widget was on a page that left.
fn fields(doc: &mut Document, catalog: ObjectId, pages: &Ids, shown: &Ids, dead: &mut Ids) -> Result<()> {
    let Some(form) = tree::child(doc, catalog, b"AcroForm", false)? else { return Ok(()) };
    let before = dead.len();
    let top = doc.get_dictionary(form)?.get_deref(b"Fields", doc).and_then(Object::as_array).cloned();
    let top = field_list(doc, top.unwrap_or_default(), pages, shown, dead, 0)?;
    let lost = dead.len() != before;
    let dict = doc.get_dictionary_mut(form)?;
    dict.set("Fields", top);
    if lost {
        // An XFA form holds the values of every field once more, as one text.
        dict.remove(b"XFA");
    }
    if let Ok(order) = dict.get(b"CO").and_then(Object::as_array) {
        let order: Vec<_> =
            order.iter().filter(|item| item.as_reference().is_ok_and(|id| !dead.contains(&id))).cloned().collect();
        dict.set("CO", order);
    }
    Ok(())
}

fn field_list(
    doc: &mut Document,
    items: Vec<Object>,
    pages: &Ids,
    shown: &Ids,
    dead: &mut Ids,
    depth: usize,
) -> Result<Vec<Object>> {
    let mut stays = Vec::new();
    for item in items {
        let Ok(id) = item.as_reference() else {
            stays.push(item);
            continue;
        };
        let Ok(field) = doc.get_dictionary(id) else { continue };
        let kids = field.get_deref(b"Kids", doc).and_then(Object::as_array).cloned().ok().filter(|k| !k.is_empty());
        let off = !shown.contains(&id)
            && (dead.contains(&id)
                || field.get(b"P").and_then(Object::as_reference).is_ok_and(|page| pages.contains(&page)));
        let gone = match kids {
            Some(kids) if depth < 64 => {
                let kids = field_list(doc, kids, pages, shown, dead, depth + 1)?;
                let empty = kids.is_empty();
                doc.get_dictionary_mut(id)?.set("Kids", kids);
                empty
            }
            _ => off,
        };
        if gone {
            dead.insert(id);
        } else {
            stays.push(item);
        }
    }
    Ok(stays)
}

/// Article threads (12.4.3): the beads of pages that left go out of the ring; a thread without beads goes.
fn threads(doc: &mut Document, catalog: ObjectId, dead: &mut Ids) -> Result<()> {
    let list = doc.get_dictionary(catalog)?.get_deref(b"Threads", doc).and_then(Object::as_array).cloned();
    let Ok(list) = list else { return Ok(()) };
    let mut stays = Vec::new();
    for item in list {
        let Ok((Some(thread), dict)) = doc.dereference(&item).and_then(|(id, o)| Ok((id, o.as_dict()?))) else {
            continue;
        };
        let mut ring = Vec::new();
        let mut next = dict.get(b"F").and_then(Object::as_reference).ok();
        while let Some(bead) = next.filter(|bead| !ring.contains(bead)) {
            ring.push(bead);
            next = doc.get_dictionary(bead).and_then(|b| b.get(b"N")).and_then(Object::as_reference).ok();
        }
        let alive: Vec<_> = ring
            .iter()
            .copied()
            .filter(|&bead| {
                let page = doc.get_dictionary(bead).and_then(|b| b.get(b"P")).and_then(Object::as_reference);
                let alive = page.is_ok_and(|page| !dead.contains(&page));
                if !alive {
                    dead.insert(bead);
                }
                alive
            })
            .collect();
        let Some(&first) = alive.first() else {
            dead.insert(thread);
            continue;
        };
        for (at, &bead) in alive.iter().enumerate() {
            let next = alive.get((at + 1) % alive.len()).copied().unwrap_or(first);
            let prev = alive.get((at + alive.len() - 1) % alive.len()).copied().unwrap_or(first);
            let dict = doc.get_dictionary_mut(bead)?;
            dict.set("N", next);
            dict.set("V", prev);
            if at == 0 {
                dict.set("T", thread);
            } else {
                dict.remove(b"T");
            }
        }
        doc.get_dictionary_mut(thread)?.set("F", first);
        stays.push(item);
    }
    doc.get_dictionary_mut(catalog)?.set("Threads", stays);
    Ok(())
}

/// The structure tree (14.7): content of pages that left goes, with the text that describes it.
fn structure(doc: &mut Document, catalog: ObjectId, pages: &Ids, dead: &mut Ids) -> Result<()> {
    let Some(root) = tree::child(doc, catalog, b"StructTreeRoot", false)? else { return Ok(()) };
    // The entries of the pages and annotations that left, found before the elements are changed.
    let mut keys = BTreeSet::new();
    for id in dead.iter() {
        let Ok(dict) = doc.get_dictionary(*id) else { continue };
        for key in [b"StructParents".as_slice(), b"StructParent"] {
            keys.extend(dict.get(key).and_then(Object::as_i64).ok());
        }
    }
    let kids = doc.get_dictionary(root)?.get(b"K").ok().cloned();
    if let Some(kids) = kids {
        let kids = element_kids(doc, kids, None, pages, dead, &mut BTreeSet::new(), 0)?.0;
        doc.get_dictionary_mut(root)?.set("K", kids);
    }
    let dict = doc.get_dictionary(root)?;
    if let Ok(parents) = dict.get(b"ParentTree") {
        let mut entries: Vec<_> = tree::pairs(doc, parents, b"Nums")
            .into_iter()
            .filter(|(key, _)| key.as_i64().is_ok_and(|key| !keys.contains(&key)))
            .collect();
        entries.sort_by_key(|(key, _)| key.as_i64().unwrap_or_default());
        let id = doc.add_object(tree::flat(entries, "Nums"));
        doc.get_dictionary_mut(root)?.set("ParentTree", id);
    }
    if let Ok(ids) = doc.get_dictionary(root)?.get(b"IDTree") {
        let entries: Vec<_> = tree::pairs(doc, ids, b"Names")
            .into_iter()
            .filter(|(_, value)| value.as_reference().map_or(true, |id| !dead.contains(&id)))
            .collect();
        let id = doc.add_object(tree::flat(entries, "Names"));
        doc.get_dictionary_mut(root)?.set("IDTree", id);
    }
    Ok(())
}

/// The kids of an element that stay, and whether any left.
fn element_kids(
    doc: &mut Document,
    kids: Object,
    page: Option<ObjectId>,
    pages: &Ids,
    dead: &mut Ids,
    seen: &mut Ids,
    depth: usize,
) -> Result<(Object, bool)> {
    let items = match doc.dereference(&kids) {
        Ok((_, Object::Array(items))) => items.clone(),
        _ => vec![kids],
    };
    let count = items.len();
    let mut stays = Vec::new();
    let mut lost = false;
    for item in items {
        if let Some((item, changed)) = element(doc, item, page, pages, dead, seen, depth)? {
            lost |= changed;
            stays.push(item);
        }
    }
    lost |= stays.len() != count;
    Ok((Object::Array(stays), lost))
}

/// One kid: a marked-content number, a reference to marked content or to an object, or an element. `None` when it
/// left; the flag says whether something below it did.
fn element(
    doc: &mut Document,
    item: Object,
    page: Option<ObjectId>,
    pages: &Ids,
    dead: &mut Ids,
    seen: &mut Ids,
    depth: usize,
) -> Result<Option<(Object, bool)>> {
    let off = |page: Option<ObjectId>| page.is_some_and(|page| pages.contains(&page));
    if item.as_i64().is_ok() {
        return Ok((!off(page)).then_some((item, false)));
    }
    let id = item.as_reference().ok();
    if let Some(id) = id
        && (dead.contains(&id) || !seen.insert(id) || depth >= 256)
    {
        return Ok((!dead.contains(&id)).then_some((item, false)));
    }
    let Ok(mut dict) = doc.dereference(&item).and_then(|(_, o)| o.as_dict()).cloned() else {
        return Ok(Some((item, false)));
    };
    let own = dict.get(b"Pg").and_then(Object::as_reference).ok().or(page);
    let kind = dict.get(b"Type").and_then(Object::as_name).unwrap_or_default();
    if kind == b"MCR" || kind == b"OBJR" {
        let object = dict.get(b"Obj").and_then(Object::as_reference).is_ok_and(|o| dead.contains(&o));
        return Ok((!off(own) && !object).then_some((item, false)));
    }
    let mut lost = false;
    if let Ok(kids) = dict.get(b"K").cloned() {
        let (kids, changed) = element_kids(doc, kids, own, pages, dead, seen, depth + 1)?;
        lost = changed;
        if kids.as_array().is_ok_and(Vec::is_empty) && changed {
            dead.extend(id);
            return Ok(None);
        }
        if changed {
            dict.set("K", kids);
        }
    } else if off(own) {
        dead.extend(id);
        return Ok(None);
    }
    if lost {
        for key in [b"ActualText".as_slice(), b"Alt", b"E"] {
            dict.remove(key);
        }
    }
    if off(dict.get(b"Pg").and_then(Object::as_reference).ok()) {
        dict.remove(b"Pg");
    }
    Ok(Some(match id {
        Some(id) => {
            doc.objects.insert(id, dict.into());
            (item, lost)
        }
        None => (dict.into(), lost),
    }))
}

/// A page keeps of its pictures and forms only those its content draws: a list that pages share names them all.
fn resources(doc: &mut Document, page: ObjectId) -> Result<()> {
    let Ok(mut resources) = doc.get_dictionary(page)?.get_deref(b"Resources", doc).and_then(Object::as_dict).cloned()
    else {
        return Ok(());
    };
    let Ok(content) = doc.get_page_content(page) else { return Ok(()) };
    let Some(mut used) = names_in(&content) else { return Ok(()) };
    let sub = |key: &[u8], resources: &Dictionary| {
        resources.get_deref(key, doc).and_then(Object::as_dict).cloned().unwrap_or_default()
    };
    let (objects, patterns) = (sub(b"XObject", &resources), sub(b"Pattern", &resources));
    // A form without resources of its own draws with those of the page.
    let mut pending: Vec<_> = used.iter().cloned().collect();
    while let Some(name) = pending.pop() {
        for list in [&objects, &patterns] {
            let Ok(Object::Stream(stream)) = list.get_deref(&name, doc) else { continue };
            if stream.dict.has(b"Resources") {
                continue;
            }
            let content = stream.decompressed_content().unwrap_or_else(|_| stream.content.clone());
            let Some(more) = names_in(&content) else { return Ok(()) };
            pending.extend(more.into_iter().filter(|name| used.insert(name.clone())));
        }
    }
    for (key, list) in [("XObject", objects), ("Pattern", patterns)] {
        if !resources.has(key.as_bytes()) {
            continue;
        }
        let mut filtered = Dictionary::new();
        for (name, value) in list.iter().filter(|(name, _)| used.contains(*name)) {
            filtered.set(name.clone(), value.clone());
        }
        resources.set(key, filtered);
    }
    doc.get_dictionary_mut(page)?.set("Resources", resources);
    Ok(())
}

/// The names a content stream uses; `None` when it cannot be read.
fn names_in(content: &[u8]) -> Option<BTreeSet<Vec<u8>>> {
    let content = Content::decode(content).ok()?;
    let names = content.operations.iter().flat_map(|operation| &operation.operands);
    Some(names.filter_map(|operand| operand.as_name().ok().map(<[u8]>::to_vec)).collect())
}
