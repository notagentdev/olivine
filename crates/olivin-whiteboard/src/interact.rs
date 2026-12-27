//! What the pointer and the keyboard do to a board: selection, dragging,
//! resizing, connecting, deleting, creating and undo.
//!
//! No window and no gpui here, so every rule below is tested directly. The
//! view only turns mouse events into these calls.

use olivin_canvas::{CanvasDoc, History, Node, NodeType, Shape, Side, Stroke};
use olivin_core::{Camera, Rect, Vec2};

use crate::edge;
use crate::links::{self, LinkEnd};
use crate::select::{self, Handle};
use crate::snap::{self, Guide};

/// Side of the square resize handle, in view pixels.
pub const HANDLE_SIZE: f32 = 10.0;
/// Radius of a connection port, in view pixels.
pub const PORT_RADIUS: f32 = 5.0;
/// Radius of the port under the pointer, in view pixels.
pub const PORT_HOT: f32 = 7.0;
/// How far from the middle of a port a press still takes it, in view pixels.
pub const PORT_REACH: f32 = 12.0;
/// A card with a side shorter than this on screen has no ports, in view pixels.
pub const PORT_MIN_SIDE: f32 = 48.0;
/// Size of the card a double click on the background makes, in world units.
pub const NEW_CARD: Vec2 = Vec2::new(200.0, 100.0);
/// Size of the card `add_file_card` makes, in world units.
pub const FILE_CARD: Vec2 = Vec2::new(400.0, 300.0);
/// Smallest size of the box a card is edited in, in view pixels.
pub const EDIT_MIN: Vec2 = Vec2::new(240.0, 120.0);

/// A card being edited: which one, and the text it had before.
pub struct Edit {
    pub id: String,
    pub before: String,
}

/// What lies under the pointer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// One of the eight handles of the one selected node.
    Resize(Handle),
    /// A connection port on one side of the one selected card or of the card
    /// under the pointer.
    Port(String, Side),
    /// The handle at one end of a link.
    LinkEnd(String, LinkEnd),
    /// A node, by id.
    Node(String),
    /// A link, by id.
    Link(String),
    /// Empty board.
    Background,
}

/// What the keyboard and the settings say about the drag in progress.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// One axis only.
    pub shift: bool,
    /// Snapping off for as long as it is held.
    pub space: bool,
    pub snap_to_grid: bool,
    pub snap_to_objects: bool,
}

/// What a card being moved or sized may snap to, and the guides the last one
/// found.
pub struct Snapping {
    zoom: f32,
    view: Rect,
    targets: Vec<Rect>,
    guides: Vec<Guide>,
}

impl Snapping {
    /// The cards `moving` does not contain that are in view.
    fn new(doc: &CanvasDoc, camera: Camera, viewport: Vec2, moving: &[String]) -> Self {
        let view = camera.visible_world(viewport);
        let targets = doc
            .nodes
            .iter()
            .filter(|node| !moving.contains(&node.id))
            .map(Node::rect)
            .filter(|rect| view.intersects(*rect))
            .collect();
        Self { zoom: camera.zoom, view, targets, guides: Vec::new() }
    }

    fn limits(&self, options: Options) -> snap::Snap<'_> {
        let on = !options.space;
        snap::Snap {
            targets: &self.targets,
            view: self.view,
            zoom: self.zoom,
            grid: on && options.snap_to_grid,
            objects: on && options.snap_to_objects,
        }
    }

    /// Where a box moved to `box_` lands instead, keeping the guides.
    fn place(&mut self, box_: Rect, options: Options) -> Vec2 {
        let snapped = self.limits(options).moving(box_);
        self.guides = snapped.guides;
        snapped.offset
    }

    /// `rect` with the edges `handle` moves snapped, keeping the guides.
    fn stretch(&mut self, rect: Rect, handle: Handle, options: Options) -> Rect {
        let (rect, guides) = self.limits(options).sizing(rect, handle);
        self.guides = guides;
        rect
    }
}

/// What the pointer is doing between press and release.
pub enum Drag {
    Draw {
        stroke: Stroke,
        target: Option<String>,
        folder: String,
        /// Shift is held: a straight line from the first point to the pointer.
        straight: bool,
    },
    Erase {
        last: Vec2,
        before: CanvasDoc,
    },
    /// A new card of this shape grows from `start` to the pointer; `square` while shift is held.
    Shape {
        shape: Shape,
        start: Vec2,
        cursor: Vec2,
        square: bool,
    },
    /// Dragging the background moves the camera.
    Pan {
        last: Vec2,
    },
    /// Dragging the background with alt draws a free line; what lies inside it is selected.
    Lasso {
        points: Vec<Vec2>,
        before: Vec<String>,
    },
    /// Dragging the background draws a box and selects what it touches.
    Select {
        start: Vec2,
        cursor: Vec2,
        before: Vec<String>,
    },
    /// Dragging a selected node moves the whole selection.
    Move {
        grab: Vec2,
        ids: Vec<String>,
        /// Everything that moves: `ids` and what lies in the groups among them, decided at the first step.
        moving: Option<Vec<String>>,
        applied: Vec2,
        start: Rect,
        snap: Snapping,
        options: Options,
        before: CanvasDoc,
    },
    /// Dragging a handle sizes the one selected node.
    Resize {
        grab: Vec2,
        handle: Handle,
        id: String,
        start: Rect,
        snap: Snapping,
        options: Options,
        before: CanvasDoc,
    },
    /// Dragging from a port, or from a card with the tool, draws an edge to
    /// the node it is released over.
    Connect {
        from: String,
        /// The port it began at; `None` with the tool, which leaves the side
        /// open.
        side: Option<Side>,
        /// The card it began at, as it was then.
        rect: Rect,
        /// Whether the pointer has left that card since: a drag that comes back to the side it began at is then a
        /// loop there, where a press on a port and a click on it draw nothing.
        left: bool,
        cursor: Vec2,
    },
    /// Pressing a link selects it; the view owns which links that is.
    Link(String),
    /// Dragging the handle at one end of a link moves that end.
    LinkEnd {
        id: String,
        end: LinkEnd,
        /// Where the press was, in board units.
        grab: Vec2,
        before: CanvasDoc,
    },
}

/// The curve a connection drag is drawing: where it starts, the side it
/// leaves and where the pointer is now.
pub type Preview = (Vec2, Side, Vec2);

impl Drag {
    /// The curve to draw while dragging, if any.
    pub fn preview(&self) -> Option<Preview> {
        match self {
            Self::Connect { side, rect, cursor, .. } => {
                let side = side.unwrap_or_else(|| edge::facing(*rect, *cursor));
                Some((edge::port(*rect, side), side, *cursor))
            }
            _ => None,
        }
    }

