//! How a card and a link look beyond JSON Canvas 1.0: the shape of a card, the stroke and the way of a link.
//!
//! The names and values are those of the field `styleAttributes` that the Obsidian plugin Advanced Canvas writes, so
//! that a board looks the same there. An app that does not know the field shows a plain card and a plain link.

use serde_json::{Map, Value};

use crate::{CanvasDoc, Edge, Node, NodeType};

const FIELD: &str = "styleAttributes";
/// A card inside a folded branch of a mind map.
const HIDDEN: &str = "olivinHidden";

/// The shape of a text card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Shape {
    /// A rectangle with round corners: the plain card.
    #[default]
    Card,
    Pill,
    Ellipse,
    Diamond,
    Parallelogram,
    Process,
    Document,
    Database,
}

impl Shape {
    pub const ALL: [Shape; 8] = [
        Shape::Card,
        Shape::Pill,
        Shape::Ellipse,
        Shape::Diamond,
        Shape::Parallelogram,
        Shape::Process,
        Shape::Document,
        Shape::Database,
    ];

    /// The name people read.
    pub fn name(self) -> &'static str {
        match self {
            Shape::Card => "Rectangle",
            Shape::Pill => "Pill",
            Shape::Ellipse => "Ellipse",
            Shape::Diamond => "Diamond",
            Shape::Parallelogram => "Parallelogram",
            Shape::Process => "Process",
            Shape::Document => "Document",
            Shape::Database => "Database",
        }
    }

    fn value(self) -> Option<&'static str> {
        Some(match self {
            Shape::Card => return None,
            Shape::Pill => "pill",
            Shape::Ellipse => "circle",
            Shape::Diamond => "diamond",
            Shape::Parallelogram => "parallelogram",
            Shape::Process => "predefined-process",
            Shape::Document => "document",
            Shape::Database => "database",
        })
    }
}

/// The stroke of a link.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Dash {
    #[default]
    Solid,
    Dotted,
    Short,
    Long,
}

impl Dash {
    pub const ALL: [Dash; 4] = [Dash::Solid, Dash::Dotted, Dash::Short, Dash::Long];

    fn value(self) -> Option<&'static str> {
        match self {
            Dash::Solid => None,
            Dash::Dotted => Some("dotted"),
            Dash::Short => Some("short-dashed"),
            Dash::Long => Some("long-dashed"),
        }
    }
}

/// The way a link takes between its two cards.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Way {
    #[default]
    Curved,
    Straight,
    /// Only horizontal and vertical pieces.
    Square,
}

impl Way {
    pub const ALL: [Way; 3] = [Way::Curved, Way::Straight, Way::Square];

    fn value(self) -> Option<&'static str> {
        match self {
            Way::Curved => None,
            Way::Straight => Some("direct"),
            Way::Square => Some("square"),
        }
    }
}

fn read<'a>(extra: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    extra.get(FIELD)?.get(key)?.as_str()
}

/// Writes one attribute and keeps the others; an object that gets empty goes. False when nothing changed.
fn write(extra: &mut Map<String, Value>, key: &str, value: Option<&str>) -> bool {
    if read(extra, key) == value {
        return false;
    }
    let mut all = match extra.remove(FIELD) {
        Some(Value::Object(all)) => all,
        _ => Map::new(),
    };
    match value {
        Some(value) => all.insert(key.to_owned(), value.into()),
        None => all.remove(key),
    };
    if !all.is_empty() {
        extra.insert(FIELD.to_owned(), Value::Object(all));
    }
    true
}

impl Node {
    /// Only a text card has a shape; a value this version does not know is the plain card.
    pub fn shape(&self) -> Shape {
        if self.kind != NodeType::Text {
            return Shape::Card;
        }
        let value = read(&self.extra, "shape");
        Shape::ALL.into_iter().find(|shape| shape.value() == value).unwrap_or_default()
    }

    /// The text stands in the middle: always in a shape, in a plain card when the file says so.
    pub fn centered(&self) -> bool {
        self.shape() != Shape::Card || read(&self.extra, "textAlign") == Some("center")
    }

    pub fn set_centered(&mut self, centered: bool) -> bool {
        self.kind == NodeType::Text && write(&mut self.extra, "textAlign", centered.then_some("center"))
    }

    /// Inside a folded branch of a mind map: not drawn and not hit. Other apps show it.
    pub fn hidden(&self) -> bool {
        self.extra.get(HIDDEN).and_then(Value::as_bool).unwrap_or(false)
    }

