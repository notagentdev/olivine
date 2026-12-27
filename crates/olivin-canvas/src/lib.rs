//! The whiteboard document: JSON Canvas 1.0 (<https://jsoncanvas.org/spec/1.0/>),
//! the open format Obsidian stores `.canvas` files in.
//!
//! Fields this crate does not know are kept in `extra` and written back, so
//! a file edited here stays intact for other tools.

mod drawing;
mod extras;
pub mod mindmap;
mod style;

pub use drawing::{Drawing, INK_REACH, Stroke, smooth_points};
pub use extras::{BackgroundStyle, inside};
pub use style::{Dash, Shape, Way};

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use olivin_core::{Rect, Vec2};
use serde::de::{self, Deserializer, Visitor};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The smallest side length a node may have.
pub const MIN_NODE_SIZE: f32 = 40.0;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CanvasDoc {
    /// In ascending z-order: later nodes are drawn above earlier ones.
    #[serde(default)]
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub edges: Vec<Edge>,
    /// SVGs live outside JSON Canvas, but participate in document history.
    #[serde(skip)]
    pub drawings: HashMap<String, Drawing>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeType {
    /// A card with Markdown text: uses `text`.
    Text,
    /// A file of the vault: uses `file` and `subpath`.
    File,
    /// A web page: uses `url`.
    Link,
    /// A frame around other nodes: uses `label`, `background`, `background_style`.
    Group,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    #[serde(deserialize_with = "coord")]
    pub x: i64,
    #[serde(deserialize_with = "coord")]
    pub y: i64,
    #[serde(deserialize_with = "coord")]
    pub width: i64,
    #[serde(deserialize_with = "coord")]
    pub height: i64,
    /// A preset `"1"` to `"6"` (red, orange, yellow, green, cyan, purple) or
    /// a hex colour such as `"#FF0000"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(rename = "type")]
    pub kind: NodeType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Vault path of the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// A heading or block inside the file, starting with `#`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subpath: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    #[serde(default, rename = "backgroundStyle", skip_serializing_if = "Option::is_none")]
    pub background_style: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Node {
    /// The area the node covers, in world units.
    pub fn rect(&self) -> Rect {
        Rect::from_origin_size(
            Vec2::new(self.x as f32, self.y as f32),
            Vec2::new(self.width as f32, self.height as f32),
        )
    }

    /// The preset or hex colour as `0xRRGGBB`; `None` if unset or malformed.
    pub fn color_rgb(&self) -> Option<u32> {
        parse_color(self.color.as_deref())
    }

    fn set_rect(&mut self, rect: Rect) {
        self.x = round(rect.min.x);
        self.y = round(rect.min.y);
        self.width = round(rect.width().max(MIN_NODE_SIZE));
        self.height = round(rect.height().max(MIN_NODE_SIZE));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

/// The shape at one end of an edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum End {
    None,
    Arrow,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Edge {
    pub id: String,
    #[serde(rename = "fromNode")]
    pub from_node: String,
    /// `None`: the side is chosen automatically.
    #[serde(default, rename = "fromSide", skip_serializing_if = "Option::is_none")]
    pub from_side: Option<Side>,
    /// `None` means [`End::None`].
    #[serde(default, rename = "fromEnd", skip_serializing_if = "Option::is_none")]
    pub from_end: Option<End>,
    #[serde(rename = "toNode")]
    pub to_node: String,
    #[serde(default, rename = "toSide", skip_serializing_if = "Option::is_none")]
    pub to_side: Option<Side>,
    /// `None` means [`End::Arrow`].
    #[serde(default, rename = "toEnd", skip_serializing_if = "Option::is_none")]
    pub to_end: Option<End>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Edge {
    /// The preset or hex colour as `0xRRGGBB`; `None` if unset or malformed.
    pub fn color_rgb(&self) -> Option<u32> {
        parse_color(self.color.as_deref())
    }

    /// The shape at the start; the spec default is [`End::None`].
    pub fn start_end(&self) -> End {
        self.from_end.unwrap_or(End::None)
    }

    /// The shape at the end; the spec default is [`End::Arrow`].
    pub fn finish_end(&self) -> End {
        self.to_end.unwrap_or(End::Arrow)
    }
}

impl CanvasDoc {
    /// Parses a `.canvas` file. An empty file is an empty canvas.
    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        if text.trim().is_empty() {
            return Ok(Self::default());
        }
        serde_json::from_str(text)
    }

    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|node| node.id == id)
    }

    /// Adds a text card. Returns its id.
    pub fn add_text_node(&mut self, rect: Rect, text: &str) -> String {
        let mut node = self.new_node(NodeType::Text, rect);
        node.text = Some(text.to_owned());
        let id = node.id.clone();
        self.nodes.push(node);
        id
    }

    /// Adds a card showing a vault file. Returns its id.
    pub fn add_file_node(&mut self, rect: Rect, file: &str) -> String {
        let mut node = self.new_node(NodeType::File, rect);
        node.file = Some(file.to_owned());
        let id = node.id.clone();
        self.nodes.push(node);
        id
    }

    /// Removes the nodes and every edge attached to one of them.
    pub fn remove_nodes(&mut self, ids: &[&str]) {
        for id in ids {
            self.drawings.remove(*id);
        }
        self.nodes.retain(|node| !ids.contains(&node.id.as_str()));
        self.edges.retain(|edge| !ids.contains(&edge.from_node.as_str()) && !ids.contains(&edge.to_node.as_str()));
    }

    /// Moves the nodes by `delta`. A moved group takes along every node that
    /// lies entirely inside it. No node is moved twice.
    pub fn move_nodes(&mut self, ids: &[&str], delta: Vec2) {
        let all = self.with_held(ids);
        self.shift_nodes(&all, delta);
    }

    /// The nodes `ids` and every node that lies in a group among them, in the order of the document.
    pub fn with_held(&self, ids: &[&str]) -> Vec<String> {
        let mut moving: Vec<bool> = self.nodes.iter().map(|node| ids.contains(&node.id.as_str())).collect();
        loop {
            let groups: Vec<Rect> = self
                .nodes
                .iter()
                .zip(&moving)
                .filter(|(node, moves)| **moves && node.kind == NodeType::Group)
                .map(|(node, _)| node.rect())
                .collect();
            let mut grew = false;
            for (node, moves) in self.nodes.iter().zip(moving.iter_mut()) {
                let rect = node.rect();
                if !*moves && groups.iter().any(|group| group.contains(rect.min) && group.contains(rect.max)) {
                    *moves = true;
                    grew = true;
                }
            }
            if !grew {
                break;
            }
        }
        self.nodes.iter().zip(moving).filter(|(_, moves)| *moves).map(|(node, _)| node.id.clone()).collect()
    }

    /// Moves the nodes `ids` and no other: a group leaves behind what lies in it.
    pub fn shift_nodes(&mut self, ids: &[String], delta: Vec2) {
        let (dx, dy) = (round(delta.x), round(delta.y));
        for node in &mut self.nodes {
            if ids.contains(&node.id) {
                node.x = node.x.saturating_add(dx);
                node.y = node.y.saturating_add(dy);
            }
        }
    }

    /// Sets a node's rectangle, enforcing [`MIN_NODE_SIZE`]. False if no such node.
    pub fn resize_node(&mut self, id: &str, rect: Rect) -> bool {
        let Some(node) = self.nodes.iter_mut().find(|node| node.id == id) else {
            return false;
        };
        node.set_rect(rect);
        true
    }

    /// Sets the text of a text node. False if no such node or not a text node.
    pub fn set_text(&mut self, id: &str, text: &str) -> bool {
        let Some(node) = self.nodes.iter_mut().find(|node| node.id == id) else {
            return false;
        };
        if node.kind != NodeType::Text {
            return false;
        }
        node.text = Some(text.to_owned());
        true
    }

    /// Gives every file card and every group background whose file moved its new path. `moves` is (old path, new
    /// path), each from the root of the vault with `/`. The `subpath` of a card stays. Returns how many changed.
    pub fn retarget_files(&mut self, moves: &[(&str, &str)]) -> usize {
        let moved = |path: &str| moves.iter().find(|(from, _)| *from == path).map(|(_, to)| (*to).to_owned());
        let mut changed = 0;
        for node in &mut self.nodes {
            if node.kind == NodeType::File {
                let Some(file) = &node.file else { continue };
                let Some(to) = moved(file) else { continue };
                node.file = Some(to);
                changed += 1;
            } else if let Some(picture) = node.background_picture() {
                let Some(to) = moved(picture) else { continue };
                node.background = Some(to);
                changed += 1;
            }
        }
        changed
    }

    /// Connects two nodes with an arrow. `None` if either does not exist or
    /// they are the same node. Returns the edge id.
    pub fn add_edge(&mut self, from_node: &str, to_node: &str) -> Option<String> {
        if from_node == to_node || self.node(from_node).is_none() || self.node(to_node).is_none() {
            return None;
        }
        let id = self.new_id();
        self.edges.push(Edge {
            id: id.clone(),
            from_node: from_node.to_owned(),
            from_side: None,
            from_end: None,
            to_node: to_node.to_owned(),
            to_side: None,
            to_end: None,
            color: None,
            label: None,
            extra: Map::new(),
        });
        Some(id)
    }

    pub fn remove_edge(&mut self, id: &str) -> bool {
        let before = self.edges.len();
        self.edges.retain(|edge| edge.id != id);
        self.edges.len() != before
    }

    /// Makes the node the topmost among non-group nodes (groups stay below
    /// the nodes they frame).
    pub fn bring_to_front(&mut self, id: &str) -> bool {
        let Some(index) = self.nodes.iter().position(|node| node.id == id) else {
            return false;
        };
        let node = self.nodes.remove(index);
        let group = node.kind == NodeType::Group;
        let position =
            self.nodes.iter().rposition(|other| (other.kind == NodeType::Group) == group).map_or(0, |last| last + 1);
        self.nodes.insert(position, node);
        true
    }

    /// The topmost node containing `point`. A group is only hit where no
    /// other node is.
    pub fn node_at(&self, point: Vec2) -> Option<&Node> {
        // A drawing only near its ink, so the cards behind it stay usable.
        let hit = |node: &&Node| {
            !node.hidden()
                && node.rect().contains(point)
                && self.drawings.get(&node.id).is_none_or(|drawing| drawing.touches(node.rect(), point, INK_REACH))
        };
        let mut cards = self.nodes.iter().rev().filter(|node| node.kind != NodeType::Group);
        let mut groups = self.nodes.iter().rev().filter(|node| node.kind == NodeType::Group);
        cards.find(hit).or_else(|| groups.find(hit))
    }

    /// Ids of the nodes intersecting `rect`, in z-order.
    pub fn nodes_in(&self, rect: Rect) -> Vec<&str> {
        self.nodes
            .iter()
            .filter(|node| !node.hidden() && node.rect().intersects(rect))
            .map(|node| node.id.as_str())
            .collect()
    }

    /// The rectangle enclosing all nodes; `None` for an empty canvas.
    pub fn bounds(&self) -> Option<Rect> {
        self.nodes.iter().filter(|node| !node.hidden()).map(Node::rect).reduce(Rect::union)
    }

    /// Where an edge starts and ends: (from point, from side, to point, to side).
    /// The point is the middle of that side of the node. A side the edge does
    /// not name is chosen so the two nodes face each other. `None` if a node
    /// is missing or hidden.
    pub fn edge_route(&self, edge: &Edge) -> Option<(Vec2, Side, Vec2, Side)> {
        let from = self.node(&edge.from_node)?;
        let to = self.node(&edge.to_node)?;
        if from.hidden() || to.hidden() {
            return None;
        }
        let (from_side, to_side) = match (edge.from_side, edge.to_side) {
            (Some(from), Some(to)) => (from, to),
            (Some(from), None) => (from, opposite(from)),
            (None, Some(to)) => (opposite(to), to),
            (None, None) => facing_sides(from.rect(), to.rect()),
        };
        Some((side_point(from.rect(), from_side), from_side, side_point(to.rect(), to_side), to_side))
    }

    fn new_node(&self, kind: NodeType, rect: Rect) -> Node {
        let mut node = Node {
            id: self.new_id(),
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            color: None,
            kind,
            text: None,
            file: None,
            subpath: None,
            url: None,
            label: None,
            background: None,
            background_style: None,
            extra: Map::new(),
        };
        node.set_rect(rect);
        node
    }

    /// An id of 16 lower-case hex characters that no node or edge uses yet.
    fn new_id(&self) -> String {
        let mut salt = (self.nodes.len() + self.edges.len()) as u64;
        loop {
            let id = fresh_id(salt);
            if self.node(&id).is_none() && !self.edges.iter().any(|edge| edge.id == id) {
                return id;
            }
            salt = salt.wrapping_add(1);
        }
    }
}

/// Undo and redo for a document. Stores whole-document snapshots.
#[derive(Clone, Debug, Default)]
pub struct History {
    // Sibling views can share immutable snapshots, even while one is being edited.
    undo: Vec<Arc<CanvasDoc>>,
    redo: Vec<Arc<CanvasDoc>>,
}

impl History {
    pub fn new() -> Self {
        Self::default()
    }

    /// Call before changing `doc`: remembers its current state and clears redo.
    pub fn record(&mut self, doc: &CanvasDoc) {
        self.undo.push(Arc::new(doc.clone()));
        self.redo.clear();
    }

    /// Puts `doc` back to the last recorded state. False if there is none.
    pub fn undo(&mut self, doc: &mut CanvasDoc) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        self.redo.push(Arc::new(std::mem::replace(doc, Arc::unwrap_or_clone(previous))));
        true
    }

    /// Puts `doc` back as `undo` does, and forgets what was: there is nothing to redo.
    pub fn take_back(&mut self, doc: &mut CanvasDoc) -> bool {
        let back = self.undo(doc);
        if back {
            self.redo.pop();
        }
        back
    }

    pub fn redo(&mut self, doc: &mut CanvasDoc) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(Arc::new(std::mem::replace(doc, Arc::unwrap_or_clone(next))));
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

/// Numbers written as floats (Obsidian does) are rounded to whole units.
fn coord<'de, D: Deserializer<'de>>(deserializer: D) -> Result<i64, D::Error> {
    struct Whole;

    impl Visitor<'_> for Whole {
        type Value = i64;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a whole or fractional number")
        }

        fn visit_i64<E: de::Error>(self, value: i64) -> Result<i64, E> {
            Ok(value)
        }

        fn visit_u64<E: de::Error>(self, value: u64) -> Result<i64, E> {
            Ok(i64::try_from(value).unwrap_or(i64::MAX))
        }

        fn visit_f64<E: de::Error>(self, value: f64) -> Result<i64, E> {
            Ok(value.round() as i64)
        }
    }

    deserializer.deserialize_any(Whole)
}

