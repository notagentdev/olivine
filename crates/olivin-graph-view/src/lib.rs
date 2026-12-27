//! The knowledge graph view.
//!
//! The physics runs on the layout thread ([`LayoutHandle`]); this view draws
//! the latest snapshot and turns mouse input into pan, zoom, node drag and
//! click. It redraws every frame while the layout moves or a drag is in
//! progress, and not at all once the graph has come to rest.

mod lapse;
mod plain;

pub use lapse::{TIME_LAPSE_SPEEDS, TimeLapse};

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, hash_map::Entry},
    rc::Rc,
    sync::{Arc, LazyLock},
    time::Instant,
};

use gpui::{
    App, Bounds, Context, EventEmitter, FocusHandle, Focusable, Hsla, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Path, Pixels, Point, ScrollWheelEvent, ShapedLine, SharedString, TextRun, Window,
    canvas, div, point, prelude::*, px,
};
use olivin_core::{Camera, GraphData, NodeKind, Rect, Vec2};
use olivin_layout::{LayoutHandle, LayoutParams, Simulation, Snapshot};
use olivin_ui::{Appearance, Theme, theme, to_point, to_vec2};

/// Alpha of a node, link or label that is not part of the hovered
/// neighbourhood.
const DIM: f32 = 0.2;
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
/// How long the camera has to stay still before the picture counts as at
/// rest again: the motion is still under way while the user is scrolling.
const QUIET_TIME: std::time::Duration = std::time::Duration::from_millis(150);

pub enum GraphViewEvent {
    /// The user opened a node; carries [`olivin_core::GraphNode::id`].
    NodeActivated(String),
    /// A right click on a node: its id and the pointer's position in the window.
    NodeMenu { id: String, position: Point<Pixels> },
}

/// How nodes, links and labels are drawn. `Default` is the original look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GraphDisplay {
    /// Show which node each link points to.
    pub arrows: bool,
    /// Shift when labels fade in: -3.0 to 3.0, 0.0 at first.
    pub text_fade: f32,
    /// Node radius multiplier: 0.1 to 5.0, 1.0 at first.
    pub node_size: f32,
    /// Link width multiplier: 0.1 to 5.0, 1.0 at first.
    pub link_thickness: f32,
}

impl Default for GraphDisplay {
    fn default() -> Self {
        Self { arrows: false, text_fade: 0.0, node_size: 1.0, link_thickness: 1.0 }
    }
}

/// Layout force multipliers: each runs from 0.0 to 4.0, with 1.0 at first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GraphForces {
    pub center: f32,
    pub repel: f32,
    pub link: f32,
    pub distance: f32,
}

impl Default for GraphForces {
    fn default() -> Self {
        Self { center: 1.0, repel: 1.0, link: 1.0, distance: 1.0 }
    }
}

impl GraphForces {
    fn layout_params(self) -> LayoutParams {
        let defaults = LayoutParams::default();
        LayoutParams {
            center_strength: defaults.center_strength * self.center,
            repulsion: defaults.repulsion * self.repel,
            link_strength: (defaults.link_strength * self.link).min(1.0),
            link_distance: defaults.link_distance * self.distance,
            ..defaults
        }
    }
}

/// A colour for the nodes it names. A node in several groups takes the first
/// group's colour; the colours are the caller's and do not follow the theme.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeGroup {
    pub color: Hsla,
    pub ids: Vec<String>,
}

/// The colour of a node of `kind`.
fn node_color(kind: NodeKind, theme: &Theme) -> Hsla {
    match kind {
        NodeKind::Note => theme.graph_node,
        NodeKind::Unresolved => theme.graph_node_unresolved,
        NodeKind::Tag => theme.graph_node_tag,
        NodeKind::Canvas | NodeKind::Attachment => theme.graph_node_attachment,
    }
}

/// Whether `node` is the hovered node or one of its neighbours. Nothing is
/// near while nothing is hovered.
fn is_near(near: &[bool], node: u32) -> bool {
    near.get(node as usize).copied().unwrap_or(false)
}

/// Whether the link `source`–`target` is one of the hovered neighbourhood's.
fn is_near_edge(near: &[bool], source: u32, target: u32) -> bool {
    is_near(near, source) && is_near(near, target)
}

/// The alpha of a node, link or label: 1 while nothing is hovered and inside
/// the hovered neighbourhood, [`DIM`] for everything else.
fn alpha(near: &[bool], kept: bool) -> f32 {
    if near.is_empty() || kept { 1.0 } else { DIM }
}

/// The colour of a node mark: the hovered node takes
/// [`olivin_ui::Theme::graph_node_focused`], a neighbour keeps its own colour
/// when it has a group and is focused otherwise, and the rest fades in its own
/// colour. `stock` is the node's own colour, `grouped` whether a group gave it.
fn node_paint(near: &[bool], hovered: Option<u32>, node: u32, stock: Hsla, grouped: bool, focused: Hsla) -> Hsla {
    if near.is_empty() {
        return stock;
    }
    if !is_near(near, node) {
        return stock.opacity(DIM);
    }
    if hovered != Some(node) && grouped { stock } else { focused }
}

