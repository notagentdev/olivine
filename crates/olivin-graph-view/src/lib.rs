//! The knowledge graph view.
//!
//! The physics runs on the layout thread ([`LayoutHandle`]); this view draws
//! the latest snapshot and turns mouse input into pan, zoom, node drag and
//! click. It redraws every frame while the layout moves or a drag is in
//! progress, and not at all once the graph has come to rest.

mod plain;

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, hash_map::Entry},
    rc::Rc,
    sync::{Arc, LazyLock},
    time::Instant,
};

use gpui::{
    App, Bounds, Context, EventEmitter, FocusHandle, Focusable, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Path, Pixels, Point, ScrollWheelEvent, ShapedLine, SharedString, TextRun, Window, canvas, div, point,
    prelude::*, px,
};
use olivin_core::{Camera, GraphData, NodeKind, Rect, Vec2};
use olivin_layout::{LayoutHandle, LayoutParams, Simulation, Snapshot};
use olivin_ui::{Theme, theme, to_point, to_vec2};

const EDGE_WIDTH: f32 = 1.0;
/// Alpha of everything that is not part of the hovered neighbourhood.
const DIM: f32 = 0.25;
/// Nodes stay grabbable-looking even when zoomed far out.
const MIN_SCREEN_RADIUS: f32 = 0.75;
const LABEL_FONT_SIZE: f32 = 11.0;
/// Vertices of the unit circle node marks are cut from.
const CIRCLE_POINTS: usize = 24;
const LABEL_LINE_HEIGHT: f32 = 13.0;
/// Distance from the node's edge to the top of its label.
const LABEL_GAP: f32 = 4.0;
/// View pixels left free around the graph by the initial fit.
const FIT_PADDING: f32 = 40.0;
/// Zoom per scrolled pixel: `exp(dy * ZOOM_PER_PIXEL)`.
const ZOOM_PER_PIXEL: f32 = 0.0025;
/// Line height that turns wheel notches into pixels.
const SCROLL_LINE_HEIGHT: f32 = 20.0;

pub enum GraphViewEvent {
    /// The user opened a node; carries [`olivin_core::GraphNode::id`].
    NodeActivated(String),
}

/// What the pointer is dragging.
#[derive(Clone, Copy)]
enum Drag {
    /// The background: `last` is the cursor in view pixels.
    Pan { last: Vec2 },
    /// A node: `down` is the press in view pixels, `grab` its world position.
    Node { node: u32, down: Vec2, grab: Vec2 },
}

/// Everything that does not change between frames, built in
/// [`GraphView::set_graph`].
struct Scene {
    ids: Vec<String>,
    labels: Vec<SharedString>,
    radii: Vec<f32>,
    colors: Vec<Hsla>,
    edges: Vec<(u32, u32)>,
    /// Compressed neighbour lists: node `i`'s neighbours are
    /// `neighbours[offsets[i]..offsets[i + 1]]`.
    offsets: Vec<u32>,
    neighbours: Vec<u32>,
    label_order: Vec<u32>,
}

impl Scene {
    fn empty() -> Self {
        Self {
            ids: Vec::new(),
            labels: Vec::new(),
            radii: Vec::new(),
            colors: Vec::new(),
            edges: Vec::new(),
            offsets: vec![0],
            neighbours: Vec::new(),
            label_order: Vec::new(),
        }
    }

