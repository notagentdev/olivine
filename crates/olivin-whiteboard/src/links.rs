//! Links between cards: what lies under the pointer, which links are
//! selected, the two ends of a link, its direction, its colour, its label and
//! following it to its far card.
//!
//! No window and no gpui here, so every rule below is tested directly. The
//! view only calls in.

use std::collections::HashMap;

use olivin_canvas::{CanvasDoc, Edge, End, History, Side};
use olivin_core::{Rect, Vec2};

use crate::edge::{self, Line};
use crate::interact::{self, Drag, Edit, HANDLE_SIZE, NEW_CARD};
use crate::{LABEL_PATCH, LABEL_SIZE, LINE_HEIGHT};

/// How near the curve a press must be to select its link, in view pixels.
pub const GRAB: f32 = 6.0;
/// The width of a selected link, in view pixels.
pub const SELECTED_WIDTH: f32 = 3.0;
/// The narrowest the field of a label is drawn, in view pixels.
const LABEL_FIELD: f32 = 80.0;
/// How wide a character of a label is taken to be, as a share of its size.
///
/// shortcut: the label box and its field are estimated from the length of the
/// text instead of its shape, so a wide or a narrow script is slightly off;
/// upgrade when a label must be hit exactly.
const CHAR_SHARE: f32 = 0.6;

/// Which end of a link a handle moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkEnd {
    Start,
    Finish,
}

/// The direction a link shows, as the two ends hold it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkDirection {
    None,
    Forward,
    Both,
}

/// Adds `id` to the selection, or takes it out again with `shift`, the way a
/// click without it makes the link the only one.
pub fn select(links: &mut Vec<String>, id: &str, shift: bool) {
    if !shift {
        *links = vec![id.to_owned()];
        return;
    }
    match links.iter().position(|other| other == id) {
        Some(index) => {
            links.remove(index);
        }
        None => links.push(id.to_owned()),
    }
}

/// The link a press at `point` selects, if one is near enough: the curve
/// within `GRAB` view pixels, or anywhere in its label.
pub fn under(doc: &CanvasDoc, point: Vec2, zoom: f32) -> Option<String> {
    let near = GRAB / zoom.max(0.01);
    let cards = cards(doc);
    let mut nearest: Option<(f32, String)> = None;
    for link in doc.edges.iter().rev() {
        // Most links of a big board are far away, and the box of their two
        // cards says so without walking their curve.
        if around(&cards, &link.from_node, &link.to_node, near).is_none_or(|box_| !box_.contains(point)) {
            continue;
        }
        let Some(line) = line_of(doc, link) else {
            continue;
        };
        let on_label = link.label.as_deref().is_some_and(|label| label_box(line.middle(), label, zoom).contains(point));
        let away = if on_label { 0.0 } else { line.distance(point) * zoom };
        if away > GRAB {
            continue;
        }
        if nearest.as_ref().is_none_or(|(closest, _)| away < *closest) {
            nearest = Some((away, link.id.clone()));
        }
    }
    nearest.map(|(_, id)| id)
}

/// The end handle a press at `point` grabs: which link and which end. A handle
/// sits on the curve, so the ends of every link are always reachable.
pub fn handle_at(doc: &CanvasDoc, point: Vec2, zoom: f32) -> Option<(String, LinkEnd)> {
    let reach = HANDLE_SIZE / 2.0 / zoom.max(0.01);
    let cards = cards(doc);
    let mut nearest: Option<(f32, String, LinkEnd)> = None;
    for link in doc.edges.iter().rev() {
        if around(&cards, &link.from_node, &link.to_node, reach).is_none_or(|box_| !box_.contains(point)) {
            continue;
        }
        let Some(line) = line_of(doc, link) else {
            continue;
        };
        for (end, at) in [(LinkEnd::Start, line.start), (LinkEnd::Finish, line.end)] {
            let away = (at - point).length();
            if away > reach {
                continue;
            }
            if nearest.as_ref().is_none_or(|(closest, ..)| away < *closest) {
                nearest = Some((away, link.id.clone(), end));
            }
        }
    }
    nearest.map(|(_, id, end)| (id, end))
}

/// The line of the link `id`, if both of its cards are there.
pub fn line(doc: &CanvasDoc, id: &str) -> Option<Line> {
    line_of(doc, doc.edges.iter().find(|link| link.id == id)?)
}

