//! Edges: which sides face each other, the curve between them and its
//! arrowheads.

use olivin_canvas::Side;
use olivin_core::{Rect, Vec2};

/// The middle of one side of `rect`.
pub fn side_center(rect: Rect, side: Side) -> Vec2 {
    let center = rect.center();
    match side {
        Side::Top => Vec2::new(center.x, rect.min.y),
        Side::Right => Vec2::new(rect.max.x, center.y),
        Side::Bottom => Vec2::new(center.x, rect.max.y),
        Side::Left => Vec2::new(rect.min.x, center.y),
    }
}

/// The outward unit normal of a side.
pub fn side_normal(side: Side) -> Vec2 {
    match side {
        Side::Top => Vec2::new(0.0, -1.0),
        Side::Right => Vec2::new(1.0, 0.0),
        Side::Bottom => Vec2::new(0.0, 1.0),
        Side::Left => Vec2::new(-1.0, 0.0),
    }
}

/// The pair of sides that face each other, from one node to the other.
pub fn facing_sides(from: Rect, to: Rect) -> (Side, Side) {
    let delta = to.center() - from.center();
    if delta.x.abs() >= delta.y.abs() {
        if delta.x >= 0.0 { (Side::Right, Side::Left) } else { (Side::Left, Side::Right) }
    } else if delta.y >= 0.0 {
        (Side::Bottom, Side::Top)
    } else {
        (Side::Top, Side::Bottom)
    }
}

/// A cubic bezier from one node's side to another's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curve {
    pub start: Vec2,
    pub control_a: Vec2,
    pub control_b: Vec2,
    pub end: Vec2,
}

/// The curve of an edge, in world units, leaving each node perpendicular to
/// the side it starts from.
pub fn curve(from: Rect, to: Rect, from_side: Option<Side>, to_side: Option<Side>) -> Curve {
    let (auto_from, auto_to) = facing_sides(from, to);
    let from_side = from_side.unwrap_or(auto_from);
    let to_side = to_side.unwrap_or(auto_to);
    let start = side_center(from, from_side);
    let end = side_center(to, to_side);
    let reach = (end - start).length() * 0.5;
    Curve {
        start,
        control_a: start + side_normal(from_side) * reach,
        control_b: end + side_normal(to_side) * reach,
        end,
    }
}

impl Curve {
    /// The direction the curve arrives in, for the arrowhead at the `to` end.
    pub fn end_direction(self) -> Vec2 {
        let direction = self.end - self.control_b;
        if direction.length_squared() > 1e-6 { direction } else { self.end - self.start }
    }

    /// The direction the curve leaves in, for an arrowhead at the `from` end,
    /// which points back out of the node.
    pub fn start_direction(self) -> Vec2 {
        let direction = self.start - self.control_a;
        if direction.length_squared() > 1e-6 { direction } else { self.start - self.end }
    }
}

/// The triangle of an arrowhead whose tip is `tip` and which points along
/// `direction`, `size` long.
pub fn arrow_head(tip: Vec2, direction: Vec2, size: f32) -> [Vec2; 3] {
    let along = if direction.length_squared() > 1e-6 { direction / direction.length() } else { Vec2::new(0.0, 1.0) };
    let across = Vec2::new(-along.y, along.x) * (size * 0.5);
    let base = tip - along * size;
    [tip, base + across, base - across]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect::from_origin_size(Vec2::new(x, y), Vec2::new(width, height))
    }

    fn close(a: Vec2, b: Vec2) -> bool {
        (a - b).length() < 1e-3
    }

    /// How far `to - from` is off the direction of `side`.
    fn off_perpendicular(from: Vec2, to: Vec2, side: Side) -> f32 {
        let along = to - from;
        let normal = side_normal(side);
        along.x * normal.y - along.y * normal.x
    }

    #[test]
    fn sides_face_each_other() {
        let middle = rect(0.0, 0.0, 100.0, 100.0);
        let right = rect(300.0, 0.0, 100.0, 100.0);
        let left = rect(-300.0, 0.0, 100.0, 100.0);
        let above = rect(0.0, -300.0, 100.0, 100.0);
        let below = rect(0.0, 300.0, 100.0, 100.0);
        assert_eq!(facing_sides(middle, right), (Side::Right, Side::Left));
        assert_eq!(facing_sides(middle, left), (Side::Left, Side::Right));
        assert_eq!(facing_sides(middle, above), (Side::Top, Side::Bottom));
        assert_eq!(facing_sides(middle, below), (Side::Bottom, Side::Top));
        // And the other way round.
        assert_eq!(facing_sides(right, middle), (Side::Left, Side::Right));
    }

    #[test]
    fn the_curve_leaves_each_side_perpendicular() {
        let from = rect(0.0, 0.0, 100.0, 100.0);
        let to = rect(300.0, 200.0, 100.0, 100.0);
        for (from_side, to_side) in
            [(Side::Right, Side::Left), (Side::Top, Side::Bottom), (Side::Left, Side::Top), (Side::Bottom, Side::Right)]
        {
            let curve = curve(from, to, Some(from_side), Some(to_side));
            assert_eq!(curve.start, side_center(from, from_side));
            assert_eq!(curve.end, side_center(to, to_side));
            assert!(off_perpendicular(curve.start, curve.control_a, from_side).abs() < 1e-3);
            assert!(off_perpendicular(curve.end, curve.control_b, to_side).abs() < 1e-3);
            // Out of the node at the start, into it at the end.
            assert!((curve.control_a - curve.start).length() > 1.0);
            assert!((curve.control_b - curve.end).length() > 1.0);
        }
    }

    #[test]
    fn an_unnamed_side_is_the_facing_one() {
        let from = rect(0.0, 0.0, 100.0, 100.0);
        let to = rect(400.0, 0.0, 100.0, 100.0);
        let curve = curve(from, to, None, None);
        assert_eq!(curve.start, side_center(from, Side::Right));
        assert_eq!(curve.end, side_center(to, Side::Left));
    }

    #[test]
    fn the_curve_runs_between_its_ends() {
        let from = rect(0.0, 0.0, 100.0, 100.0);
        let to = rect(400.0, 0.0, 100.0, 100.0);
        let curve = curve(from, to, None, None);
        // Straight from the right side of one card to the left side of the other.
        assert!(close(curve.start, Vec2::new(100.0, 50.0)));
        assert!(close(curve.end, Vec2::new(400.0, 50.0)));
        assert_eq!(curve.control_a.y, curve.start.y);
        assert_eq!(curve.control_b.y, curve.end.y);
        assert!(curve.control_a.x > curve.start.x && curve.control_b.x < curve.end.x);
        assert!(curve.end_direction().x > 0.0);
        assert!(curve.start_direction().x < 0.0, "an arrow at the start points back out of the card");
    }

    #[test]
    fn the_arrow_head_points_along_the_curve() {
        let head = arrow_head(Vec2::new(100.0, 0.0), Vec2::new(2.0, 0.0), 10.0);
        assert_eq!(head[0], Vec2::new(100.0, 0.0));
        assert!(close(head[1], Vec2::new(90.0, 5.0)));
        assert!(close(head[2], Vec2::new(90.0, -5.0)));
        // A curve that goes nowhere still gives a triangle.
        let flat = arrow_head(Vec2::ZERO, Vec2::ZERO, 4.0);
        assert!(!close(flat[1], flat[2]));
    }
}
