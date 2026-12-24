//! The shapes of text cards in the view: the tool, the choice of a shape and the outline while one is drawn.
//!
//! How a card is painted is `card_paint.rs`. `lib.rs`, `tools.rs` and `controls.rs` call in at the places named here.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use gpui::{ClickEvent, Context, Div, Global, MouseButton, Window, canvas, div, prelude::*, px, transparent_black};
use olivin_canvas::{MIN_NODE_SIZE, Node, Shape};
use olivin_core::{Rect, Vec2};
use olivin_ui::{FONT_UI_SMALL, IconName, RADIUS_S, Theme, icon};

use crate::card_paint::paint_shape;
use crate::controls::{ROW, panel};
use crate::interact::{Drag, Edit};
use crate::{Board, CARD_BORDER, Tool, WhiteboardEvent, WhiteboardView, links};

/// A press that moved less than this, in view pixels, makes a card of the size the shape has by itself.
const PRESS: f32 = 3.0;
/// Width of the panel of shapes, in view pixels.
const PANEL_WIDTH: f32 = 150.0;
/// The debug names of the rows of the panel, in the order of `Shape::ALL`.
pub(crate) const ROW_IDS: [&str; 8] = [
    "shape-card",
    "shape-pill",
    "shape-ellipse",
    "shape-diamond",
    "shape-parallelogram",
    "shape-process",
    "shape-document",
    "shape-database",
];

/// Who opened the choice of shapes, and so what a click on a shape does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    /// The tool "Shape": the next card gets it.
    Tool,
    /// The bar over the selection: the selected cards get it.
    Selection,
}

/// The shape the tool took last, over all boards while the app runs.
#[derive(Default)]
pub(crate) struct LastShape(pub(crate) Shape);

impl Global for LastShape {}

impl WhiteboardView {
    /// A press with the tool "Shape".
    pub(crate) fn shape_press(&mut self, shape: Shape, world: Vec2, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        self.selected.clear();
        self.links.clear();
        self.drag = Some(Drag::Shape { shape, start: world, cursor: world, square: false });
        cx.notify();
    }

    /// The drag `Drag::Shape` ends.
    pub(crate) fn shape_release(&mut self, shape: Shape, area: Rect, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        // Escape during the drag went back to `Select`: no card.
        if self.tool != Tool::Shape(shape) || self.locked() {
            return;
        }
        self.history.record(&self.doc);
        let id = self.doc.add_text_node(made(shape, area, self.camera().zoom), "");
        self.doc.set_shape(&id, shape);
        self.selected = vec![id.clone()];
        self.links.clear();
        self.set_tool(Tool::Select, cx);
        cx.emit(WhiteboardEvent::Changed);
        self.begin_edit(Edit { id, before: String::new() }, window, cx);
    }

    /// The panel with all shapes; without a position, which its caller sets.
    pub(crate) fn shape_panel(&self, choice: Choice, palette: &Theme, cx: &mut Context<Self>) -> Div {
        let chosen = match (choice, self.tool) {
            (Choice::Tool, Tool::Shape(shape)) => Some(shape),
            (Choice::Tool, _) => None,
            (Choice::Selection, _) => self.common_shape(),
        };
        let (text, muted, accent, hover) = (palette.text, palette.text_muted, palette.accent, palette.surface_hover);
        let mut list = panel(palette)
            .w(px(PANEL_WIDTH))
            .debug_selector(|| "shape-panel".to_owned())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        for (shape, id) in Shape::ALL.into_iter().zip(ROW_IDS) {
            let action =
                cx.listener(move |view: &mut WhiteboardView, _: &ClickEvent, _: &mut Window, cx| match choice {
                    Choice::Tool => {
                        cx.set_global(LastShape(shape));
                        view.set_tool(Tool::Shape(shape), cx);
                    }
                    Choice::Selection => {
                        view.reshape(shape, cx);
                        view.panel = None;
                    }
                });
            let outline = canvas(
                |_, _, _| {},
                move |bounds, _, window, _| paint_shape(window, shape, bounds, 0.25, transparent_black(), muted, 1.5),
            )
            .flex_none()
            .w(px(20.0))
            .h(px(14.0));
            list = list.child(
                div()
                    .id(id)
                    .debug_selector(move || id.to_owned())
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .h(px(ROW))
                    .w_full()
                    .px(px(8.0))
                    .rounded(RADIUS_S)
                    .text_size(FONT_UI_SMALL)
                    .text_color(text)
                    .hover(move |style| style.bg(hover))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(action)
                    .child(outline)
                    .child(div().flex_1().child(shape.name()))
                    .when(chosen == Some(shape), |row| {
                        row.child(
                            div()
                                .debug_selector(|| "shape-check".to_owned())
                                .child(icon(IconName::Check).text_color(accent)),
                        )
                    }),
            );
        }
        list
    }

