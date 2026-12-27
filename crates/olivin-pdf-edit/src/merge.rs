//! What comes along with inserted pages (F17): form fields, layers, named destinations, the outline and attachments.
//! A name that the file has already gets a new one, and what uses it follows.

use std::collections::BTreeSet;

use lopdf::{Document, Object, ObjectId, decode_text_string, text_string};

use crate::{Result, outline, tree};

/// A name that `taken` does not have.
fn free(taken: &BTreeSet<Vec<u8>>, name: &[u8]) -> Vec<u8> {
    (2..)
        .map(|n| [name, format!("-{n}").as_bytes()].concat())
        .find(|candidate| !taken.contains(candidate))
        .unwrap_or_else(|| name.to_vec())
}

/// Writes every use of a named destination as the string `names` gives for it.
fn retarget(object: &mut Object, names: &[(Vec<u8>, Vec<u8>)]) {
    let dict = match object {
        Object::Array(items) => return items.iter_mut().for_each(|item| retarget(item, names)),
        Object::Dictionary(dict) => dict,
        Object::Stream(stream) => &mut stream.dict,
        _ => return,
    };
    let go_to = dict.get(b"S").and_then(Object::as_name).is_ok_and(|s| s == b"GoTo");
    for (key, value) in dict.iter_mut() {
        if (key.as_slice() == b"Dest" || (go_to && key.as_slice() == b"D"))
            && let Some(used) = tree::name(value)
            && let Some((_, new)) = names.iter().find(|(old, _)| old == used)
        {
            *value = Object::string_literal(new.clone());
        } else {
            retarget(value, names);
        }
    }
}

/// Moves the old `Dests` dictionary into the name tree, so that there is one form of a name.
fn one_form(doc: &mut Document) -> Result<()> {
    let catalog = doc.trailer.get(b"Root")?.as_reference()?;
    if !doc.get_dictionary(catalog)?.has(b"Dests") {
        return Ok(());
    }
    let entries = tree::destinations(doc);
    let names: Vec<_> =
        entries.iter().filter_map(|(key, _)| tree::name(key)).map(|key| (key.to_vec(), key.to_vec())).collect();
    for object in doc.objects.values_mut() {
        retarget(object, &names);
    }
    doc.get_dictionary_mut(catalog)?.remove(b"Dests");
    tree::set_names(doc, "Dests", entries)
}

/// Renames what `theirs` calls like something of `ours`; gives the new list of `theirs`.
fn apart(ours: &[(Object, Object)], theirs: Vec<(Object, Object)>) -> (Vec<(Object, Object)>, Vec<(Vec<u8>, Vec<u8>)>) {
    let mut taken: BTreeSet<_> = ours.iter().filter_map(|(key, _)| tree::name(key)).map(<[u8]>::to_vec).collect();
    let mut renamed = Vec::new();
    let theirs = theirs
        .into_iter()
        .map(|(key, value)| {
            let Some(old) = tree::name(&key).map(<[u8]>::to_vec) else { return (key, value) };
            let new = if taken.contains(&old) { free(&taken, &old) } else { old.clone() };
            taken.insert(new.clone());
            renamed.push((old, new.clone()));
            (Object::string_literal(new), value)
        })
        .collect();
    (theirs, renamed)
}

/// Adds all objects of `other`, whose ids must not be those of `doc`, with what its catalog holds for its pages.
pub(crate) fn absorb(doc: &mut Document, mut other: Document) -> Result<()> {
    one_form(doc)?;
    one_form(&mut other)?;
    let ours = tree::names(doc, b"Dests");
    let (theirs, renamed) = apart(&ours, tree::names(&other, b"Dests"));
    for object in other.objects.values_mut() {
        retarget(object, &renamed);
    }
    let files = tree::names(doc, b"EmbeddedFiles");
    let their_files = apart(&files, tree::names(&other, b"EmbeddedFiles")).0;
    let catalog = doc.trailer.get(b"Root")?.as_reference()?;
    let their_catalog = other.trailer.get(b"Root")?.as_reference()?;
    let form = tree::child(&mut other, their_catalog, b"AcroForm", false)?;
    let layers = tree::child(&mut other, their_catalog, b"OCProperties", false)?;
    let bookmarks = tree::child(&mut other, their_catalog, b"Outlines", false)?;
    doc.max_id = doc.max_id.max(other.max_id);
    doc.objects.extend(other.objects);

    if !theirs.is_empty() {
        tree::set_names(doc, "Dests", ours.into_iter().chain(theirs).collect())?;
    }
    if !their_files.is_empty() {
        tree::set_names(doc, "EmbeddedFiles", files.into_iter().chain(their_files).collect())?;
    }
    if let Some(form) = form {
        add_form(doc, catalog, form)?;
    }
    if let Some(layers) = layers {
        add_layers(doc, catalog, layers)?;
    }
    if let Some(bookmarks) = bookmarks {
        outline::append(doc, catalog, bookmarks)?;
    }
    Ok(())
}