    fn build(graph: &GraphData, theme: &Theme) -> Self {
        let radii: Vec<f32> = graph.nodes.iter().map(|node| plain::node_radius(node.degree)).collect();
        let colors: Vec<Hsla> = graph
            .nodes
            .iter()
            .map(|node| match node.kind {
                NodeKind::Note | NodeKind::Canvas | NodeKind::Attachment => theme.graph_node,
                NodeKind::Unresolved => theme.graph_node_unresolved,
                NodeKind::Tag => theme.graph_node_tag,
            })
            .collect();
        let degrees: Vec<u32> = graph.nodes.iter().map(|node| node.degree).collect();

        let count = graph.nodes.len();
        let mut offsets = vec![0u32; count + 1];
        let mut edges = Vec::with_capacity(graph.edges.len());
        for edge in &graph.edges {
            let (source, target) = (edge.source, edge.target);
            if source as usize >= count || target as usize >= count {
                continue;
            }
            edges.push((source, target));
            for end in [source, target] {
                if let Some(slot) = offsets.get_mut(end as usize + 1) {
                    *slot += 1;
                }
            }
        }
        let mut total = 0;
        for slot in offsets.iter_mut().skip(1) {
            *slot += total;
            total = *slot;
        }
        let mut neighbours = vec![0u32; offsets.last().copied().unwrap_or(0) as usize];
        let mut cursor = offsets.clone();
        for &(source, target) in &edges {
            for (from, to) in [(source, target), (target, source)] {
                if let Some(slot) = cursor.get_mut(from as usize).and_then(|slot| neighbours.get_mut(*slot as usize)) {
                    *slot = to;
                }
                if let Some(slot) = cursor.get_mut(from as usize) {
                    *slot += 1;
                }
            }
        }

        Self {
            ids: graph.nodes.iter().map(|node| node.id.clone()).collect(),
            // A label is one line of text; `shape_line` rejects newlines.
            labels: graph
                .nodes
                .iter()
                .map(|node| SharedString::from(node.label.replace(['\n', '\r', '\t'], " ")))
                .collect(),
            radii,
            colors,
            edges,
            offsets,
            neighbours,
            label_order: plain::label_order(&degrees),
        }
    }

    fn len(&self) -> usize {
        self.ids.len()
    }

    fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    fn neighbours_of(&self, node: u32) -> &[u32] {
        let (Some(&start), Some(&end)) = (self.offsets.get(node as usize), self.offsets.get(node as usize + 1)) else {
            return &[];
        };
        self.neighbours.get(start as usize..end as usize).unwrap_or_default()
    }
}

pub struct GraphView {
    scene: Rc<Scene>,
    layout: Option<LayoutHandle>,
    camera: Camera,
    focus_handle: FocusHandle,
    /// Written by the paint closure, read by the event handlers.
    bounds: Rc<Cell<Option<Rect>>>,
    /// Shaped labels, kept between frames; shaping is the expensive part.
    labels: Rc<RefCell<HashMap<u32, ShapedLine>>>,
    /// Per node: hovered or a neighbour of the hovered node. Empty: no hover.
    near: Rc<Vec<bool>>,
    hovered: Option<u32>,
    highlighted_id: Option<String>,
    highlighted: Option<u32>,
    drag: Option<Drag>,
    /// The camera follows the unfolding layout until the layout has settled
    /// once or the user takes the camera over.
    fitting: bool,
    /// A graph has been shown; following does not start again for a later one.
    following_done: bool,
    meter: Rc<RefCell<Meter>>,
}

impl EventEmitter<GraphViewEvent> for GraphView {}

