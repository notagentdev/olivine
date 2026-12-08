//! The whiteboard view: an infinite canvas showing a [`CanvasDoc`].
//!
//! Everything is drawn by hand into a gpui `canvas`: the camera, the cards,
//! their text and the edges between them. The view only redraws when
//! something changed, never every frame.

mod color;
mod drag;
mod edge;
mod hit;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, BorderStyle, Bounds, ContentMask, Context, EventEmitter, FocusHandle, Focusable, Hsla, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Path, PathBuilder, Pixels, Point, Rgba, ScrollWheelEvent,
    SharedString, TextAlign, TextRun, Window, WrappedLine, canvas, div, point, prelude::*, px, quad, size,
    transparent_black,
};
use olivin_canvas::{CanvasDoc, End, Node, NodeType};
use olivin_core::{Camera, Rect, Vec2};
use olivin_ui::{Theme, theme, to_point, to_vec2};

/// Space between a card's border and its text, in world units.
const CARD_PADDING: f32 = 8.0;
/// Text size at zoom 1, in view pixels.
const FONT_SIZE: f32 = 14.0;
/// Text is not drawn smaller than this, however far out the camera is.
const MIN_FONT_SIZE: f32 = 6.0;
/// Line height as a multiple of the font size.
const LINE_HEIGHT: f32 = 1.35;
/// Card corner radius, in view pixels at zoom 1.
const CORNER_RADIUS: f32 = 6.0;
/// Edge line width, in view pixels.
const EDGE_WIDTH: f32 = 1.5;
/// Arrowhead length, in view pixels.
const ARROW_SIZE: f32 = 11.0;
/// Free space left around the board when it is fitted into a new viewport.
const FIT_PADDING: f32 = 40.0;
/// How strongly a scroll wheel zooms, per pixel.
const ZOOM_PER_PIXEL: f32 = 0.0025;
/// Scroll deltas in lines are converted with this line height.
const SCROLL_LINE_HEIGHT: f32 = 20.0;
/// Shaped texts kept for reuse; a small board fits many times over.
const MAX_SHAPES: usize = 512;

pub enum WhiteboardEvent {
    /// The document was edited and should be saved.
    Changed,
    /// The user opened a file card; carries the vault path as written in the
    /// document.
    OpenFile(String),
}

/// Where a node was when a drag began.
#[derive(Clone, Copy, Debug)]
struct Start {
    index: usize,
    x: i64,
    y: i64,
    width: i64,
    height: i64,
}

impl Start {
    fn of(nodes: &[Node], index: usize) -> Option<Self> {
        let node = nodes.get(index)?;
        Some(Self { index, x: node.x, y: node.y, width: node.width, height: node.height })
    }
}

/// What the pointer is doing while the button is held.
enum Drag {
    /// Dragging the background moves the camera.
    Pan { last: Vec2 },
    /// Dragging a card, or a group together with everything inside it, moves
    /// the nodes.
    Move { grab: Vec2, start: Vec<Start> },
    /// Dragging the handle resizes the selected node.
    Resize { grab: Vec2, start: Start },
}

pub struct WhiteboardView {
    doc: Arc<CanvasDoc>,
    /// `None` until the first paint of a board that has something to show,
    /// which is when the board is fitted into the viewport.
    camera: Rc<Cell<Option<Camera>>>,
    /// The area of the canvas, known only while painting.
    bounds: Rc<RefCell<Bounds<Pixels>>>,
    /// Shaped text, by text: shaping is the expensive part of a frame.
    text: Rc<RefCell<HashMap<String, Shaped>>>,
    selected: Option<usize>,
    drag: Option<Drag>,
    focus_handle: FocusHandle,
}

/// Text that has been shaped, and what it was shaped for.
struct Shaped {
    font_size: Pixels,
    wrap: Pixels,
    color: Rgba,
    lines: Vec<WrappedLine>,
}

impl Shaped {
    fn new(body: &str, font_size: Pixels, wrap: Pixels, color: Hsla, window: &mut Window) -> Self {
        let run = TextRun { color, ..window.text_style().to_run(body.len()) };
        let lines = window
            .text_system()
            .shape_text(SharedString::from(body.to_owned()), font_size, &[run], Some(wrap), None)
            .map(|lines| lines.to_vec())
            .unwrap_or_default();
        Self { font_size, wrap, color: Rgba::from(color), lines }
    }
}

impl EventEmitter<WhiteboardEvent> for WhiteboardView {}

