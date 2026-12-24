//! Freehand drawings are ordinary SVG attachments, one path per stroke.
//!
//! A smooth stroke is quadratic pieces: from the first point a line to the middle of the first two, then each inner
//! point is the control of a piece to the middle of it and the next, then a line to the last point. So the file holds
//! the points as they were, and a doubled point is a sharp corner.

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
    /// The points are the ends and controls of quadratic pieces, not corners of straight ones.
    pub smooth: bool,
}

/// Board units within which a drawing is hit by the pointer: `CanvasDoc::node_at`.
pub const INK_REACH: f32 = 8.0;

impl Stroke {
    /// The line that is seen after the first point: `(control, end)`, a straight piece without a control.
    pub fn pieces(&self) -> impl Iterator<Item = (Option<Vec2>, Vec2)> + '_ {
        let curved = self.smooth && self.points.len() > 2;
        let mid = |a: Vec2, b: Vec2| (a + b) * 0.5;
        let straight = self.points.iter().skip(1).filter(move |_| !curved).map(|&p| (None, p));
        let start = self.points.array_windows().take(1).filter(move |_| curved).map(move |&[a, b]| (None, mid(a, b)));
        let inner = self.points.get(1..).unwrap_or_default();
        let quads = inner.array_windows().filter(move |_| curved).map(move |&[c, d]| (Some(c), mid(c, d)));
        let end = self.points.last().filter(|_| curved).map(|&p| (None, p));
        straight.chain(start).chain(quads).chain(end)
    }

    /// The line that is seen as straight pieces, the curves cut into eight each.
    pub fn line(&self) -> Vec<Vec2> {
        let Some(&first) = self.points.first() else { return Vec::new() };
        let mut line = vec![first];
        let mut last = first;
        for (control, end) in self.pieces() {
            if let Some(c) = control {
                for k in 1..8 {
                    let t = k as f32 / 8.0;
                    line.push(last * ((1.0 - t) * (1.0 - t)) + c * (2.0 * t * (1.0 - t)) + end * (t * t));
                }
            }
            line.push(end);
            last = end;
        }
        line
    }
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
            if let Some(p) = stroke.points.first() {
                let _ = write!(svg, "M{:.1} {:.1}", p.x, p.y);
            }
            for (control, p) in stroke.pieces() {
                let _ = match control {
                    Some(c) => write!(svg, " Q{:.1} {:.1} {:.1} {:.1}", c.x, c.y, p.x, p.y),
                    None => write!(svg, " L{:.1} {:.1}", p.x, p.y),
                };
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
    let mut segments = PathParser::from(node.attribute("d")?);
    let Some(Ok(PathSegment::MoveTo { abs: true, x, y })) = segments.next() else { return None };
    let first = point(x, y)?;
    let mut pieces = Vec::new();
    for segment in segments {
        pieces.push(match segment.ok()? {
            PathSegment::LineTo { abs: true, x, y } => (None, point(x, y)?),
            PathSegment::Quadratic { abs: true, x1, y1, x, y } => (Some(point(x1, y1)?), point(x, y)?),
            _ => return None,
        });
    }
    let smooth = pieces.iter().any(|(control, _)| control.is_some());
    let points: Vec<Vec2> = if smooth {
        // Only the form of `Stroke::pieces`: a line, quadratic pieces, a line.
        let [(None, _), middle @ .., (None, last)] = pieces.as_slice() else { return None };
        let controls = middle.iter().map(|(control, _)| *control);
        std::iter::once(Some(first)).chain(controls).chain([Some(*last)]).collect::<Option<_>>()?
    } else {
        std::iter::once(first).chain(pieces.iter().map(|(_, p)| *p)).collect()
    };
    let stroke = Stroke { points, color: color.to_owned(), width, opacity, smooth };
    // The middles are written with one decimal of points that had more.
    let same = |a: (Option<Vec2>, Vec2), b: &(Option<Vec2>, Vec2)| a.0 == b.0 && (a.1 - b.1).length() <= 0.15;
    let ours = stroke.pieces().count() == pieces.len() && stroke.pieces().zip(&pieces).all(|(a, b)| same(a, b));
    (stroke.points.len() >= 2 && ours).then_some(stroke)
}

