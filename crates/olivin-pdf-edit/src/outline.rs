//! W4, W5: the outline (ISO 32000-1, 12.3.3); W6: page labels (12.4.2). Both go into an incremental update.
//!
//! An entry is named by its path in the outline as `olivin_pdf` reads it: `[2, 0]` is the first child of the third
//! entry at the top. Every change writes the links of all entries again (`Parent`, `Prev`, `Next`, `First`, `Last`,
//! `Count`); their titles, targets and other keys stay.

use std::collections::BTreeSet;

use lopdf::{Dictionary, Document, Object, ObjectId, Permissions, dictionary, text_string};
use olivin_pdf::{Destination, LabelRange};

use crate::{Error, Pdf, Place, Result, tree};

struct Node {
    id: ObjectId,
    open: bool,
    children: Vec<Node>,
}

fn missing(path: &[usize]) -> Error {
    let path: Vec<_> = path.iter().map(|i| (i + 1).to_string()).collect();
    Error::Invalid(format!("the outline has no entry {}", path.join(".")))
}

fn node_mut<'a>(nodes: &'a mut [Node], path: &[usize]) -> Option<&'a mut Node> {
    let (first, rest) = path.split_first()?;
    let node = nodes.get_mut(*first)?;
    if rest.is_empty() { Some(node) } else { node_mut(&mut node.children, rest) }
}

/// The list that holds the entry at `path`, and its index there.
fn siblings<'a>(nodes: &'a mut Vec<Node>, path: &[usize]) -> Option<(&'a mut Vec<Node>, usize)> {
    let (last, parent) = path.split_last()?;
    let list = if parent.is_empty() { nodes } else { &mut node_mut(nodes, parent)?.children };
    (*last < list.len()).then_some((list, *last))
}

fn path_of(nodes: &[Node], id: ObjectId) -> Option<Vec<usize>> {
    nodes.iter().enumerate().find_map(|(index, node)| {
        if node.id == id {
            return Some(vec![index]);
        }
        let mut path = path_of(&node.children, id)?;
        path.insert(0, index);
        Some(path)
    })
}

fn place(nodes: &mut Vec<Node>, at: &[usize], place: Place, node: Node) -> Result<()> {
    if place == Place::Into {
        node_mut(nodes, at).ok_or_else(|| missing(at))?.children.push(node);
        return Ok(());
    }
    let (list, index) = siblings(nodes, at).ok_or_else(|| missing(at))?;
    list.insert(if place == Place::After { index + 1 } else { index }, node);
    Ok(())
}

/// The entries shown below an open entry.
fn visible(nodes: &[Node]) -> i64 {
    nodes.iter().map(|node| 1 + if node.open { visible(&node.children) } else { 0 }).sum()
}

/// The entries below `parent`.
fn read(doc: &Document, parent: ObjectId, seen: &mut BTreeSet<ObjectId>, depth: usize) -> Vec<Node> {
    let mut nodes = Vec::new();
    let mut next = doc.get_dictionary(parent).ok().and_then(|d| d.get(b"First").and_then(Object::as_reference).ok());
    // The same guards as the reader: what it does not show is not changed.
    while let Some(id) = next {
        if depth >= 64 || !seen.insert(id) {
            break;
        }
        let Ok(item) = doc.get_dictionary(id) else { break };
        let open = item.get(b"Count").and_then(Object::as_i64).is_ok_and(|count| count > 0);
        next = item.get(b"Next").and_then(Object::as_reference).ok();
        nodes.push(Node { id, open, children: read(doc, id, seen, depth + 1) });
    }
    nodes
}