impl Focusable for WhiteboardView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl WhiteboardView {
    pub fn new(doc: CanvasDoc, cx: &mut Context<Self>) -> Self {
        Self {
            doc: Arc::new(doc),
            camera: Rc::new(Cell::new(None)),
            bounds: Rc::new(RefCell::new(Bounds::default())),
            text: Rc::new(RefCell::new(HashMap::new())),
            selected: None,
            drag: None,
            focus_handle: cx.focus_handle(),
        }
    }

    /// The document as it is now, including edits.
    pub fn doc(&self) -> &CanvasDoc {
        self.doc.as_ref()
    }

    fn camera(&self) -> Camera {
        self.camera.get().unwrap_or_default()
    }

    fn viewport(&self) -> Vec2 {
        let bounds = self.bounds.borrow();
        Vec2::new(bounds.size.width.into(), bounds.size.height.into())
    }

    /// A window position relative to the canvas, in view pixels.
    fn view_at(&self, position: Point<Pixels>) -> Vec2 {
        let bounds = self.bounds.borrow();
        to_vec2(position - bounds.origin)
    }

    fn world_at(&self, position: Point<Pixels>) -> Vec2 {
        let camera = self.camera();
        camera.view_to_world(self.view_at(position), self.viewport())
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.button != MouseButton::Left {
            return;
        }
        let camera = self.camera();
        let grab = camera.view_to_world(self.view_at(event.position), self.viewport());
        // The handle keeps its size on screen, so it is larger in the world
        // the further out the camera is.
        let target = hit::hit(&self.doc.nodes, self.selected, grab, hit::HANDLE_SIZE / camera.zoom);
        if event.click_count >= 2
            && let hit::Hit::Node(index) = target
            && let Some(node) = self.doc.nodes.get(index)
            && node.kind == NodeType::File
            && let Some(file) = node.file.clone()
        {
            cx.emit(WhiteboardEvent::OpenFile(file));
        }

        let drag = match target {
            hit::Hit::Resize(index) => Start::of(&self.doc.nodes, index).map(|start| Drag::Resize { grab, start }),
            hit::Hit::Node(index) => Some(Drag::Move { grab, start: taken(&self.doc.nodes, index) }),
            hit::Hit::Background => Some(Drag::Pan { last: self.view_at(event.position) }),
        };
        let Some(drag) = drag else {
            return;
        };
        self.drag = Some(drag);

        let selected = match target {
            hit::Hit::Node(index) => Some(index),
            hit::Hit::Resize(_) => self.selected,
            hit::Hit::Background => None,
        };
        if selected != self.selected {
            self.selected = selected;
            cx.notify();
        }
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.drag.is_none() {
            return;
        }
        let world = self.world_at(event.position);
        let view = self.view_at(event.position);
        match self.drag.as_mut() {
            Some(Drag::Pan { last }) => {
                let mut camera = self.camera.get().unwrap_or_default();
                camera.pan_by_view(view - *last);
                *last = view;
                self.camera.set(Some(camera));
                cx.notify();
            }
            Some(Drag::Move { grab, start }) => {
                let Some(first) = start.first() else {
                    return;
                };
                let to = drag::moved((first.x, first.y), *grab, world);
                shift(&mut Arc::make_mut(&mut self.doc).nodes, start, (to.0 - first.x, to.1 - first.y));
                cx.notify();
            }
            Some(Drag::Resize { grab, start }) => {
                let (width, height) = drag::resized((start.width, start.height), *grab, world);
                if let Some(node) = Arc::make_mut(&mut self.doc).nodes.get_mut(start.index) {
                    node.width = width;
                    node.height = height;
                }
                cx.notify();
            }
            None => {}
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        let edited = match &drag {
            Drag::Pan { .. } => false,
            Drag::Move { start, .. } => edited(&self.doc.nodes, start),
            Drag::Resize { start, .. } => edited(&self.doc.nodes, std::slice::from_ref(start)),
        };
        if edited {
            cx.emit(WhiteboardEvent::Changed);
        }
    }

    fn on_scroll_wheel(&mut self, event: &ScrollWheelEvent, _: &mut Window, cx: &mut Context<Self>) {
        let delta = to_vec2(event.delta.pixel_delta(px(SCROLL_LINE_HEIGHT)));
        if delta == Vec2::ZERO {
            return;
        }
        let viewport = self.viewport();
        let mut camera = self.camera();
        if event.modifiers.secondary() {
            let anchor = self.view_at(event.position);
            camera.zoom_about(anchor, viewport, (delta.y * ZOOM_PER_PIXEL).exp());
        } else {
            camera.pan_by_view(-delta);
        }
        self.camera.set(Some(camera));
        cx.notify();
    }
}

impl Render for WhiteboardView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let background = theme(cx).background;
        let store = self.bounds.clone();
        let camera = self.camera.clone();
        let text = self.text.clone();
        let doc = self.doc.clone();
        let selected = self.selected;