impl CanvasDoc {
    /// Add board-space ink, growing the card and viewBox together so old ink stays put.
    pub fn add_stroke(&mut self, target: Option<&str>, mut stroke: Stroke, folder: &str) -> String {
        let Some(bounds) = Rect::bounding(stroke.line()) else { return String::new() };
        let bounds = bounds.expand(8.0 + stroke.width / 2.0);
        let area = Rect::new(
            Vec2::new(bounds.min.x.floor(), bounds.min.y.floor()),
            Vec2::new(bounds.max.x.ceil(), bounds.max.y.ceil()),
        );
        // A smooth stroke was thinned in view pixels already.
        stroke.smooth &= stroke.points.len() > 2;
        if !stroke.smooth {
            stroke.points = simplify(&stroke.points);
        }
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
            let (view, scale) = (drawing.view, drawing.scale(card));
            let before = drawing.strokes.len();
            drawing.strokes.retain(|stroke| !near(view, scale, card, stroke, at, radius));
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

impl Drawing {
    /// Whether the ink of this drawing on the card `card` passes within `reach` board units of `at`.
    pub fn touches(&self, card: Rect, at: Vec2, reach: f32) -> bool {
        let scale = self.scale(card);
        card.expand(reach).contains(at)
            && self.strokes.iter().any(|stroke| near(self.view, scale, card, stroke, at, reach))
    }
}

/// By the line that is seen, not by its control points; `reach` from the edge of the ink.
fn near(view: Rect, scale: Vec2, card: Rect, stroke: &Stroke, at: Vec2, reach: f32) -> bool {
    let board = |p: Vec2| {
        let p = p - view.min;
        card.min + Vec2::new(p.x * scale.x, p.y * scale.y)
    };
    let reach = reach + stroke.width * (scale.x * scale.y).sqrt() / 2.0;
    stroke.line().array_windows().any(|&[a, b]| distance(at, board(a), board(b)) <= reach)
}

fn distance(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let d = b - a;
    let w = p - a;
    let t = (w.x * d.x + w.y * d.y) / d.length_squared().max(f32::MIN_POSITIVE);
    (w - d * t.clamp(0.0, 1.0)).length()
}

/// View pixels between the samples of a stroke that is smoothed.
const SAMPLE: f32 = 2.0;
/// Samples on each side that a sample is averaged with, in each of two passes.
const HALF_WINDOW: usize = 3;
/// View pixels a thinned stroke may leave the smoothed one.
const TOLERANCE: f32 = 0.25;
/// At most this many samples are left out between two points that are kept.
const MAX_RUN: usize = 32;
/// A corner turns more than this many degrees between the points this many view pixels before and after it.
const CORNER_TURN: f32 = 60.0;
const CORNER_REACH: f32 = 6.0;

/// The points of a smooth stroke for the points of the pointer, at `zoom` view pixels per board unit: the trembling
/// of the hand and the steps of whole pixels taken out, both ends and the sharp corners kept (a corner twice), thinned
/// in view pixels. Points far behind the last one do not change when more come.
pub fn smooth_points(raw: &[Vec2], zoom: f32) -> Vec<Vec2> {
    let zoom = if zoom.is_finite() && zoom > 0.0 { zoom } else { 1.0 };
    let mut view: Vec<Vec2> = Vec::with_capacity(raw.len());
    for &p in raw {
        if view.last() != Some(&(p * zoom)) {
            view.push(p * zoom);
        }
    }
    let mut result = Vec::new();
    let mut start = 0;
    for end in corners(&view).into_iter().chain([view.len().saturating_sub(1)]) {
        if let Some(part) = view.get(start..=end) {
            result.extend(thin(&average(resample(part))));
        }
        start = end;
    }
    result.into_iter().map(|p| p / zoom).collect()
}

/// The points that turn more than `CORNER_TURN`, the sharpest one of each run.
fn corners(points: &[Vec2]) -> Vec<usize> {
    let mut corners = Vec::new();
    let mut run: Option<(usize, f32)> = None;
    for (i, &p) in points.iter().enumerate() {
        let far = |q: &&Vec2| (**q - p).length() >= CORNER_REACH;
        let back = points.get(..i).and_then(|before| before.iter().rev().find(far));
        let ahead = points.get(i + 1..).and_then(|after| after.iter().find(far));
        let turn = match (back, ahead) {
            (Some(&b), Some(&a)) => {
                let (u, v) = (p - b, a - p);
                ((u.x * v.x + u.y * v.y) / (u.length() * v.length())).clamp(-1.0, 1.0).acos()
            }
            _ => 0.0,
        };
        if turn > CORNER_TURN.to_radians() {
            if run.is_none_or(|(_, sharpest)| turn > sharpest) {
                run = Some((i, turn));
            }
        } else if let Some((corner, _)) = run.take() {
            corners.push(corner);
        }
    }
    corners
}

/// Samples every `SAMPLE` pixels along the line, with both ends.
fn resample(part: &[Vec2]) -> Vec<Vec2> {
    let mut samples: Vec<Vec2> = part.first().copied().into_iter().collect();
    let mut next = SAMPLE;
    for &[a, b] in part.array_windows() {
        let length = (b - a).length();
        while next <= length {
            samples.push(a + (b - a) * (next / length));
            next += SAMPLE;
        }
        next -= length;
    }
    if let Some(&last) = part.last()
        && samples.last() != Some(&last)
    {
        samples.push(last);
    }
    samples
}

/// Two passes of a moving average whose window shrinks towards the ends, so the ends stay.
fn average(mut points: Vec<Vec2>) -> Vec<Vec2> {
    for _ in 0..2 {
        let n = points.len();
        points = points
            .iter()
            .enumerate()
            .map(|(i, &p)| {
                let k = HALF_WINDOW.min(i).min(n - 1 - i);
                let window = points.get(i - k..=i + k).unwrap_or_default();
                if window.is_empty() {
                    p
                } else {
                    window.iter().fold(Vec2::ZERO, |sum, &q| sum + q) / window.len() as f32
                }
            })
            .collect();
    }
    points
}

/// Keeps a point only where the line from the last kept one would leave the others by more than `TOLERANCE`: from
/// the start forwards, so a longer stroke keeps the points it had.
fn thin(points: &[Vec2]) -> Vec<Vec2> {
    let (Some(&first), Some(&last)) = (points.first(), points.last()) else { return Vec::new() };
    let mut kept = vec![first];
    let mut anchor = 0;
    let mut end = 2;
    while end < points.len() {
        let fits = end - anchor <= MAX_RUN
            && match (points.get(anchor), points.get(end), points.get(anchor + 1..end)) {
                (Some(&a), Some(&b), Some(between)) => between.iter().all(|&p| distance(p, a, b) <= TOLERANCE),
                _ => false,
            };
        if fits {
            end += 1;
        } else {
            anchor = end - 1;
            kept.extend(points.get(anchor).copied());
            end = anchor + 2;
        }
    }
    if points.len() > 1 {
        kept.push(last);
    }
    kept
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
            smooth: false,
        }
    }