/// The line of `link` the way it takes, if both of its cards are there and
/// shown.
pub fn line_of(doc: &CanvasDoc, link: &Edge) -> Option<Line> {
    if link.from_node == link.to_node {
        let node = doc.node(&link.from_node).filter(|node| !node.hidden())?;
        let from = link.from_side.unwrap_or(olivin_canvas::Side::Right);
        return Some(edge::self_loop(node.rect(), from, link.to_side.unwrap_or(from)));
    }
    let (_, from_side, _, to_side) = doc.edge_route(link)?;
    let from = doc.node(&link.from_node)?.rect();
    let to = doc.node(&link.to_node)?.rect();
    Some(edge::route(link.way(), from, from_side, to, to_side))
}

/// The middle of the link `id`, where its label and its field go.
pub fn middle(doc: &CanvasDoc, id: &str) -> Option<Vec2> {
    Some(line(doc, id)?.middle())
}

/// The size of the label patch of `label`, in view pixels.
pub fn label_size(label: &str) -> Vec2 {
    label_size_at(label, LABEL_SIZE)
}

/// The size of the field of `label` written in `font_size`, in view pixels.
pub fn label_size_at(label: &str, font_size: f32) -> Vec2 {
    let text = label.chars().count() as f32 * font_size * CHAR_SHARE;
    Vec2::new((text + LABEL_PATCH * 2.0).max(LABEL_FIELD), font_size * LINE_HEIGHT)
}

/// The box the label of a link takes around its middle, in world units at
/// `zoom`.
pub fn label_box(middle: Vec2, label: &str, zoom: f32) -> Rect {
    Rect::from_center_size(middle, label_size(label) / zoom.max(0.01))
}

/// One undo step taking away every selected link with every selected card and
/// the links that hung on it. False when nothing changed.
pub fn delete(doc: &mut CanvasDoc, nodes: &mut Vec<String>, links: &mut Vec<String>, history: &mut History) -> bool {
    if links.is_empty() {
        return interact::delete(doc, nodes, history);
    }
    let before = doc.clone();
    for id in links.iter() {
        doc.remove_edge(id);
    }
    let ids: Vec<&str> = nodes.iter().map(String::as_str).collect();
    doc.remove_nodes(&ids);
    links.clear();
    nodes.clear();
    record(history, doc, before)
}

/// A link drag released on the empty board leaves a card there, linked from
/// where it began: the new card's middle at `world`. Both are one undo step.
pub fn drop_card(doc: &mut CanvasDoc, history: &mut History, drag: &Drag, world: Vec2, zoom: f32) -> Option<Edit> {
    let Drag::Connect { from, side, .. } = drag else {
        return None;
    };
    if interact::end_at(doc, world, zoom).is_some() {
        return None;
    }
    let before = doc.clone();
    let card = doc.add_text_node(Rect::from_center_size(world, NEW_CARD), "");
    doc.bring_to_front(&card);
    if let Some(id) = doc.add_edge(from, &card)
        && let Some(link) = doc.edges.iter_mut().find(|link| link.id == id)
    {
        link.from_side = *side;
    }
    history.record(&before);
    Some(Edit { id: card, before: String::new() })
}

/// Moves one end of the link `id` to the card under `world`, at its side
/// nearest the pointer. Released on the empty board the link goes; released on
/// the card of its other end nothing changes. False when nothing changed.
pub fn move_end(
    doc: &mut CanvasDoc,
    history: &mut History,
    id: &str,
    end: LinkEnd,
    before: CanvasDoc,
    world: Vec2,
) -> bool {
    let target = doc.node_at(world).map(|node| (node.id.clone(), nearest_side(node.rect(), world)));
    let Some(index) = doc.edges.iter().position(|link| link.id == id) else {
        return false;
    };
    let Some((to, side)) = target else {
        doc.edges.remove(index);
        return record(history, doc, before);
    };
    let Some(link) = doc.edges.get_mut(index) else {
        return false;
    };
    let other = match end {
        LinkEnd::Start => &link.to_node,
        LinkEnd::Finish => &link.from_node,
    };
    if *other == to {
        return false;
    }
    match end {
        LinkEnd::Start => {
            link.from_node = to;
            link.from_side = Some(side);
        }
        LinkEnd::Finish => {
            link.to_node = to;
            link.to_side = Some(side);
        }
    }
    record(history, doc, before)
}