        div()
            .track_focus(&self.focus_handle)
            .size_full()
            .bg(background)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            // Released outside the view: the drag still has to end.
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_scroll_wheel(cx.listener(Self::on_scroll_wheel))
            .child(
                canvas(
                    move |bounds, _, _| *store.borrow_mut() = bounds,
                    move |bounds, _, window, cx: &mut App| {
                        let viewport = Vec2::new(bounds.size.width.into(), bounds.size.height.into());
                        let camera = match camera.get() {
                            Some(camera) => camera,
                            None => {
                                let fitted = fit(&doc.nodes, viewport);
                                camera.set(Some(fitted));
                                fitted
                            }
                        };
                        let mut cache = text.borrow_mut();
                        Board {
                            camera,
                            viewport,
                            origin: to_vec2(bounds.origin),
                            palette: theme(cx).clone(),
                            selected,
                            text: &mut cache,
                        }
                        .paint(&doc, window, cx);
                    },
                )
                .size_full(),
            )
    }
}

/// The camera that shows the whole board, in the given viewport.
fn fit(nodes: &[Node], viewport: Vec2) -> Camera {
    let mut camera = Camera::default();
    let Some(world) = nodes.iter().map(Node::rect).reduce(Rect::union) else {
        return camera;
    };
    camera.fit(world, viewport, FIT_PADDING);
    camera
}

/// The nodes a drag of `index` takes along: the node itself and, for a group,
/// everything that lies inside it.
fn taken(nodes: &[Node], index: usize) -> Vec<Start> {
    let mut indices = vec![index];
    if nodes.get(index).is_some_and(|node| node.kind == NodeType::Group) {
        indices.extend(hit::contained(nodes, index));
    }
    indices.iter().filter_map(|index| Start::of(nodes, *index)).collect()
}

/// Moves every node of `start` `delta` world units from where the drag began.
fn shift(nodes: &mut [Node], start: &[Start], delta: (i64, i64)) {
    for begin in start {
        if let Some(node) = nodes.get_mut(begin.index) {
            node.x = begin.x + delta.0;
            node.y = begin.y + delta.1;
        }
    }
}

/// Whether any node of `start` is no longer where the drag began.
fn edited(nodes: &[Node], start: &[Start]) -> bool {
    start.iter().any(|begin| {
        nodes.get(begin.index).is_some_and(|node| {
            (node.x, node.y, node.width, node.height) != (begin.x, begin.y, begin.width, begin.height)
        })
    })
}

/// The text a node shows: its Markdown for a card, its path or URL for a file
/// or link, its label for a group.
fn body(node: &Node) -> &str {
    match node.kind {
        NodeType::Text => node.text.as_deref().or(node.label.as_deref()).unwrap_or(""),
        NodeType::File => node.file.as_deref().unwrap_or(""),
        NodeType::Link => node.url.as_deref().unwrap_or(""),
        NodeType::Group => node.label.as_deref().unwrap_or(""),
    }
}

/// Shapes `body` for the given look, reusing the cached shape when it still
/// fits.
fn shape<'a>(
    cache: &'a mut HashMap<String, Shaped>,
    body: &str,
    font_size: Pixels,
    wrap: Pixels,
    color: Hsla,
    window: &mut Window,
) -> &'a Shaped {
    // shortcut: drop the whole cache instead of tracking which entries are
    // still used, where a board has hundreds of long cards.
    if cache.len() > MAX_SHAPES {
        cache.clear();
    }
    let rgba = Rgba::from(color);
    let shaped = cache.entry(body.to_owned()).or_insert_with(|| Shaped::new(body, font_size, wrap, color, window));
    if shaped.font_size != font_size || shaped.wrap != wrap || shaped.color != rgba {
        *shaped = Shaped::new(body, font_size, wrap, color, window);
    }
    shaped
}

/// One frame of the board.
struct Board<'a> {
    camera: Camera,
    viewport: Vec2,
    /// The canvas origin in window pixels.
    origin: Vec2,
    palette: Theme,
    selected: Option<usize>,
    text: &'a mut HashMap<String, Shaped>,
}