/// Writes the links of the entries of `nodes` below `parent`, and of all below them.
fn link(
    doc: &mut Document,
    id: ObjectId,
    children: &[Node],
    open: bool,
    touched: &mut BTreeSet<ObjectId>,
) -> Result<()> {
    touched.insert(id);
    let dict = doc.get_dictionary_mut(id)?;
    match (children.first(), children.last()) {
        (Some(first), Some(last)) => {
            dict.set("First", first.id);
            dict.set("Last", last.id);
            let count = visible(children);
            dict.set("Count", if open { count } else { -count });
        }
        _ => {
            dict.remove(b"First");
            dict.remove(b"Last");
            dict.remove(b"Count");
        }
    }
    let ids: Vec<_> = children.iter().map(|node| node.id).collect();
    for (index, node) in children.iter().enumerate() {
        let dict = doc.get_dictionary_mut(node.id)?;
        dict.set("Parent", id);
        for (key, value) in [(b"Prev", index.checked_sub(1)), (b"Next", Some(index + 1))] {
            match value.and_then(|i| ids.get(i)) {
                Some(&other) => dict.set(key.as_slice(), other),
                None => {
                    dict.remove(key);
                }
            }
        }
        link(doc, node.id, &node.children, node.open, touched)?;
    }
    Ok(())
}

fn save(doc: &mut Document, root: ObjectId, nodes: &[Node], touched: &mut BTreeSet<ObjectId>) -> Result<()> {
    link(doc, root, nodes, true, touched)?;
    if nodes.is_empty() {
        doc.get_dictionary_mut(root)?.set("Count", 0);
    }
    Ok(())
}

/// Takes out the entries that go to a page of `pages`; their children take their place. Their objects are `dead`.
pub(crate) fn strip(
    doc: &mut Document,
    root: ObjectId,
    pages: &BTreeSet<ObjectId>,
    named: &[(Object, Object)],
    dead: &mut BTreeSet<ObjectId>,
) -> Result<()> {
    fn walk(
        doc: &Document,
        nodes: Vec<Node>,
        pages: &BTreeSet<ObjectId>,
        named: &[(Object, Object)],
        dead: &mut BTreeSet<ObjectId>,
    ) -> Vec<Node> {
        let mut stays = Vec::new();
        for mut node in nodes {
            node.children = walk(doc, std::mem::take(&mut node.children), pages, named, dead);
            let target = doc.get_dictionary(node.id).ok().and_then(|item| tree::target(doc, item));
            if target.and_then(|dest| tree::page_of(doc, dest, named)).is_some_and(|page| pages.contains(&page)) {
                dead.insert(node.id);
                stays.append(&mut node.children);
            } else {
                stays.push(node);
            }
        }
        stays
    }
    let nodes = read(doc, root, &mut BTreeSet::new(), 0);
    let nodes = walk(doc, nodes, pages, named, dead);
    save(doc, root, &nodes, &mut BTreeSet::new())
}

/// Hangs the entries of the outline `theirs` behind those of the file.
pub(crate) fn append(doc: &mut Document, catalog: ObjectId, theirs: ObjectId) -> Result<()> {
    let Some(ours) = tree::child(doc, catalog, b"Outlines", false)? else {
        doc.get_dictionary_mut(catalog)?.set("Outlines", theirs);
        return Ok(());
    };
    let mut seen = BTreeSet::new();
    let mut nodes = read(doc, ours, &mut seen, 0);
    nodes.extend(read(doc, theirs, &mut seen, 0));
    save(doc, ours, &nodes, &mut BTreeSet::new())
}

impl Pdf {
    /// The outline root as an object of its own; made when the file has none.
    fn outline_root(&mut self) -> Result<ObjectId> {
        let catalog = self.catalog_id()?;
        let root = match self.doc.get_dictionary(catalog)?.get(b"Outlines") {
            Ok(Object::Reference(id)) => return Ok(*id),
            Ok(Object::Dictionary(dict)) => dict.clone(),
            _ => dictionary! { "Type" => "Outlines" },
        };
        let id = self.add(root);
        self.dict_mut(catalog)?.set("Outlines", id);
        Ok(id)
    }

    fn read_outline(&mut self) -> Result<(ObjectId, Vec<Node>)> {
        self.allow(Permissions::MODIFIABLE | Permissions::ASSEMBLABLE)?;
        let root = self.outline_root()?;
        let nodes = read(&self.doc, root, &mut BTreeSet::new(), 0);
        Ok((root, nodes))
    }