impl Focusable for GraphView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl GraphView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            scene: Rc::new(Scene::empty()),
            layout: None,
            camera: Camera::default(),
            focus_handle: cx.focus_handle(),
            bounds: Rc::new(Cell::new(None)),
            labels: Rc::new(RefCell::new(HashMap::new())),
            near: Rc::new(Vec::new()),
            hovered: None,
            highlighted_id: None,
            highlighted: None,
            drag: None,
            fitting: false,
            following_done: false,
            meter: Rc::new(RefCell::new(Meter::new())),
        }
    }

    /// Shows `graph`. Nodes that were already drawn keep their position and
    /// the camera stays where it is; the first non-empty graph is followed
    /// until the layout has settled.
    pub fn set_graph(&mut self, graph: GraphData, cx: &mut Context<Self>) {
        let scene = {
            let theme = theme(cx);
            Scene::build(&graph, theme)
        };
        let edges: Vec<(u32, u32)> = scene.edges.clone();

        // Nodes that were already on screen keep where they were.
        let mut positions: Vec<Option<Vec2>> = {
            let mut known: HashMap<&str, Vec2> = HashMap::new();
            if let (Some(handle), false) = (&self.layout, self.scene.is_empty()) {
                let snapshot = handle.snapshot();
                for (id, position) in self.scene.ids.iter().zip(&snapshot.positions) {
                    known.insert(id.as_str(), *position);
                }
            }
            graph.nodes.iter().map(|node| known.get(node.id.as_str()).copied()).collect()
        };
        // New nodes start near the notes they link to instead of on a spiral.
        plain::seed_positions(&mut positions, &edges);

        let simulation = Simulation::with_positions(positions, &edges, LayoutParams::default());
        match &self.layout {
            Some(handle) => handle.replace(simulation),
            None => {
                self.layout = LayoutHandle::spawn(simulation)
                    .inspect_err(|error| eprintln!("olivin: cannot start the layout thread: {error}"))
                    .ok();
            }
        }

        if !self.following_done && !scene.is_empty() {
            self.following_done = true;
            self.fitting = true;
        }
        self.scene = Rc::new(scene);
        self.labels.borrow_mut().clear();
        self.hovered = None;
        self.near = Rc::new(Vec::new());
        self.drag = None;
        self.resolve_highlighted();
        cx.notify();
    }

    /// Marks one node, e.g. the note open in the editor.
    pub fn set_highlighted(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if self.highlighted_id == id {
            return;
        }
        self.highlighted_id = id;
        self.resolve_highlighted();
        cx.notify();
    }

    fn resolve_highlighted(&mut self) {
        self.highlighted = self
            .highlighted_id
            .as_ref()
            .and_then(|id| self.scene.ids.iter().position(|known| known == id))
            .map(|index| index as u32);
    }

    /// Cursor position in view pixels; `None` before the first paint.
    fn view_position(&self, position: gpui::Point<Pixels>) -> Option<Vec2> {
        let bounds = self.bounds.get()?;
        let view = to_vec2(position) - bounds.min;
        (view.x >= 0.0 && view.y >= 0.0 && view.x <= bounds.width() && view.y <= bounds.height()).then_some(view)
    }

    fn viewport(&self) -> Vec2 {
        self.bounds.get().map_or(Vec2::ZERO, Rect::size)
    }

    /// Fits the whole graph into the window; the user has the camera now.
    fn fit_all(&mut self) {
        self.fitting = false;
        let (Some(bounds), Some(snapshot)) = (self.bounds.get(), self.layout.as_ref().map(LayoutHandle::snapshot))
        else {
            return;
        };
        if let Some(world) = Rect::bounding(snapshot.positions.iter().copied()) {
            self.camera.fit(world, bounds.size(), FIT_PADDING);
        }
    }

    fn hit(&self, view: Vec2, viewport: Vec2) -> Option<u32> {
        let snapshot = self.layout.as_ref()?.snapshot();
        plain::hit_test(&snapshot.positions, &self.scene.radii, self.camera, viewport, view, plain::HIT_TOLERANCE)
    }

    fn set_hover(&mut self, hovered: Option<u32>, cx: &mut Context<Self>) {
        if hovered == self.hovered {
            return;
        }
        self.hovered = hovered;
        self.near = match hovered {
            Some(node) => {
                let mut near = vec![false; self.scene.len()];
                if let Some(flag) = near.get_mut(node as usize) {
                    *flag = true;
                }
                for &neighbour in self.scene.neighbours_of(node) {
                    if let Some(flag) = near.get_mut(neighbour as usize) {
                        *flag = true;
                    }
                }
                Rc::new(near)
            }
            None => Rc::new(Vec::new()),
        };
        cx.notify();
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.button != MouseButton::Left {
            return;
        }
        window.focus(&self.focus_handle);
        let (Some(view), viewport) = (self.view_position(event.position), self.viewport()) else {
            return;
        };
        self.drag = match self.hit(view, viewport) {
            Some(node) => {
                let grab = self.camera.view_to_world(view, viewport);
                if let Some(handle) = &self.layout {
                    handle.pin(node, grab);
                }
                Some(Drag::Node { node, down: view, grab })
            }
            None => Some(Drag::Pan { last: view }),
        };
        cx.notify();
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (Some(view), viewport) = (self.view_position(event.position), self.viewport()) else {
            return;
        };
        match self.drag {
            Some(Drag::Pan { last }) => {
                self.fitting = false;
                self.camera.pan_by_view(view - last);
                self.drag = Some(Drag::Pan { last: view });
                cx.notify();
            }
            Some(Drag::Node { node, down, .. }) => {
                self.fitting = false;
                let grab = self.camera.view_to_world(view, viewport);
                if let Some(handle) = &self.layout {
                    handle.pin(node, grab);
                }
                self.drag = Some(Drag::Node { node, down, grab });
                cx.notify();
            }
            None => self.set_hover(self.hit(view, viewport), cx),
        }
    }

    fn on_mouse_up(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.button != MouseButton::Left {
            return;
        }
        self.end_drag(self.view_position(event.position), event.click_count, cx);
    }

    fn on_mouse_up_out(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.end_drag(None, 0, cx);
    }

    /// Ends a drag; a release inside the view decides between click and drag.
    fn end_drag(&mut self, release: Option<Vec2>, clicks: usize, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        match drag {
            Drag::Node { node, down, .. } => {
                if let Some(handle) = &self.layout {
                    handle.unpin(node);
                }
                if release.is_some_and(|up| plain::is_click(down, up))
                    && let Some(id) = self.scene.ids.get(node as usize)
                {
                    cx.emit(GraphViewEvent::NodeActivated(id.clone()));
                }
            }
            // A double-click on the empty background shows the whole graph.
            Drag::Pan { .. } if clicks >= 2 => self.fit_all(),
            Drag::Pan { .. } => {}
        }
        let viewport = self.viewport();
        let hovered = release.and_then(|view| self.hit(view, viewport));
        self.set_hover(hovered, cx);
        cx.notify();
    }

    fn on_scroll_wheel(&mut self, event: &ScrollWheelEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (Some(view), viewport) = (self.view_position(event.position), self.viewport()) else {
            return;
        };
        let dy: f32 = event.delta.pixel_delta(px(SCROLL_LINE_HEIGHT)).y.into();
        if dy == 0.0 {
            return;
        }
        self.fitting = false;
        self.camera.zoom_about(view, viewport, (dy * ZOOM_PER_PIXEL).exp());
        self.set_hover(self.hit(view, viewport), cx);
        cx.notify();
    }
}

