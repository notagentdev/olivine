//! Arranging the selection: lining the cards up, rows, columns, a grid,
//! distributing and justifying them.
//!
//! No window and no gpui here, so every rule below is tested directly.

use std::collections::HashSet;

use olivin_canvas::CanvasDoc;
use olivin_core::{Rect, Vec2};

/// Space an arrange leaves between cards, in world units.
pub const GAP: f32 = 20.0;

/// What `WhiteboardView::arrange` does to the selected cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrange {
    AlignLeft,
    AlignCenter,
    AlignRight,
    AlignTop,
    AlignMiddle,
    AlignBottom,
    Row,
    Column,
    Grid,
    DistributeHorizontal,
    DistributeVertical,
    JustifyHorizontal,
    JustifyVertical,
}

impl Arrange {
    /// How many cards it needs: distributing needs one in the middle.
    fn least(self) -> usize {
        match self {
            Self::DistributeHorizontal | Self::DistributeVertical => 3,
            _ => 2,
        }
    }
}

/// Arranges the nodes `ids` by `how`, in one go. The box every arrange works
/// from is the bounds of the selection before the change. False when it left
/// the document alone.
pub fn apply(doc: &mut CanvasDoc, ids: &[String], how: Arrange) -> bool {
    // Each card with what goes along with it, as the board is before the first move.
    let held: Vec<(&String, Vec<String>)> = ids.iter().map(|id| (id, doc.with_held(&[id]))).collect();
    // What lies in a selected group goes with the group. Of two groups that hold each other the first one counts.
    let goes_along = |at: usize, id: &String, own: &[String]| {
        held.iter()
            .enumerate()
            .any(|(other, (group, holds))| other != at && holds.contains(id) && (other < at || !own.contains(*group)))
    };
    let rects: Vec<(String, Rect)> = held
        .iter()
        .enumerate()
        .filter(|(at, (id, own))| !goes_along(*at, id, own))
        .filter_map(|(_, (id, _))| doc.node(id).map(|node| ((*id).clone(), node.rect())))
        .collect();
    if rects.len() < how.least() {
        return false;
    }
    let Some(box_) = rects.iter().map(|(_, rect)| *rect).reduce(Rect::union) else {
        return false;
    };
    let mut changed = false;
    let mut moved: HashSet<&String> = HashSet::new();
    for (id, to) in targets(&rects, box_, how) {
        let Some(from) = rects.iter().find(|(other, _)| *other == id).map(|(_, rect)| *rect) else {
            continue;
        };
        let delta = to.min - from.min;
        if delta != Vec2::ZERO {
            let along = held.iter().find(|(other, _)| **other == id).map(|(_, along)| along.as_slice());
            let along: Vec<String> = along.unwrap_or_default().iter().filter(|id| moved.insert(*id)).cloned().collect();
            doc.shift_nodes(&along, delta);
            changed = true;
        }
        if to.size() != from.size() && doc.resize_node(&id, to) {
            if to.width() != from.width() {
                doc.keep_mind_width(&id);
            }
            changed = true;
        }
    }
    changed
}

