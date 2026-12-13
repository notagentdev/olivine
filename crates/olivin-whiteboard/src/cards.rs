//! Groups, web cards, file cards narrowed to a part of the file, and the copy
//! of a selection: what the host asks of the document.
//!
//! No window and no gpui here, so every rule below is tested directly. The
//! view only calls in, and reports what changed.

use std::borrow::Cow;

use olivin_canvas::{CanvasDoc, History, Node, NodeType};
use olivin_core::{Rect, Vec2};

use crate::interact::{self, FILE_CARD};
use crate::links;
use crate::select;

/// How much bigger a group is than the cards it holds, on every side, in board
/// units.
pub const GROUP_PADDING: f32 = 20.0;
/// How far the copies of a selection land from the originals, in board units.
pub const COPY_OFFSET: f32 = 20.0;
/// The size of a group made with no card selected, in board units.
pub const EMPTY_GROUP: Vec2 = Vec2::new(400.0, 300.0);

/// A selected card, as the host needs it for its menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardInfo {
    pub id: String,
    pub kind: NodeType,
    /// A file card: the file as written in the document.
    pub file: Option<String>,
    /// A file card: the part of the file the card is narrowed to.
    pub subpath: Option<String>,
    /// A web card: its address.
    pub url: Option<String>,
    /// A text card: its text.
    pub text: Option<String>,
}

impl CardInfo {
    pub(crate) fn of(node: &Node) -> Self {
        Self {
            id: node.id.clone(),
            kind: node.kind,
            file: node.file.clone(),
            subpath: node.subpath.clone(),
            url: node.url.clone(),
            text: node.text.clone(),
        }
    }
}

/// The one-based page used both for a PDF card's picture and for opening it.
pub fn pdf_page(node: &Node) -> Option<usize> {
    if node.kind != NodeType::File
        || !olivin_core::VaultPath::new(node.file.as_deref()?)?.extension()?.eq_ignore_ascii_case("pdf")
    {
        return None;
    }
    let page = node
        .subpath
        .as_deref()
        .unwrap_or_default()
        .trim()
        .trim_start_matches('#')
        .split('&')
        .find_map(|field| field.strip_prefix("page=")?.parse::<usize>().ok().filter(|n| *n > 0));
    Some(page.unwrap_or(1))
}

/// The label of a file card: the name of its file, and the part the card is
/// narrowed to, without its "#" or "#^".
pub fn file_label(file: &str, subpath: Option<&str>) -> String {
    let name = crate::file_name(file);
    match part(subpath) {
        Some(part) => format!("{name} > {part}"),
        None => name.to_owned(),
    }
}

/// The key the text of a file card is asked for: the file as written in the
/// document, then the part the card is narrowed to.
pub fn text_key<'a>(file: &'a str, subpath: Option<&str>) -> Cow<'a, str> {
    match subpath.map(str::trim).filter(|part| !part.is_empty()) {
        Some(part) => Cow::Owned(format!("{file}{part}")),
        None => Cow::Borrowed(file),
    }
}

/// The host of an address: what stands between its "://" and the path, query
/// or fragment. An address without "://" has no host of its own, and stands
/// whole.
pub fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

/// The address of a web card: trimmed, and given "https://" in front when it has
/// no scheme of its own. `None` when there is nothing but white space.
pub fn address(url: &str) -> Option<String> {
    let text = url.trim();
    if text.is_empty() {
        return None;
    }
    if scheme(text) {
        return Some(text.to_owned());
    }
    Some(format!("https://{text}"))
}

/// Whether `text` opens with a scheme of its own: a name, a colon, and then
/// something that is not the digits of a port, which a host alone carries.
fn scheme(text: &str) -> bool {
    let Some((name, rest)) = text.split_once(':') else {
        return false;
    };
    let named = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    named && !rest.starts_with(|c: char| c.is_ascii_digit())
}