    /// The box to draw while selecting, if any.
    pub fn box_(&self) -> Option<Rect> {
        match self {
            Self::Select { start, cursor, .. } => Some(Rect::new(
                Vec2::new(start.x.min(cursor.x), start.y.min(cursor.y)),
                Vec2::new(start.x.max(cursor.x), start.y.max(cursor.y)),
            )),
            _ => None,
        }
    }

    /// The lines the last move or size snapped to.
    pub fn guides(&self) -> &[Guide] {
        match self {
            Self::Move { snap, .. } | Self::Resize { snap, .. } => &snap.guides,
            _ => &[],
        }
    }

    /// Takes what the keyboard and the settings say now.
    pub fn options(&mut self, set: Options) {
        match self {
            Self::Move { options, .. } | Self::Resize { options, .. } => *options = set,
            Self::Shape { square, .. } => *square = set.shift,
            Self::Draw { straight, .. } => *straight = set.shift,
            _ => {}
        }
    }

    /// Turns a box into a lasso, for an alt drag on the empty board.
    pub fn lasso(&mut self) -> bool {
        let Self::Select { start, before, .. } = self else {
            return false;
        };
        *self = Self::Lasso { points: vec![*start], before: std::mem::take(before) };
        true
    }

    /// The free line a lasso drag has drawn, if any.
    pub fn lasso_line(&self) -> Option<&[Vec2]> {
        match self {
            Self::Lasso { points, .. } => Some(points),
            _ => None,
        }
    }

    /// Turns a move into a move of copies of the selection, for an alt drag.
    /// The copies become the selection and the document keeps the originals.
    pub fn copy(&mut self, doc: &mut CanvasDoc, selected: &mut Vec<String>) -> bool {
        let Self::Move { ids, moving, start, .. } = self else {
            return false;
        };
        if selected.is_empty() {
            return false;
        }
        // A group is copied with what lies in it.
        let sources = doc.with_held(&selected.iter().map(String::as_str).collect::<Vec<_>>());
        let copies = select::duplicate(doc, &sources);
        let Some(copied) = copies.iter().filter_map(|id| doc.node(id)).map(Node::rect).reduce(Rect::union) else {
            return false;
        };
        *selected = sources
            .iter()
            .zip(&copies)
            .filter(|(source, _)| selected.contains(source))
            .map(|(_, copy)| copy.clone())
            .collect();
        ids.clone_from(selected);
        *moving = Some(copies);
        *start = copied;
        true
    }
}

/// Dragging the background from `view`.
pub fn pan(view: Vec2) -> Drag {
    Drag::Pan { last: view }
}

/// What is under `point`. The ports of the one selected card win over
/// everything, then its handles, then the handle at an end of a link, then the
/// ports of the card `hover` under the pointer, then a card, then a link, then
/// the empty board: a text, file or web card wins over a link, a group does
/// not, so a link over the body of a group is the one taken.
pub fn target(doc: &CanvasDoc, selected: &[String], hover: Option<&str>, point: Vec2, zoom: f32) -> Target {
    let one = single(selected).and_then(|id| doc.node(id));
    let port = |node: &Node| port_at(node.rect(), point, zoom).map(|side| Target::Port(node.id.clone(), side));
    if let Some(node) = one {
        // A port is a mark on the card; it wins over the handle and the card under it.
        if let Some(port) = port(node) {
            return port;
        }
        if let Some(handle) = select::handle_at(node.rect(), point, HANDLE_SIZE / zoom) {
            return Target::Resize(handle);
        }
    }
    // The end of a link sits on a port of its card, and stays movable.
    if let Some((id, end)) = links::handle_at(doc, point, zoom) {
        return Target::LinkEnd(id, end);
    }
    if let Some(port) = hover.and_then(|id| doc.node(id)).and_then(port) {
        return port;
    }
    // A drawing is hit by its ink, the selected one anywhere in its box.
    let chosen = |id: &String| doc.drawings.contains_key(id) && doc.node(id).is_some_and(|n| n.rect().contains(point));
    if let Some(id) = selected.iter().find(|id| chosen(id)) {
        return Target::Node(id.clone());
    }
    match doc.node_at(point) {
        // A group is the body of a board, not a card: a link over it wins.
        Some(node) if node.kind == NodeType::Group => match links::under(doc, point, zoom) {
            Some(id) => Target::Link(id),
            None => Target::Node(node.id.clone()),
        },
        Some(node) => Target::Node(node.id.clone()),
        None => match links::under(doc, point, zoom) {
            Some(id) => Target::Link(id),
            None => Target::Background,
        },
    }
}

/// The button went down at `view`; `hover` is the card under the pointer,
/// whose ports show.
pub fn press(
    doc: &mut CanvasDoc,
    selected: &mut Vec<String>,
    hover: Option<&str>,
    camera: Camera,
    viewport: Vec2,
    view: Vec2,
    shift: bool,
) -> Option<Drag> {
    let point = camera.view_to_world(view, viewport);
    match target(doc, selected, hover, point, camera.zoom) {
        Target::Node(id) => {
            if shift {
                toggle(selected, id);
                return None;
            }
            if !selected.contains(&id) {
                *selected = vec![id];
            }
            // A press is one action: the move to the front belongs to the drag
            // it starts, and to its undo step.
            let before = doc.clone();
            for id in selected.iter() {
                doc.bring_to_front(id);
            }
            let start = selection_bounds(doc, selected)?;
            let snap = Snapping::new(doc, camera, viewport, selected);
            Some(Drag::Move {
                grab: point,
                ids: selected.clone(),
                moving: None,
                applied: Vec2::ZERO,
                start,
                snap,
                options: Options::default(),
                before,
            })
        }
        Target::Background => {
            let before = if shift { selected.clone() } else { Vec::new() };
            if !shift {
                selected.clear();
            }
            Some(Drag::Select { start: point, cursor: point, before })
        }
        Target::Port(id, side) => {
            let rect = doc.node(&id)?.rect();
            Some(Drag::Connect { from: id, side: Some(side), rect, left: false, cursor: point })
        }
        Target::Resize(handle) => {
            let node = single(selected).and_then(|id| doc.node(id))?;
            let start = node.rect();
            let id = node.id.clone();
            let before = doc.clone();
            let snap = Snapping::new(doc, camera, viewport, selected);
            Some(Drag::Resize { grab: point, handle, id, start, snap, options: Options::default(), before })
        }
        Target::LinkEnd(id, end) => Some(Drag::LinkEnd { id, end, grab: point, before: doc.clone() }),
        Target::Link(id) => {
            if !shift {
                selected.clear();
            }
            Some(Drag::Link(id))
        }
    }
}