    fn smooth(points: &[(f32, f32)]) -> Stroke {
        Stroke { smooth: true, ..stroke(points) }
    }

    /// The line that is seen, walked in chords of `step`.
    fn chords(stroke: &Stroke, step: f32) -> Vec<Vec2> {
        let line = stroke.line();
        let mut out = vec![line[0]];
        for &p in &line[1..] {
            if (p - *out.last().unwrap()).length() >= step {
                out.push(p);
            }
        }
        out
    }

    fn turn(a: Vec2, b: Vec2, c: Vec2) -> f32 {
        let (u, v) = (b - a, c - b);
        ((u.x * v.x + u.y * v.y) / (u.length() * v.length())).clamp(-1., 1.).acos().to_degrees()
    }

    #[test]
    fn a_trembling_circle_comes_out_round_at_every_zoom() {
        let center = Vec2::new(100., 100.);
        let count = (std::f32::consts::TAU * 50. / 4.).round() as usize;
        let raw: Vec<Vec2> = (0..=count)
            .map(|i| {
                let a = i as f32 / count as f32 * std::f32::consts::TAU;
                let p = center + Vec2::new(a.cos(), a.sin()) * 50.;
                Vec2::new(p.x.round(), p.y.round())
            })
            .collect();
        let points = smooth_points(&raw, 1.);
        assert_eq!((points[0], *points.last().unwrap()), (raw[0], *raw.last().unwrap()));
        assert!(points.len() < raw.len(), "thinned: {} of {}", points.len(), raw.len());
        let circle = Stroke { points: points.clone(), ..smooth(&[]) };
        for p in circle.line() {
            let off = ((p - center).length() - 50.).abs();
            assert!(off <= 1.5, "{p:?} is {off} from the circle");
        }
        for &[a, b, c] in chords(&circle, 4.).array_windows() {
            assert!(turn(a, b, c) <= 25., "turn {} at {b:?}", turn(a, b, c));
        }
        let board: Vec<Vec2> = raw.iter().map(|&p| p / 4.).collect();
        for (near, far) in smooth_points(&board, 4.).iter().zip(&points) {
            assert!((*near * 4. - *far).length() < 1e-3);
        }
        let board: Vec<Vec2> = raw.iter().map(|&p| p * 4.).collect();
        assert_eq!(smooth_points(&board, 0.25).len(), points.len());
    }

