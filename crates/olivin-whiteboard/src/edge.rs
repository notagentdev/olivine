//! The shape of an edge: where it meets a side, the line it takes between two
//! cards in each of the three ways, and the arrowhead at its end.

use olivin_canvas::{Side, Way};
use olivin_core::{Rect, Vec2};

/// How far a square line runs straight out of a card before it turns, in
/// world units.
pub const OUT: f32 = 20.0;
/// How many straight steps a curve is walked in.
const SAMPLES: usize = 24;
/// Below this, two points are one, in world units.
const SAME: f32 = 0.01;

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

/// The side of `rect` that faces `point`, as two cards face each other.
pub fn facing(rect: Rect, point: Vec2) -> Side {
    let delta = point - rect.center();
    if delta.x.abs() >= delta.y.abs() {
        if delta.x >= 0.0 { Side::Right } else { Side::Left }
    } else if delta.y >= 0.0 {
        Side::Bottom
    } else {
        Side::Top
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

/// The line of a link, whichever way it takes, in world units: the hit test,
/// the middle, the bounds, the arrowheads, the handles and the paint all read
/// this one.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub start: Vec2,
    pub end: Vec2,
    pub bend: Bend,
}

/// What lies between the two ends of a line.
#[derive(Clone, Debug, PartialEq)]
pub enum Bend {
    /// A cubic bezier with these two control points.
    Curve(Vec2, Vec2),
    /// Straight pieces through these corners; none for a straight line.
    Corners(Vec<Vec2>),
}

/// The curve from `start` to `end`, leaving each end perpendicular to its
/// side.
pub fn curve(start: Vec2, from_side: Side, end: Vec2, to_side: Side) -> Line {
    let reach = (end - start).length() * 0.5;
    Line { start, end, bend: Bend::Curve(start + normal(from_side) * reach, end + normal(to_side) * reach) }
}

/// How far a loop reaches out of its card, in world units.
const LOOP_REACH: f32 = 60.0;

/// A link from a card to itself: out of `from_side` and back into `to_side`, as a loop outside the card. On one
/// side both ends stand apart on it, so the loop is seen; from one side to the one across the card the loop goes
/// round the card, over the top or under the bottom, never through it.
pub fn self_loop(rect: Rect, from_side: Side, to_side: Side) -> Line {
    let out = normal(from_side);
    // The way the loop turns: along the card, then out of it.
    let along = Vec2::new(-out.y, out.x);
    if to_side == opposite(from_side) {
        // Across the card: out of one side, round the card and in at the other. A curve between the two ports would
        // only cut through the card, however far its controls reach out.
        let (start, end) = (port(rect, from_side), port(rect, to_side));
        let a = start + out * LOOP_REACH;
        let b = end - out * LOOP_REACH;
        let half = if along.x == 0.0 { rect.height() / 2.0 } else { rect.width() / 2.0 };
        let round = rect.center() + along * (half + LOOP_REACH);
        let corners = if along.x == 0.0 {
            vec![a, Vec2::new(a.x, round.y), Vec2::new(b.x, round.y), b]
        } else {
            vec![a, Vec2::new(round.x, a.y), Vec2::new(round.x, b.y), b]
        };
        return Line { start, end, bend: Bend::Corners(corners) };
    }
    let (start, end) = if from_side == to_side {
        let length = if out.x == 0.0 { rect.width() } else { rect.height() };
        let apart = (length / 4.0).min(40.0);
        (port(rect, from_side) - along * apart, port(rect, from_side) + along * apart)
    } else {
        (port(rect, from_side), port(rect, to_side))
    };
    let reach = LOOP_REACH + (end - start).length() / 2.0;
    Line { start, end, bend: Bend::Curve(start + out * reach, end + normal(to_side) * reach) }
}

/// The line from `from_side` of `from` to `to_side` of `to`, the way `way`
/// says.
pub fn route(way: Way, from: Rect, from_side: Side, to: Rect, to_side: Side) -> Line {
    let start = port(from, from_side);
    let end = port(to, to_side);
    match way {
        Way::Curved => curve(start, from_side, end, to_side),
        Way::Straight => Line { start, end, bend: Bend::Corners(Vec::new()) },
        Way::Square => square(from, from_side, to, to_side),
    }
}

/// The point of the bezier `start`, `a`, `b`, `end` at `t`.
pub(crate) fn bezier(start: Vec2, a: Vec2, b: Vec2, end: Vec2, t: f32) -> Vec2 {
    let left = 1.0 - t;
    start * (left * left * left) + a * (3.0 * left * left * t) + b * (3.0 * left * t * t) + end * (t * t * t)
}

impl Line {
    /// Every point the line passes, a curve walked in straight steps.
    pub fn points(&self) -> Vec<Vec2> {
        match &self.bend {
            Bend::Curve(a, b) => {
                (0..=SAMPLES).map(|step| bezier(self.start, *a, *b, self.end, step as f32 / SAMPLES as f32)).collect()
            }
            Bend::Corners(corners) => {
                std::iter::once(self.start).chain(corners.iter().copied()).chain(std::iter::once(self.end)).collect()
            }
        }
    }

    /// The direction the line arrives in, for the arrowhead at the `to` end.
    pub fn end_direction(&self) -> Vec2 {
        let before = match &self.bend {
            Bend::Curve(_, b) => *b,
            Bend::Corners(corners) => corners.last().copied().unwrap_or(self.start),
        };
        let direction = self.end - before;
        if direction.length_squared() > 1e-6 { direction } else { self.end - self.start }
    }

    /// The direction the line leaves in, for an arrowhead at the `from` end,
    /// which points back out of the node.
    pub fn start_direction(&self) -> Vec2 {
        let after = match &self.bend {
            Bend::Curve(a, _) => *a,
            Bend::Corners(corners) => corners.first().copied().unwrap_or(self.end),
        };
        let direction = self.start - after;
        if direction.length_squared() > 1e-6 { direction } else { self.start - self.end }
    }

    /// The point halfway along the line, where its label goes.
    pub fn middle(&self) -> Vec2 {
        match &self.bend {
            Bend::Curve(a, b) => (self.start + *a * 3.0 + *b * 3.0 + self.end) / 8.0,
            Bend::Corners(_) => halfway(&self.points()),
        }
    }

    /// The area the line covers in world units, grown by `arrow` on every side
    /// so that an arrowhead at either tip stays inside it. The control points
    /// hold the whole of a curve, which is enough to tell an edge in view from
    /// one far outside it.
    pub fn bounds(&self, arrow: f32) -> Rect {
        let points = match &self.bend {
            Bend::Curve(a, b) => vec![self.start, *a, *b, self.end],
            Bend::Corners(_) => self.points(),
        };
        Rect::bounding(points).unwrap_or_default().expand(arrow)
    }

    /// How far `point` lies from the line, in world units.
    pub fn distance(&self, point: Vec2) -> f32 {
        pieces(&self.points()).map(|(a, b)| segment(a, b, point)).fold(f32::INFINITY, f32::min)
    }
}

/// Each straight piece between two points that follow each other.
fn pieces(points: &[Vec2]) -> impl Iterator<Item = (Vec2, Vec2)> + '_ {
    points.windows(2).filter_map(|pair| match pair {
        [a, b] => Some((*a, *b)),
        _ => None,
    })
}