/// The pointer moved to `view` while the button is held.
pub fn pointer(doc: &mut CanvasDoc, camera: &mut Camera, viewport: Vec2, drag: &mut Drag, view: Vec2) {
    match drag {
        Drag::Pan { last } => {
            camera.pan_by_view(view - *last);
            *last = view;
        }
        Drag::Erase { last, .. } => {
            let world = camera.view_to_world(view, viewport);
            let radius = crate::drawing::ERASER_RADIUS / camera.zoom;
            // Cover the space between events even on a fast pass.
            let delta = world - *last;
            let steps = (delta.length() / radius).ceil().max(1.0) as u32;
            for i in 1..=steps {
                doc.erase_at(*last + delta * (i as f32 / steps as f32), radius);
            }
            *last = world;
        }
        _ => edit(doc, drag, camera.view_to_world(view, viewport)),
    }
}

/// The button came up at `view`. True when the document changed.
pub fn release(
    doc: &mut CanvasDoc,
    history: &mut History,
    camera: &mut Camera,
    viewport: Vec2,
    mut drag: Drag,
    view: Vec2,
) -> bool {
    // The release point is the last position, whether or not a move happened
    // there.
    pointer(doc, camera, viewport, &mut drag, view);
    if let Drag::Resize { id, start, .. } = &drag
        && doc.node(id).is_some_and(|node| node.rect().width() != start.width())
    {
        doc.keep_mind_width(id);
    }
    match drag {
        Drag::Pan { .. } | Drag::Select { .. } | Drag::Lasso { .. } | Drag::Shape { .. } | Drag::Draw { .. } => false,
        Drag::Move { before, .. } | Drag::Resize { before, .. } | Drag::Erase { before, .. } => {
            commit(history, doc, before)
        }
        Drag::Connect { from, side, left, .. } => {
            let world = camera.view_to_world(view, viewport);
            connect(doc, history, &from, side, left, world, camera.zoom).is_some_and(|(_, made)| made)
        }
        Drag::Link(_) => false,
        Drag::LinkEnd { id, end, grab, before } => {
            let world = camera.view_to_world(view, viewport);
            // The handle reaches past the card: a click on it is no drag to the empty board.
            (world - grab).length() * camera.zoom > HANDLE_SIZE / 2.0
                && links::move_end(doc, history, &id, end, before, world)
        }
    }
}

/// Deletes the selection with its edges. True when the document changed.
pub fn delete(doc: &mut CanvasDoc, selected: &mut Vec<String>, history: &mut History) -> bool {
    if selected.is_empty() {
        return false;
    }
    let ids: Vec<&str> = selected.iter().map(String::as_str).collect();
    history.record(doc);
    doc.remove_nodes(&ids);
    selected.clear();
    true
}

/// Adds an empty card centred on `world`, on top and selected, ready to be
/// edited. Always changes the document.
pub fn new_card(doc: &mut CanvasDoc, selected: &mut Vec<String>, history: &mut History, world: Vec2) -> Edit {
    history.record(doc);
    let id = doc.add_text_node(Rect::from_center_size(world, NEW_CARD), "");
    doc.bring_to_front(&id);
    *selected = vec![id.clone()];
    Edit { id, before: String::new() }
}

/// Adds a file card in the middle of the view, on top and selected. Always
/// changes the document, as one undo step.
pub fn add_file_card(
    doc: &mut CanvasDoc,
    selected: &mut Vec<String>,
    history: &mut History,
    camera: Camera,
    viewport: Vec2,
    file: &str,
) -> String {
    let center = camera.view_to_world(viewport / 2.0, viewport);
    history.record(doc);
    let id = doc.add_file_node(Rect::from_center_size(center, FILE_CARD), file);
    doc.bring_to_front(&id);
    *selected = vec![id.clone()];
    id
}

/// Selects every node. True when that changed the selection.
pub fn select_all(doc: &CanvasDoc, selected: &mut Vec<String>) -> bool {
    let ids: Vec<String> = doc.nodes.iter().filter(|node| !node.hidden()).map(|node| node.id.clone()).collect();
    if *selected == ids {
        return false;
    }
    *selected = ids;
    true
}

/// The world rectangle around every selected node, if any is selected.
pub fn selection_bounds(doc: &CanvasDoc, selected: &[String]) -> Option<Rect> {
    selected.iter().filter_map(|id| doc.node(id)).map(Node::rect).reduce(Rect::union)
}

/// Starts editing the text card under `world`, if there is one.
pub fn start_edit(doc: &CanvasDoc, world: Vec2) -> Option<Edit> {
    let node = doc.node_at(world)?;
    if node.kind != NodeType::Text {
        return None;
    }
    Some(Edit { id: node.id.clone(), before: node.text.clone().unwrap_or_default() })
}

/// The box a card is edited in, in view pixels: the card on screen, but never
/// smaller than `EDIT_MIN`, so the text stays readable at any zoom.
pub fn edit_box(camera: Camera, viewport: Vec2, rect: Rect) -> Rect {
    let min = camera.world_to_view(rect.min, viewport);
    let max = camera.world_to_view(rect.max, viewport);
    let size = Vec2::new((max.x - min.x).max(EDIT_MIN.x), (max.y - min.y).max(EDIT_MIN.y));
    Rect::from_origin_size(min, size)
}

/// Writes the text of `edit` into the document, as one undo step. False when
/// the text did not change or the card is gone, and then nothing is recorded.
pub fn end_edit(doc: &mut CanvasDoc, history: &mut History, edit: &Edit, text: &str) -> bool {
    let Some(node) = doc.node(&edit.id) else {
        return false;
    };
    if node.kind != NodeType::Text || text == edit.before {
        return false;
    }
    history.record(doc);
    doc.set_text(&edit.id, text)
}

/// Steps back one action. True when the document changed.
pub fn undo(doc: &mut CanvasDoc, history: &mut History, selected: &mut Vec<String>) -> bool {
    if !history.undo(doc) {
        return false;
    }
    selected.clear();
    true
}

/// Steps forward one action. True when the document changed.
pub fn redo(doc: &mut CanvasDoc, history: &mut History, selected: &mut Vec<String>) -> bool {
    if !history.redo(doc) {
        return false;
    }
    selected.clear();
    true
}