    #[test]
    fn a_corner_and_both_ends_stay_and_more_points_change_only_the_end() {
        let raw: Vec<Vec2> = (0..=30)
            .map(|i| Vec2::new(i as f32 * 2., (i % 2) as f32 * 0.6))
            .chain((1..=30).map(|i| Vec2::new(60. + (i % 2) as f32 * 0.6, i as f32 * 2.)))
            .collect();
        let points = smooth_points(&raw, 1.);
        assert_eq!(points[0], raw[0]);
        assert_eq!(points.last(), raw.last());
        let corner = Vec2::new(60., 0.);
        let line = Stroke { points: points.clone(), ..smooth(&[]) };
        let nearest = line.line().iter().map(|&p| (p - corner).length()).fold(f32::MAX, f32::min);
        assert!(nearest <= 1.5, "the corner is {nearest} away");
        let longer: Vec<Vec2> = raw.iter().copied().chain((31..=40).map(|i| Vec2::new(60., i as f32 * 2.))).collect();
        let grown = smooth_points(&longer, 1.);
        let kept = points.iter().zip(&grown).take_while(|(a, b)| a == b).count();
        assert!(kept + 4 >= points.len(), "{kept} of {} points stay", points.len());
    }

    #[test]
    fn a_smooth_stroke_round_trips_and_the_eraser_follows_the_curve() {
        let curve = smooth(&[(0., 4.6), (12., 13.), (20., 2.2), (20., 2.2), (30., 7.)]);
        let drawing = Drawing {
            view: Rect::new(Vec2::new(-3., 1.), Vec2::new(50., 40.)),
            strokes: vec![curve, stroke(&[(1., 2.), (2., 2.), (3., 9.)])],
        };
        let svg = drawing.to_svg(Vec2::new(90., 70.));
        assert!(
            svg.contains("M0.0 4.6 L6.0 8.8 Q12.0 13.0 16.0 7.6 Q20.0 2.2 20.0 2.2 Q20.0 2.2 25.0 4.6 L30.0 7.0\"")
        );
        assert_eq!(Drawing::from_svg(&svg), Some(drawing));
        for foreign in [
            svg.replace("L6.0 8.8", "L7.0 8.8"),
            svg.replace("M0.0 4.6 L6.0 8.8 Q", "M0.0 4.6 Q"),
            svg.replace(" L30.0 7.0", ""),
            svg.replace("Q12.0", "q12.0"),
        ] {
            assert_eq!(Drawing::from_svg(&foreign), None);
        }

        let mut doc = CanvasDoc::default();
        let id = doc.add_stroke(None, Stroke { width: 2., ..smooth(&[(0., 0.), (50., 100.), (100., 0.)]) }, "");
        assert!(doc.drawings[&id].strokes[0].smooth);
        let card = doc.node(&id).unwrap().rect();
        assert!(card.max.y < 75. + 10., "the box follows the curve: {card:?}");
        assert!(!doc.erase_at(Vec2::new(50., 90.), 8.), "the control point is no ink");
        assert!(doc.erase_at(Vec2::new(50., 74.), 1.));
    }

    #[test]
    fn a_drawing_is_hit_near_its_ink_only() {
        let mut doc = CanvasDoc::default();
        let behind = doc.add_text_node(Rect::from_origin_size(Vec2::new(40., 40.), Vec2::new(20., 20.)), "behind");
        let id = doc.add_stroke(None, stroke(&[(0., 0.), (100., 0.), (100., 100.)]), "");
        assert_eq!(doc.node_at(Vec2::new(50., 9.)).map(|node| node.id.clone()), Some(id.clone()));
        assert_eq!(doc.node_at(Vec2::new(50., 50.)).map(|node| node.id.clone()), Some(behind));
        assert!(doc.node_at(Vec2::new(20., 80.)).is_none());
        assert!(doc.node_at(Vec2::new(91., 60.)).is_some());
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