/// A group around the selected cards, or an empty one with its middle at `at`.
/// The group lies behind every card, has no label and becomes the selection, as
/// one undo step. Returns its id.
pub fn create_group(doc: &mut CanvasDoc, history: &mut History, selected: &mut Vec<String>, at: Vec2) -> String {
    let area = interact::selection_bounds(doc, selected)
        .map_or(Rect::from_center_size(at, EMPTY_GROUP), |bounds| bounds.expand(GROUP_PADDING));
    let before = doc.clone();
    // A group is made as a text card and takes the kind of a group, which gives
    // it an id the document has not used.
    let id = doc.add_text_node(area, "");
    if let Some(node) = doc.nodes.iter_mut().find(|node| node.id == id) {
        node.kind = NodeType::Group;
        node.text = None;
    }
    // Behind every card: the first node.
    if let Some(index) = doc.nodes.iter().position(|node| node.id == id) {
        let node = doc.nodes.remove(index);
        doc.nodes.insert(0, node);
    }
    links::record(history, doc, before);
    *selected = vec![id.clone()];
    id
}

/// A file card of `file` with its middle at `at`, on top and selected, as one
/// undo step. Returns its id.
pub fn add_file_card(
    doc: &mut CanvasDoc,
    history: &mut History,
    selected: &mut Vec<String>,
    file: &str,
    at: Vec2,
) -> String {
    let before = doc.clone();
    let id = doc.add_file_node(Rect::from_center_size(at, FILE_CARD), file);
    links::record(history, doc, before);
    *selected = vec![id.clone()];
    id
}

/// A web card of `url` with its middle at `at`, on top and selected, as one
/// undo step. Nothing, and so no step, when the address is white space.
pub fn add_web_card(
    doc: &mut CanvasDoc,
    history: &mut History,
    selected: &mut Vec<String>,
    url: &str,
    at: Vec2,
) -> Option<String> {
    let address = address(url)?;
    let before = doc.clone();
    let id = doc.add_text_node(Rect::from_center_size(at, FILE_CARD), "");
    if let Some(node) = doc.nodes.iter_mut().find(|node| node.id == id) {
        node.kind = NodeType::Link;
        node.text = None;
        node.url = Some(address);
    }
    links::record(history, doc, before);
    *selected = vec![id.clone()];
    Some(id)
}

/// Makes the card `id` a file card of `file`: a file card gets another file and
/// loses the part it was narrowed to, a text card becomes a file card and loses
/// its text. Its place, size, colour and links stay. False when nothing changed.
pub fn set_file(doc: &mut CanvasDoc, history: &mut History, id: &str, file: &str) -> bool {
    let Some(node) = doc.node(id) else {
        return false;
    };
    if !matches!(node.kind, NodeType::File | NodeType::Text) {
        return false;
    }
    let before = doc.clone();
    if let Some(node) = doc.nodes.iter_mut().find(|node| node.id == id) {
        node.kind = NodeType::File;
        if node.file.as_deref() != Some(file) {
            doc.drawings.remove(id);
        }
        node.file = Some(file.to_owned());
        node.subpath = None;
        node.text = None;
    }
    links::record(history, doc, before)
}

/// Narrows the file card `id` to a heading ("#Heading") or a block ("#^id");
/// `None`, or white space, shows the whole file. False when nothing changed.
pub fn set_subpath(doc: &mut CanvasDoc, history: &mut History, id: &str, subpath: Option<&str>) -> bool {
    if doc.node(id).is_none_or(|node| node.kind != NodeType::File) {
        return false;
    }
    let part = subpath.and_then(narrowed);
    let before = doc.clone();
    if let Some(node) = doc.nodes.iter_mut().find(|node| node.id == id) {
        node.subpath = part;
    }
    links::record(history, doc, before)
}

/// Gives the web card `id` the address `url`, by the rules of [`address`]. False
/// when nothing changed, or when the card is not a web card.
pub fn set_url(doc: &mut CanvasDoc, history: &mut History, id: &str, url: &str) -> bool {
    if doc.node(id).is_none_or(|node| node.kind != NodeType::Link) {
        return false;
    }
    let Some(address) = address(url) else {
        return false;
    };
    let before = doc.clone();
    if let Some(node) = doc.nodes.iter_mut().find(|node| node.id == id) {
        node.url = Some(address);
    }
    links::record(history, doc, before)
}