/// Applies the drag to the document at `world`.
fn edit(doc: &mut CanvasDoc, drag: &mut Drag, world: Vec2) {
    match drag {
        Drag::Move { grab, ids, moving, applied, start, snap, options, .. } => {
            let mut delta = Vec2::new(world.x - grab.x, world.y - grab.y);
            if options.shift {
                delta = select::axis(delta);
            }
            let box_ = Rect::new(start.min + delta, start.max + delta);
            // A press that has not moved yet snaps nothing: a click on a card,
            // or on a handle, must leave it where it is.
            let offset = if delta == Vec2::ZERO { Vec2::ZERO } else { snap.place(box_, *options) };
            // The offset is whole world units from where the drag began, so
            // the cards follow the pointer and never drift with the zoom.
            let want = Vec2::new((delta.x + offset.x).round(), (delta.y + offset.y).round());
            let step = want - *applied;
            if step != Vec2::ZERO {
                // Decided once: a group does not collect the cards it is dragged over.
                let moving =
                    moving.get_or_insert_with(|| doc.with_held(&ids.iter().map(String::as_str).collect::<Vec<_>>()));
                doc.shift_nodes(moving, step);
                *applied = want;
            }
        }
        Drag::Resize { grab, handle, id, start, snap, options, .. } => {
            let delta = Vec2::new(world.x - grab.x, world.y - grab.y);
            let rect = select::resize(*start, *handle, delta, options.shift);
            let rect = if delta == Vec2::ZERO { *start } else { snap.stretch(rect, *handle, *options) };
            // `resize_node` rounds and keeps the minimum size.
            doc.resize_node(id, rect);
        }
        Drag::Connect { rect, left, cursor, .. } => {
            *cursor = world;
            *left |= !rect.contains(world);
        }
        Drag::Select { cursor, .. } | Drag::Shape { cursor, .. } => *cursor = world,
        Drag::Lasso { points, .. } => {
            if points.last() != Some(&world) {
                points.push(world);
            }
        }
        Drag::Draw { stroke, .. } => {
            if stroke.points.last() != Some(&world) {
                stroke.points.push(world);
            }
        }
        Drag::Pan { .. } | Drag::Link(_) | Drag::LinkEnd { .. } | Drag::Erase { .. } => {}
    }
}

/// Records the state before the drag if the drag changed anything.
fn commit(history: &mut History, doc: &CanvasDoc, before: CanvasDoc) -> bool {
    if *doc == before {
        return false;
    }
    history.record(&before);
    true
}

/// A drag with the tool "Connect" from the card `id`: no side at its start.
pub fn connect_from(doc: &CanvasDoc, id: &str, world: Vec2) -> Option<Drag> {
    let rect = doc.node(id)?.rect();
    Some(Drag::Connect { from: id.to_owned(), side: None, rect, left: false, cursor: world })
}

/// The card a link can begin or end at: the one under the pointer, and a drawing anywhere in its box, not only near
/// its ink. A group comes last.
pub fn card_at(doc: &CanvasDoc, world: Vec2) -> Option<&Node> {
    let hit = doc.node_at(world);
    if hit.is_some_and(|node| node.kind != NodeType::Group) {
        return hit;
    }
    let drawing = |node: &&Node| !node.hidden() && doc.drawings.contains_key(&node.id) && node.rect().contains(world);
    doc.nodes.iter().rev().find(drawing).or(hit)
}

/// The card a link let go at `world` ends at, and the side of the port within
/// reach, if any: the card under the pointer, or one whose port is near it.
pub fn end_at(doc: &CanvasDoc, world: Vec2, zoom: f32) -> Option<(String, Option<Side>)> {
    let near = |node: &&Node| !node.hidden() && port_at(node.rect(), world, zoom).is_some();
    let node = card_at(doc, world).or_else(|| doc.nodes.iter().rev().find(near))?;
    Some((node.id.clone(), port_at(node.rect(), world, zoom)))
}

/// Makes a link from `from` to the card `world` ends at, as one undo step: at
/// the side of the port let go near, else with that side open. The link and
/// whether it was made now; a link that is there already in that direction is
/// the one given. `None` over the empty board and over the card it began at.
pub fn connect(
    doc: &mut CanvasDoc,
    history: &mut History,
    from: &str,
    side: Option<Side>,
    left: bool,
    world: Vec2,
    zoom: f32,
) -> Option<(String, bool)> {
    let (to, to_side) = end_at(doc, world, zoom)?;
    if to == from {
        // Let go at another port of the card it began at: a loop at those sides. Anywhere else on it: no link.
        let (Some(from_side), Some(to_side)) = (side, to_side) else {
            return None;
        };
        if from_side == to_side && !left {
            return None;
        }
        let before = doc.clone();
        let id = doc.add_loop(from, from_side, to_side)?;
        history.record(&before);
        return Some((id, true));
    }
    if let Some(id) = links::find(doc, from, &to) {
        return Some((id, false));
    }
    let before = doc.clone();
    let id = doc.add_edge(from, &to)?;
    if let Some(edge) = doc.edges.iter_mut().find(|edge| edge.id == id) {
        edge.from_side = side;
        edge.to_side = to_side;
    }
    history.record(&before);
    Some((id, true))
}

/// The only selected node, if the selection is exactly one.
fn single(selected: &[String]) -> Option<&String> {
    match selected {
        [only] => Some(only),
        _ => None,
    }
}

/// Whether a card of `rect` shows its ports at `zoom`: both sides are long
/// enough on screen.
pub fn has_ports(rect: Rect, zoom: f32) -> bool {
    rect.width().min(rect.height()) * zoom >= PORT_MIN_SIDE
}

/// The side of `rect` whose port is within [`PORT_REACH`] view pixels of
/// `point`, if the card shows its ports.
pub fn port_at(rect: Rect, point: Vec2, zoom: f32) -> Option<Side> {
    if !has_ports(rect, zoom) {
        return None;
    }
    let reach = PORT_REACH / zoom;
    [Side::Top, Side::Right, Side::Bottom, Side::Left]
        .into_iter()
        .find(|side| (edge::port(rect, *side) - point).length() <= reach)
}