    /// The shape every selected card has.
    fn common_shape(&self) -> Option<Shape> {
        let mut shapes = self.selected.iter().filter_map(|id| self.doc.node(id)).map(Node::shape);
        let first = shapes.next()?;
        shapes.all(|shape| shape == first).then_some(first)
    }

    /// Gives every selected text card `shape`, as one undo step.
    fn reshape(&mut self, shape: Shape, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let before = self.doc.clone();
        for id in &self.selected {
            self.doc.set_shape(id, shape);
        }
        if links::record(&mut self.history, &self.doc, before) {
            cx.emit(WhiteboardEvent::Changed);
        }
        cx.notify();
    }
}

/// The shape a drag is drawing and the area it has now.
pub(crate) fn drawn(drag: &Drag) -> Option<(Shape, Rect)> {
    let Drag::Shape { shape, start, cursor, square } = *drag else { return None };
    let mut size = cursor - start;
    if square {
        let side = size.x.abs().max(size.y.abs());
        size = Vec2::new(side.copysign(size.x), side.copysign(size.y));
    }
    Rect::bounding([start, start + size]).map(|area| (shape, area))
}

/// The card a drag over `area` makes at `zoom`: the area, at least `MIN_NODE_SIZE`; after a press without a drag,
/// the size of the shape by itself, its middle at the press.
fn made(shape: Shape, area: Rect, zoom: f32) -> Rect {
    if area.width().max(area.height()) * zoom < PRESS {
        let height = if matches!(shape, Shape::Ellipse | Shape::Diamond) { 120.0 } else { 100.0 };
        return Rect::from_center_size(area.center(), Vec2::new(160.0, height));
    }
    Rect::from_origin_size(area.min, Vec2::new(area.width().max(MIN_NODE_SIZE), area.height().max(MIN_NODE_SIZE)))
}

impl Board<'_> {
    /// The outline of the shape a drag is drawing.
    pub(crate) fn shape_outline(&self, shape: Shape, area: Rect, window: &mut Window) {
        let zoom = self.camera.zoom;
        let area = self.area(made(shape, area, zoom));
        paint_shape(window, shape, area, zoom, transparent_black(), self.palette.accent, CARD_BORDER);
    }
}

/// A shape as points: its closed edge, and the open lines inside it.
pub(crate) struct Outline {
    pub(crate) edge: Vec<Vec2>,
    pub(crate) lines: Vec<Vec<Vec2>>,
}