/// The direction of the selected links: their own when they all agree, `None`
/// when they differ or nothing is selected.
pub fn direction(doc: &CanvasDoc, links: &[String]) -> Option<LinkDirection> {
    common(doc, links, direction_of)
}

/// What `read` gives for every selected link, when they all agree; `None` when
/// they differ or nothing is selected.
pub fn common<T: PartialEq>(doc: &CanvasDoc, links: &[String], read: impl Fn(&Edge) -> T) -> Option<T> {
    let mut found: Option<T> = None;
    for link in doc.edges.iter().filter(|link| links.contains(&link.id)) {
        let one = read(link);
        match &found {
            None => found = Some(one),
            Some(other) if *other != one => return None,
            Some(_) => {}
        }
    }
    found
}

/// Changes every selected link by `change`, as one undo step. False when none
/// of them changed.
pub fn restyle(
    doc: &mut CanvasDoc,
    history: &mut History,
    links: &[String],
    change: impl Fn(&mut Edge) -> bool,
) -> bool {
    let before = doc.clone();
    for link in doc.edges.iter_mut().filter(|link| links.contains(&link.id)) {
        change(link);
    }
    record(history, doc, before)
}

/// Links each card of `nodes` with the next one, in their order, as one undo
/// step; a link that is there already in that direction is not made twice.
/// False when nothing was made.
pub fn connect_all(doc: &mut CanvasDoc, history: &mut History, nodes: &[String]) -> bool {
    let before = doc.clone();
    for pair in nodes.windows(2) {
        let [from, to] = pair else {
            continue;
        };
        if find(doc, from, to).is_none() {
            doc.add_edge(from, to);
        }
    }
    record(history, doc, before)
}

/// The link from `from` to `to`, in that direction, if there is one.
pub fn find(doc: &CanvasDoc, from: &str, to: &str) -> Option<String> {
    doc.edges.iter().find(|link| link.from_node == from && link.to_node == to).map(|link| link.id.clone())
}

/// Gives every selected link `direction`, as one undo step. False when they
/// already had it.
pub fn set_direction(doc: &mut CanvasDoc, history: &mut History, links: &[String], direction: LinkDirection) -> bool {
    let (from, to) = match direction {
        LinkDirection::None => (End::None, End::None),
        LinkDirection::Forward => (End::None, End::Arrow),
        LinkDirection::Both => (End::Arrow, End::Arrow),
    };
    let before = doc.clone();
    for link in doc.edges.iter_mut().filter(|link| links.contains(&link.id)) {
        link.from_end = Some(from);
        link.to_end = Some(to);
    }
    record(history, doc, before)
}

/// Gives every selected card and link `color`, as one undo step. A colour the
/// document cannot hold leaves everything as it is.
pub fn set_color(
    doc: &mut CanvasDoc,
    history: &mut History,
    nodes: &[String],
    links: &[String],
    color: Option<String>,
) -> bool {
    if !held(color.as_deref()) {
        return false;
    }
    let before = doc.clone();
    for node in doc.nodes.iter_mut().filter(|node| nodes.contains(&node.id) && !doc.drawings.contains_key(&node.id)) {
        node.color.clone_from(&color);
    }
    for link in doc.edges.iter_mut().filter(|link| links.contains(&link.id)) {
        link.color.clone_from(&color);
    }
    record(history, doc, before)
}

/// Writes `label` on the link `id`, trimmed; only white space takes the label
/// away. False when the label did not change.
pub fn set_label(doc: &mut CanvasDoc, history: &mut History, id: &str, label: &str) -> bool {
    let before = doc.clone();
    let Some(link) = doc.edges.iter_mut().find(|link| link.id == id) else {
        return false;
    };
    let text = label.trim();
    link.label = if text.is_empty() { None } else { Some(text.to_owned()) };
    record(history, doc, before)
}

/// Takes the label off every selected link, as one undo step. False when none
/// of them had one.
pub fn remove_labels(doc: &mut CanvasDoc, history: &mut History, links: &[String]) -> bool {
    let before = doc.clone();
    for link in doc.edges.iter_mut().filter(|link| links.contains(&link.id)) {
        link.label = None;
    }
    record(history, doc, before)
}