fn toggle(selected: &mut Vec<String>, id: String) {
    match selected.iter().position(|other| *other == id) {
        Some(index) => {
            selected.remove(index);
        }
        None => selected.push(id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use olivin_canvas::{Node, NodeType};

    const VIEWPORT: Vec2 = Vec2::new(800.0, 600.0);

    /// A camera whose view point is the same number as its world point, so
    /// the points below read as both.
    fn camera() -> Camera {
        Camera { center: VIEWPORT / 2.0, zoom: 1.0 }
    }

    /// Two cards, 100 by 100, at (0, 0) and (200, 0), by id.
    fn board() -> (CanvasDoc, String, String) {
        let mut doc = CanvasDoc::default();
        let one = doc.add_text_node(Rect::from_origin_size(Vec2::ZERO, Vec2::new(100.0, 100.0)), "one");
        let two = doc.add_text_node(Rect::from_origin_size(Vec2::new(200.0, 0.0), Vec2::new(100.0, 100.0)), "two");
        (doc, one, two)
    }

    fn group(id: &str, x: i64, y: i64, width: i64, height: i64) -> Node {
        Node {
            id: id.to_owned(),
            x,
            y,
            width,
            height,
            color: None,
            kind: NodeType::Group,
            text: None,
            file: None,
            subpath: None,
            url: None,
            label: None,
            background: None,
            background_style: None,
            extra: Default::default(),
        }
    }

    fn rect(doc: &CanvasDoc, id: &str) -> Rect {
        doc.node(id).map(Node::rect).unwrap_or_default()
    }

    fn top(doc: &CanvasDoc) -> Option<String> {
        doc.nodes.last().map(|node| node.id.clone())
    }

    /// Presses at `from`, moves to `to` and releases there. True when that
    /// changed the document.
    fn gesture(doc: &mut CanvasDoc, selected: &mut Vec<String>, history: &mut History, from: Vec2, to: Vec2) -> bool {
        let mut camera = camera();
        let drag = press(doc, selected, None, camera, VIEWPORT, from, false);
        let Some(mut drag) = drag else {
            return false;
        };
        pointer(doc, &mut camera, VIEWPORT, &mut drag, to);
        release(doc, history, &mut camera, VIEWPORT, drag, to)
    }

    #[test]
    fn copying_requires_a_move_with_a_live_selection() {
        let (mut doc, _, two) = board();
        let mut selected = vec![two];
        assert!(!pan(Vec2::ZERO).copy(&mut doc, &mut selected));
        let mut drag = press(&mut doc, &mut selected, None, camera(), VIEWPORT, Vec2::new(250., 50.), false).unwrap();
        selected.clear();
        assert!(!drag.copy(&mut doc, &mut selected));
        selected.push("gone".into());
        assert!(!drag.copy(&mut doc, &mut selected));
        assert_eq!(doc.nodes.len(), 2);
    }

    #[test]
    fn a_click_selects_and_the_background_clears() {
        let (mut doc, _, two) = board();
        let mut selected = Vec::new();
        let mut history = History::new();
        // The card on top: selecting it changes neither the document nor the
        // order of the cards.
        let point = Vec2::new(250.0, 50.0);

        let drag = press(&mut doc, &mut selected, None, camera(), VIEWPORT, point, false);
        assert!(matches!(drag, Some(Drag::Move { .. })));
        assert_eq!(selected, vec![two]);
        // Without movement there is nothing to record and nothing to save.
        let Some(drag) = drag else {
            return;
        };
        assert!(!release(&mut doc, &mut history, &mut camera(), VIEWPORT, drag, point));
        assert!(!history.can_undo());

        assert!(matches!(
            press(&mut doc, &mut selected, None, camera(), VIEWPORT, Vec2::new(700.0, 500.0), false),
            Some(Drag::Select { .. })
        ));
        assert!(selected.is_empty(), "a click on the background clears the selection");
    }

    #[test]
    fn shift_click_adds_and_removes_from_the_selection() {
        let (mut doc, one, two) = board();
        let mut selected = vec![one.clone()];
        let point = Vec2::new(250.0, 50.0);

        // Nothing is dragged while the modifier is held.
        assert!(press(&mut doc, &mut selected, None, camera(), VIEWPORT, point, true).is_none());
        assert_eq!(selected, vec![one.clone(), two]);
        assert!(press(&mut doc, &mut selected, None, camera(), VIEWPORT, point, true).is_none());
        assert_eq!(selected, vec![one]);
    }

    #[test]
    fn dragging_a_selected_node_moves_the_whole_selection() {
        let (mut doc, one, two) = board();
        let mut selected = vec![one.clone(), two.clone()];
        let mut history = History::new();

        assert!(gesture(&mut doc, &mut selected, &mut history, Vec2::new(50.0, 50.0), Vec2::new(80.0, 30.0)));
        assert_eq!(rect(&doc, &one).min, Vec2::new(30.0, -20.0));
        assert_eq!(rect(&doc, &two).min, Vec2::new(230.0, -20.0));
        assert_eq!(selected.len(), 2, "the selection survives the drag");
    }

    #[test]
    fn one_drag_is_one_undo_step_and_a_click_without_movement_is_none() {
        let (mut doc, one, _) = board();
        let mut selected = Vec::new();
        let mut history = History::new();
        let before = doc.clone();

        assert!(gesture(&mut doc, &mut selected, &mut history, Vec2::new(50.0, 50.0), Vec2::new(80.0, 30.0)));
        let moved = doc.clone();
        assert!(undo(&mut doc, &mut history, &mut selected));
        assert_eq!(doc, before);
        assert!(!undo(&mut doc, &mut history, &mut selected), "one drag is one step");
        assert!(redo(&mut doc, &mut history, &mut selected));
        assert_eq!(doc, moved);
        assert!(selected.is_empty(), "undo and redo drop a selection that may be gone");
        assert_eq!(rect(&doc, &one).min, Vec2::new(30.0, -20.0));

        // A click that selects but moves nothing is not an undo step.
        let mut fresh = History::new();
        assert!(!gesture(&mut doc, &mut selected, &mut fresh, Vec2::new(60.0, 20.0), Vec2::new(60.0, 20.0)));
        assert!(!fresh.can_undo());
    }

    #[test]
    fn the_drag_follows_the_pointer_at_any_zoom() {
        for zoom in [0.5, 1.0, 3.0] {
            let (mut doc, one, _) = board();
            let mut selected = Vec::new();
            let mut history = History::new();
            let mut camera = Camera { center: Vec2::new(50.0, 50.0), zoom };
            let from = camera.world_to_view(Vec2::new(50.0, 50.0), VIEWPORT);
            let to = camera.world_to_view(Vec2::new(120.0, 90.0), VIEWPORT);

            let Some(mut drag) = press(&mut doc, &mut selected, None, camera, VIEWPORT, from, false) else {
                return;
            };
            pointer(&mut doc, &mut camera, VIEWPORT, &mut drag, to);
            assert!(release(&mut doc, &mut history, &mut camera, VIEWPORT, drag, to));
            // Seventy world units right and forty down, whatever the pixels in
            // between.
            assert_eq!(rect(&doc, &one).min, Vec2::new(70.0, 40.0), "zoom {zoom}");
        }
    }

    #[test]
    fn dragging_a_group_takes_what_lies_inside_it() {
        let mut doc = CanvasDoc::default();
        let inside = doc.add_text_node(Rect::from_origin_size(Vec2::new(10.0, 10.0), Vec2::new(50.0, 50.0)), "inside");
        let outside =
            doc.add_text_node(Rect::from_origin_size(Vec2::new(500.0, 500.0), Vec2::new(50.0, 50.0)), "outside");
        let frame = group("group", 0, 0, 200, 200);
        let id = frame.id.clone();
        doc.nodes.push(frame);

        let mut selected = Vec::new();
        let mut history = History::new();
        // A drag on the group's empty area grabs the group.
        let drag = press(&mut doc, &mut selected, None, camera(), VIEWPORT, Vec2::new(150.0, 150.0), false);
        assert!(matches!(drag, Some(Drag::Move { .. })));
        assert_eq!(selected, vec![id.clone()]);
        let Some(mut drag) = drag else {
            return;
        };
        let mut camera = camera();
        pointer(&mut doc, &mut camera, VIEWPORT, &mut drag, Vec2::new(160.0, 180.0));
        release(&mut doc, &mut history, &mut camera, VIEWPORT, drag, Vec2::new(160.0, 180.0));

        assert_eq!(rect(&doc, &id).min, Vec2::new(10.0, 30.0));
        assert_eq!(rect(&doc, &inside).min, Vec2::new(20.0, 40.0), "the card inside moves along");
        assert_eq!(rect(&doc, &outside).min, Vec2::new(500.0, 500.0), "the card outside stays");
    }

    #[test]
    fn the_handle_resizes_down_to_the_smallest_allowed() {
        let (mut doc, one, _) = board();
        let mut selected = vec![one.clone()];
        let mut history = History::new();
        let corner = Vec2::new(100.0, 100.0);

        assert_eq!(target(&doc, &selected, None, corner, 1.0), Target::Resize(Handle::BottomRight));
        // Well past the opposite corner: the minimum size stops it.
        assert!(gesture(&mut doc, &mut selected, &mut history, corner, Vec2::new(-500.0, -500.0)));
        assert_eq!(rect(&doc, &one).size(), Vec2::new(40.0, 40.0));
        assert_eq!(rect(&doc, &one).min, Vec2::ZERO, "resizing keeps the top-left corner");

        // And back out again from where the corner is now.
        assert!(gesture(&mut doc, &mut selected, &mut history, Vec2::new(40.0, 40.0), Vec2::new(140.0, 90.0)));
        assert_eq!(rect(&doc, &one).size(), Vec2::new(140.0, 90.0));
    }

    #[test]
    fn the_handle_and_the_ports_beat_the_card_under_them() {
        let (doc, one, _) = board();
        let selected = vec![one.clone()];
        assert_eq!(target(&doc, &selected, None, Vec2::new(50.0, 50.0), 1.0), Target::Node(one.clone()));
        assert_eq!(target(&doc, &selected, None, Vec2::new(100.0, 100.0), 1.0), Target::Resize(Handle::BottomRight));
        let port = |side| Target::Port(one.clone(), side);
        assert_eq!(target(&doc, &selected, None, Vec2::new(100.0, 50.0), 1.0), port(Side::Right));
        assert_eq!(target(&doc, &selected, None, Vec2::new(0.0, 50.0), 1.0), port(Side::Left));
        assert_eq!(target(&doc, &selected, None, Vec2::new(50.0, 0.0), 1.0), port(Side::Top));
        assert_eq!(target(&doc, &selected, None, Vec2::new(50.0, 100.0), 1.0), port(Side::Bottom));
        assert_eq!(target(&doc, &selected, None, Vec2::new(700.0, 500.0), 1.0), Target::Background);

        // A port belongs to a lone selection or to the card under the pointer,
        // reaches 12 view pixels, and keeps its size on screen.
        assert_eq!(target(&doc, &[], None, Vec2::new(100.0, 50.0), 1.0), Target::Node(one.clone()));
        assert_eq!(target(&doc, &[], Some(&one), Vec2::new(100.0, 50.0), 1.0), port(Side::Right));
        assert_eq!(target(&doc, &selected, None, Vec2::new(111.0, 50.0), 1.0), port(Side::Right));
        assert_eq!(target(&doc, &selected, None, Vec2::new(113.0, 50.0), 1.0), Target::Background);
        assert_eq!(target(&doc, &selected, None, Vec2::new(113.0, 50.0), 0.5), port(Side::Right));
        // A card shorter than 48 view pixels on screen has none.
        assert_eq!(target(&doc, &selected, None, Vec2::new(100.0, 50.0), 0.4), Target::Resize(Handle::Right));
    }

    #[test]
    fn a_connection_drag_makes_an_edge_from_the_port_it_started_at() {
        let (mut doc, one, two) = board();
        let mut selected = vec![one.clone()];
        let mut history = History::new();

        let port = Vec2::new(100.0, 50.0); // the right port of the first card
        assert!(gesture(&mut doc, &mut selected, &mut history, port, Vec2::new(250.0, 50.0)));
        assert_eq!(doc.edges.len(), 1);
        let Some(edge) = doc.edges.first().cloned() else {
            return;
        };
        assert_eq!((edge.from_node.as_str(), edge.to_node.as_str()), (one.as_str(), two.as_str()));
        assert_eq!(edge.from_side, Some(Side::Right));
        assert!(history.can_undo());
    }

    #[test]
    fn a_connection_released_over_nothing_changes_nothing() {
        let (mut doc, one, _) = board();
        let mut selected = vec![one];
        let mut history = History::new();
        let before = doc.clone();
        let port = Vec2::new(100.0, 50.0);
        let empty = Vec2::new(600.0, 400.0);

        let Some(mut drag) = press(&mut doc, &mut selected, None, camera(), VIEWPORT, port, false) else {
            return;
        };
        assert_eq!(drag.preview(), Some((port, Side::Right, port)));
        // The interact layer makes no card on the empty board; the view does.
        let mut look = camera();
        pointer(&mut doc, &mut look, VIEWPORT, &mut drag, empty);
        assert_eq!(drag.preview(), Some((port, Side::Right, empty)), "the preview follows the pointer");
        assert!(!release(&mut doc, &mut history, &mut camera(), VIEWPORT, drag, empty));
        assert_eq!(doc, before);
        assert!(!history.can_undo());

        // Released over the card it started from is not an edge either.
        let Some(drag) = press(&mut doc, &mut selected, None, camera(), VIEWPORT, port, false) else {
            return;
        };
        assert!(!release(&mut doc, &mut history, &mut camera(), VIEWPORT, drag, Vec2::new(150.0, 50.0)));
        assert!(doc.edges.is_empty());
    }

    #[test]
    fn a_link_ends_at_a_drawing_anywhere_in_its_box() {
        let (mut doc, one, _) = board();
        let frame = [(400.0, 400.0), (600.0, 400.0), (600.0, 600.0), (400.0, 600.0)];
        let points = frame.map(|(x, y)| Vec2::new(x, y)).to_vec();
        let stroke = Stroke { points, color: "#000000".to_owned(), width: 2.0, opacity: 1.0, smooth: false };
        let drawing = doc.add_stroke(None, stroke, "");
        let middle = Vec2::new(500.0, 500.0);
        assert!(doc.node_at(middle).is_none(), "no ink there");
        assert_eq!(end_at(&doc, middle, 1.0), Some((drawing, None)));
        assert_eq!(card_at(&doc, Vec2::new(50.0, 50.0)).map(|node| &node.id), Some(&one));
    }

    #[test]
    fn a_link_ends_at_the_side_of_the_port_it_is_let_go_near_or_leaves_it_open() {
        let (mut doc, one, two) = board();
        let mut history = History::new();
        // Within 12 view pixels of the left port of the second card, outside it.
        assert_eq!(end_at(&doc, Vec2::new(190.0, 50.0), 1.0), Some((two.clone(), Some(Side::Left))));
        assert_eq!(end_at(&doc, Vec2::new(250.0, 30.0), 1.0), Some((two.clone(), None)));
        assert_eq!(end_at(&doc, Vec2::new(150.0, 30.0), 1.0), None);

        let made = connect(&mut doc, &mut history, &one, None, false, Vec2::new(195.0, 50.0), 1.0);
        let Some((id, true)) = made else {
            panic!("a link is made: {made:?}");
        };
        let link = doc.edges.iter().find(|link| link.id == id).cloned().unwrap_or_else(|| panic!("the link"));
        assert_eq!((link.from_side, link.to_side), (None, Some(Side::Left)));
        assert!(!link.is_branch(), "a link drawn by hand is an ordinary one");

        // The second link of the same two cards in that direction is the first.
        let again = connect(&mut doc, &mut history, &one, Some(Side::Right), false, Vec2::new(250.0, 30.0), 1.0);
        assert_eq!(again, Some((id, false)));
        assert_eq!(doc.edges.len(), 1);
        // The other way round is another link.
        assert!(
            connect(&mut doc, &mut history, &two, None, false, Vec2::new(50.0, 50.0), 1.0)
                .is_some_and(|(_, made)| made)
        );
        // On the card it began at: nothing.
        assert_eq!(connect(&mut doc, &mut history, &one, None, false, Vec2::new(50.0, 50.0), 1.0), None);
        assert_eq!(doc.edges.len(), 2);
    }

    #[test]
    fn a_drag_with_the_tool_leaves_the_card_by_the_side_facing_the_pointer() {
        let (mut doc, one, two) = board();
        let Some(mut drag) = connect_from(&doc, &one, Vec2::new(50.0, 50.0)) else {
            panic!("a drag from a card");
        };
        assert!(connect_from(&doc, "gone", Vec2::ZERO).is_none());
        let mut look = camera();
        pointer(&mut doc, &mut look, VIEWPORT, &mut drag, Vec2::new(50.0, 300.0));
        assert_eq!(drag.preview(), Some((Vec2::new(50.0, 100.0), Side::Bottom, Vec2::new(50.0, 300.0))));
        pointer(&mut doc, &mut look, VIEWPORT, &mut drag, Vec2::new(250.0, 50.0));
        assert_eq!(drag.preview(), Some((Vec2::new(100.0, 50.0), Side::Right, Vec2::new(250.0, 50.0))));
        let mut history = History::new();
        assert!(release(&mut doc, &mut history, &mut look, VIEWPORT, drag, Vec2::new(250.0, 50.0)));
        let ends = doc.edges.first().map(|link| (link.to_node.clone(), link.from_side, link.to_side));
        assert_eq!(ends, Some((two, None, None)), "no side is fixed at either end");
    }

    #[test]
    fn dragging_the_background_pans_and_changes_no_document() {
        let (mut doc, _, _) = board();
        let mut history = History::new();
        let mut camera = camera();
        let before = doc.clone();

        let mut drag = pan(Vec2::new(600.0, 400.0));
        pointer(&mut doc, &mut camera, VIEWPORT, &mut drag, Vec2::new(500.0, 350.0));
        assert_eq!(camera.center, before_center() + Vec2::new(100.0, 50.0));
        assert!(!release(&mut doc, &mut history, &mut camera, VIEWPORT, drag, Vec2::new(500.0, 350.0)));
        assert_eq!(doc, before);
        assert!(!history.can_undo());
    }

    fn before_center() -> Vec2 {
        camera().center
    }

    #[test]
    fn a_click_raises_a_partly_covered_card_and_undo_lowers_it_again() {
        let (mut doc, one, two) = board();
        // Half of the first card is under the second one now.
        doc.move_nodes(&[two.as_str()], Vec2::new(-150.0, 0.0));
        assert_eq!(top(&doc), Some(two));
        let before = doc.clone();
        let mut selected = Vec::new();
        let mut history = History::new();
        let free = Vec2::new(20.0, 50.0);

        let drag = press(&mut doc, &mut selected, None, camera(), VIEWPORT, free, false);
        assert_eq!(top(&doc), Some(one), "the clicked card is on top now");
        let Some(drag) = drag else {
            return;
        };
        // Raising a card is part of the action, so it is one undo step.
        assert!(release(&mut doc, &mut history, &mut camera(), VIEWPORT, drag, free));
        assert!(undo(&mut doc, &mut history, &mut selected));
        assert_eq!(doc, before);
    }

    #[test]
    fn a_double_click_on_the_background_adds_an_empty_card_there() {
        let (mut doc, _, _) = board();
        let mut selected = Vec::new();
        let mut history = History::new();

        let edit = new_card(&mut doc, &mut selected, &mut history, Vec2::new(400.0, 300.0));
        let Some(card) = doc.nodes.last().cloned() else {
            return;
        };
        assert_eq!(card.rect().center(), Vec2::new(400.0, 300.0));
        assert_eq!(card.rect().size(), NEW_CARD);
        assert_eq!(card.text.as_deref(), Some(""));
        assert_eq!(card.kind, NodeType::Text);
        assert_eq!(selected, vec![card.id.clone()]);
        assert_eq!((edit.id.as_str(), edit.before.as_str()), (card.id.as_str(), ""));

        assert!(undo(&mut doc, &mut history, &mut selected));
        assert_eq!(doc.nodes.len(), 2);
    }

    #[test]
    fn a_double_click_on_a_text_card_starts_editing_it() {
        let (doc, one, _) = board();
        let Some(edit) = start_edit(&doc, Vec2::new(50.0, 50.0)) else {
            return;
        };
        assert_eq!((edit.id.as_str(), edit.before.as_str()), (one.as_str(), "one"));
    }

    #[test]
    fn only_a_text_card_can_be_edited() {
        let mut doc = CanvasDoc::default();
        let file = doc.add_file_node(Rect::from_origin_size(Vec2::ZERO, Vec2::new(100.0, 100.0)), "a.md");
        assert!(!file.is_empty());
        doc.nodes.push(group("group", 200, 0, 100, 100));

        assert!(start_edit(&doc, Vec2::new(50.0, 50.0)).is_none(), "a file card has no text to edit");
        assert!(start_edit(&doc, Vec2::new(250.0, 50.0)).is_none(), "a group has no text to edit");
        assert!(start_edit(&doc, Vec2::new(700.0, 500.0)).is_none(), "the background is not a card");
    }

    #[test]
    fn the_edit_box_is_the_card_but_never_smaller_than_the_minimum() {
        let card = Rect::from_origin_size(Vec2::new(10.0, 20.0), Vec2::new(400.0, 200.0));
        // At zoom 1 the box is the card.
        assert_eq!(edit_box(camera(), VIEWPORT, card), card);

        // Far out, the card shrinks below the minimum and the box stops there.
        let out = Camera { center: camera().center, zoom: 0.1 };
        let box_ = edit_box(out, VIEWPORT, card);
        assert_eq!(box_.size(), EDIT_MIN);
        assert_eq!(box_.min, out.world_to_view(card.min, VIEWPORT));

        // Far in, the box grows with the card.
        let near = Camera { center: camera().center, zoom: 4.0 };
        assert_eq!(edit_box(near, VIEWPORT, card).size(), Vec2::new(1600.0, 800.0));
    }

    #[test]
    fn ending_an_edit_with_new_text_is_one_undo_step() {
        let (mut doc, one, _) = board();
        let mut history = History::new();
        let before = doc.clone();
        let Some(edit) = start_edit(&doc, Vec2::new(50.0, 50.0)) else {
            return;
        };

        assert!(end_edit(&mut doc, &mut history, &edit, "one and more"));
        let Some(node) = doc.node(&one) else {
            return;
        };
        assert_eq!(node.text.as_deref(), Some("one and more"));
        assert!(undo(&mut doc, &mut history, &mut Vec::new()));
        assert_eq!(doc, before, "one edit is one step, and it comes back whole");
    }

    #[test]
    fn ending_an_edit_with_the_same_text_changes_and_records_nothing() {
        let (mut doc, _, _) = board();
        let mut history = History::new();
        let before = doc.clone();
        let Some(edit) = start_edit(&doc, Vec2::new(50.0, 50.0)) else {
            return;
        };

        assert!(!end_edit(&mut doc, &mut history, &edit, "one"));
        assert_eq!(doc, before);
        assert!(!history.can_undo());

        // A card that is gone ends the edit without writing anything either.
        doc.remove_nodes(&[edit.id.as_str()]);
        let mut history = History::new();
        assert!(!end_edit(&mut doc, &mut history, &edit, "late"));
        assert!(!history.can_undo());
    }

    #[test]
    fn a_press_outside_the_box_only_ends_the_edit() {
        let (mut doc, one, _) = board();
        let selected = vec![one.clone()];
        let mut history = History::new();
        let before = doc.clone();
        let card = rect(&doc, &one);
        let box_ = edit_box(camera(), VIEWPORT, card);
        let Some(edit) = start_edit(&doc, Vec2::new(50.0, 50.0)) else {
            return;
        };

        // A press on the board, outside the box, ends the edit and reaches
        // nothing else: no `press`, so no drag, no selection, no card under it.
        let outside = Vec2::new(600.0, 400.0);
        assert!(!box_.contains(outside));
        assert!(!end_edit(&mut doc, &mut history, &edit, "one"), "the text did not change");
        assert_eq!(selected, vec![one.clone()], "the selection is left alone");
        assert!(!history.can_undo());
        assert_eq!(doc, before);

        // A press inside the box belongs to the editor.
        assert!(box_.contains(Vec2::new(50.0, 50.0)));
    }

    #[test]
    fn delete_removes_the_selection_and_its_edges() {
        let (mut doc, one, two) = board();
        assert!(doc.add_edge(&one, &two).is_some());
        let mut selected = vec![one];
        let mut history = History::new();

        assert!(delete(&mut doc, &mut selected, &mut history));
        assert_eq!(doc.nodes.len(), 1);
        assert!(doc.edges.is_empty(), "the edge went with the card");
        assert!(selected.is_empty());
        assert!(undo(&mut doc, &mut history, &mut selected));
        assert_eq!(doc.nodes.len(), 2);
        assert_eq!(doc.edges.len(), 1);

        // Nothing selected, nothing to do.
        assert!(!delete(&mut doc, &mut selected, &mut history));
    }

    #[test]
    fn a_file_card_is_centred_on_the_view_and_on_top() {
        let (mut doc, _, _) = board();
        let mut selected = Vec::new();
        let mut history = History::new();

        let id = add_file_card(&mut doc, &mut selected, &mut history, camera(), VIEWPORT, "Notes/Ideas.md");

        let card = doc.node(&id).map(Node::rect).unwrap_or_default();
        assert_eq!(card, Rect::from_center_size(camera().center, FILE_CARD));
        assert_eq!(top(&doc).as_deref(), Some(id.as_str()));
        assert_eq!(selected, vec![id.clone()]);
        assert!(doc.node(&id).is_some_and(|node| node.kind == NodeType::File));
        assert_eq!(doc.node(&id).and_then(|node| node.file.clone()).as_deref(), Some("Notes/Ideas.md"));

        // One undo step takes the card away again.
        assert!(undo(&mut doc, &mut history, &mut selected));
        assert!(doc.node(&id).is_none());
    }

    #[test]
    fn select_all_picks_every_node_once() {
        let (doc, one, two) = board();
        let mut selected = Vec::new();
        assert!(select_all(&doc, &mut selected));
        assert_eq!(selected, vec![one, two]);
        assert!(!select_all(&doc, &mut selected), "the same selection is no change");
    }

    #[test]
    fn the_selection_bounds_span_every_selected_node() {
        let (doc, one, two) = board();
        assert_eq!(selection_bounds(&doc, &[]), None);
        assert_eq!(selection_bounds(&doc, std::slice::from_ref(&one)), Some(rect(&doc, &one)));
        assert_eq!(selection_bounds(&doc, &[one.clone(), two.clone()]), Some(rect(&doc, &one).union(rect(&doc, &two))));
    }
}