/// A float world coordinate as a whole canvas unit; NaN and infinity become 0
/// or saturate because `as` does that.
fn round(value: f32) -> i64 {
    value.round() as i64
}

fn fresh_id(salt: u64) -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    format!("{:016x}", mix(salt ^ mix(nanos)))
}

fn mix(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9E37_79B9_7F4A_7C15);
    value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^ (value >> 31)
}

fn opposite(side: Side) -> Side {
    match side {
        Side::Top => Side::Bottom,
        Side::Right => Side::Left,
        Side::Bottom => Side::Top,
        Side::Left => Side::Right,
    }
}

/// The sides of two nodes that face each other.
fn facing_sides(from: Rect, to: Rect) -> (Side, Side) {
    let delta = to.center() - from.center();
    if delta.x.abs() >= delta.y.abs() {
        if delta.x >= 0.0 { (Side::Right, Side::Left) } else { (Side::Left, Side::Right) }
    } else if delta.y >= 0.0 {
        (Side::Bottom, Side::Top)
    } else {
        (Side::Top, Side::Bottom)
    }
}

/// The middle of `side` of `rect`.
fn side_point(rect: Rect, side: Side) -> Vec2 {
    match side {
        Side::Top => Vec2::new(rect.center().x, rect.min.y),
        Side::Right => Vec2::new(rect.max.x, rect.center().y),
        Side::Bottom => Vec2::new(rect.center().x, rect.max.y),
        Side::Left => Vec2::new(rect.min.x, rect.center().y),
    }
}