    pub fn set_hidden(&mut self, hidden: bool) {
        if hidden {
            self.extra.insert(HIDDEN.to_owned(), true.into());
        } else {
            self.extra.remove(HIDDEN);
        }
    }
}

impl Edge {
    pub fn dash(&self) -> Dash {
        let value = read(&self.extra, "path");
        Dash::ALL.into_iter().find(|dash| dash.value() == value).unwrap_or_default()
    }

    pub fn set_dash(&mut self, dash: Dash) -> bool {
        write(&mut self.extra, "path", dash.value())
    }

    /// The path finding of the plugin (`a-star`) is drawn as `Square` and stays in the file.
    pub fn way(&self) -> Way {
        match read(&self.extra, "pathfindingMethod") {
            Some("direct") => Way::Straight,
            Some("square" | "a-star") => Way::Square,
            _ => Way::Curved,
        }
    }

    pub fn set_way(&mut self, way: Way) -> bool {
        self.way() != way && write(&mut self.extra, "pathfindingMethod", way.value())
    }
}

impl CanvasDoc {
    /// Gives a text card a shape. False when nothing changed.
    pub fn set_shape(&mut self, id: &str, shape: Shape) -> bool {
        let node = self.nodes.iter_mut().find(|node| node.id == id && node.kind == NodeType::Text);
        node.is_some_and(|node| node.shape() != shape && write(&mut node.extra, "shape", shape.value()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOARD: &str = r#"{"nodes":[{"id":"a","type":"text","text":"A","x":0,"y":0,"width":100,"height":60,
        "styleAttributes":{"border":"dashed","shape":"diamond"}},
        {"id":"b","type":"file","file":"B.md","x":300,"y":0,"width":100,"height":60,"styleAttributes":{"shape":"pill"}}],
        "edges":[{"id":"e","fromNode":"a","toNode":"b","styleAttributes":{"path":"long-dashed","pathfindingMethod":"a-star"}}]}"#;

    #[test]
    fn the_attributes_are_read_and_the_ones_not_known_stay() {
        let mut doc = CanvasDoc::from_json(BOARD).unwrap();
        assert_eq!(doc.node("a").unwrap().shape(), Shape::Diamond);
        assert!(doc.node("a").unwrap().centered());
        assert_eq!(doc.node("b").unwrap().shape(), Shape::Card, "only a text card has a shape");
        assert_eq!((doc.edges[0].dash(), doc.edges[0].way()), (Dash::Long, Way::Square));
        assert!(!doc.edges[0].set_way(Way::Square), "the value of the plugin stays");

        assert!(doc.set_shape("a", Shape::Card) && !doc.set_shape("a", Shape::Card));
        assert!(!doc.set_shape("b", Shape::Pill) && !doc.set_shape("none", Shape::Pill));
        assert_eq!(doc.node("a").unwrap().extra[FIELD], serde_json::json!({"border": "dashed"}));
        assert!(doc.edges[0].set_dash(Dash::Solid) && doc.edges[0].set_way(Way::Curved));
        assert!(!doc.edges[0].extra.contains_key(FIELD), "an empty object goes");
    }

    #[test]
    fn every_value_comes_back() {
        let mut doc = CanvasDoc::from_json(BOARD).unwrap();
        for shape in Shape::ALL {
            doc.set_shape("a", shape);
            let again = CanvasDoc::from_json(&doc.to_json().unwrap()).unwrap();
            assert_eq!(again.node("a").unwrap().shape(), shape);
        }
        for (dash, way) in Dash::ALL.into_iter().flat_map(|dash| Way::ALL.map(|way| (dash, way))) {
            doc.edges[0].set_dash(dash);
            doc.edges[0].set_way(way);
            let again = CanvasDoc::from_json(&doc.to_json().unwrap()).unwrap();
            assert_eq!((again.edges[0].dash(), again.edges[0].way()), (dash, way));
        }
    }

    #[test]
    fn a_hidden_card_is_not_hit_and_not_counted_in_the_bounds() {
        let mut doc = CanvasDoc::from_json(BOARD).unwrap();
        let bounds = doc.bounds();
        doc.nodes[1].set_hidden(true);
        assert!(doc.node_at(olivin_core::Vec2::new(350., 30.)).is_none());
        assert_eq!(doc.nodes_in(bounds.unwrap()), ["a"]);
        assert_eq!(doc.bounds(), Some(doc.nodes[0].rect()));
        doc.nodes[1].set_hidden(false);
        assert_eq!(doc.bounds(), bounds);
        assert!(!doc.to_json().unwrap().contains(HIDDEN));
    }
}
