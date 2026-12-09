//! Where a box being moved, or a card being sized, lands: on the grid, or on
//! the edge or the middle of another card.
//!
//! No window and no gpui here: the view paints the guides this returns.

use olivin_core::{Rect, Vec2};

use crate::select::Handle;

/// How near a line has to be to snap to it, in view pixels.
pub const LIMIT: f32 = 8.0;
/// Step of the grid, in world units.
pub const GRID: f32 = 20.0;

/// One line to paint: `at` is the world x of a vertical line or the world y of
/// a horizontal one, and `from`..`to` the span along the other axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Guide {
    pub vertical: bool,
    pub at: f32,
    pub from: f32,
    pub to: f32,
}

/// Where a box should go, and the lines to paint while it is there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapped {
    pub offset: Vec2,
    pub guides: Vec<Guide>,
}

/// What may snap, and to what.
pub struct Snap<'a> {
    /// The cards nothing of the change moves.
    pub targets: &'a [Rect],
    /// The part of the board a card must be in to be a target, in world units.
    pub view: Rect,
    pub zoom: f32,
    pub grid: bool,
    pub objects: bool,
}

impl Snap<'_> {
    /// Where a box moved to `box_` should go instead, and the guides to paint.
    pub fn moving(&self, box_: Rect) -> Snapped {
        let mut offset = Vec2::ZERO;
        let mut guides = Vec::new();
        for axis in Axis::ALL {
            let hit = if self.objects { self.nearest(axis, box_, &axis.at(box_)) } else { None };
            match hit {
                Some((by, guide)) => {
                    offset = axis.push(offset, by);
                    guides.push(guide);
                }
                None if self.grid => offset = axis.push(offset, grid(axis.min(box_))),
                None => {}
            }
        }
        Snapped { offset, guides }
    }

    /// `rect` with the edges `handle` moves snapped, and the guides to paint.
    pub fn sizing(&self, rect: Rect, handle: Handle) -> (Rect, Vec<Guide>) {
        let mut snap = rect;
        let mut guides = Vec::new();
        for axis in Axis::ALL {
            let Some(edge) = axis.moving(handle) else {
                continue;
            };
            let at = edge.at(axis, snap);
            let hit = if self.objects { self.nearest(axis, snap, &[at]) } else { None };
            match hit {
                Some((by, guide)) => {
                    snap = axis.stretch(snap, edge, by);
                    guides.push(guide);
                }
                None if self.grid => snap = axis.stretch(snap, edge, grid(at)),
                None => {}
            }
        }
        (snap, guides)
    }

    /// The nearest line of a target within reach of one of `lines`, as the
    /// move along `axis` it takes and the guide through it.
    fn nearest(&self, axis: Axis, moving: Rect, lines: &[f32]) -> Option<(f32, Guide)> {
        let limit = LIMIT / self.zoom.max(f32::EPSILON);
        let mut best: Option<(f32, f32, f32, Rect)> = None;
        for target in self.targets {
            if !self.view.intersects(*target) {
                continue;
            }
            for at in axis.at(*target) {
                for line in lines {
                    let offset = at - line;
                    if offset.abs() >= limit {
                        continue;
                    }
                    if best.is_none_or(|(distance, ..)| offset.abs() < distance) {
                        best = Some((offset.abs(), offset, at, *target));
                    }
                }
            }
        }
        let (_, offset, at, target) = best?;
        Some((offset, axis.guide(at, axis.shift(moving, offset), target)))
    }
}

/// The offset that puts `value` on the grid.
fn grid(value: f32) -> f32 {
    (value / GRID).round() * GRID - value
}

/// The axis a snap happens along.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Axis {
    X,
    Y,
}

impl Axis {
    const ALL: [Self; 2] = [Self::X, Self::Y];

    /// The leading edge, the middle and the trailing edge of `rect`.
    fn at(self, rect: Rect) -> [f32; 3] {
        let centre = rect.center();
        match self {
            Self::X => [rect.min.x, centre.x, rect.max.x],
            Self::Y => [rect.min.y, centre.y, rect.max.y],
        }
    }

    fn min(self, rect: Rect) -> f32 {
        match self {
            Self::X => rect.min.x,
            Self::Y => rect.min.y,
        }
    }

    /// The edge of `handle` this axis moves, if any.
    fn moving(self, handle: Handle) -> Option<Edge> {
        match self {
            Self::X if handle.moves_left() => Some(Edge::Min),
            Self::X if handle.moves_right() => Some(Edge::Max),
            Self::Y if handle.moves_top() => Some(Edge::Min),
            Self::Y if handle.moves_bottom() => Some(Edge::Max),
            _ => None,
        }
    }

    fn push(self, at: Vec2, by: f32) -> Vec2 {
        match self {
            Self::X => Vec2::new(at.x + by, at.y),
            Self::Y => Vec2::new(at.x, at.y + by),
        }
    }

    fn shift(self, rect: Rect, by: f32) -> Rect {
        let mut rect = rect;
        match self {
            Self::X => {
                rect.min.x += by;
                rect.max.x += by;
            }
            Self::Y => {
                rect.min.y += by;
                rect.max.y += by;
            }
        }
        rect
    }

    fn stretch(self, rect: Rect, edge: Edge, by: f32) -> Rect {
        let mut rect = rect;
        match (self, edge) {
            (Self::X, Edge::Min) => rect.min.x += by,
            (Self::X, Edge::Max) => rect.max.x += by,
            (Self::Y, Edge::Min) => rect.min.y += by,
            (Self::Y, Edge::Max) => rect.max.y += by,
        }
        rect
    }

    /// The line through `at`, reaching from the start of one box to the end of
    /// the other.
    fn guide(self, at: f32, moving: Rect, target: Rect) -> Guide {
        let (from, to) = match self {
            Self::X => (moving.min.y.min(target.min.y), moving.max.y.max(target.max.y)),
            Self::Y => (moving.min.x.min(target.min.x), moving.max.x.max(target.max.x)),
        };
        Guide { vertical: self == Self::X, at, from, to }
    }
}

/// One edge of a box along an axis.
#[derive(Clone, Copy)]
enum Edge {
    Min,
    Max,
}

impl Edge {
    fn at(self, axis: Axis, rect: Rect) -> f32 {
        match (axis, self) {
            (Axis::X, Self::Min) => rect.min.x,
            (Axis::X, Self::Max) => rect.max.x,
            (Axis::Y, Self::Min) => rect.min.y,
            (Axis::Y, Self::Max) => rect.max.y,
        }
    }
}