/// One frame's worth of drawing inputs, so both canvas closures see the same
/// state without borrowing the view.
struct Paint {
    scene: Rc<Scene>,
    near: Rc<Vec<bool>>,
    hovered: Option<u32>,
    highlighted: Option<u32>,
    camera: Camera,
    snapshot: Option<Arc<Snapshot>>,
    /// The dragged node and the world position the cursor holds it at.
    grab: Option<(u32, Vec2)>,
    labels: Rc<RefCell<HashMap<u32, ShapedLine>>>,
    colors: PaintColors,
    bounds: Rc<Cell<Option<Rect>>>,
    meter: Rc<RefCell<Meter>>,
}

#[derive(Clone, Copy)]
struct PaintColors {
    label: Hsla,
    accent: Hsla,
    edge: Hsla,
}

impl Paint {
    fn position(&self, node: u32) -> Option<Vec2> {
        if let Some((dragged, position)) = self.grab
            && dragged == node
        {
            return Some(position);
        }
        self.snapshot.as_ref()?.positions.get(node as usize).copied()
    }

    fn is_near(&self, node: u32) -> bool {
        self.near.is_empty() || self.near.get(node as usize).copied().unwrap_or(false)
    }

    fn draw_graph(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let start = Instant::now();
        let viewport = Vec2::new(bounds.size.width.into(), bounds.size.height.into());
        self.bounds.set(Some(Rect::from_origin_size(to_vec2(bounds.origin), viewport)));
        if self.snapshot.is_none() {
            return;
        }
        let camera = self.camera;
        let viewport_size = viewport;
        let origin = to_vec2(bounds.origin);
        let to_view = |world: Vec2| camera.world_to_view(world, viewport_size) + origin;
        let world = plain::visible_world(camera, viewport, plain::CULL_MARGIN);
        let dimmed = !self.near.is_empty();

        // All edges of one colour go into one path as plain triangles: one
        // draw call, no tessellator, no 65k-vertex limit (see `docs/gpui.md`).
        let solid = (point(0., 1.), point(0., 1.), point(0., 1.));
        let mut normal: Option<Path<Pixels>> = None;
        let mut accent: Option<Path<Pixels>> = None;
        let mut edges_drawn = 0;
        for &(source, target) in &self.scene.edges {
            let (Some(a), Some(b)) = (self.position(source), self.position(target)) else {
                continue;
            };
            if !plain::edge_visible(a, b, world) {
                continue;
            }
            let (a, b) = (to_view(a), to_view(b));
            let along = b - a;
            let length = along.length();
            if length <= 0.0 {
                continue;
            }
            edges_drawn += 1;
            let across = Vec2::new(-along.y, along.x) * (EDGE_WIDTH * 0.5 / length);
            let corners = [to_point(a + across), to_point(a - across), to_point(b - across), to_point(b + across)];
            // `is_near` is only true for a hovered node's neighbourhood.
            let path = if self.is_near(source) && self.is_near(target) && dimmed {
                accent.get_or_insert_with(|| Path::new(corners[0]))
            } else {
                normal.get_or_insert_with(|| Path::new(corners[0]))
            };
            path.push_triangle((corners[0], corners[1], corners[2]), solid);
            path.push_triangle((corners[0], corners[2], corners[3]), solid);
        }
        let edge_color = if dimmed { self.colors.edge.opacity(DIM) } else { self.colors.edge };
        if let Some(path) = normal {
            window.paint_path(path, edge_color);
        }
        if let Some(path) = accent {
            window.paint_path(path, self.colors.accent);
        }
        let edges_ms = millis(start.elapsed());
        let nodes_start = Instant::now();

        // Circles go into one path per colour, like the edges: `paint_quad`
        // per node copies the primitive several times and dominates the frame.
        let mut batches: Vec<(Hsla, Path<Pixels>)> = Vec::new();
        let mut nodes_drawn = 0;
        for node in 0..self.scene.len() {
            let index = node as u32;
            let Some(position) = self.position(index) else {
                continue;
            };
            let radius = self.scene.radii.get(node).copied().unwrap_or(plain::MIN_RADIUS);
            if !plain::node_visible(position, radius, world) {
                continue;
            }
            let screen_radius = (radius * camera.zoom).max(MIN_SCREEN_RADIUS);
            let center = to_view(position);
            let color = if self.highlighted == Some(index) {
                self.colors.accent
            } else {
                let alpha = if self.is_near(index) { 1.0 } else { DIM };
                self.scene.colors.get(node).copied().unwrap_or(self.colors.accent).opacity(alpha)
            };
            let batch = match batches.iter().position(|(batch, _)| *batch == color) {
                Some(batch) => batch,
                None => {
                    batches.push((color, Path::new(point(px(center.x), px(center.y)))));
                    batches.len() - 1
                }
            };
            if let Some((_, path)) = batches.get_mut(batch) {
                push_circle(path, center, screen_radius);
            }
            nodes_drawn += 1;
        }
        for (color, path) in batches {
            window.paint_path(path, color);
        }
        let nodes_ms = millis(nodes_start.elapsed());
        let labels_start = Instant::now();

        // The hovered node's label stays at full opacity while the rest fade.
        if let Some(node) = self.hovered
            && let Some(position) = self.position(node)
        {
            self.paint_label(node, position, bounds, window, cx);
        }

        self.meter.borrow_mut().frame(Frame {
            edges: edges_ms,
            nodes: nodes_ms,
            labels: millis(labels_start.elapsed()),
            nodes_drawn,
            edges_drawn,
        });
    }