/// Obsidian's preset colours, then `#RGB` and `#RRGGBB` in any case.
fn parse_color(color: Option<&str>) -> Option<u32> {
    const PRESETS: [u32; 6] = [0xFB464C, 0xE9973F, 0xE0DE71, 0x44CF6E, 0x53DFDD, 0xA882FF];
    let color = color?.trim();
    if let Some(index) = ["1", "2", "3", "4", "5", "6"].iter().position(|preset| *preset == color) {
        return PRESETS.get(index).copied();
    }
    let digits: Vec<u32> = color.strip_prefix('#')?.chars().map(|c| c.to_digit(16)).collect::<Option<_>>()?;
    match digits.len() {
        3 => {
            let wide = |index: usize| digits.get(index).copied().unwrap_or(0) * 17;
            Some(wide(0) << 16 | wide(1) << 8 | wide(2))
        }
        6 => Some(digits.iter().fold(0, |value, digit| value << 4 | digit)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r##"{
        "nodes": [
            {"id":"g","x":-40,"y":-40,"width":600,"height":300,"type":"group","label":"Ideas"},
            {"id":"a","x":0,"y":0,"width":250,"height":60,"color":"4","type":"text","text":"# Hello"},
            {"id":"b","x":300,"y":0,"width":250,"height":160,"type":"file","file":"notes/a.md","subpath":"#Top","styleAttributes":{"shape":"pill"}},
            {"id":"c","x":0,"y":200,"width":250,"height":60,"type":"link","url":"https://jsoncanvas.org"}
        ],
        "edges": [
            {"id":"e","fromNode":"a","fromSide":"right","toNode":"b","toSide":"left","toEnd":"none","label":"see","color":"#ff0000"}
        ],
        "metadata": {"version": "1.0-1.0"}
    }"##;

    #[test]
    fn reads_all_node_types_and_keeps_unknown_fields() {
        let doc = CanvasDoc::from_json(SAMPLE).unwrap();
        assert_eq!(doc.nodes.len(), 4);
        assert_eq!(doc.nodes[0].kind, NodeType::Group);
        assert_eq!(doc.nodes[1].text.as_deref(), Some("# Hello"));
        assert_eq!(doc.nodes[1].color.as_deref(), Some("4"));
        assert_eq!(doc.node("b").unwrap().subpath.as_deref(), Some("#Top"));
        assert_eq!(doc.node("b").unwrap().rect().max, Vec2::new(550.0, 160.0));
        assert_eq!(doc.edges[0].from_side, Some(Side::Right));
        assert_eq!(doc.edges[0].to_end, Some(End::None));
        assert_eq!(doc.edges[0].from_end, None);

        let original: Value = serde_json::from_str(SAMPLE).unwrap();
        let written: Value = serde_json::from_str(&doc.to_json().unwrap()).unwrap();
        assert_eq!(written, original, "a load and save changes nothing");
    }

    #[test]
    fn empty_inputs_are_empty_canvases() {
        assert_eq!(CanvasDoc::from_json("").unwrap(), CanvasDoc::default());
        assert_eq!(CanvasDoc::from_json("{}").unwrap(), CanvasDoc::default());
        assert!(CanvasDoc::from_json("{\"nodes\": 3}").is_err());
    }

    const OBSIDIAN: &str = r##"{
        "nodes": [
            {"id":"0f4a1b2c3d4e5f60","type":"group","x":-80,"y":-220,"width":900,"height":720,
             "label":"Project","background":"#0f0f0f","backgroundStyle":"cover",
             "obsidian":{"groupStyle":"frame"}},
            {"id":"1a2b3c4d5e6f7081","type":"text","x":0,"y":-180,"width":320,"height":120,
             "text":"# Chapter one\nSome **Markdown**.","color":"2","styleAttributes":{"border":"solid"}},
            {"id":"2b3c4d5e6f708192","type":"file","x":380,"y":-180,"width":420,"height":300,
             "file":"Projects/Plan.md","subpath":"#Milestones","color":"#53DFDD"},
            {"id":"3c4d5e6f708192a3","type":"link","x":0,"y":40,"width":320,"height":120,
             "url":"https://jsoncanvas.org/spec/1.0/"},
            {"id":"4d5e6f708192a3b4","type":"text","x":380,"y":180,"width":420,"height":200,
             "text":"- [ ] ship it","color":"1"}
        ],
        "edges": [
            {"id":"5e6f708192a3b4c5","fromNode":"1a2b3c4d5e6f7081","fromSide":"right",
             "toNode":"2b3c4d5e6f708192","toSide":"left","label":"led to","color":"3"},
            {"id":"6f708192a3b4c5d6","fromNode":"2b3c4d5e6f708192","toNode":"4d5e6f708192a3b4",
             "label":"needs","color":"#FF8800","fromEnd":"none","toEnd":"arrow"},
            {"id":"708192a3b4c5d6e7","fromNode":"3c4d5e6f708192a3","toNode":"1a2b3c4d5e6f7081"}
        ],
        "metadata": {"version":"1.0-1.0","name":"Project board"},
        "extraFlag": true
    }"##;

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect::from_origin_size(Vec2::new(x, y), Vec2::new(width, height))
    }

    fn push(doc: &mut CanvasDoc, id: &str, kind: NodeType, area: Rect) -> String {
        let mut node = doc.new_node(kind, area);
        node.id = id.to_owned();
        doc.nodes.push(node);
        id.to_owned()
    }

    fn ids(doc: &CanvasDoc) -> Vec<&str> {
        doc.nodes.iter().map(|node| node.id.as_str()).collect()
    }

    #[test]
    fn add_text_node_creates_a_card() {
        let mut doc = CanvasDoc::default();
        let id = doc.add_text_node(rect(10.0, 20.0, 200.0, 100.0), "# Hi");
        assert_eq!(id.len(), 16);
        let node = doc.node(&id).unwrap();
        assert_eq!(node.kind, NodeType::Text);
        assert_eq!(node.text.as_deref(), Some("# Hi"));
        assert_eq!((node.x, node.y, node.width, node.height), (10, 20, 200, 100));
    }

    #[test]
    fn add_file_node_creates_a_card_that_respects_the_minimum_size() {
        let mut doc = CanvasDoc::default();
        let id = doc.add_file_node(rect(0.0, 0.0, 1.0, 1.0), "notes/a.md");
        let node = doc.node(&id).unwrap();
        assert_eq!(node.kind, NodeType::File);
        assert_eq!(node.file.as_deref(), Some("notes/a.md"));
        assert_eq!((node.width, node.height), (40, 40));
    }

    #[test]
    fn remove_nodes_drops_attached_edges_and_keeps_others() {
        let mut doc = CanvasDoc::default();
        for id in ["a", "b", "c"] {
            push(&mut doc, id, NodeType::Text, rect(0.0, 0.0, 100.0, 60.0));
        }
        doc.add_edge("a", "b").unwrap();
        doc.add_edge("b", "c").unwrap();
        doc.remove_nodes(&["a"]);
        assert_eq!(ids(&doc), vec!["b", "c"]);
        assert_eq!(doc.edges.len(), 1);
        assert_eq!((doc.edges[0].from_node.as_str(), doc.edges[0].to_node.as_str()), ("b", "c"));
        doc.remove_nodes(&["missing"]);
        assert_eq!(doc.edges.len(), 1);
    }

    #[test]
    fn move_nodes_moves_only_the_selection() {
        let mut doc = CanvasDoc::default();
        push(&mut doc, "a", NodeType::Text, rect(0.0, 0.0, 100.0, 60.0));
        push(&mut doc, "b", NodeType::Text, rect(200.0, 0.0, 100.0, 60.0));
        doc.move_nodes(&["a"], Vec2::new(10.0, 20.0));
        assert_eq!((doc.node("a").unwrap().x, doc.node("a").unwrap().y), (10, 20));
        assert_eq!((doc.node("b").unwrap().x, doc.node("b").unwrap().y), (200, 0));
        doc.move_nodes(&["missing"], Vec2::new(5.0, 5.0));
        assert_eq!((doc.node("a").unwrap().x, doc.node("b").unwrap().x), (10, 200));
    }

    #[test]
    fn a_moved_group_takes_contained_nodes_but_not_overlapping_ones() {
        let mut doc = CanvasDoc::default();
        push(&mut doc, "g", NodeType::Group, rect(0.0, 0.0, 400.0, 300.0));
        push(&mut doc, "in", NodeType::Text, rect(50.0, 50.0, 100.0, 60.0));
        push(&mut doc, "edge", NodeType::Text, rect(350.0, 250.0, 100.0, 100.0));
        push(&mut doc, "out", NodeType::Text, rect(600.0, 0.0, 100.0, 60.0));
        doc.move_nodes(&["g"], Vec2::new(10.0, 0.0));
        assert_eq!(doc.node("in").unwrap().x, 60);
        assert_eq!(doc.node("edge").unwrap().x, 350);
        assert_eq!(doc.node("out").unwrap().x, 600);
        assert_eq!(doc.node("g").unwrap().x, 10);
    }

    #[test]
    fn a_node_selected_with_its_group_moves_once() {
        let mut doc = CanvasDoc::default();
        push(&mut doc, "g", NodeType::Group, rect(0.0, 0.0, 400.0, 300.0));
        push(&mut doc, "a", NodeType::Text, rect(50.0, 50.0, 100.0, 60.0));
        assert_eq!(doc.with_held(&["g"]).len(), doc.with_held(&["g", "a"]).len());
        doc.move_nodes(&["g", "a"], Vec2::new(10.0, 20.0));
        assert_eq!((doc.node("a").unwrap().x, doc.node("a").unwrap().y), (60, 70));
    }

    #[test]
    fn resize_node_enforces_the_minimum_size() {
        let mut doc = CanvasDoc::default();
        push(&mut doc, "a", NodeType::Text, rect(0.0, 0.0, 100.0, 100.0));
        assert!(doc.resize_node("a", rect(10.0, 10.0, 200.0, 150.0)));
        assert_eq!(doc.node("a").unwrap().rect(), rect(10.0, 10.0, 200.0, 150.0));
        assert!(doc.resize_node("a", rect(10.0, 10.0, 1.0, 1.0)));
        assert_eq!(doc.node("a").unwrap().rect(), rect(10.0, 10.0, MIN_NODE_SIZE, MIN_NODE_SIZE));
        assert!(!doc.resize_node("missing", rect(0.0, 0.0, 100.0, 100.0)));
    }

    #[test]
    fn set_text_writes_text_nodes_only() {
        let mut doc = CanvasDoc::default();
        push(&mut doc, "t", NodeType::Text, rect(0.0, 0.0, 100.0, 60.0));
        push(&mut doc, "f", NodeType::File, rect(0.0, 100.0, 100.0, 60.0));
        assert!(doc.set_text("t", "new"));
        assert_eq!(doc.node("t").unwrap().text.as_deref(), Some("new"));
        assert!(!doc.set_text("f", "new"));
        assert_eq!(doc.node("f").unwrap().text, None);
        assert!(!doc.set_text("missing", "new"));
    }

    #[test]
    fn add_edge_needs_two_different_existing_nodes() {
        let mut doc = CanvasDoc::default();
        push(&mut doc, "a", NodeType::Text, rect(0.0, 0.0, 100.0, 60.0));
        push(&mut doc, "b", NodeType::Text, rect(200.0, 0.0, 100.0, 60.0));
        let id = doc.add_edge("a", "b").unwrap();
        assert_eq!(doc.edges.len(), 1);
        assert_eq!(doc.edges[0].id, id);
        assert_eq!((doc.edges[0].from_node.as_str(), doc.edges[0].to_node.as_str()), ("a", "b"));
        assert_eq!(doc.edges[0].start_end(), End::None);
        assert_eq!(doc.edges[0].finish_end(), End::Arrow);
        assert!(doc.add_edge("a", "a").is_none());
        assert!(doc.add_edge("a", "missing").is_none());
        assert!(doc.add_edge("missing", "a").is_none());
        assert_eq!(doc.edges.len(), 1);
    }

    #[test]
    fn remove_edge_reports_whether_it_found_one() {
        let mut doc = CanvasDoc::default();
        push(&mut doc, "a", NodeType::Text, rect(0.0, 0.0, 100.0, 60.0));
        push(&mut doc, "b", NodeType::Text, rect(200.0, 0.0, 100.0, 60.0));
        let id = doc.add_edge("a", "b").unwrap();
        assert!(doc.remove_edge(&id));
        assert!(doc.edges.is_empty());
        assert!(!doc.remove_edge(&id));
    }

    #[test]
    fn bring_to_front_keeps_groups_below_cards() {
        let mut doc = CanvasDoc::default();
        push(&mut doc, "g", NodeType::Group, rect(-10.0, -10.0, 500.0, 500.0));
        push(&mut doc, "a", NodeType::Text, rect(0.0, 0.0, 100.0, 60.0));
        push(&mut doc, "b", NodeType::Text, rect(200.0, 0.0, 100.0, 60.0));
        assert!(doc.bring_to_front("a"));
        assert_eq!(ids(&doc), vec!["g", "b", "a"]);
        assert!(doc.bring_to_front("g"));
        assert_eq!(ids(&doc), vec!["g", "b", "a"]);
        assert!(!doc.bring_to_front("missing"));
    }

    #[test]
    fn a_step_taken_back_leaves_nothing_to_redo() {
        let (mut doc, mut history) = (CanvasDoc::default(), History::new());
        history.record(&doc);
        doc.add_text_node(rect(0.0, 0.0, 100.0, 100.0), "");
        assert!(history.take_back(&mut doc) && doc.nodes.is_empty());
        assert!(!history.can_undo() && !history.can_redo() && !history.take_back(&mut doc));
    }

    #[test]
    fn node_at_finds_the_topmost_card_and_groups_only_between_cards() {
        let mut doc = CanvasDoc::default();
        push(&mut doc, "g", NodeType::Group, rect(0.0, 0.0, 400.0, 400.0));
        push(&mut doc, "a", NodeType::Text, rect(0.0, 0.0, 100.0, 100.0));
        push(&mut doc, "b", NodeType::Text, rect(50.0, 50.0, 100.0, 100.0));
        assert_eq!(doc.node_at(Vec2::new(60.0, 60.0)).unwrap().id, "b");
        assert_eq!(doc.node_at(Vec2::new(20.0, 20.0)).unwrap().id, "a");
        assert_eq!(doc.node_at(Vec2::new(300.0, 300.0)).unwrap().id, "g");
        assert!(doc.node_at(Vec2::new(-10.0, -10.0)).is_none());
    }

    #[test]
    fn nodes_in_lists_intersecting_nodes_in_z_order() {
        let mut doc = CanvasDoc::default();
        push(&mut doc, "a", NodeType::Text, rect(0.0, 0.0, 100.0, 100.0));
        push(&mut doc, "b", NodeType::Text, rect(50.0, 50.0, 100.0, 100.0));
        push(&mut doc, "c", NodeType::Text, rect(300.0, 300.0, 100.0, 100.0));
        assert_eq!(doc.nodes_in(rect(-10.0, -10.0, 30.0, 30.0)), vec!["a"]);
        assert_eq!(doc.nodes_in(rect(0.0, 0.0, 200.0, 200.0)), vec!["a", "b"]);
        assert_eq!(doc.nodes_in(rect(1000.0, 1000.0, 10.0, 10.0)), Vec::<&str>::new());
    }

    #[test]
    fn bounds_encloses_every_node() {
        let mut doc = CanvasDoc::default();
        assert!(doc.bounds().is_none());
        push(&mut doc, "a", NodeType::Text, rect(0.0, 0.0, 100.0, 60.0));
        push(&mut doc, "b", NodeType::Text, rect(200.0, 100.0, 50.0, 50.0));
        assert_eq!(doc.bounds(), Some(rect(0.0, 0.0, 250.0, 150.0)));
    }

    #[test]
    fn edge_route_uses_named_sides() {
        let mut doc = CanvasDoc::default();
        push(&mut doc, "a", NodeType::Text, rect(0.0, 0.0, 100.0, 60.0));
        push(&mut doc, "b", NodeType::Text, rect(300.0, 0.0, 100.0, 60.0));
        doc.add_edge("a", "b").unwrap();
        doc.edges[0].from_side = Some(Side::Right);
        doc.edges[0].to_side = Some(Side::Left);
        let route = doc.edge_route(&doc.edges[0]).unwrap();
        assert_eq!(route, (Vec2::new(100.0, 30.0), Side::Right, Vec2::new(300.0, 30.0), Side::Left));
    }

    #[test]
    fn edge_route_chooses_sides_that_face_each_other() {
        let mut doc = CanvasDoc::default();
        push(&mut doc, "a", NodeType::Text, rect(0.0, 0.0, 100.0, 60.0));
        push(&mut doc, "b", NodeType::Text, rect(300.0, 0.0, 100.0, 60.0));
        doc.add_edge("a", "b").unwrap();
        let right = doc.edge_route(&doc.edges[0]).unwrap();
        assert_eq!(right, (Vec2::new(100.0, 30.0), Side::Right, Vec2::new(300.0, 30.0), Side::Left));

        if let Some(b) = doc.nodes.iter_mut().find(|node| node.id == "b") {
            b.x = -300;
            b.y = 0;
        }
        let left = doc.edge_route(&doc.edges[0]).unwrap();
        assert_eq!(left, (Vec2::new(0.0, 30.0), Side::Left, Vec2::new(-200.0, 30.0), Side::Right));

        if let Some(b) = doc.nodes.iter_mut().find(|node| node.id == "b") {
            b.x = 0;
            b.y = 300;
        }
        let below = doc.edge_route(&doc.edges[0]).unwrap();
        assert_eq!(below, (Vec2::new(50.0, 60.0), Side::Bottom, Vec2::new(50.0, 300.0), Side::Top));

        if let Some(b) = doc.nodes.iter_mut().find(|node| node.id == "b") {
            b.x = 0;
            b.y = -300;
        }
        let above = doc.edge_route(&doc.edges[0]).unwrap();
        assert_eq!(above, (Vec2::new(50.0, 0.0), Side::Top, Vec2::new(50.0, -240.0), Side::Bottom));
    }

    #[test]
    fn edge_route_with_one_named_side_faces_it() {
        let mut doc = CanvasDoc::default();
        push(&mut doc, "a", NodeType::Text, rect(0.0, 0.0, 100.0, 60.0));
        push(&mut doc, "b", NodeType::Text, rect(0.0, 300.0, 100.0, 60.0));
        doc.add_edge("a", "b").unwrap();
        doc.edges[0].to_side = Some(Side::Top);
        let route = doc.edge_route(&doc.edges[0]).unwrap();
        assert_eq!(route.1, Side::Bottom);
        assert_eq!(route.3, Side::Top);
        doc.edges[0].to_side = None;
        doc.edges[0].from_side = Some(Side::Right);
        let route = doc.edge_route(&doc.edges[0]).unwrap();
        assert_eq!(route.1, Side::Right);
        assert_eq!(route.3, Side::Left);
        for (from, to) in [(Side::Bottom, Side::Top), (Side::Left, Side::Right)] {
            doc.edges[0].from_side = Some(from);
            assert_eq!(doc.edge_route(&doc.edges[0]).unwrap().3, to);
        }
    }

    #[test]
    fn non_numeric_coordinates_explain_the_expected_type() {
        let error = CanvasDoc::from_json(r#"{"nodes":[{"id":"a","type":"text","x":false}]}"#).unwrap_err();
        assert!(error.to_string().contains("a whole or fractional number"));
    }

    #[test]
    fn edge_route_without_both_nodes_is_none() {
        let mut doc = CanvasDoc::default();
        push(&mut doc, "a", NodeType::Text, rect(0.0, 0.0, 100.0, 60.0));
        push(&mut doc, "b", NodeType::Text, rect(300.0, 0.0, 100.0, 60.0));
        doc.add_edge("a", "b").unwrap();
        let mut edge = doc.edges[0].clone();
        edge.to_node = "gone".to_owned();
        assert!(doc.edge_route(&edge).is_none());
        edge.to_node = "b".to_owned();
        edge.from_node = "gone".to_owned();
        assert!(doc.edge_route(&edge).is_none());
    }

    #[test]
    fn colours_parse_presets_and_hex() {
        let mut doc = CanvasDoc::default();
        push(&mut doc, "n", NodeType::Text, rect(0.0, 0.0, 100.0, 60.0));
        let mut node = doc.node("n").unwrap().clone();
        for (preset, value) in
            [("1", 0xFB464C_u32), ("2", 0xE9973F), ("3", 0xE0DE71), ("4", 0x44CF6E), ("5", 0x53DFDD), ("6", 0xA882FF)]
        {
            node.color = Some(preset.to_owned());
            assert_eq!(node.color_rgb(), Some(value));
        }
        for (hex, value) in [("#f00", 0xFF0000_u32), ("#0F0", 0x00FF00), ("#53dfdd", 0x53DFDD), ("#FF8800", 0xFF8800)] {
            node.color = Some(hex.to_owned());
            assert_eq!(node.color_rgb(), Some(value));
        }
        for malformed in ["#12345", "#GG0000", "7", "red", "", "#"] {
            node.color = Some(malformed.to_owned());
            assert_eq!(node.color_rgb(), None, "{malformed}");
        }
        node.color = None;
        assert_eq!(node.color_rgb(), None);

        let mut edge = Edge {
            id: "e".to_owned(),
            from_node: "a".to_owned(),
            from_side: None,
            from_end: None,
            to_node: "b".to_owned(),
            to_side: None,
            to_end: None,
            color: Some("#0f0".to_owned()),
            label: None,
            extra: Map::new(),
        };
        assert_eq!(edge.color_rgb(), Some(0x00FF00));
        edge.color = Some("6".to_owned());
        assert_eq!(edge.color_rgb(), Some(0xA882FF));
        edge.color = None;
        assert_eq!(edge.color_rgb(), None);
    }

    #[test]
    fn edge_ends_default_like_the_spec() {
        let mut edge = Edge {
            id: "e".to_owned(),
            from_node: "a".to_owned(),
            from_side: None,
            from_end: None,
            to_node: "b".to_owned(),
            to_side: None,
            to_end: None,
            color: None,
            label: None,
            extra: Map::new(),
        };
        assert_eq!(edge.start_end(), End::None);
        assert_eq!(edge.finish_end(), End::Arrow);
        edge.from_end = Some(End::Arrow);
        edge.to_end = Some(End::None);
        assert_eq!(edge.start_end(), End::Arrow);
        assert_eq!(edge.finish_end(), End::None);
    }

    #[test]
    fn float_coordinates_load_rounded_and_write_as_integers() {
        let text = r##"{"nodes":[{"id":"a","x":12.0,"y":12.6,"width":99.5,"height":20.5,"type":"text","text":"hi"}]}"##;
        let doc = CanvasDoc::from_json(text).unwrap();
        let node = doc.node("a").unwrap();
        assert_eq!((node.x, node.y, node.width, node.height), (12, 13, 100, 21));
        let written = doc.to_json().unwrap();
        assert!(written.contains("\"x\": 12,"), "{written}");
        assert!(written.contains("\"y\": 13,"), "{written}");
        let value: Value = serde_json::from_str(&written).unwrap();
        assert_eq!(value["nodes"][0]["width"], Value::from(100));
    }

    #[test]
    fn an_obsidian_canvas_survives_load_and_save() {
        let doc = CanvasDoc::from_json(OBSIDIAN).unwrap();
        assert_eq!(doc.nodes.len(), 5);
        assert_eq!(doc.edges.len(), 3);
        assert_eq!(doc.node("2b3c4d5e6f708192").unwrap().subpath.as_deref(), Some("#Milestones"));
        assert_eq!(doc.node("0f4a1b2c3d4e5f60").unwrap().label.as_deref(), Some("Project"));
        let written = doc.to_json().unwrap();
        assert_eq!(CanvasDoc::from_json(&written).unwrap(), doc);
        let original: Value = serde_json::from_str(OBSIDIAN).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&written).unwrap(), original);
    }

    #[test]
    fn editing_one_node_leaves_the_rest_of_an_obsidian_canvas_intact() {
        let original: Value = serde_json::from_str(OBSIDIAN).unwrap();
        let mut doc = CanvasDoc::from_json(OBSIDIAN).unwrap();
        assert!(doc.set_text("1a2b3c4d5e6f7081", "changed"));
        let written: Value = serde_json::from_str(&doc.to_json().unwrap()).unwrap();
        let edited = doc.nodes.iter().position(|node| node.id == "1a2b3c4d5e6f7081").unwrap();
        assert_eq!(written["nodes"][edited]["text"], Value::from("changed"));
        let before = original["nodes"].as_array().unwrap();
        let after = written["nodes"].as_array().unwrap();
        assert_eq!(before.len(), after.len());
        for (index, (before, after)) in before.iter().zip(after).enumerate() {
            if index != edited {
                assert_eq!(before, after, "node {index} changed");
            }
        }
        assert_eq!(written["edges"], original["edges"]);
        assert_eq!(written["metadata"], original["metadata"]);
        assert_eq!(written["extraFlag"], original["extraFlag"]);
    }

    #[test]
    fn unknown_fields_survive_edits_of_other_nodes() {
        let mut doc = CanvasDoc::from_json(SAMPLE).unwrap();
        let before = doc.node("b").unwrap().extra.clone();
        doc.move_nodes(&["a"], Vec2::new(5.0, 5.0));
        assert!(doc.bring_to_front("c"));
        assert!(doc.set_text("a", "changed"));
        doc.remove_nodes(&["c"]);
        assert_eq!(doc.node("b").unwrap().extra, before);
        assert!(doc.extra.contains_key("metadata"));
    }

    #[test]
    fn copied_history_can_undo_without_mutating_the_other_view() {
        let mut history = History::new();
        let mut doc = CanvasDoc::default();
        history.record(&doc);
        doc.add_text_node(rect(0., 0., 120., 60.), "one");
        let (mut second, mut other) = (history.clone(), doc.clone());
        assert!(second.undo(&mut other));
        assert!(other.nodes.is_empty());
        assert_eq!(doc.nodes.len(), 1);
        assert!(history.can_undo());
        assert!(!history.can_redo());
        assert!(second.redo(&mut other));
        assert_eq!(doc, other);
    }

    #[test]
    fn undo_and_redo_walk_the_history() {
        let mut history = History::new();
        let mut doc = CanvasDoc::default();
        assert!(!history.can_undo() && !history.can_redo());
        assert!(!history.undo(&mut doc));
        assert!(!history.redo(&mut doc));

        history.record(&doc);
        doc.add_text_node(rect(0.0, 0.0, 100.0, 60.0), "one");
        history.record(&doc);
        doc.add_text_node(rect(0.0, 100.0, 100.0, 60.0), "two");

        assert!(history.can_undo() && !history.can_redo());
        assert!(history.undo(&mut doc));
        assert_eq!(doc.nodes.len(), 1);
        assert!(history.undo(&mut doc));
        assert!(doc.nodes.is_empty());
        assert!(!history.undo(&mut doc));
        assert!(!history.can_undo() && history.can_redo());
        assert!(history.redo(&mut doc));
        assert_eq!(doc.nodes.len(), 1);
        assert!(history.redo(&mut doc));
        assert_eq!(doc.nodes.len(), 2);
        assert!(!history.redo(&mut doc));
    }

    #[test]
    fn a_new_record_clears_redo() {
        let mut history = History::default();
        let mut doc = CanvasDoc::default();
        history.record(&doc);
        doc.add_text_node(rect(0.0, 0.0, 100.0, 60.0), "one");
        assert!(history.undo(&mut doc));
        assert!(history.can_redo());
        history.record(&doc);
        assert!(!history.can_redo());
    }

    #[test]
    fn history_keeps_every_step() {
        let mut history = History::new();
        let mut doc = CanvasDoc::default();
        for _ in 0..150 {
            history.record(&doc);
            doc.add_text_node(rect(0.0, 0.0, 100.0, 60.0), "card");
        }
        let mut undone = 0;
        while history.undo(&mut doc) {
            undone += 1;
        }
        assert_eq!(undone, 150);
        assert!(doc.nodes.is_empty());
    }

    #[test]
    fn a_thousand_generated_ids_are_unique_and_lower_hex() {
        let mut doc = CanvasDoc::default();
        let generated: Vec<String> =
            (0..1000).map(|_| doc.add_text_node(rect(0.0, 0.0, 100.0, 60.0), "card")).collect();
        let unique: std::collections::HashSet<&String> = generated.iter().collect();
        assert_eq!(unique.len(), generated.len());
        assert!(
            unique
                .iter()
                .all(|id| id.len() == 16 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
        );
    }

    #[test]
    fn new_edges_get_ids_of_their_own() {
        let mut doc = CanvasDoc::default();
        push(&mut doc, "a", NodeType::Text, rect(0.0, 0.0, 100.0, 60.0));
        push(&mut doc, "b", NodeType::Text, rect(200.0, 0.0, 100.0, 60.0));
        let first = doc.add_edge("a", "b").unwrap();
        let second = doc.add_edge("b", "a").unwrap();
        assert_ne!(first, second);
        assert_eq!(first.len(), 16);
        assert!(doc.node(&first).is_none());
    }

    #[test]
    fn retarget_files_moves_a_file_card_and_keeps_the_rest() {
        let mut doc = CanvasDoc::from_json(SAMPLE).unwrap();
        let before: Value = serde_json::from_str(SAMPLE).unwrap();

        assert_eq!(doc.retarget_files(&[("notes/a.md", "notes/b.md")]), 1);
        let card = doc.node("b").expect("the card");
        assert_eq!(card.file.as_deref(), Some("notes/b.md"));
        assert_eq!(card.subpath.as_deref(), Some("#Top"), "the subpath stays");

        let mut expected = before;
        expected["nodes"][2]["file"] = Value::from("notes/b.md");
        assert_eq!(
            serde_json::from_str::<Value>(&doc.to_json().unwrap()).unwrap(),
            expected,
            "only the file of the card changed"
        );
        assert_eq!(doc.retarget_files(&[("notes/c.md", "notes/d.md")]), 0, "no file card of that file");
    }

    #[test]
    fn retarget_files_changes_every_card_below_a_folder() {
        let mut doc = CanvasDoc::from_json(
            r##"{"nodes":[
                {"id":"a","x":0,"y":0,"width":100,"height":60,"type":"file","file":"notes/a.md","subpath":"#One"},
                {"id":"b","x":0,"y":0,"width":100,"height":60,"type":"file","file":"notes/deep/b.md"},
                {"id":"c","x":0,"y":0,"width":100,"height":60,"type":"file","file":"other/a.md"},
                {"id":"d","x":0,"y":0,"width":100,"height":60,"type":"file","file":"notes/a.png"}
            ]}"##,
        )
        .unwrap();

        // The folder `notes` moved to `archive`, given as the files it holds.
        let moves = [("notes/a.md", "archive/a.md"), ("notes/deep/b.md", "archive/deep/b.md")];
        assert_eq!(doc.retarget_files(&moves), 2);
        assert_eq!(doc.node("a").and_then(|card| card.file.as_deref()), Some("archive/a.md"));
        assert_eq!(doc.node("a").and_then(|card| card.subpath.as_deref()), Some("#One"));
        assert_eq!(doc.node("b").and_then(|card| card.file.as_deref()), Some("archive/deep/b.md"));
        assert_eq!(doc.node("c").and_then(|card| card.file.as_deref()), Some("other/a.md"), "another folder");
        assert_eq!(doc.node("d").and_then(|card| card.file.as_deref()), Some("notes/a.png"), "a file below");
    }

    #[test]
    fn retarget_files_moves_the_background_picture_of_a_group() {
        let mut doc = CanvasDoc::from_json(
            r##"{"nodes":[
                {"id":"a","x":0,"y":0,"width":400,"height":300,"type":"group","label":"Frame",
                 "background":"pictures/one.png","backgroundStyle":"cover"},
                {"id":"b","x":0,"y":0,"width":400,"height":300,"type":"group","label":"Plain"}
            ]}"##,
        )
        .unwrap();

        assert_eq!(doc.retarget_files(&[("pictures/one.png", "images/one.png")]), 1);
        let group = doc.node("a").expect("the group");
        assert_eq!(group.background.as_deref(), Some("images/one.png"));
        assert_eq!(group.background_style(), BackgroundStyle::Cover, "the style stays");
        assert_eq!(doc.node("b").and_then(|group| group.background.as_deref()), None, "a group without one");
    }
}