/// Where every node ends up.
fn targets(rects: &[(String, Rect)], box_: Rect, how: Arrange) -> Vec<(String, Rect)> {
    let centre = box_.center();
    let at = |rect: &Rect, min: Vec2| Rect::from_origin_size(min, rect.size());
    match how {
        Arrange::AlignLeft => put(rects, |rect| at(rect, Vec2::new(box_.min.x, rect.min.y))),
        Arrange::AlignCenter => put(rects, |rect| at(rect, Vec2::new(centre.x - rect.width() / 2.0, rect.min.y))),
        Arrange::AlignRight => put(rects, |rect| at(rect, Vec2::new(box_.max.x - rect.width(), rect.min.y))),
        Arrange::AlignTop => put(rects, |rect| at(rect, Vec2::new(rect.min.x, box_.min.y))),
        Arrange::AlignMiddle => put(rects, |rect| at(rect, Vec2::new(rect.min.x, centre.y - rect.height() / 2.0))),
        Arrange::AlignBottom => put(rects, |rect| at(rect, Vec2::new(rect.min.x, box_.max.y - rect.height()))),
        Arrange::JustifyHorizontal => put(rects, |rect| {
            Rect::from_origin_size(Vec2::new(box_.min.x, rect.min.y), Vec2::new(box_.width(), rect.height()))
        }),
        Arrange::JustifyVertical => put(rects, |rect| {
            Rect::from_origin_size(Vec2::new(rect.min.x, box_.min.y), Vec2::new(rect.width(), box_.height()))
        }),
        Arrange::Row => {
            let mut x = box_.min.x;
            let mut out = Vec::with_capacity(rects.len());
            for (id, rect) in sorted(rects, |rect| (rect.min.x, rect.min.y)) {
                out.push((id.clone(), at(rect, Vec2::new(x, box_.min.y))));
                x += rect.width() + GAP;
            }
            out
        }
        Arrange::Column => {
            let mut y = box_.min.y;
            let mut out = Vec::with_capacity(rects.len());
            for (id, rect) in sorted(rects, |rect| (rect.min.y, rect.min.x)) {
                out.push((id.clone(), at(rect, Vec2::new(box_.min.x, y))));
                y += rect.height() + GAP;
            }
            out
        }
        Arrange::Grid => {
            let cell = Vec2::new(
                rects.iter().map(|(_, rect)| rect.width()).fold(0.0, f32::max),
                rects.iter().map(|(_, rect)| rect.height()).fold(0.0, f32::max),
            );
            let columns = (rects.len() as f32).sqrt().ceil().max(1.0) as usize;
            let mut out = Vec::with_capacity(rects.len());
            for (index, (id, rect)) in sorted(rects, |rect| (rect.min.y, rect.min.x)).into_iter().enumerate() {
                let column = (index % columns) as f32;
                let row = (index / columns) as f32;
                let min = Vec2::new(box_.min.x + column * (cell.x + GAP), box_.min.y + row * (cell.y + GAP));
                out.push((id.clone(), at(rect, min)));
            }
            out
        }
        Arrange::DistributeHorizontal => {
            let order = sorted(rects, |rect| (rect.min.x, rect.min.y));
            let (Some(first), Some(last)) = (order.first(), order.last()) else {
                return Vec::new();
            };
            let span = last.1.max.x - first.1.min.x;
            let total: f32 = order.iter().map(|(_, rect)| rect.width()).sum();
            let gap = (span - total) / (order.len() - 1) as f32;
            let mut x = first.1.min.x;
            let mut out = Vec::with_capacity(order.len());
            for (id, rect) in order {
                out.push((id.clone(), at(rect, Vec2::new(x, rect.min.y))));
                x += rect.width() + gap;
            }
            out
        }
        Arrange::DistributeVertical => {
            let order = sorted(rects, |rect| (rect.min.y, rect.min.x));
            let (Some(first), Some(last)) = (order.first(), order.last()) else {
                return Vec::new();
            };
            let span = last.1.max.y - first.1.min.y;
            let total: f32 = order.iter().map(|(_, rect)| rect.height()).sum();
            let gap = (span - total) / (order.len() - 1) as f32;
            let mut y = first.1.min.y;
            let mut out = Vec::with_capacity(order.len());
            for (id, rect) in order {
                out.push((id.clone(), at(rect, Vec2::new(rect.min.x, y))));
                y += rect.height() + gap;
            }
            out
        }
    }
}

/// `rects` with `to` applied to each, keeping their order.
fn put(rects: &[(String, Rect)], to: impl Fn(&Rect) -> Rect) -> Vec<(String, Rect)> {
    rects.iter().map(|(id, rect)| (id.clone(), to(rect))).collect()
}

/// The cards in the order `by` gives, smallest first, ties in document order.
fn sorted(rects: &[(String, Rect)], by: fn(&Rect) -> (f32, f32)) -> Vec<&(String, Rect)> {
    let mut sorted: Vec<&(String, Rect)> = rects.iter().collect();
    sorted.sort_by(|a, b| {
        let (ax, ay) = by(&a.1);
        let (bx, by_) = by(&b.1);
        ax.total_cmp(&bx).then_with(|| ay.total_cmp(&by_))
    });
    sorted
}