/// The middle of the card at the end of the link `id` that lies further from
/// `center`.
pub fn far_end(doc: &CanvasDoc, id: &str, center: Vec2) -> Option<Vec2> {
    let link = doc.edges.iter().find(|link| link.id == id)?;
    let from = doc.node(&link.from_node)?.rect().center();
    let to = doc.node(&link.to_node)?.rect().center();
    Some(if (from - center).length() >= (to - center).length() { from } else { to })
}

/// A colour the document holds: a preset, `#rrggbb`, `#rgb`, or none at all.
fn held(color: Option<&str>) -> bool {
    let Some(text) = color else {
        return true;
    };
    if matches!(text, "1" | "2" | "3" | "4" | "5" | "6") {
        return true;
    }
    let Some(digits) = text.strip_prefix('#') else {
        return false;
    };
    matches!(digits.chars().count(), 3 | 6) && digits.chars().all(|digit| digit.is_ascii_hexdigit())
}

fn direction_of(link: &olivin_canvas::Edge) -> LinkDirection {
    // shortcut: a link with an arrow only at its start reads as Forward, the
    // nearest direction the format has; upgrade if a back arrow of its own
    // ever shows.
    match (link.start_end(), link.finish_end()) {
        (End::None, End::None) => LinkDirection::None,
        (End::Arrow, End::None) | (End::None, End::Arrow) => LinkDirection::Forward,
        (End::Arrow, End::Arrow) => LinkDirection::Both,
    }
}

/// The side of `rect` whose middle is nearest the pointer.
fn nearest_side(rect: Rect, point: Vec2) -> Side {
    let mut best = (f32::INFINITY, Side::Top);
    for side in [Side::Top, Side::Right, Side::Bottom, Side::Left] {
        let away = (edge::port(rect, side) - point).length();
        if away < best.0 {
            best = (away, side);
        }
    }
    best.1
}

/// The cards by id, so a board with many links is not walked once per link.
fn cards(doc: &CanvasDoc) -> HashMap<&str, Rect> {
    doc.nodes.iter().map(|node| (node.id.as_str(), node.rect())).collect()
}

/// The box a link can reach within `near` world units of its curve: the box of
/// its two cards, widened by as far as the curve may bulge. None when one of
/// its cards is gone.
fn around(cards: &HashMap<&str, Rect>, from: &str, to: &str, near: f32) -> Option<Rect> {
    let box_ = cards.get(from)?.union(*cards.get(to)?);
    Some(box_.expand((box_.max - box_.min).length() * 0.5 + near))
}