fn list(doc: &Document, dict: ObjectId, key: &[u8]) -> Vec<Object> {
    let list = doc.get_dictionary(dict).and_then(|d| d.get_deref(key, doc)).and_then(Object::as_array);
    list.cloned().unwrap_or_default()
}

/// The partial name of a field.
fn title(doc: &Document, field: &Object) -> Option<String> {
    let dict = doc.dereference(field).ok()?.1.as_dict().ok()?;
    dict.get_deref(b"T", doc).and_then(decode_text_string).ok()
}

fn add_form(doc: &mut Document, catalog: ObjectId, theirs: ObjectId) -> Result<()> {
    let Some(ours) = tree::child(doc, catalog, b"AcroForm", false)? else {
        doc.get_dictionary_mut(catalog)?.set("AcroForm", theirs);
        return Ok(());
    };
    let mut fields = list(doc, ours, b"Fields");
    let mut taken: BTreeSet<_> = fields.iter().filter_map(|field| title(doc, field)).map(String::into_bytes).collect();
    for field in list(doc, theirs, b"Fields") {
        if let (Some(name), Ok(id)) = (title(doc, &field), field.as_reference())
            && !taken.insert(name.clone().into_bytes())
        {
            let new = String::from_utf8_lossy(&free(&taken, name.as_bytes())).into_owned();
            taken.insert(new.clone().into_bytes());
            doc.get_dictionary_mut(id)?.set("T", text_string(&new));
        }
        fields.push(field);
    }
    let mut order = list(doc, ours, b"CO");
    order.extend(list(doc, theirs, b"CO"));
    // The fonts and states their fields name, where ours has none of the name.
    if let Some(their) = tree::child(doc, theirs, b"DR", false)? {
        let resources = tree::child(doc, ours, b"DR", true)?;
        if let Some(resources) = resources {
            let categories: Vec<_> = doc.get_dictionary(their)?.iter().map(|(key, _)| key.clone()).collect();
            for category in categories {
                let Some(from) = tree::child(doc, their, &category, false)? else { continue };
                let Some(to) = tree::child(doc, resources, &category, true)? else { continue };
                let entries = doc.get_dictionary(from)?.clone();
                let into = doc.get_dictionary_mut(to)?;
                for (name, value) in entries.iter() {
                    if !into.has(name) {
                        into.set(name.clone(), value.clone());
                    }
                }
            }
        }
    }
    let appearances = doc.get_dictionary(theirs)?.get(b"NeedAppearances").and_then(Object::as_bool).unwrap_or(false);
    let dict = doc.get_dictionary_mut(ours)?;
    dict.set("Fields", fields);
    if !order.is_empty() {
        dict.set("CO", order);
    }
    if appearances {
        dict.set("NeedAppearances", true);
    }
    Ok(())
}

/// Optional content (8.11): their groups, shown or hidden as their file had them.
fn add_layers(doc: &mut Document, catalog: ObjectId, theirs: ObjectId) -> Result<()> {
    let Some(ours) = tree::child(doc, catalog, b"OCProperties", false)? else {
        doc.get_dictionary_mut(catalog)?.set("OCProperties", theirs);
        return Ok(());
    };
    let groups = list(doc, theirs, b"OCGs");
    let mut all = list(doc, ours, b"OCGs");
    all.extend(groups.iter().cloned());
    doc.get_dictionary_mut(ours)?.set("OCGs", all);
    let default = tree::child(doc, ours, b"D", true)?;
    let their = tree::child(doc, theirs, b"D", true)?;
    let (Some(default), Some(their)) = (default, their) else { return Ok(()) };
    let off_by_default = |doc: &Document, id| {
        let base = doc.get_dictionary(id).and_then(|d| d.get(b"BaseState")).and_then(Object::as_name);
        base.is_ok_and(|base| base == b"OFF")
    };
    let (on, off) = (list(doc, their, b"ON"), list(doc, their, b"OFF"));
    let hidden: Vec<_> = groups
        .iter()
        .filter(|group| if off_by_default(doc, their) { !on.contains(group) } else { off.contains(group) })
        .cloned()
        .collect();
    let key = if off_by_default(doc, default) { "ON" } else { "OFF" };
    let mut state = list(doc, default, key.as_bytes());
    if key == "ON" {
        state.extend(groups.iter().filter(|group| !hidden.contains(group)).cloned());
    } else {
        state.extend(hidden);
    }
    let mut order = list(doc, default, b"Order");
    let their_order = list(doc, their, b"Order");
    order.extend(if their_order.is_empty() { groups } else { their_order });
    let mut locked = list(doc, default, b"Locked");
    locked.extend(list(doc, their, b"Locked"));
    let dict = doc.get_dictionary_mut(default)?;
    if !state.is_empty() {
        dict.set(key, state);
    }
    dict.set("Order", order);
    if !locked.is_empty() {
        dict.set("Locked", locked);
    }
    Ok(())
}