    fn draw_labels(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let start = Instant::now();
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        let camera = self.camera;
        let viewport = Vec2::new(bounds.size.width.into(), bounds.size.height.into());
        let visible = camera.visible_world(viewport);
        let labels =
            plain::select_labels(&self.scene.label_order, &snapshot.positions, visible, self.hovered, plain::LABEL_CAP);
        for node in labels {
            // Already drawn at full opacity in the graph layer.
            if Some(node) == self.hovered {
                continue;
            }
            let Some(position) = snapshot.positions.get(node as usize).copied() else {
                continue;
            };
            self.paint_label(node, position, bounds, window, cx);
        }
        self.meter.borrow_mut().labels(millis(start.elapsed()));
    }

    fn paint_label(&self, node: u32, position: Vec2, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let mut cache = self.labels.borrow_mut();
        if let Entry::Vacant(entry) = cache.entry(node) {
            let Some(text) = self.scene.labels.get(node as usize) else {
                return;
            };
            let run = TextRun {
                len: text.len(),
                font: window.text_style().font(),
                color: self.colors.label,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            entry.insert(window.text_system().shape_line(text.clone(), px(LABEL_FONT_SIZE), &[run], None));
        }
        let Some(line) = cache.get(&node) else {
            return;
        };
        let viewport = Vec2::new(bounds.size.width.into(), bounds.size.height.into());
        let origin = to_vec2(bounds.origin);
        let center = self.camera.world_to_view(position, viewport) + origin;
        let radius = self.scene.radii.get(node as usize).copied().unwrap_or(plain::MIN_RADIUS) * self.camera.zoom;
        let width: f32 = line.width.into();
        let at = point(px(center.x - width * 0.5), px(center.y + radius + LABEL_GAP));
        let _ = line.paint(at, px(LABEL_LINE_HEIGHT), window, cx);
    }
}

/// How long one frame's paint passes took, in milliseconds.
struct Frame {
    edges: f64,
    nodes: f64,
    labels: f64,
    nodes_drawn: u32,
    edges_drawn: u32,
}

/// Frame statistics, printed once per second while `OLIVIN_PERF` is set.
struct Meter {
    enabled: bool,
    since: Instant,
    frames: u32,
    paint_total: f64,
    paint_max: f64,
    edge_total: f64,
    node_total: f64,
    label_total: f64,
    /// Time from the previous painted frame to the last one: what is left of
    /// the frame after `paint` (scene upload, present).
    previous: Option<Instant>,
    interval_total: f64,
    interval_max: f64,
    nodes: u32,
    edges: u32,
}

static PERF: LazyLock<bool> = LazyLock::new(|| std::env::var_os("OLIVIN_PERF").is_some());

fn millis(duration: std::time::Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

fn unit_circle() -> &'static [(f32, f32); CIRCLE_POINTS] {
    static POINTS: LazyLock<[(f32, f32); CIRCLE_POINTS]> = LazyLock::new(|| {
        let mut points = [(1.0, 0.0); CIRCLE_POINTS];
        for (index, slot) in points.iter_mut().enumerate() {
            let angle = std::f32::consts::TAU * index as f32 / CIRCLE_POINTS as f32;
            *slot = (angle.cos(), angle.sin());
        }
        points
    });
    &POINTS
}

/// Adds a node mark to `path` as a triangle fan: many nodes are tiny, so the
/// vertex count follows the screen radius.
fn push_circle(path: &mut Path<Pixels>, center: Vec2, radius: f32) {
    let middle = point(px(center.x), px(center.y));
    let solid = (point(0., 1.), point(0., 1.), point(0., 1.));
    circle_fan(center, radius, |previous, next| path.push_triangle((middle, previous, next), solid));
}

/// The fan of a node mark's triangles: `triangle` gets the two ring points of
/// each segment, the last segment closing the ring on its first point.
fn circle_fan(center: Vec2, radius: f32, mut triangle: impl FnMut(Point<Pixels>, Point<Pixels>)) {
    let (_, step) = circle_ring(radius);
    let vertex =
        |&(x, y): &(f32, f32)| -> Point<Pixels> { point(px(center.x + x * radius), px(center.y + y * radius)) };
    let mut ring = unit_circle().iter().step_by(step).map(vertex);
    let Some(first) = ring.next() else {
        return;
    };
    let mut previous = first;
    for next in ring.chain(std::iter::once(first)) {
        triangle(previous, next);
        previous = next;
    }
}

/// Corners and stride of a circle mark; a whole number of strides closes the
/// ring on its first point.
fn circle_ring(radius: f32) -> (usize, usize) {
    // A mark under three pixels across reads as a dot, so a triangle is enough.
    let segments = if radius < 1.5 {
        3
    } else if radius < 4.0 {
        6
    } else if radius < 10.0 {
        8
    } else if radius < 20.0 {
        12
    } else {
        CIRCLE_POINTS
    };
    (segments, CIRCLE_POINTS / segments)
}

impl Meter {
    fn new() -> Self {
        Self {
            enabled: *PERF,
            since: Instant::now(),
            frames: 0,
            paint_total: 0.0,
            paint_max: 0.0,
            edge_total: 0.0,
            node_total: 0.0,
            label_total: 0.0,
            previous: None,
            interval_total: 0.0,
            interval_max: 0.0,
            nodes: 0,
            edges: 0,
        }
    }

