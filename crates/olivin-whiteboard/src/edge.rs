//! The shape of an edge: where it meets a side, the curve between two points
//! and the arrowhead at its end.

use olivin_canvas::Side;
use olivin_core::{Rect, Vec2};

/// The middle of one side of `rect`, where an edge meets a node.
pub fn port(rect: Rect, side: Side) -> Vec2 {
    let center = rect.center();
    match side {
        Side::Top => Vec2::new(center.x, rect.min.y),
        Side::Right => Vec2::new(rect.max.x, center.y),
        Side::Bottom => Vec2::new(center.x, rect.max.y),
        Side::Left => Vec2::new(rect.min.x, center.y),
    }
}

/// The side across the node.
pub fn opposite(side: Side) -> Side {
    match side {
        Side::Top => Side::Bottom,
        Side::Right => Side::Left,
        Side::Bottom => Side::Top,
        Side::Left => Side::Right,
    }
}

fn normal(side: Side) -> Vec2 {
    match side {
        Side::Top => Vec2::new(0.0, -1.0),
        Side::Right => Vec2::new(1.0, 0.0),
        Side::Bottom => Vec2::new(0.0, 1.0),
        Side::Left => Vec2::new(-1.0, 0.0),
    }
}

/// A cubic bezier, in world units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curve {
    pub start: Vec2,
    pub control_a: Vec2,
    pub control_b: Vec2,
    pub end: Vec2,
}

/// The curve from `start` to `end`, leaving each end perpendicular to its
/// side.
pub fn curve(start: Vec2, from_side: Side, end: Vec2, to_side: Side) -> Curve {
    let reach = (end - start).length() * 0.5;
    Curve { start, control_a: start + normal(from_side) * reach, control_b: end + normal(to_side) * reach, end }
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

    /// The point halfway along the curve, where its label goes.
    pub fn middle(self) -> Vec2 {
        (self.start + self.control_a * 3.0 + self.control_b * 3.0 + self.end) / 8.0
    }

    /// The area the curve covers in world units, grown by `arrow` on every
    /// side so that an arrowhead at either tip stays inside it. The control
    /// points hold the whole curve, which is enough to tell an edge in view
    /// from one far outside it.
    pub fn bounds(self, arrow: f32) -> Rect {
        Rect::bounding([self.start, self.control_a, self.control_b, self.end]).unwrap_or_default().expand(arrow)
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
        let normal = normal(side);
        along.x * normal.y - along.y * normal.x
    }

    #[test]
    fn a_port_is_the_middle_of_its_side() {
        let rect = rect(0.0, 0.0, 100.0, 60.0);
        assert_eq!(port(rect, Side::Top), Vec2::new(50.0, 0.0));
        assert_eq!(port(rect, Side::Right), Vec2::new(100.0, 30.0));
        assert_eq!(port(rect, Side::Bottom), Vec2::new(50.0, 60.0));
        assert_eq!(port(rect, Side::Left), Vec2::new(0.0, 30.0));
        assert_eq!(opposite(Side::Top), Side::Bottom);
        assert_eq!(opposite(Side::Bottom), Side::Top);
        assert_eq!(opposite(Side::Left), Side::Right);
        assert_eq!(opposite(opposite(Side::Right)), Side::Right);
    }

    #[test]
    fn the_curve_leaves_each_side_perpendicular() {
        for (from_side, to_side) in
            [(Side::Right, Side::Left), (Side::Top, Side::Bottom), (Side::Left, Side::Top), (Side::Bottom, Side::Right)]
        {
            let start = Vec2::new(100.0, 50.0);
            let end = Vec2::new(400.0, 250.0);
            let curve = curve(start, from_side, end, to_side);
            assert_eq!(curve.start, start);
            assert_eq!(curve.end, end);
            assert!(off_perpendicular(curve.start, curve.control_a, from_side).abs() < 1e-3);
            assert!(off_perpendicular(curve.end, curve.control_b, to_side).abs() < 1e-3);
            // Out of the node at the start, into it at the end.
            assert!((curve.control_a - curve.start).length() > 1.0);
            assert!((curve.control_b - curve.end).length() > 1.0);
        }
    }

    #[test]
    fn the_curve_runs_between_its_ends() {
        let curve = curve(Vec2::new(100.0, 50.0), Side::Right, Vec2::new(400.0, 50.0), Side::Left);
        assert_eq!(curve.control_a.y, curve.start.y);
        assert_eq!(curve.control_b.y, curve.end.y);
        assert!(curve.control_a.x > curve.start.x && curve.control_b.x < curve.end.x);
        assert!(curve.end_direction().x > 0.0);
        assert!(curve.start_direction().x < 0.0, "an arrow at the start points back out of the card");
    }

    #[test]
    fn the_middle_is_halfway_along_the_curve() {
        let straight = curve(Vec2::new(0.0, 0.0), Side::Right, Vec2::new(100.0, 0.0), Side::Left);
        assert!(close(straight.middle(), Vec2::new(50.0, 0.0)));
        // An S curve still passes halfway between its ends at its middle.
        let s_curve = curve(Vec2::new(0.0, 0.0), Side::Right, Vec2::new(100.0, 200.0), Side::Left);
        assert_eq!(s_curve.middle().x, 50.0);
        assert_eq!(s_curve.middle().y, 100.0);
    }

    #[test]
    fn the_bounds_of_a_curve_are_its_box_grown_for_its_arrows() {
        let straight = curve(Vec2::new(0.0, 0.0), Side::Right, Vec2::new(100.0, 0.0), Side::Left);
        assert_eq!(straight.bounds(6.0), rect(-6.0, -6.0, 112.0, 12.0));
        // A curve that bows out keeps the control points that pull it there.
        let bowed = curve(Vec2::new(0.0, 0.0), Side::Left, Vec2::new(0.0, 100.0), Side::Left);
        assert!(bowed.bounds(0.0).contains(Vec2::new(-50.0, 50.0)));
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
