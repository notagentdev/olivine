//! Selecting cards with a box, the eight handles a selection is sized with,
//! one-axis moves and the copy an alt press makes.
//!
//! No window and no gpui here, so every rule below is tested directly.

use olivin_canvas::{CanvasDoc, Edge, MIN_NODE_SIZE, Node};
use olivin_core::{Rect, VaultPath, Vec2};

/// Side of the square painted on a corner, in view pixels.
pub const CORNER: f32 = 8.0;

/// One of the eight places a selection is sized from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

impl Handle {
    pub fn moves_left(self) -> bool {
        matches!(self, Self::TopLeft | Self::Left | Self::BottomLeft)
    }

    pub fn moves_right(self) -> bool {
        matches!(self, Self::TopRight | Self::Right | Self::BottomRight)
    }

    pub fn moves_top(self) -> bool {
        matches!(self, Self::TopLeft | Self::Top | Self::TopRight)
    }

    pub fn moves_bottom(self) -> bool {
        matches!(self, Self::BottomLeft | Self::Bottom | Self::BottomRight)
    }

    pub fn is_corner(self) -> bool {
        matches!(self, Self::TopLeft | Self::TopRight | Self::BottomRight | Self::BottomLeft)
    }
}

/// The four squares painted on the corners of `rect`, `size` view pixels wide.
pub fn corners(rect: Rect, size: f32) -> [Rect; 4] {
    let area = Vec2::new(size, size);
    [
        Rect::from_center_size(rect.min, area),
        Rect::from_center_size(Vec2::new(rect.max.x, rect.min.y), area),
        Rect::from_center_size(rect.max, area),
        Rect::from_center_size(Vec2::new(rect.min.x, rect.max.y), area),
    ]
}

/// The handle under `point`, `size` world units wide: a corner square, or the
/// band just outside an edge between two corners.
pub fn handle_at(rect: Rect, point: Vec2, size: f32) -> Option<Handle> {
    let corner = [Handle::TopLeft, Handle::TopRight, Handle::BottomRight, Handle::BottomLeft];
    if let Some(index) = corners(rect, size).iter().position(|area| area.contains(point)) {
        return corner.get(index).copied();
    }
    let half = size / 2.0;
    let min = rect.min;
    let max = rect.max;
    let bands = [
        (Handle::Left, Rect::new(Vec2::new(min.x - half, min.y + half), Vec2::new(min.x, max.y - half))),
        (Handle::Right, Rect::new(Vec2::new(max.x, min.y + half), Vec2::new(max.x + half, max.y - half))),
        (Handle::Top, Rect::new(Vec2::new(min.x + half, min.y - half), Vec2::new(max.x - half, min.y))),
        (Handle::Bottom, Rect::new(Vec2::new(min.x + half, max.y), Vec2::new(max.x - half, max.y + half))),
    ];
    bands
        .into_iter()
        .find(|(_, band)| half > 0.0 && band.width() >= 0.0 && band.height() >= 0.0 && band.contains(point))
        .map(|(handle, _)| handle)
}

/// The box `handle` makes of `start` when the pointer moved by `delta`. The
/// opposite edges stay where they are, the size never drops below
/// [`MIN_NODE_SIZE`], and `ratio` keeps the start ratio.
pub fn resize(start: Rect, handle: Handle, delta: Vec2, ratio: bool) -> Rect {
    let moved = stretch(start, handle, delta);
    let sized = if ratio { proportional(start, handle, moved) } else { moved };
    smallest(sized, handle)
}

/// The delta of a move held to one axis: the one the pointer went furthest
/// along.
pub fn axis(delta: Vec2) -> Vec2 {
    if delta.x.abs() >= delta.y.abs() { Vec2::new(delta.x, 0.0) } else { Vec2::new(0.0, delta.y) }
}

/// Copies the selected nodes and the edges between them. The copies sit on
/// top and are returned in the order they were made.
pub fn duplicate(doc: &mut CanvasDoc, ids: &[String]) -> Vec<String> {
    let sources: Vec<Node> = ids.iter().filter_map(|id| doc.node(id)).cloned().collect();
    let mut copies = Vec::with_capacity(sources.len());
    for source in &sources {
        let id = doc.add_text_node(source.rect(), "");
        if let Some(node) = doc.nodes.iter_mut().find(|node| node.id == id) {
            *node = source.clone();
            node.id = id.clone();
            // Give the copy its own attachment so editing it cannot overwrite the original.
            if let Some(drawing) = doc.drawings.get(&source.id).cloned() {
                let name = format!("Drawing {id}.svg");
                let folder = source.file.as_deref().and_then(VaultPath::new).and_then(|path| path.parent());
                node.file = Some(folder.and_then(|path| path.join(&name)).map(String::from).unwrap_or(name));
                doc.drawings.insert(id.clone(), drawing);
            }
        }
        doc.bring_to_front(&id);
        copies.push(id);
    }
    let pairs: Vec<(&str, &str)> =
        sources.iter().zip(&copies).map(|(source, copy)| (source.id.as_str(), copy.as_str())).collect();
    let inside: Vec<Edge> = doc
        .edges
        .iter()
        .filter(|edge| {
            let from = pairs.iter().any(|(old, _)| *old == edge.from_node);
            let to = pairs.iter().any(|(old, _)| *old == edge.to_node);
            from && to
        })
        .cloned()
        .collect();
    for edge in inside {
        let Some(from) = copy_of(&pairs, &edge.from_node) else {
            continue;
        };
        let Some(to) = copy_of(&pairs, &edge.to_node) else {
            continue;
        };
        let Some(id) = doc.add_edge(from, to) else {
            continue;
        };
        if let Some(copy) = doc.edges.iter_mut().find(|other| other.id == id) {
            *copy = edge;
            copy.id = id.clone();
            // The link keeps its look, and joins the copies it was made for.
            copy.from_node = from.to_owned();
            copy.to_node = to.to_owned();
        }
    }
    copies
}