    /// One drawn frame of the graph layer.
    fn frame(&mut self, frame: Frame) {
        if !self.enabled {
            return;
        }
        let now = Instant::now();
        if let Some(previous) = self.previous {
            let interval = millis(now - previous);
            self.interval_total += interval;
            self.interval_max = self.interval_max.max(interval);
        }
        self.previous = Some(now);
        self.frames += 1;
        self.edge_total += frame.edges;
        self.node_total += frame.nodes;
        self.label_total += frame.labels;
        self.paint_total += frame.edges + frame.nodes + frame.labels;
        self.paint_max = self.paint_max.max(frame.edges + frame.nodes + frame.labels);
        self.nodes = frame.nodes_drawn;
        self.edges = frame.edges_drawn;
        self.report();
    }

    /// Time spent painting labels of the same frame, in a further layer.
    fn labels(&mut self, millis: f64) {
        if !self.enabled {
            return;
        }
        self.label_total += millis;
        self.paint_total += millis;
    }

    fn report(&mut self) {
        let elapsed = self.since.elapsed().as_secs_f64();
        if elapsed < 1.0 || self.frames == 0 {
            return;
        }
        let frames = f64::from(self.frames);
        eprintln!(
            "olivin perf: {:.0} frames/s, paint mean {:.2} ms, max {:.2} ms, frame mean {:.2} ms, max {:.2} ms, edges {:.2} ms, nodes {:.2} ms, labels {:.2} ms, {} nodes, {} edges",
            frames / elapsed,
            self.paint_total / frames,
            self.paint_max,
            self.interval_total / frames,
            self.interval_max,
            self.edge_total / frames,
            self.node_total / frames,
            self.label_total / frames,
            self.nodes,
            self.edges
        );
        let previous = self.previous;
        *self = Self::new();
        // The next interval is the gap to this frame, still.
        self.previous = previous;
    }
}

impl Render for GraphView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (background, label_color, accent, edge_color) = {
            let theme = theme(cx);
            (theme.background, theme.text_muted, theme.accent, theme.graph_edge)
        };
        let snapshot = self.layout.as_ref().map(LayoutHandle::snapshot);

