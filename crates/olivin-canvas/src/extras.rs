//! What stage 26 adds to the document: the background picture of a group, a link from a card to itself and the
//! lasso. Contract: `docs/contracts.md`, "Whiteboards: Markdown in cards, group pictures, menus".

use olivin_core::Vec2;
use serde_json::Map;

use crate::{CanvasDoc, Edge, NodeType, Side};

/// How the background picture of a group fills it (JSON Canvas `backgroundStyle`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BackgroundStyle {
    /// The whole group, the picture cut where its ratio differs. What a group without a style shows.
    #[default]
    Cover,
    /// The whole picture inside the group, with its ratio.
    Ratio,
    /// The picture at its own size, repeated over the group.
    Repeat,
}

impl BackgroundStyle {
    pub const ALL: [Self; 3] = [Self::Cover, Self::Ratio, Self::Repeat];

    /// The value written in the file.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cover => "cover",
            Self::Ratio => "ratio",
            Self::Repeat => "repeat",
        }
    }

    /// The style of a written value; anything else is the default, as the spec leaves it.
    pub fn parse(text: Option<&str>) -> Self {
        Self::ALL.into_iter().find(|style| Some(style.as_str()) == text.map(str::trim)).unwrap_or_default()
    }
}

impl crate::Node {
    /// The background picture of a group, if it has one.
    pub fn background_picture(&self) -> Option<&str> {
        (self.kind == NodeType::Group).then_some(self.background.as_deref()?).filter(|path| !path.trim().is_empty())
    }

    pub fn background_style(&self) -> BackgroundStyle {
        BackgroundStyle::parse(self.background_style.as_deref())
    }
}

impl CanvasDoc {
    /// Gives the group `id` this background picture, or takes it away with its style. False when nothing changed or
    /// `id` is no group.
    pub fn set_background(&mut self, id: &str, picture: Option<&str>) -> bool {
        let Some(node) = self.nodes.iter_mut().find(|node| node.id == id && node.kind == NodeType::Group) else {
            return false;
        };
        let picture = picture.map(str::trim).filter(|path| !path.is_empty()).map(str::to_owned);
        if node.background == picture {
            return false;
        }
        if picture.is_none() {
            node.background_style = None;
        }
        node.background = picture;
        true
    }

    /// Sets how the picture of the group `id` fills it. False when nothing changed, `id` is no group or has no picture.
    pub fn set_background_style(&mut self, id: &str, style: BackgroundStyle) -> bool {
        let Some(node) = self.nodes.iter_mut().find(|node| node.id == id && node.kind == NodeType::Group) else {
            return false;
        };
        if node.background.is_none() || BackgroundStyle::parse(node.background_style.as_deref()) == style {
            return false;
        }
        node.background_style = Some(style.as_str().to_owned());
        true
    }

    /// A link from the card `id` to itself, leaving at `from_side` and coming back at `to_side`. `None` when no
    /// card has the id.
    pub fn add_loop(&mut self, id: &str, from_side: Side, to_side: Side) -> Option<String> {
        self.node(id)?;
        let edge = self.new_id();
        self.edges.push(Edge {
            id: edge.clone(),
            from_node: id.to_owned(),
            from_side: Some(from_side),
            from_end: None,
            to_node: id.to_owned(),
            to_side: Some(to_side),
            to_end: None,
            color: None,
            label: None,
            extra: Map::new(),
        });
        Some(edge)
    }

    /// The shown cards that lie wholly inside the closed line `lasso`, in z-order: drawings are cards too.
    pub fn nodes_in_lasso(&self, lasso: &[Vec2]) -> Vec<&str> {
        if lasso.len() < 3 {
            return Vec::new();
        }
        self.nodes
            .iter()
            .filter(|node| !node.hidden())
            .filter(|node| {
                let rect = node.rect();
                let corners =
                    [rect.min, Vec2::new(rect.max.x, rect.min.y), rect.max, Vec2::new(rect.min.x, rect.max.y)];
                corners.into_iter().all(|corner| inside(lasso, corner))
            })
            .map(|node| node.id.as_str())
            .collect()
    }
}

/// Whether `point` lies inside the closed polygon `lasso`, by the even-odd rule.
pub fn inside(lasso: &[Vec2], point: Vec2) -> bool {
    let mut inside = false;
    let mut previous = match lasso.last() {
        Some(last) => *last,
        None => return false,
    };
    for &current in lasso {
        if (current.y > point.y) != (previous.y > point.y) {
            let x = (previous.x - current.x) * (point.y - current.y) / (previous.y - current.y) + current.x;
            if point.x < x {
                inside = !inside;
            }
        }
        previous = current;
    }
    inside
}

