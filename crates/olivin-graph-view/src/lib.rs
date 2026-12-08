//! The knowledge graph view.
//!
//! Physics runs on the layout thread ([`LayoutHandle`]); this view only draws
//! the latest snapshot. It redraws every frame while the layout moves and not
//! at all once it has settled.

use std::sync::Arc;

use gpui::{
    App, BorderStyle, Bounds, Context, EventEmitter, FocusHandle, Focusable, Hsla, Path, Pixels, Window, canvas, div,
    point, prelude::*, px, quad, size, transparent_black,
};
use olivin_core::{Camera, GraphData, Vec2};
use olivin_layout::{LayoutHandle, LayoutParams, Simulation, Snapshot};
use olivin_ui::{theme, to_point, to_vec2};

const NODE_RADIUS: f32 = 4.0;
const EDGE_WIDTH: f32 = 1.0;

pub enum GraphViewEvent {
    /// The user opened a node; carries [`olivin_core::GraphNode::id`].
    NodeActivated(String),
}

pub struct GraphView {
    graph: Arc<GraphData>,
    layout: Option<LayoutHandle>,
    camera: Camera,
    focus_handle: FocusHandle,
}

impl EventEmitter<GraphViewEvent> for GraphView {}

impl Focusable for GraphView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl GraphView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self { graph: Arc::default(), layout: None, camera: Camera::default(), focus_handle: cx.focus_handle() }
    }

    /// Shows `graph`, laid out from scratch.
    pub fn set_graph(&mut self, graph: GraphData, cx: &mut Context<Self>) {
        let edges: Vec<(u32, u32)> = graph.edges.iter().map(|edge| (edge.source, edge.target)).collect();
        let simulation = Simulation::new(graph.nodes.len(), &edges, LayoutParams::default());
        self.layout = LayoutHandle::spawn(simulation)
            .inspect_err(|error| eprintln!("olivin: cannot start the layout thread: {error}"))
            .ok();
        self.graph = Arc::new(graph);
        cx.notify();
    }
}

impl Render for GraphView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let (background, node_color, edge_color) = (theme.background, theme.graph_node, theme.graph_edge);
        let snapshot = self.layout.as_ref().map(LayoutHandle::snapshot);
        if snapshot.as_ref().is_some_and(|snapshot| !snapshot.settled) {
            // Still moving: draw again on the next display frame.
            window.request_animation_frame();
        }
        let graph = self.graph.clone();
        let camera = self.camera;

        div().track_focus(&self.focus_handle).size_full().bg(background).child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let Some(snapshot) = snapshot else { return };
                    paint_graph(&graph, &snapshot, camera, bounds, node_color, edge_color, window);
                },
            )
            .size_full(),
        )
    }
}

fn paint_graph(
    graph: &GraphData,
    snapshot: &Snapshot,
    camera: Camera,
    bounds: Bounds<Pixels>,
    node_color: Hsla,
    edge_color: Hsla,
    window: &mut Window,
) {
    let viewport = Vec2::new(bounds.size.width.into(), bounds.size.height.into());
    let origin = to_vec2(bounds.origin);
    let to_window = |world: Vec2| camera.world_to_view(world, viewport) + origin;

    // All edges go into one path as plain triangles: one draw call, no
    // tessellator, and none of the 65k-vertex limit `PathBuilder` strokes have.
    let solid = (point(0., 1.), point(0., 1.), point(0., 1.));
    let mut edges: Option<Path<Pixels>> = None;
    for edge in &graph.edges {
        let (Some(&a), Some(&b)) =
            (snapshot.positions.get(edge.source as usize), snapshot.positions.get(edge.target as usize))
        else {
            continue;
        };
        let (a, b) = (to_window(a), to_window(b));
        let along = b - a;
        let length = along.length();
        if length < 1e-3 {
            continue;
        }
        let across = Vec2::new(-along.y, along.x) * (EDGE_WIDTH * 0.5 / length);
        let corners = [to_point(a + across), to_point(a - across), to_point(b - across), to_point(b + across)];
        let path = edges.get_or_insert_with(|| Path::new(corners[0]));
        path.push_triangle((corners[0], corners[1], corners[2]), solid);
        path.push_triangle((corners[0], corners[2], corners[3]), solid);
    }
    if let Some(path) = edges {
        window.paint_path(path, edge_color);
    }

    // Quads are instanced by gpui; a fully rounded quad is a circle.
    let radius = NODE_RADIUS * camera.zoom.clamp(0.5, 2.0);
    for &position in &snapshot.positions {
        let center = to_window(position);
        let circle = Bounds {
            origin: point(px(center.x - radius), px(center.y - radius)),
            size: size(px(radius * 2.0), px(radius * 2.0)),
        };
        window.paint_quad(quad(circle, px(radius), node_color, px(0.), transparent_black(), BorderStyle::default()));
    }
}