/// Records the state before a change, unless there was no change. True when
/// the document changed.
pub(crate) fn record(history: &mut History, doc: &CanvasDoc, before: CanvasDoc) -> bool {
    if *doc == before {
        return false;
    }
    history.record(&before);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect::from_origin_size(Vec2::new(x, y), Vec2::new(width, height))
    }

    fn card(doc: &mut CanvasDoc, x: f32, y: f32, text: &str) -> String {
        doc.add_text_node(rect(x, y, 100.0, 100.0), text)
    }

    /// Two cards and the link between their right and left sides, so the curve
    /// runs from (100, 50) to (400, 350) around its middle (250, 200).
    fn board() -> (CanvasDoc, String, String) {
        let mut doc = CanvasDoc::default();
        let one = card(&mut doc, 0.0, 0.0, "one");
        let two = card(&mut doc, 400.0, 300.0, "two");
        let link = doc.add_edge(&one, &two).expect("a link between the two cards");
        if let Some(edge) = doc.edges.iter_mut().find(|edge| edge.id == link) {
            edge.from_side = Some(Side::Right);
            edge.to_side = Some(Side::Left);
        }
        (doc, one, link)
    }

    #[test]
    fn edits_to_a_deleted_link_leave_the_board_unchanged() {
        let (mut doc, _, id) = board();
        doc.edges.clear();
        let before = doc.clone();
        let mut history = History::new();
        assert!(!move_end(&mut doc, &mut history, &id, LinkEnd::Start, before.clone(), Vec2::ZERO));
        assert!(!set_label(&mut doc, &mut history, &id, "missing"));
        assert_eq!(direction(&doc, &[id]), None);
        assert_eq!(doc, before);
    }

    #[test]
    fn a_collapsed_segment_is_a_point() {
        assert_eq!(edge::segment(Vec2::ZERO, Vec2::ZERO, Vec2::new(3., 4.)), 5.);
    }

    /// The point of the curve at `t`.
    fn along(curve: &Line, t: f32) -> Vec2 {
        let edge::Bend::Curve(a, b) = curve.bend else {
            panic!("a curve");
        };
        edge::bezier(curve.start, a, b, curve.end, t)
    }

    /// The point of the curve at `t`, moved `view_pixels` to the side of the
    /// curve at `zoom`.
    fn beside(curve: &Line, t: f32, view_pixels: f32, zoom: f32) -> Vec2 {
        let point = along(curve, t);
        let step = 0.01;
        let ahead = along(curve, (t + step).min(1.0));
        let behind = along(curve, (t - step).max(0.0));
        let across = ahead - behind;
        let across = Vec2::new(-across.y, across.x);
        point + across / across.length() * (view_pixels / zoom)
    }

    #[test]
    fn a_point_on_the_curve_is_no_distance_from_it() {
        let (doc, _, link) = board();
        let curve = line(&doc, &link).expect("a curve between the two cards");
        let middle = curve.middle();
        assert!((middle - Vec2::new(250.0, 200.0)).length() < 1e-3, "{middle:?}");
        for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
            assert!(curve.distance(along(&curve, t)) < 0.5, "{t} lies on the curve");
        }
    }

    #[test]
    fn a_press_up_to_six_view_pixels_from_the_curve_hits_its_link() {
        let (doc, _, link) = board();
        let curve = line(&doc, &link).expect("a curve between the two cards");
        for zoom in [0.5, 1.0, 2.0] {
            for t in [0.25, 0.5, 0.75] {
                let near = beside(&curve, t, 5.0, zoom);
                assert_eq!(under(&doc, near, zoom).as_deref(), Some(link.as_str()), "5px at zoom {zoom}");
                let far = beside(&curve, t, 7.0, zoom);
                assert_eq!(under(&doc, far, zoom), None, "7px at zoom {zoom}");
            }
        }
    }

    #[test]
    fn a_point_inside_the_box_of_the_curve_but_far_from_it_hits_nothing() {
        let (doc, _, _) = board();
        assert_eq!(under(&doc, Vec2::new(110.0, 340.0), 1.0), None);
        assert_eq!(under(&doc, Vec2::new(390.0, 60.0), 1.0), None);
    }

    #[test]
    fn a_press_on_the_patch_of_a_label_hits_its_link() {
        let (mut doc, _, link) = board();
        if let Some(edge) = doc.edges.iter_mut().find(|edge| edge.id == link) {
            edge.label = Some("abc".to_owned());
        }
        let middle = Vec2::new(250.0, 200.0);
        let width = label_size("abc").x;
        assert!(width >= 80.0, "the patch is at least 80 wide, got {width}");
        // As far to the side as the patch goes, but well off the curve.
        let patch = middle + Vec2::new(width / 2.0 - 5.0, 0.0);
        assert_eq!(under(&doc, patch, 1.0).as_deref(), Some(link.as_str()));
        assert_eq!(under(&doc, middle + Vec2::new(width, 0.0), 1.0), None, "past the patch");
        // The patch is in world units, so it shrinks on screen as the view zooms out.
        assert!(label_box(middle, "abc", 2.0).size().x < label_box(middle, "abc", 1.0).size().x);
    }

    #[test]
    fn a_handle_sits_on_each_end_of_the_link() {
        let (doc, _, link) = board();
        let curve = line(&doc, &link).expect("a curve between the two cards");
        let start = handle_at(&doc, curve.start, 1.0);
        assert_eq!(start.as_ref().map(|(id, end)| (id.as_str(), *end)), Some((link.as_str(), LinkEnd::Start)));
        let finish = handle_at(&doc, curve.end, 1.0);
        assert_eq!(finish.as_ref().map(|(id, end)| (id.as_str(), *end)), Some((link.as_str(), LinkEnd::Finish)));
        assert_eq!(handle_at(&doc, curve.middle(), 1.0), None, "nothing to grab halfway");
        assert_eq!(handle_at(&doc, curve.start + Vec2::new(5.0, 0.0), 2.0), None, "5px at zoom 2 is past the handle");
    }

    #[test]
    fn a_link_without_ends_reads_as_forward() {
        let (doc, _, link) = board();
        let edge = doc.edges.iter().find(|edge| edge.id == link).expect("the link");
        assert_eq!(direction_of(edge), LinkDirection::Forward, "an arrow at the finish is the default");
        let mut back = edge.clone();
        back.from_end = Some(End::Arrow);
        back.to_end = Some(End::None);
        assert_eq!(direction_of(&back), LinkDirection::Forward);
        back.to_end = Some(End::Arrow);
        assert_eq!(direction_of(&back), LinkDirection::Both);
        back.from_end = Some(End::None);
        back.to_end = Some(End::None);
        assert_eq!(direction_of(&back), LinkDirection::None);
    }

    #[test]
    fn the_direction_of_the_link_is_written_into_both_of_its_ends() {
        let (mut doc, _, link) = board();
        let mut history = History::new();
        let ends = |doc: &CanvasDoc| {
            let edge = doc.edges.iter().find(|edge| edge.id == link).expect("the link");
            (edge.from_end, edge.to_end)
        };
        assert!(set_direction(&mut doc, &mut history, std::slice::from_ref(&link), LinkDirection::Both));
        assert_eq!(ends(&doc), (Some(End::Arrow), Some(End::Arrow)));
        assert!(!set_direction(&mut doc, &mut history, std::slice::from_ref(&link), LinkDirection::Both));
        assert!(set_direction(&mut doc, &mut history, std::slice::from_ref(&link), LinkDirection::None));
        assert_eq!(ends(&doc), (Some(End::None), Some(End::None)));
        assert!(set_direction(&mut doc, &mut history, std::slice::from_ref(&link), LinkDirection::Forward));
        assert_eq!(ends(&doc), (Some(End::None), Some(End::Arrow)));
        assert!(history.undo(&mut doc));
        assert_eq!(ends(&doc), (Some(End::None), Some(End::None)), "each change is one step");
    }

    #[test]
    fn only_a_colour_the_document_holds_is_taken() {
        for held_color in
            [None, Some("1".to_owned()), Some("6".to_owned()), Some("#abc".to_owned()), Some("#aabbcc".to_owned())]
        {
            assert!(super::held(held_color.as_deref()), "{held_color:?} is a colour");
        }
        for refused in [
            Some("blue".to_owned()),
            Some("7".to_owned()),
            Some("#ab".to_owned()),
            Some("#aabbgg".to_owned()),
            Some("".to_owned()),
        ] {
            assert!(!super::held(refused.as_deref()), "{refused:?} is not");
        }
        let (mut doc, one, link) = board();
        let mut history = History::new();
        let before = doc.clone();
        assert!(!set_color(&mut doc, &mut history, &[one], &[link], Some("blue".to_owned())));
        assert_eq!(doc, before);
        assert!(!history.can_undo());
    }

    #[test]
    #[ignore = "timing, run it by hand: cargo test -p olivin-whiteboard --lib links -- --ignored --nocapture"]
    fn finding_the_link_under_the_pointer_on_two_thousand_links_is_quick() {
        let mut doc = CanvasDoc::default();
        for row in 0..100 {
            for column in 0..20 {
                let x = column as f32 * 300.0;
                let y = row as f32 * 300.0;
                let one = card(&mut doc, x, y, "one");
                let two = card(&mut doc, x + 200.0, y + 100.0, "two");
                doc.add_edge(&one, &two);
            }
        }
        assert_eq!(doc.edges.len(), 2000);
        let curve = doc.edges.first().and_then(|edge| line(&doc, &edge.id));
        let somewhere = curve.map_or(Vec2::new(150.0, 50.0), |curve| curve.middle());
        let start = std::time::Instant::now();
        let found = under(&doc, somewhere, 1.0);
        let taken = start.elapsed();
        assert!(found.is_some(), "a link is under the pointer");
        println!("2000 links: {taken:?}");
        assert!(taken < std::time::Duration::from_millis(1), "took {taken:?}");
    }
}
