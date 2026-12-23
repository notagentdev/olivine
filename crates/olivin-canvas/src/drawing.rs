//! Freehand drawings are ordinary SVG attachments, one path per stroke.

use std::fmt::Write;

use olivin_core::{Rect, VaultPath, Vec2};
use svgtypes::{PathParser, PathSegment, ViewBox};

use crate::{CanvasDoc, NodeType};

#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    /// SVG user coordinates inside the drawing's viewBox.
    pub points: Vec<Vec2>,
    pub color: String,
    pub width: f32,
    pub opacity: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawing {
    pub view: Rect,
    pub strokes: Vec<Stroke>,
}

impl Drawing {
    pub fn to_svg(&self, card_size: Vec2) -> String {
        let mut svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" data-olivin-drawing="1" viewBox="{} {} {} {}" width="{}" height="{}" preserveAspectRatio="none">"#,
            self.view.min.x,
            self.view.min.y,
            self.view.width(),
            self.view.height(),
            card_size.x,
            card_size.y
        );
        for stroke in &self.strokes {
            svg.push_str("\n  <path d=\"");
            for (i, p) in stroke.points.iter().enumerate() {
                let command = if i == 0 { "M" } else { " L" };
                let _ = write!(svg, "{command}{:.1} {:.1}", p.x, p.y);
            }
            let color = if valid_color(&stroke.color) { &stroke.color } else { "#000000" };
            let _ = write!(svg, r#"" fill="none" stroke="{color}" stroke-width="{}""#, stroke.width);
            if stroke.opacity < 1.0 {
                let _ = write!(svg, r#" stroke-opacity="{}""#, stroke.opacity);
            }
            svg.push_str(r#" stroke-linecap="round" stroke-linejoin="round"/>"#);
        }
        svg.push_str("\n</svg>\n");
        svg
    }

    pub fn from_svg(text: &str) -> Option<Self> {
        let doc = roxmltree::Document::parse(text).ok()?;
        let root = doc.root_element();
        if !root.has_tag_name(("http://www.w3.org/2000/svg", "svg"))
            || root.attribute("data-olivin-drawing")? != "1"
            || root.attribute("preserveAspectRatio")? != "none"
            || root.attributes().len() != 5
            || number(root.attribute("width")?)? <= 0.0
            || number(root.attribute("height")?)? <= 0.0
        {
            return None;
        }
        let area: ViewBox = root.attribute("viewBox")?.parse().ok()?;
        let view = Rect::from_origin_size(point(area.x, area.y)?, point(area.w, area.h)?);
        if !(view.width() > 0.0 && view.height() > 0.0 && view.max.x.is_finite() && view.max.y.is_finite()) {
            return None;
        }
        let mut strokes = Vec::new();
        for child in root.children() {
            if child.is_text() && child.text()?.trim().is_empty() {
                continue;
            }
            strokes.push(read_path(child)?);
        }
        Some(Self { view, strokes })
    }

    /// The card may have been resized independently on each axis.
    pub fn scale(&self, card: Rect) -> Vec2 {
        // A hand-edited board may have a zero-sized card. Avoid dividing by
        // zero when the next stroke expands it back to a normal size.
        let axis = |card: f32, view: f32| {
            let scale = card / view;
            if scale.is_finite() && scale > 0.0 { scale } else { 1.0 }
        };
        Vec2::new(axis(card.width(), self.view.width()), axis(card.height(), self.view.height()))
    }
}

fn number(text: &str) -> Option<f32> {
    let n: f32 = text.trim().parse().ok()?;
    n.is_finite().then_some(n)
}

fn point(x: f64, y: f64) -> Option<Vec2> {
    let p = Vec2::new(x as f32, y as f32);
    (p.x.is_finite() && p.y.is_finite()).then_some(p)
}

fn valid_color(color: &str) -> bool {
    color.strip_prefix('#').is_some_and(|s| s.len() == 6 && s.bytes().all(|c| c.is_ascii_hexdigit()))
}

fn read_path(node: roxmltree::Node<'_, '_>) -> Option<Stroke> {
    let color = node.attribute("stroke")?;
    let width = number(node.attribute("stroke-width")?)?;
    let opacity = number(node.attribute("stroke-opacity").unwrap_or("1"))?;
    if !node.has_tag_name(("http://www.w3.org/2000/svg", "path"))
        || node.children().any(|child| !child.is_text() || child.text().is_none_or(|s| !s.trim().is_empty()))
        || node.attributes().len() != 6 + usize::from(node.has_attribute("stroke-opacity"))
        || node.attribute("fill")? != "none"
        || node.attribute("stroke-linecap")? != "round"
        || node.attribute("stroke-linejoin")? != "round"
        || !valid_color(color)
        || width <= 0.0
        || !(0.0..=1.0).contains(&opacity)
    {
        return None;
    }
    let mut points = Vec::new();
    for segment in PathParser::from(node.attribute("d")?) {
        points.push(match segment.ok()? {
            PathSegment::MoveTo { abs: true, x, y } if points.is_empty() => point(x, y)?,
            PathSegment::LineTo { abs: true, x, y } if !points.is_empty() => point(x, y)?,
            _ => return None,
        });
    }
    (points.len() >= 2).then(|| Stroke { points, color: color.to_owned(), width, opacity })
}

impl CanvasDoc {
    /// Add board-space ink, growing the card and viewBox together so old ink stays put.
    pub fn add_stroke(&mut self, target: Option<&str>, mut stroke: Stroke, folder: &str) -> String {
        let Some(bounds) = Rect::bounding(stroke.points.iter().copied()) else { return String::new() };
        let bounds = bounds.expand(8.0 + stroke.width / 2.0);
        let area = Rect::new(
            Vec2::new(bounds.min.x.floor(), bounds.min.y.floor()),
            Vec2::new(bounds.max.x.ceil(), bounds.max.y.ceil()),
        );
        stroke.points = simplify(&stroke.points);
        if let Some(id) = target
            && let Some(drawing) = self.drawings.get_mut(id)
            && let Some(node) = self.nodes.iter_mut().find(|node| node.id == id)
        {
            let old = node.rect();
            let scale = drawing.scale(old);
            let origin = drawing.view.min;
            let local = |p: Vec2| origin + Vec2::new((p.x - old.min.x) / scale.x, (p.y - old.min.y) / scale.y);
            node.set_rect(old.union(area));
            let new = node.rect();
            drawing.view = Rect::new(local(new.min), local(new.max));
            for p in &mut stroke.points {
                *p = local(*p);
            }
            stroke.width /= (scale.x * scale.y).sqrt();
            drawing.strokes.push(stroke);
            return id.to_owned();
        }
        let mut node = self.new_node(NodeType::File, area);
        let id = node.id.clone();
        let name = format!("Drawing {id}.svg");
        node.file = Some(VaultPath::new(folder).and_then(|p| p.join(&name)).map(String::from).unwrap_or(name));
        for p in &mut stroke.points {
            *p -= area.min;
        }
        let view = Rect::from_origin_size(Vec2::ZERO, node.rect().size());
        self.drawings.insert(id.clone(), Drawing { view, strokes: vec![stroke] });
        self.nodes.push(node);
        id
    }

    pub fn erase_at(&mut self, at: Vec2, radius: f32) -> bool {
        let mut removed = false;
        let mut empty = Vec::new();
        for node in &self.nodes {
            let Some(drawing) = self.drawings.get_mut(&node.id) else { continue };
            let card = node.rect();
            if !card.expand(radius).contains(at) {
                continue;
            }
            let scale = drawing.scale(card);
            let board = |p: Vec2| {
                let p = p - drawing.view.min;
                card.min + Vec2::new(p.x * scale.x, p.y * scale.y)
            };
            let before = drawing.strokes.len();
            drawing.strokes.retain(|stroke| {
                let reach = radius + stroke.width * (scale.x * scale.y).sqrt() / 2.0;
                !stroke.points.array_windows().any(|&[a, b]| distance(at, board(a), board(b)) <= reach)
            });
            if drawing.strokes.len() < before {
                removed = true;
                if drawing.strokes.is_empty() {
                    empty.push(node.id.clone());
                }
            }
        }
        if !empty.is_empty() {
            self.remove_nodes(&empty.iter().map(String::as_str).collect::<Vec<_>>());
        }
        removed
    }
}

fn distance(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let d = b - a;
    let w = p - a;
    let t = (w.x * d.x + w.y * d.y) / d.length_squared().max(f32::MIN_POSITIVE);
    (w - d * t.clamp(0.0, 1.0)).length()
}

/// Ramer–Douglas–Peucker with an explicit stack for long strokes.
fn simplify(points: &[Vec2]) -> Vec<Vec2> {
    let Some(&first) = points.first() else { return Vec::new() };
    let mut result = vec![first];
    let mut pending = vec![points];
    while let Some(part) = pending.pop() {
        let (Some(&a), Some(&b)) = (part.first(), part.last()) else { continue };
        let farthest = part.iter().enumerate().map(|(i, &p)| (i, distance(p, a, b))).max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, d)) = farthest
            && d > 0.5
            && i > 0
            && i < part.len() - 1
        {
            if let Some(right) = part.get(i..) {
                pending.push(right);
            }
            if let Some(left) = part.get(..=i) {
                pending.push(left);
            }
        } else {
            result.push(b);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::History;

    fn stroke(points: &[(f32, f32)]) -> Stroke {
        Stroke {
            points: points.iter().map(|&(x, y)| Vec2::new(x, y)).collect(),
            color: "#23abff".into(),
            width: 4.,
            opacity: 1.,
        }
    }

    #[test]
    fn svg_round_trip_and_foreign_paths() {
        let drawing = Drawing {
            view: Rect::new(Vec2::new(-3., 1.), Vec2::new(50., 40.)),
            strokes: vec![stroke(&[(0., 4.5), (12., 13.)]), Stroke { opacity: 0.35, ..stroke(&[(1., 2.), (2., 2.)]) }],
        };
        let svg = drawing.to_svg(Vec2::new(90., 70.));
        assert_eq!(Drawing::from_svg(&svg), Some(drawing.clone()));
        let spaced = svg.replace("M0.0 4.5 L", " M 0, 4.5\n L ").replace("stroke-width=\"4\"", "stroke-width = '4'");
        assert_eq!(Drawing::from_svg(&spaced.replace("/>", ">\n </path>")), Some(drawing));
        for invalid in [
            svg.replace("data-olivin-drawing", "other"),
            svg.replace("-3 1 53 39", "1e30 1 1 39"),
            svg.replace('L', "l"),
            svg.replace(" L", " Q"),
            svg.replace("4.5", "NaN"),
            svg.replace("<path", "<rect"),
            svg.replace("#23abff", "url(#id)"),
        ] {
            assert_eq!(Drawing::from_svg(&invalid), None);
        }
        assert_eq!(Drawing::from_svg("<svg/>"), None);
    }

    #[test]
    fn growing_a_resized_card_keeps_the_old_ink_in_place() {
        let mut doc = CanvasDoc::default();
        let id = doc.add_stroke(None, stroke(&[(0., 0.), (5., 0.4), (10., 0.), (40., 0.), (40., 20.)]), "Art");
        let node = doc.node(&id).unwrap();
        assert_eq!(node.file, Some(format!("Art/Drawing {id}.svg")));
        assert_eq!(doc.drawings[&id].strokes[0].points.len(), 3);
        doc.resize_node(&id, Rect::from_origin_size(Vec2::new(100., 40.), node.rect().size() * 2.));
        let old = doc.node(&id).unwrap().rect();
        doc.add_stroke(Some(&id), stroke(&[(120., 60.), (0., -50.)]), "");
        let card = doc.node(&id).unwrap().rect();
        assert!(card.contains(Vec2::new(-8., -58.)) && card.contains(old.max));
        let drawing = &doc.drawings[&id];
        assert_eq!(drawing.scale(card), Vec2::new(2., 2.));
        assert_eq!(card.min + (drawing.strokes[0].points[0] - drawing.view.min) * 2., Vec2::new(120., 60.));
        assert_eq!(drawing.strokes.len(), 2);
        assert!(doc.erase_at(Vec2::new(160., 60.), 1.));
        assert_eq!(doc.drawings[&id].strokes.len(), 1);
    }

    #[test]
    fn json_is_unchanged_and_undo_restores_the_last_dot() {
        let json = r#"{"nodes":[{"type":"file","file":"a.svg","id":"a","x":0,"y":0,"width":40,"height":40}],"edges":[],"metadata":1}"#;
        let mut doc = CanvasDoc::from_json(json).unwrap();
        let mut ink = CanvasDoc::default();
        let id = ink.add_stroke(None, stroke(&[(10., 10.)]), "");
        let dot = &ink.drawings[&id].strokes[0];
        assert_eq!(dot.points, [Vec2::new(10., 10.); 2]);
        doc.drawings.insert("a".into(), ink.drawings.remove(&id).unwrap());
        assert_eq!(serde_json::to_value(&doc).unwrap(), serde_json::from_str::<serde_json::Value>(json).unwrap());
        let mut history = History::new();
        history.record(&doc);
        assert!(!doc.erase_at(Vec2::new(30., 10.), 8.));
        assert!(doc.erase_at(Vec2::new(10., 10.), 8.));
        assert!(doc.drawings.is_empty() && doc.nodes.is_empty());
        assert!(history.undo(&mut doc));
        assert_eq!(doc.drawings["a"].strokes.len(), 1);
        assert!(history.redo(&mut doc));
        assert!(doc.drawings.is_empty() && doc.nodes.is_empty());
    }
}