/// The outline of `shape` in `rect`. `scale` is the length of one board unit in the unit of `rect`; the curves have
/// points about 4 of that unit apart.
pub(crate) fn outline(shape: Shape, rect: Rect, scale: f32) -> Outline {
    let (min, max, center) = (rect.min, rect.max, rect.center());
    let (width, height) = (rect.width(), rect.height());
    let corners = vec![min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)];
    let mut lines = Vec::new();
    let mut edge: Vec<Vec2> = match shape {
        Shape::Card => corners,
        Shape::Pill => {
            let radius = width.min(height) / 2.0;
            let radii = Vec2::new(radius, radius);
            arc(Vec2::new(max.x - radius, min.y + radius), radii, -FRAC_PI_2, 0.0)
                .chain(arc(max - radii, radii, 0.0, FRAC_PI_2))
                .chain(arc(Vec2::new(min.x + radius, max.y - radius), radii, FRAC_PI_2, PI))
                .chain(arc(min + radii, radii, PI, PI + FRAC_PI_2))
                .collect()
        }
        Shape::Ellipse => {
            let mut edge: Vec<Vec2> = arc(center, rect.size() / 2.0, 0.0, TAU).collect();
            edge.pop();
            edge
        }
        Shape::Diamond => vec![
            Vec2::new(center.x, min.y),
            Vec2::new(max.x, center.y),
            Vec2::new(center.x, max.y),
            Vec2::new(min.x, center.y),
        ],
        Shape::Parallelogram => {
            let slant = slant(width, height);
            vec![
                Vec2::new(min.x + slant, min.y),
                Vec2::new(max.x, min.y),
                Vec2::new(max.x - slant, max.y),
                Vec2::new(min.x, max.y),
            ]
        }
        Shape::Process => {
            let side = side(width, scale);
            for x in [min.x + side, max.x - side] {
                lines.push(vec![Vec2::new(x, min.y), Vec2::new(x, max.y)]);
            }
            corners
        }
        Shape::Document => {
            let wave = wave(height, scale);
            let middle = max.y - wave / 2.0;
            let steps = steps(width);
            // One period of a sine from right to left: down at the left, up at the right.
            let bottom = (0..=steps).rev().map(|step| {
                let t = step as f32 / steps as f32;
                Vec2::new(min.x + t * width, middle + wave / 2.0 * (TAU * t).sin())
            });
            [min, Vec2::new(max.x, min.y)].into_iter().chain(bottom).collect()
        }
        Shape::Database => {
            let cap = cap(height, scale);
            let radii = Vec2::new(width / 2.0, cap / 2.0);
            let top = Vec2::new(center.x, min.y + cap / 2.0);
            let bottom = Vec2::new(center.x, max.y - cap / 2.0);
            // The arc of the top is drawn whole: its lower half lies inside.
            lines.push(arc(top, radii, 0.0, PI).collect());
            arc(top, radii, PI, TAU).chain(arc(bottom, radii, 0.0, PI)).collect()
        }
    };
    edge.dedup_by(|a, b| (*a - *b).length() < 1e-4);
    Outline { edge, lines }
}

/// Where the text of `shape` in `rect` stands without crossing the outline.
pub(crate) fn text_area(shape: Shape, rect: Rect, scale: f32) -> Rect {
    let (width, height) = (rect.width(), rect.height());
    let inset = |x: f32, y: f32| Rect::new(rect.min + Vec2::new(x, y), rect.max - Vec2::new(x, y));
    match shape {
        Shape::Card => rect,
        // Nearly a circle, the round ends would leave no room between them.
        Shape::Pill if width.max(height) < 2.0 * width.min(height) => {
            Rect::from_center_size(rect.center(), rect.size() * 0.7)
        }
        Shape::Pill => {
            let radius = width.min(height) / 2.0;
            if width >= height { inset(radius, 0.0) } else { inset(0.0, radius) }
        }
        Shape::Ellipse => Rect::from_center_size(rect.center(), rect.size() * 0.7),
        Shape::Diamond => Rect::from_center_size(rect.center(), rect.size() * 0.5),
        Shape::Parallelogram => inset(slant(width, height), 0.0),
        Shape::Process => inset(side(width, scale), 0.0),
        Shape::Document => Rect::new(rect.min, rect.max - Vec2::new(0.0, wave(height, scale))),
        Shape::Database => inset(0.0, cap(height, scale)),
    }
}

/// How far a parallelogram leans: 20 % of the width, at most half the height.
fn slant(width: f32, height: f32) -> f32 {
    (0.2 * width).min(height / 2.0)
}

/// How far the lines of a process stand in: 10 % of the width, at most 16.
fn side(width: f32, scale: f32) -> f32 {
    (0.1 * width).min(16.0 * scale)
}

/// The height of the wave of a document: 10 % of the height, at most 16.
fn wave(height: f32, scale: f32) -> f32 {
    (0.1 * height).min(16.0 * scale)
}

/// The height of an arc of a database: 12 % of the height, at most 20.
fn cap(height: f32, scale: f32) -> f32 {
    (0.12 * height).min(20.0 * scale)
}

/// How many pieces a curve of `length` is cut into: about 4 long, a multiple of 4 so every quarter ends on a point.
fn steps(length: f32) -> usize {
    4 * ((length / 16.0).ceil() as usize).clamp(1, 128)
}

/// Points of the ellipse around `center` from the angle `from` to `to` (y down), both ends included.
fn arc(center: Vec2, radii: Vec2, from: f32, to: f32) -> impl Iterator<Item = Vec2> {
    let steps = steps((radii.x + radii.y) / 2.0 * (to - from).abs());
    (0..=steps).map(move |step| {
        let angle = from + (to - from) * step as f32 / steps as f32;
        center + Vec2::new(radii.x * angle.cos(), radii.y * angle.sin())
    })
}