impl Board<'_> {
    fn paint(&mut self, doc: &CanvasDoc, window: &mut Window, cx: &mut App) {
        self.edges(doc, window);
        let visible = self.camera.visible_world(self.viewport);
        for (index, node) in doc.nodes.iter().enumerate() {
            if !visible.intersects(node.rect()) {
                continue;
            }
            let selected = self.selected == Some(index);
            self.node(node, selected, window, cx);
        }
        if let Some(index) = self.selected
            && let Some(node) = doc.nodes.get(index)
        {
            self.handle(node, window);
        }
    }

    /// A world point in window pixels.
    fn at(&self, world: Vec2) -> Point<Pixels> {
        to_point(self.camera.world_to_view(world, self.viewport) + self.origin)
    }

    /// A world rectangle in window pixels.
    fn area(&self, rect: Rect) -> Bounds<Pixels> {
        let min = self.camera.world_to_view(rect.min, self.viewport) + self.origin;
        let max = self.camera.world_to_view(rect.max, self.viewport) + self.origin;
        Bounds { origin: to_point(min), size: size(px(max.x - min.x), px(max.y - min.y)) }
    }

    fn edges(&mut self, doc: &CanvasDoc, window: &mut Window) {
        for edge in &doc.edges {
            let (Some(from), Some(to)) = (doc.node(&edge.from_node), doc.node(&edge.to_node)) else {
                continue;
            };
            let curve = edge::curve(from.rect(), to.rect(), edge.from_side, edge.to_side);
            let color = edge
                .color
                .as_deref()
                .and_then(color::parse)
                .map_or(self.palette.graph_edge, |hex| gpui::rgb(hex).into());

            // shortcut: one tessellated path per edge; batch by colour when a
            // board has hundreds.
            let mut path = PathBuilder::stroke(px(EDGE_WIDTH));
            path.move_to(self.at(curve.start));
            path.cubic_bezier_to(self.at(curve.end), self.at(curve.control_a), self.at(curve.control_b));
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }

            let size = ARROW_SIZE / self.camera.zoom;
            if edge.from_end == Some(End::Arrow) {
                self.arrow(curve.start, curve.start_direction(), size, color, window);
            }
            if edge.to_end != Some(End::None) {
                self.arrow(curve.end, curve.end_direction(), size, color, window);
            }
        }
    }

    fn arrow(&self, tip: Vec2, direction: Vec2, size: f32, color: Hsla, window: &mut Window) {
        let [tip, left, right] = edge::arrow_head(tip, direction, size);
        let solid = (point(0., 1.), point(0., 1.), point(0., 1.));
        let mut path = Path::new(self.at(tip));
        path.push_triangle((self.at(tip), self.at(left), self.at(right)), solid);
        window.paint_path(path, color);
    }

    fn node(&mut self, node: &Node, selected: bool, window: &mut Window, cx: &mut App) {
        let area = self.area(node.rect());
        let (width, border) = if selected { (px(2.0), self.palette.accent) } else { (px(1.0), self.palette.border) };
        let radius = px(CORNER_RADIUS * self.camera.zoom);
        window.paint_quad(quad(area, radius, self.fill(node), width, border, BorderStyle::default()));
        self.text(node, window, cx);
    }

    fn fill(&self, node: &Node) -> Hsla {
        match node.color.as_deref().and_then(color::parse) {
            Some(hex) => gpui::rgb(hex).into(),
            None if node.kind == NodeType::Group => self.palette.surface.opacity(0.4),
            None => self.palette.surface,
        }
    }

    fn text(&mut self, node: &Node, window: &mut Window, cx: &mut App) {
        let body = body(node);
        let zoom = self.camera.zoom;
        let padding = CARD_PADDING * zoom;
        let area = self.area(node.rect());
        let width = f32::from(area.size.width) - 2.0 * padding;
        let height = f32::from(area.size.height) - 2.0 * padding;
        if body.is_empty() || width < 1.0 || height < 1.0 {
            return;
        }
        let font_size = px((FONT_SIZE * zoom).max(MIN_FONT_SIZE));
        let line_height = font_size * LINE_HEIGHT;
        let color = if node.kind == NodeType::Group { self.palette.text_muted } else { self.palette.text };
        let inner = Bounds {
            origin: point(area.origin.x + px(padding), area.origin.y + px(padding)),
            size: size(px(width), px(height)),
        };
        let lines = &shape(self.text, body, font_size, px(width), color, window).lines;
        window.with_content_mask(Some(ContentMask { bounds: inner }), |window| {
            let mut y = inner.origin.y;
            for line in lines {
                // Failing to paint one line must not take the frame down.
                let _ = line.paint(point(inner.origin.x, y), line_height, TextAlign::Left, None, window, cx);
                y += line_height;
            }
        });
    }

    fn handle(&self, node: &Node, window: &mut Window) {
        let corner = self.at(node.rect().max);
        let side = px(hit::HANDLE_SIZE);
        let area = Bounds { origin: point(corner.x - side * 0.5, corner.y - side * 0.5), size: size(side, side) };
        window.paint_quad(quad(
            area,
            px(2.0),
            self.palette.accent,
            px(0.),
            transparent_black(),
            BorderStyle::default(),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, kind: NodeType, x: i64, y: i64, width: i64, height: i64) -> Node {
        Node {
            id: id.to_owned(),
            x,
            y,
            width,
            height,
            color: None,
            kind,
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

    #[test]
    fn the_first_board_is_fitted_into_the_viewport() {
        let viewport = Vec2::new(800.0, 600.0);
        let nodes = vec![node("a", NodeType::Text, -1000, -100, 2000, 200)];
        let camera = fit(&nodes, viewport);
        let visible = camera.visible_world(viewport);
        assert!(visible.contains(Vec2::new(-1000.0, -100.0)));
        assert!(visible.contains(Vec2::new(1000.0, 100.0)));
        assert!(visible.width() > 2000.0, "padding is left around the board");
        assert_eq!(camera.center, Vec2::ZERO);
    }

    #[test]
    fn an_empty_board_has_nothing_to_fit() {
        assert_eq!(fit(&[], Vec2::new(800.0, 600.0)).zoom, Camera::default().zoom);
        assert_eq!(fit(&[], Vec2::new(0.0, 0.0)).center, Vec2::ZERO);
    }

    #[test]
    fn dragging_a_group_takes_what_is_inside_it() {
        let nodes = vec![
            node("group", NodeType::Group, 0, 0, 600, 400),
            node("inside", NodeType::Text, 20, 20, 200, 100),
            node("outside", NodeType::Text, 700, 20, 200, 100),
        ];
        let start = taken(&nodes, 0);
        let indices: Vec<usize> = start.iter().map(|begin| begin.index).collect();
        assert_eq!(indices, vec![0, 1]);
        assert_eq!((start[1].x, start[1].y), (20, 20));

        // A plain card takes only itself.
        assert_eq!(taken(&nodes, 1).len(), 1);
        assert!(taken(&nodes, 9).is_empty());
    }

    #[test]
    fn a_move_shifts_every_taken_node() {
        let nodes = vec![
            node("group", NodeType::Group, 0, 0, 600, 400),
            node("inside", NodeType::Text, 20, 20, 200, 100),
            node("outside", NodeType::Text, 700, 20, 200, 100),
        ];
        let start = taken(&nodes, 0);
        let mut moved = nodes.clone();
        shift(&mut moved, &start, (30, -10));
        assert_eq!((moved[0].x, moved[0].y), (30, -10));
        assert_eq!((moved[1].x, moved[1].y), (50, 10));
        assert_eq!((moved[2].x, moved[2].y), (700, 20));
        assert!(edited(&moved, &start));
    }

    #[test]
    fn a_drag_that_changes_nothing_is_no_edit() {
        let nodes = vec![node("a", NodeType::Text, 0, 0, 200, 100)];
        let start = taken(&nodes, 0);
        assert!(!edited(&nodes, &start));
        let mut resized = nodes.clone();
        resized[0].width = 300;
        assert!(edited(&resized, &start));
        // A node that vanished under the drag is not a change either.
        assert!(!edited(&[], &start));
    }

    #[test]
    fn a_node_shows_the_field_of_its_type() {
        let mut card = node("a", NodeType::Text, 0, 0, 100, 100);
        card.text = Some("hello".to_owned());
        let mut file = node("b", NodeType::File, 0, 0, 100, 100);
        file.file = Some("Notes/a.md".to_owned());
        let mut link = node("c", NodeType::Link, 0, 0, 100, 100);
        link.url = Some("https://example.com".to_owned());
        let mut group = node("d", NodeType::Group, 0, 0, 100, 100);
        group.label = Some("Reading".to_owned());
        let empty = node("e", NodeType::Text, 0, 0, 100, 100);
        assert_eq!(body(&card), "hello");
        assert_eq!(body(&file), "Notes/a.md");
        assert_eq!(body(&link), "https://example.com");
        assert_eq!(body(&group), "Reading");
        assert_eq!(body(&empty), "");
    }
}