/// Each node's group colour, by node index, worked out once per change of the
/// groups or of the graph. A group naming an id the graph does not have
/// colours nothing; the first group naming a node wins.
fn group_colors(scene: &Scene, groups: &[NodeGroup]) -> Vec<Option<Hsla>> {
    let mut colors = vec![None; scene.len()];
    if groups.is_empty() || colors.is_empty() {
        return colors;
    }
    let index_of: HashMap<&str, usize> = scene.ids.iter().enumerate().map(|(index, id)| (id.as_str(), index)).collect();
    for group in groups {
        for id in &group.ids {
            if let Some(slot) = index_of.get(id.as_str()).and_then(|&index| colors.get_mut(index)) {
                slot.get_or_insert(group.color);
            }
        }
    }
    colors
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
    kinds: Vec<NodeKind>,
    edges: Vec<(u32, u32)>,
    /// Every edge's slot, for a frame that draws them all.
    slots: Vec<u32>,
    /// Edges best first, so a frame over the budget drops the same ones every
    /// time (see [`plain::edge_rank`]).
    edge_rank: Vec<u32>,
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
            kinds: Vec::new(),
            edges: Vec::new(),
            slots: Vec::new(),
            edge_rank: Vec::new(),
            offsets: vec![0],
            neighbours: Vec::new(),
            label_order: Vec::new(),
        }
    }

    fn build(graph: &GraphData) -> Self {
        let radii: Vec<f32> = graph.nodes.iter().map(|node| plain::node_radius(node.degree)).collect();
        let kinds: Vec<NodeKind> = graph.nodes.iter().map(|node| node.kind).collect();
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
            kinds,
            slots: (0..edges.len() as u32).collect(),
            edge_rank: plain::edge_rank(&edges, count),
            edges,
            offsets,
            neighbours,
            label_order: plain::label_order(&degrees),
        }
    }

    fn len(&self) -> usize {
        self.ids.len()
    }

    /// Each node's colour by its kind in `theme`; rebuilt when the theme
    /// changes, so a frame of an unchanged theme does no work for it.
    fn colors(&self, theme: &Theme) -> Vec<Hsla> {
        self.kinds.iter().map(|&kind| node_color(kind, theme)).collect()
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
    /// Keep animating if the layout thread has yet to publish the force change.
    pending_forces: Option<u64>,
    display: GraphDisplay,
    forces: GraphForces,
    camera: Camera,
    focus_handle: FocusHandle,
    /// Written by the paint closure, read by the event handlers.
    bounds: Rc<Cell<Option<Rect>>>,
    /// Shaped labels, kept between frames; shaping is the expensive part.
    labels: Rc<RefCell<HashMap<u32, ShapedLine>>>,
    /// Each node's colour, for the theme in `colors_for`.
    node_colors: Rc<Vec<Hsla>>,
    /// The groups the caller gave, and each node's group colour by index.
    groups: Vec<NodeGroup>,
    group_colors: Rc<Vec<Option<Hsla>>>,
    /// The theme `node_colors` were built for; a change of the theme rebuilds
    /// them in the next frame and never otherwise.
    colors_for: Option<Appearance>,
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
    /// The camera was moved recently: the picture still counts as moving
    /// until it has been quiet for [`QUIET_TIME`].
    camera_moving: bool,
    /// Counts camera inputs, so an older quiet timer cannot end a newer motion.
    camera_epoch: u64,
    /// The time-lapse while one is shown: the graph as it was at a time.
    lapse: Option<lapse::Lapse>,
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
            pending_forces: None,
            display: GraphDisplay::default(),
            forces: GraphForces::default(),
            camera: Camera::default(),
            focus_handle: cx.focus_handle(),
            bounds: Rc::new(Cell::new(None)),
            labels: Rc::new(RefCell::new(HashMap::new())),
            node_colors: Rc::new(Vec::new()),
            groups: Vec::new(),
            group_colors: Rc::new(Vec::new()),
            colors_for: None,
            near: Rc::new(Vec::new()),
            hovered: None,
            highlighted_id: None,
            highlighted: None,
            drag: None,
            fitting: false,
            following_done: false,
            camera_moving: false,
            camera_epoch: 0,
            lapse: None,
            meter: Rc::new(RefCell::new(Meter::new())),
        }
    }

    /// Shows `graph`. Nodes that were already drawn keep their position and
    /// the camera stays where it is; the first non-empty graph is followed
    /// until the layout has settled.
    pub fn set_graph(&mut self, graph: GraphData, cx: &mut Context<Self>) {
        let scene = Scene::build(&graph);
        self.node_colors = Rc::new(scene.colors(theme(cx)));
        self.colors_for = Some(theme(cx).appearance);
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

        let simulation = Simulation::with_positions(positions, &edges, self.forces.layout_params());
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
        if let Some(lapse) = &mut self.lapse {
            lapse.arrange(&self.scene);
            lapse.rebuild(&self.scene);
        }
        self.group_colors = Rc::new(group_colors(&self.scene, &self.groups));
        self.labels.borrow_mut().clear();
        self.hovered = None;
        self.near = Rc::new(Vec::new());
        self.drag = None;
        self.resolve_highlighted();
        cx.notify();
    }

    pub fn display(&self) -> GraphDisplay {
        self.display
    }

    /// Shows how the graph grew: with `Some(times)`, the time of each node by its id (the app
    /// gives the creation time of its file), only the nodes made up to the time of the
    /// time-lapse and the links with both ends among them are drawn. The time-lapse starts
    /// at its first time, paused. A node without a time comes with the first node it is
    /// linked to that has one. `None` ends the time-lapse: the whole graph is back.
    /// The time of a node and the graph may change while it runs.
    pub fn set_time_lapse(&mut self, times: Option<HashMap<String, std::time::SystemTime>>, cx: &mut Context<Self>) {
        self.lapse = times.map(|times| lapse::Lapse::new(times, &self.scene));
        cx.notify();
    }

    /// Where the time-lapse stands; `None` while the whole graph is shown.
    pub fn time_lapse(&self) -> Option<TimeLapse> {
        self.lapse.as_ref().map(|lapse| lapse.state(&self.scene))
    }

    /// Plays the time-lapse or pauses it. Playing from its end starts again from its first
    /// time; at its end it pauses by itself.
    pub fn set_time_lapse_playing(&mut self, playing: bool, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        if let Some(lapse) = &mut self.lapse {
            lapse.set_playing(playing, now, &self.scene);
            cx.notify();
        }
    }

    /// Shows the time `fraction` of the way from the first time to the last: 0.0 to 1.0, a
    /// value outside is the nearer end.
    pub fn set_time_lapse_position(&mut self, fraction: f32, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        if let Some(lapse) = &mut self.lapse {
            lapse.seek(fraction, now, &self.scene);
            cx.notify();
        }
    }

    /// How fast the time-lapse plays: 1.0 plays all of it in 30 seconds. A number that is
    /// not above zero is taken as 1.0.
    pub fn set_time_lapse_speed(&mut self, speed: f32, cx: &mut Context<Self>) {
        if let Some(lapse) = &mut self.lapse {
            lapse.set_speed(speed);
            cx.notify();
        }
    }

    /// Plays `passed` of the time-lapse's own clock at once; a frame does this with the time
    /// that went by since the last one.
    pub fn advance_time_lapse(&mut self, passed: std::time::Duration, cx: &mut Context<Self>) {
        if let Some(lapse) = &mut self.lapse {
            lapse.advance(passed, &self.scene);
            cx.notify();
        }
    }

    /// Applies display settings; values outside their ranges are clamped.
    pub fn set_display(&mut self, display: GraphDisplay, cx: &mut Context<Self>) {
        let defaults = GraphDisplay::default();
        let display = GraphDisplay {
            arrows: display.arrows,
            text_fade: plain::setting(display.text_fade, -3.0, 3.0, defaults.text_fade),
            node_size: plain::setting(display.node_size, 0.1, 5.0, defaults.node_size),
            link_thickness: plain::setting(display.link_thickness, 0.1, 5.0, defaults.link_thickness),
        };
        if self.display != display {
            self.display = display;
            cx.notify();
        }
    }

    pub fn forces(&self) -> GraphForces {
        self.forces
    }

    /// Warms the existing layout with new forces, without replacing it.
    pub fn set_forces(&mut self, forces: GraphForces, cx: &mut Context<Self>) {
        let factor = |value| plain::setting(value, 0.0, 4.0, 1.0);
        let forces = GraphForces {
            center: factor(forces.center),
            repel: factor(forces.repel),
            link: factor(forces.link),
            distance: factor(forces.distance),
        };
        if self.forces == forces {
            return;
        }
        self.forces = forces;
        if let Some(layout) = &self.layout {
            layout.set_params(forces.layout_params());
            // A step already in progress may still publish a settled snapshot.
            let snapshot = layout.snapshot();
            self.pending_forces = Some(snapshot.generation + if snapshot.settled { 1 } else { 2 });
        }
        cx.notify();
    }

    /// Colours the nodes these groups name; the groups stay for later graphs.
    pub fn set_groups(&mut self, groups: Vec<NodeGroup>, cx: &mut Context<Self>) {
        self.groups = groups;
        self.group_colors = Rc::new(group_colors(&self.scene, &self.groups));
        cx.notify();
    }

    /// The groups the view draws, in the order they were given.
    pub fn groups(&self) -> &[NodeGroup] {
        &self.groups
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

    /// The id the highlighted node was last given, whether or not the current
    /// graph has a node of it.
    pub fn highlighted(&self) -> Option<&str> {
        self.highlighted_id.as_deref()
    }

    fn resolve_highlighted(&mut self) {
        self.highlighted = self
            .highlighted_id
            .as_ref()
            .and_then(|id| self.scene.ids.iter().position(|known| known == id))
            .map(|index| index as u32);
    }

    /// What the view shows: the world point at its centre and view pixels
    /// per world unit.
    pub fn camera(&self) -> Camera {
        self.camera
    }

    /// Shows a different part of the world. Counts as the user taking the
    /// camera over: the view stops following the layout.
    pub fn set_camera(&mut self, camera: Camera, cx: &mut Context<Self>) {
        self.fitting = false;
        self.camera = camera;
        self.camera_is_moving(cx);
        cx.notify();
    }

    /// Marks a camera input: the picture counts as moving until the input has
    /// been quiet for [`QUIET_TIME`], and one last frame then draws every
    /// edge again.
    fn camera_is_moving(&mut self, cx: &mut Context<Self>) {
        self.camera_moving = true;
        self.camera_epoch += 1;
        let epoch = self.camera_epoch;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(QUIET_TIME).await;
            this.update(cx, |view, cx| {
                if view.camera_epoch != epoch {
                    return;
                }
                view.camera_moving = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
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

    /// Whether another frame has to follow this one: the layout is still
    /// moving, the camera follows it, or a drag is in progress.
    fn animating(&self, snapshot: Option<&Snapshot>) -> bool {
        self.drag.is_some()
            || self.lapse.as_ref().is_some_and(|lapse| lapse.playing)
            || self.fitting
            || self.camera_moving
            || self.pending_forces.is_some()
            || snapshot.is_some_and(|snapshot| !snapshot.settled)
    }

    fn hit(&self, view: Vec2, viewport: Vec2) -> Option<u32> {
        let snapshot = self.layout.as_ref()?.snapshot();
        let frame = self.lapse.as_ref().map(|lapse| lapse.frame.clone());
        plain::hit_test_among(
            &snapshot.positions,
            &self.scene.radii,
            self.camera,
            viewport,
            view,
            (plain::HIT_TOLERANCE, self.display.node_size),
            |node| frame.as_ref().is_none_or(|frame| frame.is_there(node)),
        )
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

    fn on_right_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.button != MouseButton::Right {
            return;
        }
        // A right click must not transfer focus, including on empty space.
        window.prevent_default();
        if let Some(view) = self.view_position(event.position)
            && let Some(node) = self.hit(view, self.viewport())
            && let Some(id) = self.scene.ids.get(node as usize)
        {
            cx.emit(GraphViewEvent::NodeMenu { id: id.clone(), position: event.position });
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let modifiers = key.modifiers;
        if !self.focus_handle.is_focused(window) || modifiers.number_of_modifiers() > u8::from(modifiers.shift) {
            return;
        }
        // GPUI can remove shift from a keystroke that produced a symbol like `+`.
        let shift = modifiers.shift || window.modifiers().shift;
        let key = if shift && key.key == "_" { "-" } else { &key.key };
        if key == "escape" && self.lapse.is_some() {
            self.set_time_lapse(None, cx);
            cx.stop_propagation();
            return;
        }
        if let Some(camera) = plain::key_camera(self.camera, self.viewport(), key, shift) {
            self.set_camera(camera, cx);
            cx.stop_propagation();
        }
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
        self.camera_is_moving(cx);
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
    display: GraphDisplay,
    camera: Camera,
    snapshot: Option<Arc<Snapshot>>,
    /// The dragged node and the world position the cursor holds it at.
    grab: Option<(u32, Vec2)>,
    labels: Rc<RefCell<HashMap<u32, ShapedLine>>>,
    /// Each node's colour by kind, for the theme the view was drawn in.
    node_colors: Rc<Vec<Hsla>>,
    /// Each node's group colour, where a group gave it one.
    group_colors: Rc<Vec<Option<Hsla>>>,
    colors: PaintColors,
    bounds: Rc<Cell<Option<Rect>>>,
    meter: Rc<RefCell<Meter>>,
    /// What the time-lapse shows, while one runs.
    lapse: Option<Rc<lapse::LapseFrame>>,
    /// Every edge of the graph is drawn, not just the ones that fit the
    /// budget: the frame at rest.
    full_detail: bool,
}

#[derive(Clone, Copy)]
struct PaintColors {
    /// Every label.
    label: Hsla,
    /// The node the view marks, e.g. the note open in the editor.
    highlighted: Hsla,
    /// A node of the hovered neighbourhood.
    focused: Hsla,
    /// A link of the hovered neighbourhood.
    focused_edge: Hsla,
    /// Every other link.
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

    /// Whether every edge of `node` is drawn even past the budget: the
    /// hovered node's neighbourhood and the marked node.
    fn keeps_edges_of(&self, node: u32) -> bool {
        is_near(&self.near, node) || self.highlighted == Some(node)
    }

    #[inline]
    fn radius(&self, node: usize) -> f32 {
        let grown = self.lapse.as_ref().map_or(1.0, |lapse| lapse.scale(node));
        plain::scaled_radius(&self.scene.radii, node, self.display.node_size) * grown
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

        // While the picture moves, only the best edges of the graph are drawn
        // when more are in view than one frame can afford; hovering and the
        // marked node keep all of theirs. At rest `None`: every edge.
        let (link_budget, mut heads_left) = if self.full_detail {
            (0, if self.display.arrows { usize::MAX } else { 0 })
        } else {
            plain::moving_budgets(viewport, self.display.arrows)
        };
        let ranked = !self.full_detail && heads_left > 0;
        let (rank, slots) = match &self.lapse {
            Some(lapse) => (&lapse.rank, &lapse.slots),
            None => (&self.scene.edge_rank, &self.scene.slots),
        };
        let mut chosen = match &self.snapshot {
            Some(snapshot) if !self.full_detail => {
                plain::select_edges(rank, &self.scene.edges, &snapshot.positions, world, link_budget, |node| {
                    self.keeps_edges_of(node)
                })
            }
            _ => None,
        };
        // Only heads need rank order; preserve document order otherwise.
        if !ranked && let Some(chosen) = &mut chosen {
            chosen.sort_unstable();
        }
        let budgeted = chosen.is_some();
        let all_slots = if ranked { rank } else { slots };

        // All edges of one colour go into one path as plain triangles: one
        // draw call, no tessellator, no 65k-vertex limit (see `docs/gpui.md`).
        let solid = (point(0., 1.), point(0., 1.), point(0., 1.));
        let mut normal: Option<Path<Pixels>> = None;
        let mut focused: Option<Path<Pixels>> = None;
        let mut edges_drawn = 0;
        #[cfg(test)]
        let (mut edge_slots, mut arrow_slots) = (Vec::new(), Vec::new());
        let width = self.display.link_thickness;
        let half_width = plain::half_edge_width(width);
        for &slot in chosen.as_deref().unwrap_or(all_slots) {
            let Some(&(source, target)) = self.scene.edges.get(slot as usize) else {
                continue;
            };
            let (Some(a), Some(b)) = (self.position(source), self.position(target)) else {
                continue;
            };
            // A budgeted frame has been clipped already, against the positions
            // it chose its edges with.
            if !budgeted && !plain::edge_visible(a, b, world) {
                continue;
            }
            let (a, b) = (to_view(a), to_view(b));
            let along = b - a;
            let length = along.length();
            // Under half a pixel across there is nothing to see.
            if length < plain::MIN_EDGE_PIXELS {
                continue;
            }
            edges_drawn += 1;
            #[cfg(test)]
            edge_slots.push(slot);
            let head = if heads_left > 0 {
                plain::arrow_head(
                    a,
                    b,
                    length,
                    plain::screen_radius(self.radius(source as usize), camera.zoom),
                    plain::screen_radius(self.radius(target as usize), camera.zoom),
                    width,
                )
            } else {
                None
            };
            let end = head.as_ref().map_or(b, |head| head.base);
            let across = Vec2::new(-along.y, along.x) * (half_width / length);
            let corners = [to_point(a + across), to_point(a - across), to_point(end - across), to_point(end + across)];
            let path = if is_near_edge(&self.near, source, target) {
                focused.get_or_insert_with(|| Path::new(corners[0]))
            } else {
                normal.get_or_insert_with(|| Path::new(corners[0]))
            };
            if let Some(head) = head {
                heads_left -= 1;
                path.push_triangle((to_point(head.tip), to_point(head.corner_a), to_point(head.corner_b)), solid);
                #[cfg(test)]
                arrow_slots.push(slot);
                if !head.has_shaft {
                    continue;
                }
            }
            path.push_triangle((corners[0], corners[1], corners[2]), solid);
            path.push_triangle((corners[0], corners[2], corners[3]), solid);
        }
        if let Some(path) = normal {
            window.paint_path(path, self.colors.edge.opacity(alpha(&self.near, false)));
        }
        if let Some(path) = focused {
            window.paint_path(path, self.colors.focused_edge);
        }
        let edges_ms = millis(start.elapsed());
        let nodes_start = Instant::now();

        // Circles go into one path per colour, like the edges: `paint_quad`
        // per node copies the primitive several times and dominates the frame.
        let mut batches: Vec<(Hsla, Path<Pixels>)> = Vec::new();
        let mut nodes_drawn = 0;
        for node in 0..self.scene.len() {
            let index = node as u32;
            if self.lapse.as_ref().is_some_and(|lapse| !lapse.is_there(node)) {
                continue;
            }
            let Some(position) = self.position(index) else {
                continue;
            };
            let radius = self.radius(node);
            if !plain::node_visible(position, radius, world) {
                continue;
            }
            let screen_radius = plain::screen_radius(radius, camera.zoom);
            let center = to_view(position);
            let group = self.group_colors.get(node).copied().flatten();
            let color = if self.highlighted == Some(index) {
                self.colors.highlighted
            } else {
                let stock = group.or_else(|| self.node_colors.get(node).copied()).unwrap_or(self.colors.highlighted);
                node_paint(&self.near, self.hovered, index, stock, group.is_some(), self.colors.focused)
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
            #[cfg(test)]
            edge_slots,
            #[cfg(test)]
            arrow_slots,
        });
    }

    /// Draws the labels of one dimming state: `faded` the ones outside the
    /// hovered neighbourhood, the rest otherwise. A frame draws each label
    /// once, in the layer whose opacity is its own.
    fn draw_labels(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App, faded: bool) {
        let start = Instant::now();
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        let camera = self.camera;
        let viewport = Vec2::new(bounds.size.width.into(), bounds.size.height.into());
        let visible = camera.visible_world(viewport);
        let order = self.lapse.as_ref().map_or(&self.scene.label_order, |lapse| &lapse.labels);
        let labels = plain::select_labels(order, &snapshot.positions, visible, self.hovered);
        for node in labels {
            // Already drawn at full opacity in the graph layer.
            if Some(node) == self.hovered {
                continue;
            }
            if (alpha(&self.near, is_near(&self.near, node)) < 1.0) != faded {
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
        let radius = self.radius(node as usize) * self.camera.zoom;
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
    #[cfg(test)]
    edge_slots: Vec<u32>,
    #[cfg(test)]
    arrow_slots: Vec<u32>,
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
    #[cfg(test)]
    edge_slots: Vec<u32>,
    #[cfg(test)]
    arrow_slots: Vec<u32>,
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
            #[cfg(test)]
            edge_slots: Vec::new(),
            #[cfg(test)]
            arrow_slots: Vec::new(),
        }
    }

    /// One drawn frame of the graph layer. Counted always: a test measures
    /// `draw_graph` with it.
    fn frame(&mut self, frame: Frame) {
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
        #[cfg(test)]
        {
            self.edge_slots = frame.edge_slots;
            self.arrow_slots = frame.arrow_slots;
        }
        self.report();
    }

    /// Time spent painting labels of the same frame, in a further layer.
    fn labels(&mut self, millis: f64) {
        self.label_total += millis;
        self.paint_total += millis;
    }

    /// Milliseconds spent in `draw_graph` and the frames counted, since the
    /// last report.
    #[cfg(test)]
    fn totals(&self) -> (f64, f64, u32) {
        (self.edge_total, self.node_total, self.frames)
    }

    fn report(&mut self) {
        if !self.enabled {
            return;
        }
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
        let (background, colors) = {
            let theme = theme(cx);
            (
                theme.background,
                PaintColors {
                    label: theme.graph_text,
                    highlighted: theme.accent,
                    focused: theme.graph_node_focused,
                    focused_edge: theme.graph_edge_highlight,
                    edge: theme.graph_edge,
                },
            )
        };
        // Node colours and shaped labels carry the theme's colours: rebuilt
        // when the theme changed, and only then, so an unchanged theme costs
        // one comparison per frame.
        let appearance = theme(cx).appearance;
        if self.colors_for != Some(appearance) {
            self.node_colors = Rc::new(self.scene.colors(theme(cx)));
            self.labels.borrow_mut().clear();
            self.colors_for = Some(appearance);
        }
        let snapshot = self.layout.as_ref().map(LayoutHandle::snapshot);
        if let Some(generation) = self.pending_forces
            && snapshot.as_ref().is_some_and(|snapshot| snapshot.generation >= generation)
        {
            self.pending_forces = None;
        }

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

        if let Some(lapse) = &mut self.lapse {
            lapse.tick(cx.background_executor().now(), &self.scene);
        }

        // Only ask for the next frame while something actually changes.
        let moving = self.animating(snapshot.as_deref());
        if moving {
            window.request_animation_frame();
        }

        let opacity = plain::faded_label_opacity(self.camera.zoom, self.display.text_fade);
        let grab = self.drag.and_then(|drag| match drag {
            Drag::Node { node, grab, .. } => Some((node, grab)),
            Drag::Pan { .. } => None,
        });
        let paint = Rc::new(Paint {
            scene: self.scene.clone(),
            near: self.near.clone(),
            hovered: self.hovered,
            highlighted: self.highlighted,
            display: self.display,
            camera: self.camera,
            snapshot,
            grab,
            labels: self.labels.clone(),
            node_colors: self.node_colors.clone(),
            group_colors: self.group_colors.clone(),
            colors,
            bounds: self.bounds.clone(),
            meter: self.meter.clone(),
            lapse: self.lapse.as_ref().map(|lapse| lapse.frame.clone()),
            full_detail: !moving,
        });

        let graph_paint = paint.clone();
        let graph_layer =
            canvas(|_, _, _| {}, move |bounds, _, window, cx| graph_paint.draw_graph(bounds, window, cx)).size_full();

        // While a node is hovered its neighbourhood's labels stay bright and
        // the rest fade; without a hover a single layer draws them all.
        let label_layers = (opacity > 0.0).then(|| {
            let layer = |faded: bool, opacity: f32| {
                let label_paint = paint.clone();
                div().absolute().inset_0().opacity(opacity).child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, window, cx| label_paint.draw_labels(bounds, window, cx, faded),
                    )
                    .size_full(),
                )
            };
            let mut layers = vec![layer(false, opacity)];
            if !self.near.is_empty() {
                layers.push(layer(true, opacity * DIM));
            }
            layers
        });

        div()
            .track_focus(&self.focus_handle)
            .size_full()
            .overflow_hidden()
            .bg(background)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .capture_any_mouse_down(cx.listener(Self::on_right_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up_out))
            .on_scroll_wheel(cx.listener(Self::on_scroll_wheel))
            .child(graph_layer)
            .children(label_layers.into_iter().flatten())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_combination_of_force_extremes_keeps_positions_finite() {
        let edges: Vec<_> = (1..200).flat_map(|node| [(node, node - 1), (node, node / 5)]).collect();
        for mask in 0..16u8 {
            let factor = |bit: u32| if mask & (1 << bit) == 0 { 0.0 } else { 4.0 };
            let forces = GraphForces { center: factor(0), repel: factor(1), link: factor(2), distance: factor(3) };
            let mut simulation = Simulation::new(200, &edges, forces.layout_params());
            for step in 0..300 {
                simulation.step();
                assert!(
                    simulation.positions().iter().all(|p| p.x.is_finite() && p.y.is_finite()),
                    "{forces:?}, step {step}"
                );
            }
        }
    }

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

    /// Every kind of node takes its own colour in both themes; both files a
    /// note embeds share one.
    #[test]
    fn every_node_kind_takes_its_colour_in_both_themes() {
        for theme in [Theme::dark(), Theme::light()] {
            assert_eq!(node_color(NodeKind::Note, &theme), theme.graph_node, "a note");
            assert_eq!(node_color(NodeKind::Unresolved, &theme), theme.graph_node_unresolved, "a missing note");
            assert_eq!(node_color(NodeKind::Tag, &theme), theme.graph_node_tag, "a tag");
            assert_eq!(node_color(NodeKind::Canvas, &theme), theme.graph_node_attachment, "a whiteboard");
            assert_eq!(node_color(NodeKind::Attachment, &theme), theme.graph_node_attachment, "an attachment");
        }
    }

    /// While a node is hovered its neighbourhood keeps full strength and
    /// everything else drops to [`DIM`]; with no hover nothing fades.
    #[test]
    fn a_hover_keeps_its_neighbourhood_bright_and_fades_the_rest() {
        let theme = Theme::dark();
        let (stock, focused) = (theme.graph_node, theme.graph_node_focused);
        let near = [true, true, false];

        assert_eq!(alpha(&near, true), 1.0, "a node of the neighbourhood");
        assert_eq!(alpha(&near, false), DIM, "a node outside it");
        assert_eq!(
            node_paint(&near, Some(0), 0, stock, false, focused),
            focused,
            "the hovered node takes the focused colour"
        );
        assert_eq!(node_paint(&near, Some(0), 1, stock, false, focused), focused, "so does its neighbour");
        assert_eq!(node_paint(&near, Some(0), 2, stock, false, focused), stock.opacity(DIM), "the rest fades");
        assert!(is_near_edge(&near, 0, 1), "a link of the neighbourhood");
        assert!(!is_near_edge(&near, 1, 2), "a link out of it fades with its node");

        let none: [bool; 0] = [];
        assert_eq!(alpha(&none, false), 1.0, "no hover, no fade");
        assert!(!is_near(&none, 0));
        assert_eq!(node_paint(&none, Some(0), 2, stock, false, focused), stock, "nothing is focused or faded");
    }

    /// The graph of the group tests: `GraphData` of one note per id.
    fn scene_of(ids: &[&str]) -> Scene {
        let nodes = ids
            .iter()
            .map(|id| olivin_core::GraphNode {
                id: (*id).to_owned(),
                label: (*id).to_owned(),
                kind: NodeKind::Note,
                degree: 0,
            })
            .collect();
        Scene::build(&GraphData { nodes, edges: Vec::new() })
    }

    fn red() -> Hsla {
        Hsla::from(gpui::rgb(0xfb464c))
    }

    fn blue() -> Hsla {
        Hsla::from(gpui::rgb(0x53dfdd))
    }

    /// A node in no group, in one and in two: the first group wins.
    #[test]
    fn a_group_colours_its_nodes_and_the_first_one_naming_a_node_wins() {
        let scene = scene_of(&["a.md", "b.md", "c.md"]);
        assert_eq!(group_colors(&scene, &[]), vec![None, None, None], "no group, no colour");

        let one = [NodeGroup { color: red(), ids: vec!["a.md".to_owned(), "b.md".to_owned()] }];
        assert_eq!(group_colors(&scene, &one), vec![Some(red()), Some(red()), None], "a node of one group");

        let two = [
            NodeGroup { color: red(), ids: vec!["b.md".to_owned()] },
            NodeGroup { color: blue(), ids: vec!["b.md".to_owned(), "c.md".to_owned()] },
        ];
        assert_eq!(
            group_colors(&scene, &two),
            vec![None, Some(red()), Some(blue())],
            "a node in two groups takes the colour of the first"
        );
    }

    /// An id the graph does not have colours nothing, and an empty list leaves
    /// every node with its kind's colour.
    #[test]
    fn a_group_naming_an_unknown_node_is_ignored() {
        let scene = scene_of(&["a.md", "b.md"]);
        let groups = [NodeGroup { color: red(), ids: vec!["gone.md".to_owned(), "b.md".to_owned()] }];
        assert_eq!(group_colors(&scene, &groups), vec![None, Some(red())], "the unknown id is skipped");

        let empty = scene_of(&[]);
        assert!(group_colors(&empty, &groups).is_empty(), "an empty graph needs no colours");
        assert_eq!(group_colors(&scene, &[]), vec![None, None], "without groups the kind colours are drawn");
    }

    /// A hover focuses the hovered node; a neighbour keeps its group's colour
    /// and is focused without one; everything else fades in its own colour.
    #[test]
    fn a_hover_keeps_a_group_colour_on_its_neighbours_and_fades_the_rest() {
        let theme = Theme::dark();
        let (own, focused) = (theme.graph_node, theme.graph_node_focused);
        let near = [true, true, true, false];

        assert_eq!(node_paint(&near, Some(0), 0, red(), true, focused), focused, "the hovered node is focused");
        assert_eq!(node_paint(&near, Some(0), 1, own, false, focused), focused, "a neighbour without a group");
        assert_eq!(node_paint(&near, Some(0), 2, blue(), true, focused), blue(), "a neighbour keeps its group colour");
        assert_eq!(node_paint(&near, Some(0), 3, blue(), true, focused), blue().opacity(DIM), "the rest fades");
        assert_eq!(node_paint(&near, Some(0), 3, own, false, focused), own.opacity(DIM));
    }
}

/// Headless tests on gpui's test platform: a real window, so the view lays
/// out, hit-tests, paints and handles mouse input for real. No frames run on
/// their own (the test window ignores animation requests), so every frame here
/// is one the test asked for.
#[cfg(test)]
mod ui_tests {
    use std::time::Duration;

    use gpui::{
        AnyView, Entity, Modifiers, ModifiersChangedEvent, ScrollDelta, ScrollWheelEvent, TestAppContext, TouchPhase,
        VisualTestContext, size,
    };
    use olivin_core::{GraphEdge, GraphNode};

    use super::*;

    /// The view is drawn at the window's origin, so window coordinates and
    /// view coordinates are the same.
    const VIEW_WIDTH: f32 = 800.0;
    const VIEW_HEIGHT: f32 = 600.0;

    fn viewport() -> Vec2 {
        Vec2::new(VIEW_WIDTH, VIEW_HEIGHT)
    }

    fn close(a: Vec2, b: Vec2) -> bool {
        (a - b).length() < 1e-3
    }

    fn graph_node(id: &str, kind: NodeKind, degree: u32) -> GraphNode {
        GraphNode { id: id.to_owned(), label: id.to_owned(), kind, degree }
    }

    fn edge(source: u32, target: u32) -> GraphEdge {
        GraphEdge { source, target }
    }

    /// `a`–`b` linked, `c` alone: a neighbourhood to dim and a node to click.
    fn triangle() -> GraphData {
        GraphData {
            nodes: vec![
                graph_node("a.md", NodeKind::Note, 1),
                graph_node("b.md", NodeKind::Note, 1),
                graph_node("c.md", NodeKind::Note, 0),
            ],
            edges: vec![edge(0, 1)],
        }
    }

    /// Hubs, unresolved links and tags in one graph of a size a vault reaches.
    fn large_graph() -> GraphData {
        let mut graph = GraphData::default();
        for index in 0..300u32 {
            let kind = match index % 5 {
                0 => NodeKind::Note,
                1 => NodeKind::Canvas,
                2 => NodeKind::Attachment,
                3 => NodeKind::Unresolved,
                _ => NodeKind::Tag,
            };
            let degree = if index % 40 == 0 { 60 } else { index % 9 };
            graph.nodes.push(graph_node(&format!("node-{index}.md"), kind, degree));
        }
        for hub in 0..5u32 {
            for target in 1..60u32 {
                graph.edges.push(edge(hub * 60, hub * 60 + target));
            }
        }
        graph
    }

    /// A view of `graph` in its own window.
    fn open(graph: GraphData, cx: &mut TestAppContext) -> (Entity<GraphView>, &mut VisualTestContext) {
        let (view, cx) = cx.add_window_view(|_, cx| {
            let mut view = GraphView::new(cx);
            view.set_graph(graph, cx);
            view
        });
        cx.simulate_resize(size(px(VIEW_WIDTH), px(VIEW_HEIGHT)));
        (view, cx)
    }

    /// Paints one frame, the view filling the window from its origin.
    fn paint(view: &Entity<GraphView>, cx: &mut VisualTestContext) {
        cx.draw(point(px(0.0), px(0.0)), size(px(VIEW_WIDTH), px(VIEW_HEIGHT)), |_, _| AnyView::from(view.clone()));
    }

    fn snapshot(view: &Entity<GraphView>, cx: &mut TestAppContext) -> Arc<Snapshot> {
        view.read_with(cx, |view, _| view.layout.as_ref().map(LayoutHandle::snapshot)).unwrap_or_default()
    }

    fn camera(view: &Entity<GraphView>, cx: &mut TestAppContext) -> Camera {
        view.read_with(cx, |view, _| view.camera)
    }

    fn drag(view: &Entity<GraphView>, cx: &mut TestAppContext) -> Option<Drag> {
        view.read_with(cx, |view, _| view.drag)
    }

    fn highlighted(view: &Entity<GraphView>, cx: &mut TestAppContext) -> Option<String> {
        view.read_with(cx, |view, _| view.highlighted().map(str::to_owned))
    }

    /// The node the view marks, by index.
    fn marked(view: &Entity<GraphView>, cx: &mut TestAppContext) -> Option<u32> {
        view.read_with(cx, |view, _| view.highlighted)
    }

    fn hovered(view: &Entity<GraphView>, cx: &mut TestAppContext) -> Option<u32> {
        view.read_with(cx, |view, _| view.hovered)
    }

    fn near(view: &Entity<GraphView>, cx: &mut TestAppContext) -> Vec<bool> {
        view.read_with(cx, |view, _| view.near.as_ref().clone())
    }

    fn label_count(view: &Entity<GraphView>, cx: &mut TestAppContext) -> usize {
        view.read_with(cx, |view, _| view.labels.borrow().len())
    }

    /// Whether the coming frame would be followed by another one.
    fn animating(view: &Entity<GraphView>, cx: &mut TestAppContext) -> bool {
        cx.update(|app| {
            let view = view.read(app);
            let snapshot = view.layout.as_ref().map(LayoutHandle::snapshot);
            view.animating(snapshot.as_deref())
        })
    }

    /// Where `node` currently sits on screen.
    fn node_at(view: &Entity<GraphView>, cx: &mut TestAppContext, node: u32) -> Point<Pixels> {
        let (position, camera) = view.read_with(cx, |view, _| {
            let position =
                view.layout.as_ref().and_then(|handle| handle.snapshot().positions.get(node as usize).copied());
            (position.unwrap_or_default(), view.camera)
        });
        to_point(camera.world_to_view(position, viewport()))
    }

    /// A point of the view that is over no node, for background gestures.
    fn background(view: &Entity<GraphView>, cx: &mut TestAppContext) -> Point<Pixels> {
        let corners = [(4.0, 4.0), (VIEW_WIDTH - 4.0, 4.0), (4.0, VIEW_HEIGHT - 4.0), (VIEW_WIDTH * 0.5, 4.0)];
        for (x, y) in corners {
            let at = point(px(x), px(y));
            if view.read_with(cx, |view, _| view.hit(to_vec2(at), viewport())).is_none() {
                return at;
            }
        }
        panic!("every corner of the view is over a node");
    }

    /// Waits until the layout has settled, so node positions stop moving. The
    /// default cooling would take seconds of wall clock.
    fn settle(view: &Entity<GraphView>, cx: &mut TestAppContext) {
        view.update(cx, |view, _| {
            if let Some(handle) = &view.layout {
                handle.set_params(LayoutParams { alpha_decay: 0.9, ..LayoutParams::default() });
            }
        });
        wait_for(view, cx, |snapshot| snapshot.settled);
    }

    /// Waits (up to a generous deadline) for the layout thread to publish a
    /// snapshot that satisfies `ready`.
    fn wait_for(view: &Entity<GraphView>, cx: &mut TestAppContext, ready: impl Fn(&Snapshot) -> bool) -> Arc<Snapshot> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let latest = snapshot(view, cx);
            if ready(&latest) {
                return latest;
            }
            assert!(Instant::now() < deadline, "the layout did not reach the expected state");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Every node id the view reported as activated.
    fn activations(view: &Entity<GraphView>, cx: &mut TestAppContext) -> Rc<RefCell<Vec<String>>> {
        let log = Rc::new(RefCell::new(Vec::new()));
        let sink = log.clone();
        cx.update(|app| {
            app.subscribe(view, move |_, event: &GraphViewEvent, _| {
                if let GraphViewEvent::NodeActivated(id) = event {
                    sink.borrow_mut().push(id.clone());
                }
            })
            .detach();
        });
        log
    }

    #[gpui::test]
    fn settings_start_at_the_original_values_and_sanitize_every_field(cx: &mut TestAppContext) {
        let view = cx.new(GraphView::new);
        assert_eq!(
            view.read_with(cx, |view, _| view.display()),
            GraphDisplay { arrows: false, text_fade: 0.0, node_size: 1.0, link_thickness: 1.0 }
        );
        assert_eq!(
            view.read_with(cx, |view, _| view.forces()),
            GraphForces { center: 1.0, repel: 1.0, link: 1.0, distance: 1.0 }
        );
        for (input, fade, size, force) in
            [(f32::NEG_INFINITY, -3.0, 0.1, 0.0), (100.0, 3.0, 5.0, 4.0), (f32::NAN, 0.0, 1.0, 1.0)]
        {
            view.update(cx, |view, cx| {
                view.set_display(
                    GraphDisplay { arrows: true, text_fade: input, node_size: input, link_thickness: input },
                    cx,
                );
                view.set_forces(GraphForces { center: input, repel: input, link: input, distance: input }, cx);
                assert_eq!(
                    view.display(),
                    GraphDisplay { arrows: true, text_fade: fade, node_size: size, link_thickness: size }
                );
                assert_eq!(view.forces(), GraphForces { center: force, repel: force, link: force, distance: force });
            });
        }
    }

    #[gpui::test]
    fn repeating_the_settings_neither_notifies_nor_wakes_the_layout(cx: &mut TestAppContext) {
        let (view, cx) = open(triangle(), cx);
        settle(&view, cx);
        paint(&view, cx);
        let before = snapshot(&view, cx);
        let notified = Rc::new(Cell::new(false));
        let sink = notified.clone();
        let _subscription = cx.update(|_, app| app.observe(&view, move |_, _| sink.set(true)));
        view.update(cx, |view, cx| {
            view.set_display(view.display(), cx);
            view.set_forces(view.forces(), cx);
        });
        assert!(!notified.get());
        assert!(!animating(&view, cx));
        assert_eq!(snapshot(&view, cx), before);
    }

    #[gpui::test]
    fn force_change_reheats_in_place_with_the_requested_params(cx: &mut TestAppContext) {
        let (view, cx) = open(triangle(), cx);
        let mut expected = Simulation::new(3, &[(0, 1)], LayoutParams { alpha_decay: 1.0, ..LayoutParams::default() });
        expected.step();
        view.update(cx, |view, _| view.layout = Some(LayoutHandle::spawn(expected.clone()).unwrap()));
        let before = snapshot(&view, cx);
        let forces = GraphForces { center: 2.0, repel: 0.5, link: 4.0, distance: 3.0 };
        view.update(cx, |view, cx| view.set_forces(forces, cx));
        let immediate = snapshot(&view, cx);
        assert!(animating(&view, cx));
        let after = wait_for(&view, cx, |snapshot| snapshot.generation > before.generation);
        assert!(!after.settled);
        assert_ne!(after.positions, before.positions);

        // The layout thread may already have published steps by the time the setter returns.
        expected.set_params(LayoutParams {
            center_strength: 0.06,
            repulsion: 60.0,
            link_strength: 1.0,
            link_distance: 120.0,
            ..LayoutParams::default()
        });
        expected.reheat(0.3);
        for generation in 0..=after.generation {
            if generation == immediate.generation {
                assert_eq!(immediate.positions, expected.positions(), "no jump on changing forces");
            }
            if generation == after.generation {
                assert_eq!(after.positions, expected.positions(), "steps use all four new values");
            }
            expected.step();
        }
    }

    #[gpui::test]
    fn forces_stay_applied_when_a_different_graph_arrives(cx: &mut TestAppContext) {
        let (view, cx) = open(triangle(), cx);
        let forces = GraphForces { center: 0.0, repel: 0.0, link: 0.0, distance: 0.0 };
        let replacement = GraphData { nodes: vec![graph_node("other.md", NodeKind::Note, 0)], edges: vec![] };
        view.update(cx, |view, cx| {
            view.set_forces(forces, cx);
            view.set_graph(replacement, cx);
            assert_eq!(view.forces(), forces);
        });
        let first = wait_for(&view, cx, |snapshot| snapshot.positions.len() == 1);
        let later = wait_for(&view, cx, |snapshot| snapshot.generation >= first.generation + 3);
        assert_eq!(later.positions, Simulation::new(1, &[], LayoutParams::default()).positions());
    }

    #[gpui::test]
    fn larger_nodes_are_clickable_outside_the_original_reach(cx: &mut TestAppContext) {
        let graph = GraphData { nodes: vec![graph_node("only.md", NodeKind::Note, 0)], edges: vec![] };
        let (view, cx) = open(graph, cx);
        settle(&view, cx);
        view.update(cx, |view, cx| view.set_camera(Camera { center: Vec2::ZERO, zoom: 6.0 }, cx));
        let log = activations(&view, cx);
        paint(&view, cx);
        let stock_radius = plain::node_radius(0) * 6.0;
        let at = to_point(to_vec2(node_at(&view, cx, 0)) + Vec2::new(1.5 * stock_radius, 0.0));
        cx.simulate_click(at, Modifiers::none());
        assert!(log.borrow().is_empty());

        view.update(cx, |view, cx| view.set_display(GraphDisplay { node_size: 2.0, ..view.display() }, cx));
        paint(&view, cx);
        cx.simulate_click(at, Modifiers::none());
        assert_eq!(&*log.borrow(), &["only.md"]);
    }

    #[gpui::test]
    fn the_edge_batch_draws_heads_only_when_enabled(cx: &mut TestAppContext) {
        let mut graph = triangle();
        graph.edges.push(edge(1, 2));
        let (view, cx) = open(graph, cx);
        settle(&view, cx);
        for (arrows, expected) in [(false, 0), (true, 2), (false, 0)] {
            view.update(cx, |view, cx| view.set_display(GraphDisplay { arrows, ..view.display() }, cx));
            paint(&view, cx);
            paint(&view, cx);
            view.read_with(cx, |view, _| {
                let meter = view.meter.borrow();
                assert_eq!(meter.edges, 2);
                assert_eq!(meter.arrow_slots.len(), expected);
            });
        }
    }

    #[gpui::test]
    fn thick_short_arrows_keep_the_head_when_it_fills_the_whole_link(cx: &mut TestAppContext) {
        let (view, cx) = open(triangle(), cx);
        settle(&view, cx);
        let positions = &snapshot(&view, cx).positions;
        let (a, b) = (positions[0], positions[1]);
        view.update(cx, |v, cx| {
            v.set_display(GraphDisplay { arrows: true, node_size: 0.1, link_thickness: 3., ..v.display() }, cx);
            v.set_camera(Camera { center: (a + b) * 0.5, zoom: 18. / (b - a).length() }, cx);
        });
        paint(&view, cx);
        view.read_with(cx, |v, _| assert_eq!(v.meter.borrow().arrow_slots, [0]));
    }

    #[gpui::test]
    fn right_click_requests_a_node_menu_but_not_for_the_background(cx: &mut TestAppContext) {
        let (view, cx) = open(triangle(), cx);
        let menu = Rc::new(RefCell::new(Vec::new()));
        let sink = menu.clone();
        let _subscription = cx.update(|_, app| {
            app.subscribe(&view, move |_, event, _| {
                if let GraphViewEvent::NodeMenu { id, position } = event {
                    sink.borrow_mut().push((id.clone(), *position));
                }
            })
        });
        let log = activations(&view, cx);
        settle(&view, cx);
        paint(&view, cx);
        paint(&view, cx);
        cx.update(|window, _| window.refresh());
        let empty = background(&view, cx);
        cx.simulate_mouse_down(empty, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(empty, MouseButton::Right, Modifiers::none());
        assert!(menu.borrow().is_empty());
        cx.update(|window, app| assert!(!view.read(app).focus_handle.is_focused(window)));

        let at = node_at(&view, cx, 0);
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
        assert_eq!(&*menu.borrow(), &[("a.md".to_owned(), at)]);
        assert!(log.borrow().is_empty());
        assert!(drag(&view, cx).is_none());
        cx.simulate_click(at, Modifiers::none());
        assert_eq!(&*log.borrow(), &["a.md"]);
        assert_eq!(menu.borrow().len(), 1);
    }

    #[gpui::test]
    fn focused_graph_handles_both_speeds_of_pan_and_zoom(cx: &mut TestAppContext) {
        let (view, cx) = open(GraphData::default(), cx);
        let base = Camera { center: Vec2::new(17.0, -23.0), zoom: 2.0 };
        view.update(cx, |view, cx| view.set_camera(base, cx));
        paint(&view, cx);
        cx.simulate_keystrokes("+ left shift-down");
        assert_eq!(camera(&view, cx), base, "unfocused graph ignores keys");

        cx.update(|window, app| window.focus(&view.read(app).focus_handle));
        for (key, dx, dy, zoom_direction) in [
            ("left", -1.0, 0.0, 0),
            ("right", 1.0, 0.0, 0),
            ("up", 0.0, -1.0, 0),
            ("down", 0.0, 1.0, 0),
            ("+", 0.0, 0.0, 1),
            ("=", 0.0, 0.0, 1),
            ("-", 0.0, 0.0, -1),
        ] {
            for (shift, speed) in [(false, 1), (true, 4)] {
                view.update(cx, |view, cx| view.set_camera(base, cx));
                paint(&view, cx);
                view.update(cx, |view, _| view.fitting = true);
                let keystroke = if shift { format!("shift-{key}") } else { key.to_owned() };
                cx.simulate_keystrokes(&keystroke);
                let after = camera(&view, cx);
                let expected_center = base.center - Vec2::new(dx, dy) * (50.0 * speed as f32 / base.zoom);
                assert!(close(after.center, expected_center), "{keystroke}: {after:?}");
                assert!(
                    (after.zoom - base.zoom * 1.2_f32.powi(zoom_direction * speed)).abs() < 1e-5,
                    "{keystroke}: {after:?}"
                );
                assert!(!view.read_with(cx, |view, _| view.fitting), "{keystroke} stops following");
            }
        }

        // Native GPUI events can normalize shifted symbols and lose shift in the keystroke.
        for (key, power) in [("+", 4), ("_", -4)] {
            view.update(cx, |view, cx| view.set_camera(base, cx));
            paint(&view, cx);
            cx.simulate_event(ModifiersChangedEvent {
                modifiers: Modifiers { shift: true, ..Modifiers::none() },
                capslock: Default::default(),
            });
            cx.simulate_keystrokes(key);
            assert!((camera(&view, cx).zoom - base.zoom * 1.2_f32.powi(power)).abs() < 1e-5);
        }
    }

    #[gpui::test]
    fn draws_an_empty_graph(cx: &mut TestAppContext) {
        let (view, cx) = open(GraphData::default(), cx);
        for _ in 0..3 {
            paint(&view, cx);
        }
        assert_eq!(
            view.read_with(cx, |view, _| view.bounds.get()),
            Some(Rect::from_origin_size(Vec2::ZERO, viewport()))
        );
        assert_eq!(camera(&view, cx), Camera::default(), "an empty graph leaves the camera alone");
    }

    #[gpui::test]
    fn draws_one_node_and_two_linked_ones(cx: &mut TestAppContext) {
        let lone = GraphData { nodes: vec![graph_node("a.md", NodeKind::Note, 0)], edges: Vec::new() };
        let (view, cx) = open(lone, cx);
        paint(&view, cx);
        paint(&view, cx);

        let (view, cx) = open(triangle(), cx);
        paint(&view, cx);
        paint(&view, cx);
        assert!(view.read_with(cx, |view, _| view.bounds.get()).is_some());
    }

    /// Every size class of node mark, every node colour and both zoom limits.
    #[gpui::test]
    fn draws_every_node_size_at_every_zoom(cx: &mut TestAppContext) {
        let degrees = [400, 0, 1, 4, 9, 16, 25, 64, 100];
        let kinds = [NodeKind::Note, NodeKind::Canvas, NodeKind::Attachment, NodeKind::Unresolved, NodeKind::Tag];
        let mut graph = GraphData::default();
        for (index, degree) in degrees.iter().enumerate() {
            let id = format!("node-{index}.md");
            graph.nodes.push(graph_node(&id, kinds[index % kinds.len()], *degree));
            if index > 0 {
                graph.edges.push(edge(0, index as u32));
            }
        }
        let (view, cx) = open(graph, cx);
        paint(&view, cx);
        let center = snapshot(&view, cx).positions.first().copied().unwrap_or_default();
        for zoom in [Camera::MIN_ZOOM, 0.5, 1.0, 2.0, Camera::MAX_ZOOM] {
            view.update(cx, |view, _| {
                view.fitting = false;
                view.camera = Camera { center, zoom };
            });
            paint(&view, cx);
            paint(&view, cx);
        }
        assert_eq!(camera(&view, cx).zoom, Camera::MAX_ZOOM);
    }

    #[gpui::test]
    fn draws_a_large_graph_while_the_layout_moves(cx: &mut TestAppContext) {
        let (view, cx) = open(large_graph(), cx);
        let mut generations = Vec::new();
        for _ in 0..20 {
            paint(&view, cx);
            generations.push(snapshot(&view, cx).generation);
            std::thread::sleep(Duration::from_millis(2));
        }
        let (Some(first), Some(last)) = (generations.first(), generations.last()) else {
            panic!("no frame was drawn");
        };
        assert!(last > first, "the layout moved while it was drawn: {generations:?}");
    }

    #[gpui::test]
    fn draws_the_highlighted_node(cx: &mut TestAppContext) {
        let (view, cx) = open(triangle(), cx);
        settle(&view, cx);
        paint(&view, cx);
        paint(&view, cx);

        view.update(cx, |view, cx| view.set_highlighted(Some("b.md".to_owned()), cx));
        paint(&view, cx);
        assert_eq!(view.read_with(cx, |view, _| view.highlighted), Some(1));

        view.update(cx, |view, cx| view.set_highlighted(Some("gone.md".to_owned()), cx));
        paint(&view, cx);
        assert_eq!(view.read_with(cx, |view, _| view.highlighted), None, "an unknown id marks nothing");
    }

    /// The id reads back as given, even for a graph that has no such node, and
    /// a later graph marks it or nothing without `set_highlighted` again.
    #[gpui::test]
    fn highlighted_reads_back_the_id_and_follows_a_new_graph(cx: &mut TestAppContext) {
        let (view, cx) = open(triangle(), cx);
        assert_eq!(highlighted(&view, cx), None, "nothing is highlighted at first");

        view.update(cx, |view, cx| view.set_highlighted(Some("b.md".to_owned()), cx));
        assert_eq!(highlighted(&view, cx).as_deref(), Some("b.md"));
        assert_eq!(marked(&view, cx), Some(1));

        view.update(cx, |view, cx| view.set_highlighted(Some("gone.md".to_owned()), cx));
        assert_eq!(highlighted(&view, cx).as_deref(), Some("gone.md"), "an unknown id is remembered too");
        assert_eq!(marked(&view, cx), None, "an unknown id marks nothing yet");

        let with_gone = GraphData { nodes: vec![graph_node("gone.md", NodeKind::Note, 0)], edges: Vec::new() };
        view.update(cx, |view, cx| view.set_graph(with_gone, cx));
        assert_eq!(marked(&view, cx), Some(0), "a graph that brings the node marks it");
        assert_eq!(highlighted(&view, cx).as_deref(), Some("gone.md"));

        view.update(cx, |view, cx| view.set_graph(triangle(), cx));
        assert_eq!(marked(&view, cx), None, "a graph that loses it marks nothing");
        assert_eq!(highlighted(&view, cx).as_deref(), Some("gone.md"), "but the id stays");

        view.update(cx, |view, cx| view.set_highlighted(None, cx));
        assert_eq!(highlighted(&view, cx), None);
        assert_eq!(marked(&view, cx), None);
    }

    #[gpui::test]
    fn draws_labels_only_once_zoomed_in(cx: &mut TestAppContext) {
        let (view, cx) = open(triangle(), cx);
        settle(&view, cx);
        // Zoomed out, with the cache of the frames the window drew while it
        // opened dropped: it then shows what a frame at this zoom shapes.
        view.update(cx, |view, _| {
            view.fitting = false;
            view.camera = Camera { center: Vec2::ZERO, zoom: 0.5 };
            view.labels.borrow_mut().clear();
        });
        paint(&view, cx);
        paint(&view, cx);
        assert_eq!(plain::label_opacity(0.5), 0.0, "labels are fully faded out below the fade-in zoom");
        assert_eq!(label_count(&view, cx), 0, "no label is shaped while they are invisible");

        view.update(cx, |view, _| view.camera.zoom = 2.0);
        paint(&view, cx);
        paint(&view, cx);
        assert!(plain::label_opacity(2.0) > 0.0);
        assert!(label_count(&view, cx) > 0, "labels are shaped and drawn once zoomed in");
    }

    /// A theme picked at runtime repaints the graph in the new colours on the
    /// next frame, and a frame of an unchanged theme rebuilds nothing.
    #[gpui::test]
    fn a_theme_change_repaints_the_graph_in_the_new_colours(cx: &mut TestAppContext) {
        let (view, cx) = open(triangle(), cx);
        paint(&view, cx);
        // The colour the app draws with, not a base theme's: the test app starts
        // in the catalog's dark theme.
        let dark_color = cx.update(|_, app| olivin_ui::theme(app).graph_node);
        let (dark, appearance) = view.read_with(cx, |view, _| (view.node_colors.as_ref().clone(), view.colors_for));
        assert_eq!((dark.clone(), appearance), (vec![dark_color; 3], Some(Appearance::Dark)));

        let before = view.read_with(cx, |view, _| view.node_colors.clone());
        paint(&view, cx);
        let after = view.read_with(cx, |view, _| view.node_colors.clone());
        assert!(Rc::ptr_eq(&before, &after), "a frame of an unchanged theme rebuilds no colour");

        cx.update(|_, app| olivin_ui::set_theme_mode(olivin_ui::ThemeMode::Light, app));
        paint(&view, cx);
        let light_color = cx.update(|_, app| olivin_ui::theme(app).graph_node);
        assert_ne!(dark_color, light_color, "the two themes colour a note differently");
        let (light, appearance) = view.read_with(cx, |view, _| (view.node_colors.as_ref().clone(), view.colors_for));
        assert_eq!(
            (light, appearance),
            (vec![light_color; 3], Some(Appearance::Light)),
            "the next frame is drawn in the light theme"
        );

        cx.update(|_, app| olivin_ui::set_theme_mode(olivin_ui::ThemeMode::Dark, app));
        paint(&view, cx);
        let (back, appearance) = view.read_with(cx, |view, _| (view.node_colors.as_ref().clone(), view.colors_for));
        assert_eq!((back, appearance), (dark, Some(Appearance::Dark)), "and back in the dark one");
    }

    #[gpui::test]
    fn hovering_dimms_everything_but_the_neighbourhood_and_restores(cx: &mut TestAppContext) {
        let (view, cx) = open(triangle(), cx);
        settle(&view, cx);
        paint(&view, cx);
        paint(&view, cx);

        let on_node = node_at(&view, cx, 0);
        cx.simulate_mouse_move(on_node, None, Modifiers::none());
        paint(&view, cx);
        assert_eq!(hovered(&view, cx), Some(0));
        assert_eq!(near(&view, cx), vec![true, true, false], "the hovered node and its neighbour stay bright");

        let empty = background(&view, cx);
        cx.simulate_mouse_move(empty, None, Modifiers::none());
        paint(&view, cx);
        assert_eq!(hovered(&view, cx), None);
        assert!(near(&view, cx).is_empty(), "nothing is dimmed again");
    }

    #[gpui::test]
    fn clicking_a_node_activates_it_and_a_drag_does_not(cx: &mut TestAppContext) {
        let (view, cx) = open(triangle(), cx);
        settle(&view, cx);
        paint(&view, cx);
        paint(&view, cx);
        let activations = activations(&view, cx);

        let on_node = node_at(&view, cx, 1);
        cx.simulate_click(on_node, Modifiers::none());
        assert_eq!(activations.borrow().clone(), vec!["b.md".to_owned()]);
        assert!(drag(&view, cx).is_none(), "a click ends the drag");

        let start = node_at(&view, cx, 0);
        let moved = start + point(px(20.0), px(0.0));
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(moved, Some(MouseButton::Left), Modifiers::none());
        cx.simulate_mouse_up(moved, MouseButton::Left, Modifiers::none());
        assert_eq!(activations.borrow().len(), 1, "a press that travels further than the click slop is a drag");
    }

    #[gpui::test]
    fn dragging_a_node_holds_it_under_the_cursor_and_releases_it(cx: &mut TestAppContext) {
        let (view, cx) = open(triangle(), cx);
        paint(&view, cx);

        let start = node_at(&view, cx, 0);
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        let moved = start + point(px(40.0), px(25.0));
        cx.simulate_mouse_move(moved, Some(MouseButton::Left), Modifiers::none());
        paint(&view, cx);

        let grab = camera(&view, cx).view_to_world(to_vec2(moved), viewport());
        let Some(Drag::Node { node, grab: held, .. }) = drag(&view, cx) else {
            panic!("a node drag was expected");
        };
        assert_eq!(node, 0);
        assert!(close(held, grab), "the node is held where the cursor is");
        wait_for(&view, cx, |snapshot| snapshot.positions.first().is_some_and(|position| close(*position, grab)));

        cx.simulate_mouse_up(moved, MouseButton::Left, Modifiers::none());
        assert!(drag(&view, cx).is_none());
        wait_for(&view, cx, |snapshot| snapshot.positions.first().is_some_and(|position| !close(*position, grab)));
    }

    #[gpui::test]
    fn dragging_the_background_pans_the_camera(cx: &mut TestAppContext) {
        let (view, cx) = open(triangle(), cx);
        settle(&view, cx);
        paint(&view, cx);
        paint(&view, cx);

        let start = background(&view, cx);
        let before = camera(&view, cx);
        let held = before.view_to_world(to_vec2(start), viewport());
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        let end = start + point(px(60.0), px(40.0));
        cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        paint(&view, cx);

        let after = camera(&view, cx);
        assert_eq!(after.zoom, before.zoom, "panning does not zoom");
        assert!(
            close(after.view_to_world(to_vec2(end), viewport()), held),
            "the world point under the cursor stays put"
        );
    }

    #[test]
    fn stale_endpoints_and_rank_slots_are_ignored() {
        let mut graph = triangle();
        graph.edges.extend([edge(0, 9), edge(99, 1)]);
        let scene = Scene::build(&graph);
        assert_eq!(scene.neighbours_of(0), &[1]);
        assert!(scene.neighbours_of(99).is_empty());
        assert_eq!(scene.edges.len(), 1);
        let world = Rect::from_origin_size(Vec2::ZERO, viewport());
        assert_eq!(
            plain::select_edges(&[8, 0], &scene.edges, &[Vec2::ZERO, viewport()], world, 0, |_| false),
            Some(vec![])
        );
    }

    #[test]
    fn performance_report_resets_totals_but_keeps_the_last_frame_boundary() {
        let mut meter = Meter::new();
        meter.enabled = true;
        meter.since -= Duration::from_secs(2);
        meter.report();
        let boundary = Some(Instant::now());
        meter.previous = boundary;
        meter.frames = 2;
        meter.edge_total = 5.;
        meter.node_total = 7.;
        meter.report();
        assert_eq!(meter.totals(), (0., 0., 0));
        assert_eq!(meter.previous, boundary);
    }

    #[gpui::test]
    fn horizontal_wheel_and_unbound_keys_leave_an_unloaded_graph_still(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| GraphView::new(cx));
        cx.simulate_resize(size(px(VIEW_WIDTH), px(VIEW_HEIGHT)));
        paint(&view, cx);
        let before = camera(&view, cx);
        let position = point(px(100.), px(90.));
        cx.simulate_click(position, Modifiers::none());
        paint(&view, cx);
        cx.simulate_keystrokes("secondary-left q");
        cx.simulate_event(ScrollWheelEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(90.), px(0.))),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
        });
        view.update(cx, |v, _| v.fit_all());
        paint(&view, cx);
        assert_eq!(camera(&view, cx), before);
        assert_eq!(view.read_with(cx, |v, _| v.meter.borrow().frames), 0);
    }

    #[gpui::test]
    fn scrolling_zooms_about_the_cursor_within_the_limits(cx: &mut TestAppContext) {
        let (view, cx) = open(triangle(), cx);
        settle(&view, cx);
        paint(&view, cx);
        paint(&view, cx);

        // A small graph is fitted at the maximum zoom, so start in the middle.
        view.update(cx, |view, _| {
            view.fitting = false;
            view.camera.zoom = 1.0;
        });
        paint(&view, cx);
        let at = point(px(200.0), px(150.0));
        cx.simulate_mouse_move(at, None, Modifiers::none());
        let before = camera(&view, cx);
        let held = before.view_to_world(to_vec2(at), viewport());
        let wheel = |dy: f32| ScrollWheelEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.0), px(dy))),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
        };

        // A positive y delta is the scroll down direction, as in the whiteboard.
        cx.simulate_event(wheel(100.0));
        let zoomed = camera(&view, cx);
        assert!(zoomed.zoom > before.zoom, "scrolling zooms in");
        assert!(close(zoomed.view_to_world(to_vec2(at), viewport()), held), "the point under the cursor stays put");
        paint(&view, cx);

        for _ in 0..10 {
            cx.simulate_event(wheel(2000.0));
        }
        assert_eq!(camera(&view, cx).zoom, Camera::MAX_ZOOM);
        for _ in 0..10 {
            cx.simulate_event(wheel(-2000.0));
        }
        assert_eq!(camera(&view, cx).zoom, Camera::MIN_ZOOM);
    }

    #[gpui::test]
    fn double_clicking_the_background_fits_the_graph(cx: &mut TestAppContext) {
        let (view, cx) = open(triangle(), cx);
        settle(&view, cx);
        paint(&view, cx);
        paint(&view, cx);
        let positions = snapshot(&view, cx).positions.clone();

        view.update(cx, |view, _| view.camera = Camera { center: Vec2::new(5000.0, 5000.0), zoom: 0.05 });
        paint(&view, cx);
        let at = background(&view, cx);
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        cx.simulate_event(MouseUpEvent {
            position: at,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count: 2,
        });
        paint(&view, cx);

        let Some(world) = Rect::bounding(positions) else {
            panic!("the graph has no nodes");
        };
        let mut fitted = Camera::default();
        fitted.fit(world, viewport(), FIT_PADDING);
        let after = camera(&view, cx);
        assert!(close(after.center, fitted.center), "the whole graph is centred again");
        assert!((after.zoom - fitted.zoom).abs() < 1e-4, "and zoomed to fit");
    }

    #[gpui::test]
    fn a_new_graph_keeps_the_positions_of_surviving_nodes_and_the_camera(cx: &mut TestAppContext) {
        let (view, cx) = open(triangle(), cx);
        settle(&view, cx);
        paint(&view, cx);
        paint(&view, cx);

        // Known, widely spread positions, so a re-seeded node cannot pass for
        // a kept one.
        let placed = [Vec2::new(120.0, 0.0), Vec2::new(0.0, 120.0), Vec2::new(-120.0, -120.0)];
        view.update(cx, |view, _| {
            if let Some(handle) = &view.layout {
                for (node, position) in placed.iter().enumerate() {
                    handle.pin(node as u32, *position);
                }
            }
        });
        wait_for(&view, cx, |snapshot| {
            placed
                .iter()
                .enumerate()
                .all(|(node, position)| snapshot.positions.get(node).is_some_and(|known| close(*known, *position)))
        });
        paint(&view, cx);
        let before = camera(&view, cx);

        // `b` leaves, `d` joins; `a` and `c` stay.
        let graph = GraphData {
            nodes: vec![
                graph_node("a.md", NodeKind::Note, 1),
                graph_node("c.md", NodeKind::Note, 2),
                graph_node("d.md", NodeKind::Note, 1),
            ],
            edges: vec![edge(0, 1), edge(1, 2)],
        };
        view.update(cx, |view, cx| view.set_graph(graph, cx));
        settle(&view, cx);
        paint(&view, cx);

        assert_eq!(camera(&view, cx), before, "the camera stays where the user left it");
        let after = snapshot(&view, cx);
        for (node, was) in [(0usize, placed[0]), (1, placed[2])] {
            let now = after.positions.get(node).copied().unwrap_or_default();
            // A fresh spiral seed of these three nodes would be over 60 away.
            assert!((now - was).length() < 30.0, "node {node} moved from {was:?} to {now:?}");
        }
        assert!(after.positions.get(2).is_some(), "the new node got a position");
    }

    #[gpui::test]
    fn a_settled_untouched_view_asks_for_no_further_frame(cx: &mut TestAppContext) {
        let (view, cx) = open(triangle(), cx);
        settle(&view, cx);
        paint(&view, cx);
        paint(&view, cx);
        assert!(!animating(&view, cx), "a settled graph that is untouched needs no frame");

        let at = node_at(&view, cx, 0);
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        assert!(animating(&view, cx), "a drag keeps the frames coming");
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        assert!(!animating(&view, cx));
    }

    /// The colour each node is drawn in by its group, where it has one.
    fn node_groups(view: &Entity<GraphView>, cx: &mut TestAppContext) -> Vec<Option<Hsla>> {
        view.read_with(cx, |view, _| view.group_colors.as_ref().clone())
    }

    fn group(color: Hsla, ids: &[&str]) -> NodeGroup {
        NodeGroup { color, ids: ids.iter().map(|id| (*id).to_owned()).collect() }
    }

    fn red() -> Hsla {
        Hsla::from(gpui::rgb(0xfb464c))
    }

    fn blue() -> Hsla {
        Hsla::from(gpui::rgb(0x53dfdd))
    }

    /// Groups set before their nodes arrive colour the nodes of a later graph,
    /// and the groups read back as given.
    #[gpui::test]
    fn groups_colour_the_nodes_of_a_graph_that_comes_later(cx: &mut TestAppContext) {
        let (view, cx) = open(triangle(), cx);
        view.update(cx, |view, cx| view.set_groups(vec![group(red(), &["d.md"]), group(blue(), &["a.md"])], cx));
        paint(&view, cx);
        assert_eq!(node_groups(&view, cx), vec![Some(blue()), None, None], "`d.md` is not in this graph yet");
        assert_eq!(view.read_with(cx, |view, _| view.groups().len()), 2, "the groups read back");

        let graph = GraphData {
            nodes: vec![graph_node("a.md", NodeKind::Note, 1), graph_node("d.md", NodeKind::Note, 1)],
            edges: vec![edge(0, 1)],
        };
        view.update(cx, |view, cx| view.set_graph(graph, cx));
        paint(&view, cx);
        assert_eq!(
            node_groups(&view, cx),
            vec![Some(blue()), Some(red())],
            "a node of the new graph takes the colour of its group"
        );

        view.update(cx, |view, cx| view.set_groups(Vec::new(), cx));
        paint(&view, cx);
        assert_eq!(node_groups(&view, cx), vec![None, None], "no groups, the kind colours are drawn again");
        assert!(view.read_with(cx, |view, _| view.groups().is_empty()));
    }

    /// A change of the theme recolours the nodes by kind and leaves the group
    /// colours as the caller gave them.
    #[gpui::test]
    fn a_theme_change_keeps_the_group_colours(cx: &mut TestAppContext) {
        let (view, cx) = open(triangle(), cx);
        view.update(cx, |view, cx| view.set_groups(vec![group(red(), &["b.md"])], cx));
        paint(&view, cx);
        let dark_color = cx.update(|_, app| olivin_ui::theme(app).graph_node);
        let (kind, groups) =
            view.read_with(cx, |view, _| (view.node_colors.as_ref().clone(), view.group_colors.clone()));
        assert_eq!(kind, vec![dark_color; 3], "the kind colours of the dark theme");
        assert_eq!(groups.as_ref().clone(), vec![None, Some(red()), None], "the group colour of `b.md`");

        cx.update(|_, app| olivin_ui::set_theme_mode(olivin_ui::ThemeMode::Light, app));
        paint(&view, cx);
        let light_color = cx.update(|_, app| olivin_ui::theme(app).graph_node);
        assert_ne!(dark_color, light_color, "the two themes colour a note differently");
        let (kind, groups) =
            view.read_with(cx, |view, _| (view.node_colors.as_ref().clone(), view.group_colors.clone()));
        assert_eq!(kind, vec![light_color; 3], "the node colours follow the theme");
        assert_eq!(groups.as_ref().clone(), vec![None, Some(red()), None], "the group colours do not");

        cx.update(|_, app| olivin_ui::set_theme_mode(olivin_ui::ThemeMode::Dark, app));
        paint(&view, cx);
    }

    /// A vault-sized random graph like the one the stress example generates:
    /// about four links per node, earlier nodes picked more often, so hubs
    /// appear.
    fn stress_graph(node_count: u32) -> GraphData {
        let mut state = 0x2545_f491u32;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        let nodes: Vec<GraphNode> =
            (0..node_count).map(|index| graph_node(&format!("note-{index}.md"), NodeKind::Note, 4)).collect();
        let mut edges: Vec<GraphEdge> = Vec::new();
        for source in 1..node_count {
            let mut added: [Option<u32>; 4] = [None; 4];
            for slot in 0..added.len() {
                let target = (next() % source).min(next() % source);
                if added.iter().flatten().any(|&seen| seen == target) {
                    continue;
                }
                if let Some(slot) = added.get_mut(slot) {
                    *slot = Some(target);
                }
                edges.push(edge(source, target));
            }
        }
        GraphData { nodes, edges }
    }

    /// `nodes` nodes, each linked to `per_node` others, so far more edges fit
    /// in view than one moving frame draws.
    fn over_budget_graph(nodes: u32, per_node: u32) -> GraphData {
        let list: Vec<GraphNode> =
            (0..nodes).map(|index| graph_node(&format!("node-{index}.md"), NodeKind::Note, per_node)).collect();
        let mut edges: Vec<GraphEdge> = Vec::new();
        for source in 0..nodes {
            for step in 1..=per_node {
                let target = (u64::from(source) * 7 + u64::from(step) * 13) % u64::from(nodes);
                let target = target as u32;
                if target != source {
                    edges.push(edge(source, target));
                }
            }
        }
        GraphData { nodes: list, edges }
    }

    /// Fits the whole graph into the window, as the view does on its own.
    fn fit(view: &Entity<GraphView>, cx: &mut TestAppContext) {
        let positions = snapshot(view, cx).positions.clone();
        let Some(world) = Rect::bounding(positions) else {
            panic!("the graph has no nodes");
        };
        let mut camera = Camera::default();
        camera.fit(world, viewport(), FIT_PADDING);
        view.update(cx, |view, cx| view.set_camera(camera, cx));
    }

    /// Edges painted by the last frame.
    fn edges_drawn(view: &Entity<GraphView>, cx: &mut TestAppContext) -> u32 {
        view.read_with(cx, |view, _| view.meter.borrow().edges)
    }

    #[gpui::test]
    fn set_camera_shows_that_part_of_the_world(cx: &mut TestAppContext) {
        let (view, cx) = open(triangle(), cx);
        settle(&view, cx);
        paint(&view, cx);
        paint(&view, cx);
        assert!(!animating(&view, cx));

        let wanted = Camera { center: Vec2::new(40.0, -20.0), zoom: 2.0 };
        view.update(cx, |view, cx| view.set_camera(wanted, cx));
        assert_eq!(camera(&view, cx), wanted, "the view shows the camera it was given");
        assert!(!view.read_with(cx, |view, _| view.fitting), "the user has the camera now");
        assert!(animating(&view, cx), "the frame after the move still draws");

        paint(&view, cx);
        assert_eq!(camera(&view, cx), wanted, "a frame does not move the camera back");
    }

    #[gpui::test]
    fn a_moving_frame_draws_the_best_edges_within_the_budget(cx: &mut TestAppContext) {
        let graph = over_budget_graph(600, 40);
        let total = graph.edges.len();
        let (view, cx) = open(graph, cx);
        settle(&view, cx);
        fit(&view, cx);

        // The camera was just moved: the picture counts as moving.
        paint(&view, cx);
        let moving = edges_drawn(&view, cx) as usize;
        assert!(
            moving <= plain::EDGE_BUDGET,
            "{moving} edges is over the {total}-edge budget of {}",
            plain::EDGE_BUDGET
        );
        assert!(moving > plain::EDGE_BUDGET / 2, "the budget is spent, not undercut: {moving}");

        // A node the ranking left out keeps every edge it has.
        let last = 599u32;
        let over = node_at(&view, cx, last);
        cx.simulate_mouse_move(over, None, Modifiers::none());
        paint(&view, cx);
        let hovered = edges_drawn(&view, cx) as usize;
        assert!(hovered > plain::EDGE_BUDGET, "the hovered neighbourhood is drawn past the budget: {hovered}");

        // Quiet for `QUIET_TIME`: one frame at rest draws every edge again.
        cx.simulate_mouse_move(point(px(4.0), px(4.0)), None, Modifiers::none());
        cx.executor().advance_clock(QUIET_TIME * 2);
        cx.run_until_parked();
        assert!(!animating(&view, cx));
        paint(&view, cx);
        let rest = edges_drawn(&view, cx) as usize;
        assert!(rest > hovered, "at rest every edge is drawn: {rest} of {total}");
    }

    #[gpui::test]
    fn moving_arrows_keep_the_links_and_give_heads_to_the_best_first(cx: &mut TestAppContext) {
        // A low-ranked link first in document order, then more long links than fit the moving budget.
        const SIDE: u32 = 150;
        let nodes = (0..2 * SIDE + 2)
            .map(|node| graph_node(&format!("node-{node}.md"), NodeKind::Note, if node < 2 * SIDE { SIDE } else { 1 }))
            .collect();
        let mut graph = GraphData { nodes, edges: vec![edge(2 * SIDE, 2 * SIDE + 1)] };
        for source in 0..SIDE {
            graph.edges.extend((SIDE..2 * SIDE).map(|target| edge(source, target)));
        }
        let initial = [-200.0, 200.0]
            .into_iter()
            .flat_map(|x| (0..SIDE).map(move |y| Some(Vec2::new(x, y as f32 - 75.0))))
            .chain([Some(Vec2::new(-200.0, 200.0)), Some(Vec2::new(200.0, 200.0))])
            .collect();
        let total = graph.edges.len();
        let (view, cx) = open(graph, cx);
        view.update(cx, |view, cx| {
            let params = LayoutParams { alpha_decay: 1.0, ..LayoutParams::default() };
            let mut simulation = Simulation::with_positions(initial, &view.scene.edges, params);
            simulation.step();
            view.layout = Some(LayoutHandle::spawn(simulation).unwrap());
            view.set_camera(Camera::default(), cx);
            view.set_highlighted(Some(format!("node-{}.md", 2 * SIDE)), cx);
        });
        assert!(animating(&view, cx));
        paint(&view, cx);
        let stock = view.read_with(cx, |view, _| view.meter.borrow().edge_slots.clone());
        let (links, heads) = plain::moving_budgets(viewport(), true);
        assert_eq!(stock.len(), links + 1, "the highlighted link exceeds the link budget, not the head budget");

        view.update(cx, |view, cx| view.set_display(GraphDisplay { arrows: true, ..view.display() }, cx));
        for _ in 0..2 {
            paint(&view, cx);
            view.read_with(cx, |view, _| {
                let meter = view.meter.borrow();
                let mut drawn = meter.edge_slots.clone();
                drawn.sort_unstable();
                assert_eq!(drawn, stock);
                assert_eq!(meter.arrow_slots, view.scene.edge_rank[..heads]);
            });
        }

        cx.executor().advance_clock(QUIET_TIME * 2);
        cx.run_until_parked();
        assert!(!animating(&view, cx));
        paint(&view, cx);
        view.read_with(cx, |view, _| {
            let meter = view.meter.borrow();
            assert_eq!(meter.edge_slots.len(), total);
            assert_eq!(meter.arrow_slots, meter.edge_slots);
        });
    }

    #[gpui::test]
    fn the_picture_counts_as_moving_until_the_input_is_quiet(cx: &mut TestAppContext) {
        let (view, cx) = open(triangle(), cx);
        settle(&view, cx);
        paint(&view, cx);
        paint(&view, cx);
        let at = point(px(200.0), px(150.0));
        let wheel = ScrollWheelEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.0), px(10.0))),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
        };

        cx.simulate_event(wheel);
        assert!(animating(&view, cx), "the wheel starts a motion");
        cx.executor().advance_clock(QUIET_TIME / 2);
        cx.run_until_parked();
        assert!(animating(&view, cx), "half the quiet time is too early to stop");
        cx.executor().advance_clock(QUIET_TIME);
        cx.run_until_parked();
        assert!(!animating(&view, cx), "the motion ends once the wheel is quiet");
    }

    /// What one frame costs on a vault-sized graph. Run with
    /// `cargo test -p olivin-graph-view -- --ignored --nocapture`.
    /// Set `OLIVIN_STRESS_ARROWS=1` to include arrowheads.
    #[gpui::test]
    #[ignore = "measures frames; run it on purpose"]
    fn stress_frame_measurement(cx: &mut TestAppContext) {
        let (view, cx) = open(stress_graph(10_000), cx);
        settle(&view, cx);
        fit(&view, cx);
        if std::env::var_os("OLIVIN_STRESS_ARROWS").is_some() {
            view.update(cx, |view, cx| view.set_display(GraphDisplay { arrows: true, ..view.display() }, cx));
        }
        let nodes = view.read_with(cx, |view, _| view.scene.len());
        let edges = view.read_with(cx, |view, _| view.scene.edges.len());

        let frames = 20;
        let measure = |cx: &mut VisualTestContext, frames: u32, moving: bool| {
            let (before_edges, before_nodes, before_frames) =
                view.read_with(&*cx, |view, _| view.meter.borrow().totals());
            let mut whole = 0.0;
            for _ in 0..frames {
                view.update(&mut *cx, |view, _| view.camera_moving = moving);
                let started = Instant::now();
                paint(&view, cx);
                whole += millis(started.elapsed());
            }
            let (edges, nodes, counted) = view.read_with(&*cx, |view, _| view.meter.borrow().totals());
            let drawn = f64::from(counted.saturating_sub(before_frames).max(1));
            (
                f64::from(frames) / drawn,
                (edges - before_edges) / drawn,
                (nodes - before_nodes) / drawn,
                whole / f64::from(frames),
            )
        };

        let (_, moving_edges, moving_nodes, moving_whole) = measure(cx, frames, true);
        eprintln!(
            "olivin stress: {nodes} nodes, {edges} edges, moving: draw_graph edges {moving_edges:.2} ms, nodes {moving_nodes:.2} ms, whole paint {moving_whole:.2} ms"
        );
        let (_, rest_edges, rest_nodes, rest_whole) = measure(cx, 5, false);
        eprintln!(
            "olivin stress: at rest: draw_graph edges {rest_edges:.2} ms, nodes {rest_nodes:.2} ms, whole paint {rest_whole:.2} ms"
        );
    }

    mod time_lapse_tests;
}