/// Writes `label` on the group `id`, trimmed; only white space takes the label
/// away. False when the card is no group or the label did not change.
pub fn set_label(doc: &mut CanvasDoc, history: &mut History, id: &str, label: &str) -> bool {
    if doc.node(id).is_none_or(|node| node.kind != NodeType::Group) {
        return false;
    }
    let text = label.trim();
    let before = doc.clone();
    if let Some(node) = doc.nodes.iter_mut().find(|node| node.id == id) {
        node.label = if text.is_empty() { None } else { Some(text.to_owned()) };
    }
    links::record(history, doc, before)
}

/// Copies the selected cards and the links between two of them, 20 to the right
/// and 20 down, as one undo step. The copies become the selection. False when
/// nothing is selected.
pub fn duplicate(doc: &mut CanvasDoc, history: &mut History, selected: &mut Vec<String>) -> bool {
    if selected.is_empty() {
        return false;
    }
    let before = doc.clone();
    let copies = select::duplicate(doc, selected);
    for node in doc.nodes.iter_mut().filter(|node| copies.contains(&node.id)) {
        // The copies move on their own: a copied group must leave the cards
        // inside the original where they are.
        node.x += COPY_OFFSET as i64;
        node.y += COPY_OFFSET as i64;
    }
    links::record(history, doc, before);
    *selected = copies;
    true
}

/// The size of the field of the label of a group, in view pixels.
pub fn label_extent(node: &Node, font_size: f32) -> Vec2 {
    links::label_size_at(node.label.as_deref().unwrap_or_default(), font_size)
}

/// The box the label of the group `node` takes, in board units at `zoom`: the
/// field of its label, standing just above its top left corner.
pub fn label_box(node: &Node, font_size: f32, zoom: f32) -> Rect {
    let zoom = zoom.max(0.01);
    let size = label_extent(node, font_size) / zoom;
    let corner = node.rect().min;
    Rect::from_origin_size(Vec2::new(corner.x, corner.y - crate::ABOVE_GAP - size.y), size)
}

/// The label of the group under `point`, if any: the topmost group whose label
/// stands over the point.
pub fn label_at(doc: &CanvasDoc, point: Vec2, font_size: f32, zoom: f32) -> Option<String> {
    doc.nodes
        .iter()
        .rev()
        .find(|node| node.kind == NodeType::Group && label_box(node, font_size, zoom).contains(point))
        .map(|node| node.id.clone())
}

/// The part of a file a card is narrowed to, as written in the document: trimmed,
/// and given its "#" when it has none.
fn narrowed(text: &str) -> Option<String> {
    let part = text.trim();
    if part.is_empty() {
        return None;
    }
    Some(if part.starts_with('#') { part.to_owned() } else { format!("#{part}") })
}