        // Glide towards the fit of the growing layout; ends for good when the
        // layout settles, and the user ends it by taking the camera over.
        if self.fitting
            && let (Some(snapshot), Some(bounds)) = (snapshot.as_ref(), self.bounds.get())
        {
            if let Some(world) = Rect::bounding(snapshot.positions.iter().copied()) {
                if snapshot.settled {
                    // The last step fits exactly, so nothing is left outside.
                    self.camera.fit(world, bounds.size(), FIT_PADDING);
                } else {
                    plain::approach_fit(&mut self.camera, world, bounds.size(), FIT_PADDING, plain::FIT_FOLLOW);
                }
            }
            if snapshot.settled {
                self.fitting = false;
            }
        }

        // Only ask for the next frame while something actually changes.
        let moving = snapshot.as_ref().is_some_and(|snapshot| !snapshot.settled);
        if self.drag.is_some() || self.fitting || moving {
            window.request_animation_frame();
        }

        let opacity = plain::label_opacity(self.camera.zoom);
        let grab = self.drag.and_then(|drag| match drag {
            Drag::Node { node, grab, .. } => Some((node, grab)),
            Drag::Pan { .. } => None,
        });
        let paint = Rc::new(Paint {
            scene: self.scene.clone(),
            near: self.near.clone(),
            hovered: self.hovered,
            highlighted: self.highlighted,
            camera: self.camera,
            snapshot,
            grab,
            labels: self.labels.clone(),
            colors: PaintColors { label: label_color, accent, edge: edge_color },
            bounds: self.bounds.clone(),
            meter: self.meter.clone(),
        });