/// Ends a box drag from `start` to `cursor`: everything the box touches is
/// selected, next to what `before` already held. True when that changed the
/// selection.
pub fn finish(doc: &CanvasDoc, selected: &mut Vec<String>, start: Vec2, cursor: Vec2, before: Vec<String>) -> bool {
    let box_ = Rect::new(
        Vec2::new(start.x.min(cursor.x), start.y.min(cursor.y)),
        Vec2::new(start.x.max(cursor.x), start.y.max(cursor.y)),
    );
    let mut ids = before;
    for id in doc.nodes_in(box_) {
        if !ids.iter().any(|other| other == id) {
            ids.push(id.to_owned());
        }
    }
    if *selected == ids {
        return false;
    }
    *selected = ids;
    true
}

/// Selects the card `id`, or adds it to the selection when `shift` is held.
/// True when that changed the selection.
pub fn card_press(selected: &mut Vec<String>, id: &str, shift: bool) -> bool {
    let before = selected.clone();
    if shift {
        match selected.iter().position(|other| other == id) {
            Some(index) => {
                selected.remove(index);
            }
            None => selected.push(id.to_owned()),
        }
    } else {
        *selected = vec![id.to_owned()];
    }
    *selected != before
}

/// The id of the copy of `old`, if it was copied.
fn copy_of<'a>(pairs: &[(&'a str, &'a str)], old: &str) -> Option<&'a str> {
    pairs.iter().find(|(source, _)| *source == old).map(|(_, copy)| *copy)
}

/// `start` with the edges `handle` moves following `delta`.
fn stretch(start: Rect, handle: Handle, delta: Vec2) -> Rect {
    let mut min = start.min;
    let mut max = start.max;
    if handle.moves_left() {
        min.x += delta.x;
    }
    if handle.moves_right() {
        max.x += delta.x;
    }
    if handle.moves_top() {
        min.y += delta.y;
    }
    if handle.moves_bottom() {
        max.y += delta.y;
    }
    Rect::new(min, max)
}

/// `moved` scaled to the start ratio, anchored on the edges `handle` keeps.
fn proportional(start: Rect, handle: Handle, moved: Rect) -> Rect {
    let size = start.size();
    let wide = moved.width() / size.x.max(1.0);
    let tall = moved.height() / size.y.max(1.0);
    let mut scale = if handle.is_corner() {
        if (wide - 1.0).abs() >= (tall - 1.0).abs() { wide } else { tall }
    } else if handle.moves_left() || handle.moves_right() {
        wide
    } else {
        tall
    };
    scale = scale.max((MIN_NODE_SIZE / size.x).max(MIN_NODE_SIZE / size.y));
    let scaled = size * scale;
    let centre = start.center();
    let mut min = start.min;
    let mut max = start.max;
    if handle.moves_left() {
        min.x = max.x - scaled.x;
    } else if handle.moves_right() {
        max.x = min.x + scaled.x;
    } else {
        min.x = centre.x - scaled.x / 2.0;
        max.x = centre.x + scaled.x / 2.0;
    }
    if handle.moves_top() {
        min.y = max.y - scaled.y;
    } else if handle.moves_bottom() {
        max.y = min.y + scaled.y;
    } else {
        min.y = centre.y - scaled.y / 2.0;
        max.y = centre.y + scaled.y / 2.0;
    }
    Rect::new(min, max)
}

/// `rect` grown to [`MIN_NODE_SIZE`], keeping the edges `handle` does not move.
fn smallest(mut rect: Rect, handle: Handle) -> Rect {
    if rect.width() < MIN_NODE_SIZE {
        if handle.moves_left() {
            rect.min.x = rect.max.x - MIN_NODE_SIZE;
        } else if handle.moves_right() {
            rect.max.x = rect.min.x + MIN_NODE_SIZE;
        }
    }
    if rect.height() < MIN_NODE_SIZE {
        if handle.moves_top() {
            rect.min.y = rect.max.y - MIN_NODE_SIZE;
        } else if handle.moves_bottom() {
            rect.max.y = rect.min.y + MIN_NODE_SIZE;
        }
    }
    rect
}