    fn save_outline(&mut self, root: ObjectId, nodes: &[Node]) -> Result<()> {
        save(&mut self.doc, root, nodes, &mut self.touched)
    }

    /// Adds an entry next to the entry at `at`; with an empty path, as the last entry at the top.
    pub fn add_outline(&mut self, at: &[usize], place: Place, title: &str, destination: &Destination) -> Result<()> {
        let dest = self.destination(destination)?;
        let (root, mut nodes) = self.read_outline()?;
        let id = self.add(dictionary! { "Title" => text_string(title), "Dest" => dest });
        let node = Node { id, open: false, children: Vec::new() };
        if at.is_empty() {
            nodes.push(node);
        } else {
            self::place(&mut nodes, at, place, node)?;
        }
        self.save_outline(root, &nodes)
    }

    pub fn rename_outline(&mut self, at: &[usize], title: &str) -> Result<()> {
        let (_, mut nodes) = self.read_outline()?;
        let id = node_mut(&mut nodes, at).ok_or_else(|| missing(at))?.id;
        self.dict_mut(id)?.set("Title", text_string(title));
        Ok(())
    }

    /// Deletes an entry with its children.
    pub fn delete_outline(&mut self, at: &[usize]) -> Result<()> {
        let (root, mut nodes) = self.read_outline()?;
        let (list, index) = siblings(&mut nodes, at).ok_or_else(|| missing(at))?;
        list.remove(index);
        self.save_outline(root, &nodes)
    }

    /// Moves an entry with its children before, after or into another one.
    pub fn move_outline(&mut self, from: &[usize], to: &[usize], place: Place) -> Result<()> {
        let (root, mut nodes) = self.read_outline()?;
        let target = node_mut(&mut nodes, to).ok_or_else(|| missing(to))?.id;
        let (list, index) = siblings(&mut nodes, from).ok_or_else(|| missing(from))?;
        let node = list.remove(index);
        let Some(to) = path_of(&nodes, target) else {
            return Err(Error::Invalid("an entry cannot move into itself".into()));
        };
        self::place(&mut nodes, &to, place, node)?;
        self.save_outline(root, &nodes)
    }

    /// Sets the page labels; no ranges removes them. A range for the first page is added when missing.
    pub fn set_page_labels(&mut self, ranges: &[LabelRange]) -> Result<()> {
        self.allow(Permissions::MODIFIABLE | Permissions::ASSEMBLABLE)?;
        let count = self.original.len();
        let mut ranges = ranges.to_vec();
        ranges.sort_by_key(|range| range.start);
        if ranges.windows(2).any(|pair| matches!(pair, [a, b] if a.start == b.start)) {
            return Err(Error::Invalid("two label ranges start on the same page".into()));
        }
        if let Some(range) = ranges
            .iter()
            .find(|range| range.start >= count || range.first == 0 || range.style.is_some_and(|s| !"DrRaA".contains(s)))
        {
            return Err(Error::Invalid(format!("the label range at page {} is not valid", range.start + 1)));
        }
        if ranges.first().is_some_and(|range| range.start != 0) {
            ranges.insert(0, LabelRange { start: 0, style: Some('D'), prefix: String::new(), first: 1 });
        }
        let mut nums = Vec::new();
        for range in &ranges {
            let mut label = Dictionary::new();
            if let Some(style) = range.style {
                label.set("S", Object::Name(style.to_string().into_bytes()));
            }
            if !range.prefix.is_empty() {
                label.set("P", text_string(&range.prefix));
            }
            if range.first != 1 {
                label.set("St", i64::try_from(range.first).unwrap_or(i64::MAX));
            }
            nums.push(Object::Integer(i64::try_from(range.start).unwrap_or(i64::MAX)));
            nums.push(label.into());
        }
        let catalog = self.catalog_id()?;
        let dict = self.dict_mut(catalog)?;
        if nums.is_empty() {
            dict.remove(b"PageLabels");
        } else {
            dict.set("PageLabels", dictionary! { "Nums" => nums });
        }
        Ok(())
    }
}