        let graph_paint = paint.clone();
        let graph_layer =
            canvas(|_, _, _| {}, move |bounds, _, window, cx| graph_paint.draw_graph(bounds, window, cx)).size_full();

        let label_layer = (opacity > 0.0).then(|| {
            let label_paint = paint;
            div().absolute().inset_0().opacity(opacity).child(
                canvas(|_, _, _| {}, move |bounds, _, window, cx| label_paint.draw_labels(bounds, window, cx))
                    .size_full(),
            )
        });

        div()
            .track_focus(&self.focus_handle)
            .size_full()
            .overflow_hidden()
            .bg(background)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up_out))
            .on_scroll_wheel(cx.listener(Self::on_scroll_wheel))
            .child(graph_layer)
            .children(label_layer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn circle_marks_close_their_ring_and_refine_with_radius() {
        let (mut previous, mut previous_step) = (0, usize::MAX);
        for radius in [1.0, 5.0, 15.0, 100.0] {
            let (segments, step) = circle_ring(radius);
            assert_eq!(segments * step, CIRCLE_POINTS, "the ring closes on its first point");
            assert!(segments >= previous && step <= previous_step, "more segments as it grows");
            (previous, previous_step) = (segments, step);
        }
        assert_eq!(circle_ring(100.0), (CIRCLE_POINTS, 1));
    }

    /// One radius of every size class: the fan has one triangle per ring
    /// segment, chains along the ring and closes on its first point.
    #[test]
    fn node_marks_close_their_fan_on_the_first_ring_point() {
        let center = Vec2::new(12.0, -7.0);
        for radius in [1.0, 5.0, 15.0, 100.0] {
            let (segments, _) = circle_ring(radius);
            let mut fan: Vec<(Point<Pixels>, Point<Pixels>)> = Vec::new();
            circle_fan(center, radius, |previous, next| fan.push((previous, next)));

            assert_eq!(fan.len(), segments, "one triangle per segment at radius {radius}");
            for pair in fan.windows(2) {
                let (Some(&(_, next)), Some(&(previous, _))) = (pair.first(), pair.get(1)) else {
                    continue;
                };
                assert_eq!(previous, next, "the triangles follow the ring at radius {radius}");
            }
            let first = point(px(center.x + radius), px(center.y));
            assert_eq!(fan.first().map(|&(previous, _)| previous), Some(first), "the fan starts on point 0");
            assert_eq!(fan.last().map(|&(_, next)| next), Some(first), "and closes on it");
            for &(previous, next) in &fan {
                for corner in [previous, next] {
                    let corner = to_vec2(corner) - center;
                    assert!((corner.length() - radius).abs() < 1e-3, "{corner:?} is on the ring");
                }
            }
        }
    }
}