/// The part of a file a card is narrowed to, without its "#" or "#^", for the
/// name above the card.
fn part(subpath: Option<&str>) -> Option<&str> {
    let text = subpath?.trim().trim_start_matches('#').trim_start_matches('^').trim();
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use olivin_canvas::{End, Side};

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect::from_origin_size(Vec2::new(x, y), Vec2::new(width, height))
    }

    /// Two cards, 100 by 100, at (0, 0) and (200, 0).
    fn board() -> (CanvasDoc, String, String) {
        let mut doc = CanvasDoc::default();
        let one = doc.add_text_node(rect(0.0, 0.0, 100.0, 100.0), "one");
        let two = doc.add_text_node(rect(200.0, 0.0, 100.0, 100.0), "two");
        (doc, one, two)
    }

    fn area(doc: &CanvasDoc, id: &str) -> Rect {
        doc.node(id).map(Node::rect).unwrap_or_default()
    }

    #[test]
    fn an_address_without_a_scheme_is_given_https() {
        assert_eq!(address("example.org").as_deref(), Some("https://example.org"));
        assert_eq!(address("  example.org/a  ").as_deref(), Some("https://example.org/a"));
        for kept in ["http://a.b/c", "mailto:x@y.z", "file:///a", "https://example.org"] {
            assert_eq!(address(kept).as_deref(), Some(kept), "{kept} keeps its scheme");
        }
        for empty in ["", "   ", "\n\t"] {
            assert_eq!(address(empty), None, "{empty:?} is no address");
        }
    }

    #[test]
    fn the_host_of_an_address_leaves_out_its_path() {
        assert_eq!(host("https://example.org"), "example.org");
        assert_eq!(host("https://example.org/a/b?c=1"), "example.org");
        assert_eq!(host("https://example.org:8080/a"), "example.org:8080");
        assert_eq!(host("https://example.org?q=1"), "example.org");
        assert_eq!(host("https://example.org#top"), "example.org");
        // An address without "://" has no host of its own, and stands whole.
        assert_eq!(host("mailto:x@y.z"), "mailto:x@y.z");
        assert_eq!(host(""), "");
    }

    #[test]
    fn the_name_of_a_file_card_holds_the_part_it_is_narrowed_to() {
        assert_eq!(file_label("Notes/Ideas.md", None), "Ideas");
        assert_eq!(file_label("Notes/Ideas.md", Some("#Plan")), "Ideas > Plan");
        assert_eq!(file_label("Notes/Ideas.md", Some("#^abc")), "Ideas > abc");
        assert_eq!(file_label("Notes/Ideas.md", Some("  ")), "Ideas");
    }

    #[test]
    fn the_text_of_a_narrowed_card_is_asked_under_the_key_of_file_and_part() {
        assert_eq!(text_key("Notes/Ideas.md", None), "Notes/Ideas.md");
        assert_eq!(text_key("Notes/Ideas.md", Some("  ")), "Notes/Ideas.md");
        assert_eq!(text_key("Notes/Ideas.md", Some("#Plan")), "Notes/Ideas.md#Plan");
        assert_eq!(text_key("Notes/Ideas.md", Some("#^abc")), "Notes/Ideas.md#^abc");
    }

    #[test]
    fn a_group_is_the_box_of_the_selection_with_twenty_more_on_every_side() {
        let (mut doc, one, two) = board();
        let mut history = History::new();
        let mut selected = vec![one.clone(), two.clone()];
        let before = doc.clone();

        let id = create_group(&mut doc, &mut history, &mut selected, Vec2::new(700.0, 700.0));
        let area = area(&doc, &id);
        assert_eq!(area, Rect::from_origin_size(Vec2::new(-20.0, -20.0), Vec2::new(340.0, 140.0)));
        assert_eq!(doc.nodes.first().map(|node| node.id.clone()), Some(id.clone()), "behind every card");
        assert_eq!(doc.node(&id).map(|node| node.kind), Some(NodeType::Group));
        assert_eq!(doc.node(&id).and_then(|node| node.label.clone()), None, "a new group has no label");
        assert_eq!(selected, vec![id.clone()]);

        assert!(history.undo(&mut doc));
        assert_eq!(doc, before, "one step takes the group away");
    }

    #[test]
    fn an_empty_group_is_four_hundred_by_three_hundred_at_the_point() {
        let (mut doc, _, _) = board();
        let mut history = History::new();
        let mut selected = Vec::new();
        let at = Vec2::new(400.0, 300.0);

        let id = create_group(&mut doc, &mut history, &mut selected, at);
        let area = area(&doc, &id);
        assert_eq!(area.size(), EMPTY_GROUP);
        assert_eq!(area.center(), at);
        assert_eq!(doc.nodes.first().map(|node| node.id.clone()), Some(id));
    }

    #[test]
    fn a_web_card_is_four_hundred_by_three_hundred_at_the_point() {
        let (mut doc, _, _) = board();
        let mut history = History::new();
        let mut selected = Vec::new();
        let at = Vec2::new(400.0, 300.0);
        let before = doc.clone();

        let Some(id) = add_web_card(&mut doc, &mut history, &mut selected, "example.org", at) else {
            panic!("an address makes a card");
        };
        let card = area(&doc, &id);
        assert_eq!(card.size(), FILE_CARD);
        assert_eq!(card.center(), at);
        let node = doc.node(&id);
        assert_eq!(node.map(|node| node.kind), Some(NodeType::Link));
        assert_eq!(node.and_then(|node| node.url.clone()).as_deref(), Some("https://example.org"));
        assert_eq!(node.and_then(|node| node.text.clone()), None);
        assert_eq!(selected, vec![id.clone()]);

        // White space makes no card and no step of undo.
        let mut fresh = History::new();
        assert_eq!(add_web_card(&mut doc, &mut fresh, &mut selected, "  ", at), None);
        assert_eq!(selected, vec![id]);
        assert!(!fresh.can_undo());

        assert!(history.undo(&mut doc));
        assert_eq!(doc, before);
    }

    #[test]
    fn a_file_card_of_a_point_is_the_size_of_a_file_card() {
        let (mut doc, _, _) = board();
        let mut history = History::new();
        let mut selected = Vec::new();
        let at = Vec2::new(-300.0, 120.0);

        let id = add_file_card(&mut doc, &mut history, &mut selected, "Notes/Ideas.md", at);
        assert_eq!(area(&doc, &id), Rect::from_center_size(at, FILE_CARD));
        assert_eq!(doc.node(&id).and_then(|node| node.file.clone()).as_deref(), Some("Notes/Ideas.md"));
        assert_eq!(selected, vec![id]);
        assert!(history.can_undo());
    }

    #[test]
    fn a_file_card_takes_another_file_and_loses_its_part() {
        let (mut doc, one, two) = board();
        let mut history = History::new();
        let mut selected = Vec::new();
        doc.add_edge(&one, &two);
        let id = add_file_card(&mut doc, &mut history, &mut selected, "Notes/Ideas.md", Vec2::new(300.0, 300.0));
        if let Some(node) = doc.nodes.iter_mut().find(|node| node.id == id) {
            node.subpath = Some("#Plan".to_owned());
            node.color = Some("2".to_owned());
        }
        let before = area(&doc, &id);
        let mut fresh = History::new();

        assert!(set_file(&mut doc, &mut fresh, &id, "Notes/Other.md"));
        let node = doc.node(&id);
        assert_eq!(node.and_then(|node| node.file.clone()).as_deref(), Some("Notes/Other.md"));
        assert_eq!(node.and_then(|node| node.subpath.clone()), None, "the part is gone");
        assert_eq!(node.and_then(|node| node.color.clone()).as_deref(), Some("2"), "the colour stays");
        assert_eq!(area(&doc, &id), before, "the place and the size stay");
        assert!(fresh.can_undo());
        assert!(!set_file(&mut doc, &mut fresh, &id, "Notes/Other.md"), "the same file is no change");
    }

    #[test]
    fn a_text_card_becomes_a_file_card_without_its_text() {
        let (mut doc, one, _) = board();
        let mut history = History::new();

        assert!(set_file(&mut doc, &mut history, &one, "Notes/Ideas.md"));
        let node = doc.node(&one);
        assert_eq!(node.map(|node| node.kind), Some(NodeType::File));
        assert_eq!(node.and_then(|node| node.file.clone()).as_deref(), Some("Notes/Ideas.md"));
        assert_eq!(node.and_then(|node| node.text.clone()), None, "the text went with the card");
        assert_eq!(area(&doc, &one), rect(0.0, 0.0, 100.0, 100.0), "the box stays");
    }

    #[test]
    fn only_a_file_or_a_text_card_takes_a_file() {
        let (mut doc, _, _) = board();
        let mut history = History::new();
        doc.nodes.insert(0, group_of("frame"));
        doc.nodes.push(web_of("page"));
        let before = doc.clone();

        for id in ["frame", "page", "gone"] {
            assert!(!set_file(&mut doc, &mut history, id, "Notes/Ideas.md"), "{id} takes no file");
        }
        assert_eq!(doc, before);
        assert!(!history.can_undo());
    }

    #[test]
    fn a_file_card_is_narrowed_to_a_heading_and_back() {
        let (mut doc, _, _) = board();
        let mut history = History::new();
        let mut selected = Vec::new();
        let id = add_file_card(&mut doc, &mut history, &mut selected, "Notes/Ideas.md", Vec2::ZERO);
        let part = |doc: &CanvasDoc| doc.node(&id).and_then(|node| node.subpath.clone());

        assert!(set_subpath(&mut doc, &mut history, &id, Some("Plan")), "a part without its mark is given one");
        assert_eq!(part(&doc).as_deref(), Some("#Plan"));
        assert!(!set_subpath(&mut doc, &mut history, &id, Some("#Plan")), "the same part is no change");
        assert!(set_subpath(&mut doc, &mut history, &id, Some("#^abc")));
        assert_eq!(part(&doc).as_deref(), Some("#^abc"));
        assert!(set_subpath(&mut doc, &mut history, &id, None));
        assert_eq!(part(&doc), None, "no part shows the whole file");
        assert!(!set_subpath(&mut doc, &mut history, &id, Some("  ")), "white space is no part");
    }

    #[test]
    fn only_a_file_card_is_narrowed() {
        let (mut doc, one, _) = board();
        let mut history = History::new();
        let before = doc.clone();
        assert!(!set_subpath(&mut doc, &mut history, &one, Some("#Plan")));
        assert!(!set_subpath(&mut doc, &mut history, "gone", Some("#Plan")));
        assert_eq!(doc, before);
    }

    #[test]
    fn a_web_card_takes_another_address_by_the_rules_of_an_address() {
        let (mut doc, _, _) = board();
        let mut history = History::new();
        let mut selected = Vec::new();
        let id = add_web_card(&mut doc, &mut history, &mut selected, "https://a.b", Vec2::ZERO).unwrap_or_default();
        let url = |doc: &CanvasDoc| doc.node(&id).and_then(|node| node.url.clone());

        assert!(set_url(&mut doc, &mut history, &id, "example.org"));
        assert_eq!(url(&doc).as_deref(), Some("https://example.org"), "an address without a scheme is given one");
        assert!(!set_url(&mut doc, &mut history, &id, " example.org "), "the same address is no change");
        assert!(!set_url(&mut doc, &mut history, &id, "   "), "white space is no address");
        assert_eq!(url(&doc).as_deref(), Some("https://example.org"));
    }

    #[test]
    fn only_a_web_card_takes_an_address() {
        let (mut doc, one, _) = board();
        let mut history = History::new();
        let before = doc.clone();
        assert!(!set_url(&mut doc, &mut history, &one, "example.org"));
        assert!(!set_url(&mut doc, &mut history, "gone", "example.org"));
        assert_eq!(doc, before);
    }

    #[test]
    fn the_label_of_a_group_is_written_and_white_space_takes_it_away() {
        let (mut doc, _, _) = board();
        let mut history = History::new();
        doc.nodes.insert(0, group_of("frame"));
        let label = |doc: &CanvasDoc| doc.node("frame").and_then(|node| node.label.clone());

        assert!(set_label(&mut doc, &mut history, "frame", "  Reading  "));
        assert_eq!(label(&doc).as_deref(), Some("Reading"), "the label is trimmed");
        assert!(!set_label(&mut doc, &mut history, "frame", "Reading"), "the same label is no change");
        assert!(set_label(&mut doc, &mut history, "frame", "  "));
        assert_eq!(label(&doc), None, "white space is no label");
        assert!(!set_label(&mut doc, &mut history, "frame", ""), "and no step of its own");
    }

    #[test]
    fn only_a_group_takes_a_label() {
        let (mut doc, one, _) = board();
        let mut history = History::new();
        let before = doc.clone();
        assert!(!set_label(&mut doc, &mut history, &one, "Reading"));
        assert!(!set_label(&mut doc, &mut history, "gone", "Reading"));
        assert_eq!(doc, before);
    }

    #[test]
    fn a_copy_lands_twenty_to_the_right_and_down_with_the_link_between() {
        let (mut doc, one, two) = board();
        let link = doc.add_edge(&one, &two).unwrap_or_default();
        if let Some(edge) = doc.edges.iter_mut().find(|edge| edge.id == link) {
            edge.label = Some("talks".to_owned());
            edge.color = Some("#FF0000".to_owned());
            edge.from_side = Some(Side::Right);
            edge.to_side = Some(Side::Left);
            edge.from_end = Some(End::Arrow);
            edge.to_end = Some(End::None);
        }
        let mut history = History::new();
        let mut selected = vec![one.clone(), two.clone()];
        let before = doc.clone();

        assert!(duplicate(&mut doc, &mut history, &mut selected));
        assert_eq!(selected.len(), 2);
        assert_ne!(selected, vec![one.clone(), two.clone()], "the copies have ids of their own");
        let shift = Vec2::new(COPY_OFFSET, COPY_OFFSET);
        for (source, copy) in [(one.as_str(), &selected[0]), (two.as_str(), &selected[1])] {
            let from = area(&doc, source);
            assert_eq!(area(&doc, copy), Rect::new(from.min + shift, from.max + shift), "{copy} is a copy");
        }
        assert_eq!(area(&doc, &one), rect(0.0, 0.0, 100.0, 100.0), "the original stays");
        assert_eq!(doc.edges.len(), 2);
        let copy = doc.edges.iter().find(|edge| edge.id != link);
        let Some(copy) = copy else {
            return;
        };
        assert_eq!((copy.from_node.as_str(), copy.to_node.as_str()), (selected[0].as_str(), selected[1].as_str()));
        assert_eq!(copy.label.as_deref(), Some("talks"), "the label is copied");
        assert_eq!(copy.color.as_deref(), Some("#FF0000"));
        assert_eq!((copy.from_side, copy.to_side), (Some(Side::Right), Some(Side::Left)));
        assert_eq!((copy.from_end, copy.to_end), (Some(End::Arrow), Some(End::None)));

        assert!(history.undo(&mut doc));
        assert_eq!(doc, before, "one step takes every copy away");
    }

    #[test]
    fn a_copied_group_leaves_the_cards_inside_the_original() {
        let mut doc = CanvasDoc::default();
        let inside = doc.add_text_node(rect(40.0, 40.0, 100.0, 100.0), "inside");
        doc.nodes.insert(0, group_of("frame"));
        let mut history = History::new();
        let mut selected = vec!["frame".to_owned()];

        assert!(duplicate(&mut doc, &mut history, &mut selected));
        assert_eq!(area(&doc, &selected[0]), rect(20.0, 20.0, 200.0, 200.0), "the copy holds no card");
        assert_eq!(area(&doc, &inside), rect(40.0, 40.0, 100.0, 100.0), "the card of the original stays");
    }

    #[test]
    fn a_link_to_a_card_that_is_not_copied_stays_behind() {
        let (mut doc, one, two) = board();
        let three = doc.add_text_node(rect(400.0, 0.0, 100.0, 100.0), "three");
        doc.add_edge(&one, &two);
        doc.add_edge(&two, &three);
        let mut history = History::new();
        let mut selected = vec![one, two];

        assert!(duplicate(&mut doc, &mut history, &mut selected));
        assert_eq!(doc.edges.len(), 3, "only the link between two copies is copied");
    }

    #[test]
    fn nothing_selected_is_nothing_to_copy() {
        let (mut doc, _, _) = board();
        let mut history = History::new();
        let before = doc.clone();
        let mut selected = Vec::new();

        assert!(!duplicate(&mut doc, &mut history, &mut selected));
        assert_eq!(doc, before);
        assert!(!history.can_undo());
    }

    #[test]
    fn the_label_of_a_group_stands_above_its_top_left_corner() {
        let mut frame = group_of("frame");
        frame.x = 100;
        frame.y = 50;
        frame.width = 300;
        frame.height = 200;
        frame.label = Some("Reading".to_owned());

        let box_ = label_box(&frame, 15.0, 1.0);
        assert_eq!(box_.min.x, 100.0, "the label starts at the corner");
        assert!(box_.max.y <= 50.0, "and stands above it: {box_:?}");
        assert!(box_.width() >= 80.0, "a field is at least this wide");

        let mut doc = CanvasDoc::default();
        doc.nodes.push(frame.clone());
        let middle = box_.center();
        assert_eq!(label_at(&doc, middle, 15.0, 1.0).as_deref(), Some("frame"));
        assert_eq!(label_at(&doc, Vec2::new(400.0, 300.0), 15.0, 1.0), None, "the body is no label");

        // The label is a field on screen: it widens on the board as the view
        // zooms out.
        assert!(label_box(&frame, 15.0, 0.5).width() > box_.width());
        assert!(label_at(&doc, middle, 15.0, 4.0).is_none(), "the field shrinks on the board as the view zooms in");
    }

    /// A group of 200 by 200 at the origin, by id.
    fn group_of(id: &str) -> Node {
        Node {
            id: id.to_owned(),
            x: 0,
            y: 0,
            width: 200,
            height: 200,
            color: None,
            kind: NodeType::Group,
            text: None,
            file: None,
            subpath: None,
            url: None,
            label: None,
            background: None,
            background_style: None,
            extra: Default::default(),
        }
    }

    /// A web card of 200 by 200 at the origin, by id.
    fn web_of(id: &str) -> Node {
        Node { kind: NodeType::Link, text: None, url: Some("https://example.org".to_owned()), ..group_of(id) }
    }
}