/// The point half the length along the pieces through `points`.
fn halfway(points: &[Vec2]) -> Vec2 {
    let mut left = pieces(points).map(|(a, b)| (b - a).length()).sum::<f32>() / 2.0;
    for (a, b) in pieces(points) {
        let length = (b - a).length();
        if length >= left && length > 0.0 {
            return a + (b - a) * (left / length);
        }
        left -= length;
    }
    points.first().copied().unwrap_or_default()
}

/// How far `point` lies from the straight line from `a` to `b`.
pub(crate) fn segment(a: Vec2, b: Vec2, point: Vec2) -> f32 {
    let along = b - a;
    let length = along.length_squared();
    let t = if length > 0.0 {
        let to = point - a;
        ((to.x * along.x + to.y * along.y) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (point - (a + along * t)).length()
}

/// The square line: straight out of both cards by at least [`OUT`], then only
/// horizontal and vertical pieces. Of the ways that turn only at right angles
/// and never run back over themselves, the one that crosses no card and is
/// shortest with the fewest turns.
fn square(from: Rect, from_side: Side, to: Rect, to_side: Side) -> Line {
    let start = port(from, from_side);
    let end = port(to, to_side);
    let a = start + normal(from_side) * OUT;
    let b = end + normal(to_side) * OUT;
    let middle = (a + b) / 2.0;
    let around = from.union(to).expand(OUT);
    // On a tie the earlier one wins: a turn halfway before a turn at a card.
    let between = [
        vec![Vec2::new(middle.x, a.y), Vec2::new(middle.x, b.y)],
        vec![Vec2::new(a.x, middle.y), Vec2::new(b.x, middle.y)],
        vec![Vec2::new(b.x, a.y)],
        vec![Vec2::new(a.x, b.y)],
        vec![Vec2::new(a.x, around.min.y), Vec2::new(b.x, around.min.y)],
        vec![Vec2::new(a.x, around.max.y), Vec2::new(b.x, around.max.y)],
        vec![Vec2::new(around.min.x, a.y), Vec2::new(around.min.x, b.y)],
        vec![Vec2::new(around.max.x, a.y), Vec2::new(around.max.x, b.y)],
    ];
    let mut best: Option<(f32, Vec<Vec2>)> = None;
    for corners in between {
        let mut points = vec![start, a];
        points.extend(corners);
        points.extend([b, end]);
        let Some(points) = squared(points) else {
            continue;
        };
        if overlapping(&points) {
            continue;
        }
        let length: f32 = pieces(&points).map(|(p, q)| (q - p).length()).sum();
        let crossed = pieces(&points).filter(|(p, q)| through(*p, *q, from) || through(*p, *q, to)).count();
        let score = length + points.len() as f32 * OUT + crossed as f32 * 1e6;
        if best.as_ref().is_none_or(|(least, _)| score < *least) {
            best = Some((score, points));
        }
    }
    // shortcut: cards that overlap may leave no square way; the line then
    // goes straight between the two points out of the cards. Upgrade with a
    // search around the cards if overlapping cards are linked often.
    let corners = match best {
        Some((_, points)) => points.get(1..points.len().saturating_sub(1)).map(<[Vec2]>::to_vec).unwrap_or_default(),
        None => vec![a, b],
    };
    Line { start, end, bend: Bend::Corners(corners) }
}

/// `points` without repeats and with every straight run as one piece. `None`
/// when a piece is not horizontal or vertical, or when the line turns back.
fn squared(points: Vec<Vec2>) -> Option<Vec<Vec2>> {
    let mut out: Vec<Vec2> = Vec::new();
    for point in points {
        if out.last().is_some_and(|last| (*last - point).length() < SAME) {
            continue;
        }
        if let Some(last) = out.last() {
            let step = point - *last;
            if step.x.abs() >= SAME && step.y.abs() >= SAME {
                return None;
            }
        }
        if let [.., before, last] = out.as_slice() {
            let one = *last - *before;
            let two = point - *last;
            let level = |step: Vec2| step.y.abs() < SAME;
            if level(one) == level(two) {
                if one.x * two.x + one.y * two.y < 0.0 {
                    return None;
                }
                out.pop();
            }
        }
        out.push(point);
    }
    Some(out)
}

/// Whether two pieces that do not follow each other lie over each other.
fn overlapping(points: &[Vec2]) -> bool {
    let all: Vec<(Vec2, Vec2)> = pieces(points).collect();
    all.iter().enumerate().any(|(index, one)| all.iter().skip(index + 2).any(|two| over(*one, *two)))
}

/// Whether two horizontal or vertical pieces share a stretch of their line.
fn over((a, b): (Vec2, Vec2), (c, d): (Vec2, Vec2)) -> bool {
    let shared = |p: f32, q: f32, r: f32, s: f32| p.max(q).min(r.max(s)) - p.min(q).max(r.min(s)) > SAME;
    let level = (a.y - b.y).abs() < SAME && (c.y - d.y).abs() < SAME && (a.y - c.y).abs() < SAME;
    let upright = (a.x - b.x).abs() < SAME && (c.x - d.x).abs() < SAME && (a.x - c.x).abs() < SAME;
    (level && shared(a.x, b.x, c.x, d.x)) || (upright && shared(a.y, b.y, c.y, d.y))
}

/// Whether the horizontal or vertical piece from `a` to `b` runs through the
/// inside of `rect`, not only along its edge.
fn through(a: Vec2, b: Vec2, rect: Rect) -> bool {
    let (low, high) = (Vec2::new(a.x.min(b.x), a.y.min(b.y)), Vec2::new(a.x.max(b.x), a.y.max(b.y)));
    low.x < rect.max.x - SAME && high.x > rect.min.x + SAME && low.y < rect.max.y - SAME && high.y > rect.min.y + SAME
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
mod loop_tests {
    use super::*;

    #[test]
    fn a_loop_leaves_and_comes_back_outside_its_card() {
        let rect = Rect::from_origin_size(Vec2::ZERO, Vec2::new(200.0, 100.0));
        let same = self_loop(rect, Side::Top, Side::Top);
        assert!(same.start.y == 0.0 && same.end.y == 0.0 && same.start.x < same.end.x, "both ends on the top side");
        assert!(same.points().iter().all(|point| point.y <= 0.0), "the loop stands above the card");
        assert!(same.points().iter().any(|point| point.y < -40.0), "and reaches out of it");
        let corner = self_loop(rect, Side::Right, Side::Bottom);
        assert_eq!((corner.start, corner.end), (Vec2::new(200.0, 50.0), Vec2::new(100.0, 100.0)));
    }

    #[test]
    fn a_loop_from_one_side_to_the_side_across_goes_round_the_card() {
        let rect = Rect::from_origin_size(Vec2::new(100.0, 100.0), Vec2::new(200.0, 100.0));
        let pairs = [(Side::Left, Side::Right), (Side::Right, Side::Left), (Side::Top, Side::Bottom)];
        for (from_side, to_side) in pairs {
            let line = self_loop(rect, from_side, to_side);
            assert_eq!(line.start, port(rect, from_side), "it leaves the side it began at");
            assert_eq!(line.end, port(rect, to_side), "and comes back into the other one");
            let points = line.points();
            let inner = points.iter().enumerate().filter(|(index, _)| *index > 0 && index + 1 < points.len());
            for (index, point) in inner {
                assert!(!rect.contains(*point), "point {index} at {point:?} lies in the card");
            }
            let round = |point: &Vec2| {
                (rect.min.y - point.y).max(point.y - rect.max.y).max(rect.min.x - point.x).max(point.x - rect.max.x)
            };
            assert!(points.iter().any(|point| round(point) > LOOP_REACH / 2.0), "it stands out of the card");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDES: [Side; 4] = [Side::Top, Side::Right, Side::Bottom, Side::Left];

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect::from_origin_size(Vec2::new(x, y), Vec2::new(width, height))
    }

    fn close(a: Vec2, b: Vec2) -> bool {
        (a - b).length() < 1e-3
    }

    /// The two control points of a curve.
    fn controls(line: &Line) -> (Vec2, Vec2) {
        match line.bend {
            Bend::Curve(a, b) => (a, b),
            Bend::Corners(_) => panic!("not a curve"),
        }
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
        assert_eq!(facing(rect, Vec2::new(300.0, 40.0)), Side::Right);
        assert_eq!(facing(rect, Vec2::new(-300.0, 40.0)), Side::Left);
        assert_eq!(facing(rect, Vec2::new(50.0, 300.0)), Side::Bottom);
        assert_eq!(facing(rect, Vec2::new(50.0, -300.0)), Side::Top);
    }

    #[test]
    fn the_curve_leaves_each_side_perpendicular() {
        for (from_side, to_side) in
            [(Side::Right, Side::Left), (Side::Top, Side::Bottom), (Side::Left, Side::Top), (Side::Bottom, Side::Right)]
        {
            let start = Vec2::new(100.0, 50.0);
            let end = Vec2::new(400.0, 250.0);
            let curve = curve(start, from_side, end, to_side);
            let (a, b) = controls(&curve);
            assert_eq!(curve.start, start);
            assert_eq!(curve.end, end);
            assert!(off_perpendicular(curve.start, a, from_side).abs() < 1e-3);
            assert!(off_perpendicular(curve.end, b, to_side).abs() < 1e-3);
            // Out of the node at the start, into it at the end.
            assert!((a - curve.start).length() > 1.0);
            assert!((b - curve.end).length() > 1.0);
        }
    }

    #[test]
    fn the_curve_runs_between_its_ends() {
        let curve = curve(Vec2::new(100.0, 50.0), Side::Right, Vec2::new(400.0, 50.0), Side::Left);
        let (a, b) = controls(&curve);
        assert_eq!(a.y, curve.start.y);
        assert_eq!(b.y, curve.end.y);
        assert!(a.x > curve.start.x && b.x < curve.end.x);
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

    #[test]
    fn a_straight_line_runs_from_the_middle_of_a_side_to_the_middle_of_a_side() {
        let line = route(
            Way::Straight,
            rect(0.0, 0.0, 100.0, 100.0),
            Side::Right,
            rect(300.0, 200.0, 100.0, 100.0),
            Side::Top,
        );
        assert_eq!(line.start, Vec2::new(100.0, 50.0));
        assert_eq!(line.end, Vec2::new(350.0, 200.0));
        assert_eq!(line.bend, Bend::Corners(Vec::new()));
        assert!(close(line.middle(), Vec2::new(225.0, 125.0)));
        assert!(close(line.end_direction(), Vec2::new(250.0, 150.0)));
    }

    /// The target card for a test of the square way: in front of `side` of the
    /// card at the origin, behind it or beside it.
    fn placed(side: Side, where_: usize) -> Rect {
        let out = normal(side) * 300.0;
        let offset = match where_ {
            0 => out,
            1 => out * -1.0,
            _ => Vec2::new(-out.y, out.x),
        };
        rect(offset.x, offset.y, 100.0, 100.0)
    }

    #[test]
    fn a_square_line_turns_only_at_right_angles_and_leaves_both_cards_straight_out() {
        let from = rect(0.0, 0.0, 100.0, 100.0);
        for from_side in SIDES {
            for to_side in SIDES {
                for where_ in 0..3 {
                    let to = placed(from_side, where_);
                    let line = route(Way::Square, from, from_side, to, to_side);
                    let points = line.points();
                    let all: Vec<(Vec2, Vec2)> = pieces(&points).collect();
                    let case = format!("{from_side:?} to {to_side:?}, place {where_}: {points:?}");
                    for (a, b) in &all {
                        assert!((a.x - b.x).abs() < SAME || (a.y - b.y).abs() < SAME, "a piece is not level: {case}");
                        assert!((*b - *a).length() >= SAME, "an empty piece: {case}");
                    }
                    for pair in all.windows(2) {
                        let [(a, b), (_, c)] = pair else { continue };
                        let (one, two) = (*b - *a, *c - *b);
                        assert!((one.x * two.x + one.y * two.y).abs() < SAME, "not a right angle: {case}");
                    }
                    let (first, last) =
                        (all.first().copied().unwrap_or_default(), all.last().copied().unwrap_or_default());
                    let out = first.1 - first.0;
                    assert!(
                        close(out / out.length(), normal(from_side)),
                        "the first piece leaves straight out: {case}"
                    );
                    assert!(out.length() >= OUT - SAME, "at least {OUT} out: {case}");
                    let into = last.0 - last.1;
                    assert!(close(into / into.length(), normal(to_side)), "the last piece comes straight in: {case}");
                    assert!(into.length() >= OUT - SAME, "at least {OUT} in: {case}");
                    assert!(!overlapping(&points), "two pieces lie over each other: {case}");
                    for (a, b) in &all {
                        assert!(!through(*a, *b, from) && !through(*a, *b, to), "a piece crosses a card: {case}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_middle_and_the_hit_test_lie_on_every_way() {
        let from = rect(0.0, 0.0, 100.0, 100.0);
        let to = rect(300.0, 250.0, 100.0, 100.0);
        for way in [Way::Curved, Way::Straight, Way::Square] {
            let line = route(way, from, Side::Bottom, to, Side::Left);
            assert!(line.distance(line.middle()) < 0.5, "the middle of {way:?} is on it");
            for point in line.points() {
                assert!(line.distance(point) < 1e-3, "{point:?} lies on {way:?}");
            }
            assert!(line.distance(line.middle() + Vec2::new(40.0, -40.0)) > 5.0, "a point off {way:?} is not on it");
            assert!(line.bounds(0.0).contains(line.middle()));
        }
        // The square way: the middle is half of its length along it.
        let square = route(Way::Square, from, Side::Right, rect(300.0, 0.0, 100.0, 100.0), Side::Left);
        assert_eq!(square.points(), vec![Vec2::new(100.0, 50.0), Vec2::new(300.0, 50.0)]);
        assert!(close(square.middle(), Vec2::new(200.0, 50.0)));
        let bent = route(Way::Square, from, Side::Right, rect(300.0, 200.0, 100.0, 100.0), Side::Left);
        assert_eq!(
            bent.points(),
            vec![Vec2::new(100.0, 50.0), Vec2::new(200.0, 50.0), Vec2::new(200.0, 250.0), Vec2::new(300.0, 250.0)]
        );
        assert!(close(bent.middle(), Vec2::new(200.0, 150.0)));
        assert!(close(bent.end_direction() / bent.end_direction().length(), Vec2::new(1.0, 0.0)));
        assert!(close(bent.start_direction() / bent.start_direction().length(), Vec2::new(-1.0, 0.0)));
    }
}