#[cfg(test)]
mod tests {
    use olivin_core::Rect;

    use super::*;

    fn group_doc() -> (CanvasDoc, String, String) {
        let mut doc = CanvasDoc::default();
        let text = doc.add_text_node(Rect::from_origin_size(Vec2::ZERO, Vec2::new(100.0, 100.0)), "a");
        let mut group = doc.new_node(NodeType::Group, Rect::from_origin_size(Vec2::ZERO, Vec2::new(400.0, 300.0)));
        let id = group.id.clone();
        group.label = Some("G".into());
        doc.nodes.insert(0, group);
        (doc, id, text)
    }

    #[test]
    fn a_group_background_and_style_are_set_and_taken_away() {
        let (mut doc, group, text) = group_doc();
        assert!(!doc.set_background(&text, Some("a.png")), "a text card has no background");
        assert!(!doc.set_background_style(&group, BackgroundStyle::Ratio), "no style without a picture");
        assert!(doc.set_background(&group, Some("Pictures/a.png")));
        assert!(!doc.set_background(&group, Some("Pictures/a.png")), "the same picture changes nothing");
        assert_eq!(doc.node(&group).and_then(|node| node.background_picture()), Some("Pictures/a.png"));
        assert_eq!(doc.node(&group).map(|node| node.background_style()), Some(BackgroundStyle::Cover));
        for style in [BackgroundStyle::Ratio, BackgroundStyle::Repeat, BackgroundStyle::Cover] {
            assert!(doc.set_background_style(&group, style));
            assert!(!doc.set_background_style(&group, style));
            assert_eq!(doc.node(&group).map(|node| node.background_style()), Some(style));
        }
        let again = CanvasDoc::from_json(&doc.to_json().unwrap()).unwrap();
        let saved = again.node(&group).unwrap();
        assert_eq!(
            (saved.background.as_deref(), saved.background_style.as_deref()),
            (Some("Pictures/a.png"), Some("cover"))
        );
        assert!(doc.set_background(&group, None));
        let node = doc.node(&group).unwrap();
        assert_eq!((node.background.as_deref(), node.background_style.as_deref()), (None, None));
    }

    #[test]
    fn a_background_style_of_a_group_the_spec_does_not_know_is_cover() {
        assert_eq!(BackgroundStyle::parse(Some("stretch")), BackgroundStyle::Cover);
        assert_eq!(BackgroundStyle::parse(None), BackgroundStyle::Cover);
        assert_eq!(BackgroundStyle::parse(Some(" repeat ")), BackgroundStyle::Repeat);
    }

    #[test]
    fn a_loop_starts_and_ends_at_the_same_card_and_survives_a_round_trip() {
        let (mut doc, _, text) = group_doc();
        let id = doc.add_loop(&text, Side::Right, Side::Top).unwrap();
        assert!(doc.add_loop("missing", Side::Top, Side::Top).is_none());
        let again = CanvasDoc::from_json(&doc.to_json().unwrap()).unwrap();
        let edge = again.edges.iter().find(|edge| edge.id == id).unwrap();
        assert_eq!((edge.from_node.as_str(), edge.to_node.as_str()), (text.as_str(), text.as_str()));
        assert_eq!((edge.from_side, edge.to_side), (Some(Side::Right), Some(Side::Top)));
        assert!(again.edge_route(edge).is_some(), "a loop has a route");
    }

    #[test]
    fn the_lasso_takes_the_cards_wholly_inside_it() {
        let mut doc = CanvasDoc::default();
        let inner = doc.add_text_node(Rect::from_origin_size(Vec2::new(10.0, 10.0), Vec2::new(40.0, 40.0)), "in");
        let half = doc.add_text_node(Rect::from_origin_size(Vec2::new(80.0, 80.0), Vec2::new(100.0, 100.0)), "half");
        let _out = doc.add_text_node(Rect::from_origin_size(Vec2::new(500.0, 0.0), Vec2::new(40.0, 40.0)), "out");
        // A triangle around the first card only; a bent line, not a box.
        let lasso = [Vec2::new(0.0, 0.0), Vec2::new(150.0, 0.0), Vec2::new(0.0, 150.0)];
        assert_eq!(doc.nodes_in_lasso(&lasso), vec![inner.as_str()]);
        let around =
            [Vec2::new(-10.0, -10.0), Vec2::new(300.0, -10.0), Vec2::new(300.0, 300.0), Vec2::new(-10.0, 300.0)];
        assert_eq!(doc.nodes_in_lasso(&around), vec![inner.as_str(), half.as_str()]);
        assert!(doc.nodes_in_lasso(&lasso[..2]).is_empty(), "two points enclose nothing");
    }
}
