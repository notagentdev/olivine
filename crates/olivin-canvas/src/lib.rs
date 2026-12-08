//! The whiteboard document: JSON Canvas 1.0 (<https://jsoncanvas.org/spec/1.0/>),
//! the open format Obsidian stores `.canvas` files in.
//!
//! Fields this crate does not know are kept in `extra` and written back, so
//! a file edited here stays intact for other tools.

use olivin_core::{Rect, Vec2};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CanvasDoc {
    /// In ascending z-order: later nodes are drawn above earlier ones.
    #[serde(default)]
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub edges: Vec<Edge>,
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
    pub x: i64,
    pub y: i64,
    pub width: i64,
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
}
