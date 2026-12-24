//! Freehand tools and vector ink. The saved SVG is never rasterised by the board.

use gpui::{
    BorderStyle, Bounds, ClickEvent, Context, Div, Global, MouseButton, PathBuilder, Rgba, Window, div, prelude::*, px,
    quad, rgb, transparent_black,
};
use lyon::{
    math::point,
    path::{LineCap, LineJoin, Path},
    tessellation::{BuffersBuilder, StrokeOptions, StrokeTessellator, StrokeVertex, VertexBuffers},
};
use olivin_canvas::{CanvasDoc, INK_REACH, Stroke, smooth_points};
use olivin_core::{Rect, Vec2};
use olivin_ui::{RADIUS_S, Theme, theme, to_point};

use crate::controls::{BAR_GAP, COLOR_DOT, COLOR_FIELD, ROW, panel};
use crate::{Board, Tool, WhiteboardEvent, WhiteboardView, interact::Drag};

pub(crate) const ERASER_RADIUS: f32 = 8.0;

#[derive(Clone, Copy)]
struct Brush {
    preset: u8,
    width: f32,
}

/// The two brushes remember independent choices across boards for this app session.
struct Brushes {
    pen: Brush,
    highlighter: Brush,
}

impl Default for Brushes {
    fn default() -> Self {
        Self { pen: Brush { preset: 0, width: 2.0 }, highlighter: Brush { preset: 3, width: 20.0 } }
    }
}

impl Global for Brushes {}

impl Brushes {
    fn brush(&mut self, tool: Tool) -> &mut Brush {
        if tool == Tool::Highlighter { &mut self.highlighter } else { &mut self.pen }
    }
}

/// View pixels a press may move and still be a dot.
const PRESS: f32 = 3.0;
/// View pixels from the box of a drawing of the session within which a stroke goes into it.
const NEAR: f32 = 80.0;
/// Degrees from a step of 45 within which a straight line takes that step.
const STEP_SNAP: f32 = 5.0;

/// What was drawn since the tool was chosen.
#[derive(Default)]
pub(crate) struct Session {
    /// The drawings begun or continued, by node id.
    drawings: Vec<String>,
    /// The zoom the running stroke began at: it is thinned in those view pixels.
    zoom: f32,
}

impl WhiteboardView {
    /// An eraser preview, unlike pen ink, has already changed the document.
    pub(super) fn cancel_drawing(&mut self) {
        if matches!(self.drag, Some(Drag::Draw { .. } | Drag::Erase { .. } | Drag::Shape { .. })) {
            let drag = self.drag.take();
            if let Some(Drag::Erase { before, .. }) = drag {
                self.doc = before;
            }
        }
    }

    pub fn set_drawing_folder(&mut self, folder: String, cx: &mut Context<Self>) {
        self.drawing_folder = Some(folder);
        cx.notify();
    }

    /// The drag `Drag::Draw` ends: its last point is in the stroke already. A press without a movement is a dot in a
    /// drawing of the session or nothing at all.
    pub(super) fn ink_release(&mut self, drag: Drag, cx: &mut Context<Self>) {
        let Drag::Draw { stroke, target, folder, straight } = drag else { return };
        let (stroke, dot) = finished(stroke, straight, self.ink.zoom);
        let target = target.or_else(|| self.ink_target(&stroke, dot));
        if dot && target.is_none() {
            cx.notify();
            return;
        }
        self.history.record(&self.doc);
        let id = self.doc.add_stroke(target.as_deref(), stroke, &folder);
        if !self.ink.drawings.contains(&id) {
            self.ink.drawings.push(id);
        }
        cx.emit(WhiteboardEvent::Changed);
        cx.notify();
    }

    /// The drawing a finished stroke goes into: one it touches (a dot only one of the session), else the nearest one
    /// of the session within `NEAR` view pixels of its box.
    fn ink_target(&self, stroke: &Stroke, dot: bool) -> Option<String> {
        let line = stroke.line();
        let bounds = Rect::bounding(line.iter().copied())?;
        let reach = INK_REACH + stroke.width / 2.0;
        let ours = |id: &String| self.ink.drawings.contains(id);
        let drawings =
            self.doc.nodes.iter().rev().filter(|node| !node.hidden() && self.doc.drawings.contains_key(&node.id));
        let touched = drawings
            .clone()
            .filter(|node| !dot || ours(&node.id))
            .find(|node| touches(&self.doc, &node.id, &line, reach));
        let near = NEAR / self.ink.zoom.max(f32::MIN_POSITIVE);
        let nearest = || {
            drawings
                .filter(|node| ours(&node.id))
                .map(|node| (node, gap(node.rect(), bounds)))
                .filter(|(_, gap)| *gap <= near)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(node, _)| node)
        };
        touched.or_else(nearest).map(|node| node.id.clone())
    }

    /// The stroke a drag is drawing, as it is painted now: by the same functions as the finished one.
    pub(super) fn live_ink(&self) -> Option<Stroke> {
        let Some(Drag::Draw { stroke, straight, .. }) = &self.drag else { return None };
        Some(finished(stroke.clone(), *straight, self.ink.zoom).0)
    }

    pub(super) fn start_drawing(&mut self, world: Vec2, cx: &mut Context<Self>) {
        self.selected.clear();
        self.links.clear();
        self.drag = match self.tool {
            Tool::Eraser => {
                let before = self.doc.clone();
                self.doc.erase_at(world, ERASER_RADIUS / self.camera().zoom);
                Some(Drag::Erase { last: world, before })
            }
            tool @ (Tool::Pen | Tool::Highlighter) => {
                let brush = *cx.default_global::<Brushes>().brush(tool);
                let palette = theme(cx);
                let color = Rgba::from(palette.canvas_color(brush.preset).unwrap_or(palette.text));
                let color = format!(
                    "#{:02x}{:02x}{:02x}",
                    (color.r * 255.).round() as u8,
                    (color.g * 255.).round() as u8,
                    (color.b * 255.).round() as u8
                );
                let stroke = Stroke {
                    points: vec![world],
                    color,
                    width: brush.width,
                    opacity: if tool == Tool::Highlighter { 0.35 } else { 1.0 },
                    smooth: true,
                };
                self.ink.zoom = self.camera().zoom;
                // A double click chose this drawing: the first stroke goes into it wherever it is.
                let target = self.drawing_target.take();
                self.ink.drawings.extend(target.clone());
                Some(Drag::Draw {
                    stroke,
                    target,
                    folder: self.drawing_folder.clone().unwrap_or_default(),
                    straight: false,
                })
            }
            _ => None,
        };
        cx.notify();
    }
}

/// The stroke the pointer drew, at `zoom`, and whether it is a dot: smooth, straight with shift, a dot of two equal
/// points for a press that moved less than `PRESS` view pixels.
fn finished(mut stroke: Stroke, straight: bool, zoom: f32) -> (Stroke, bool) {
    let (Some(&first), Some(&last)) = (stroke.points.first(), stroke.points.last()) else { return (stroke, false) };
    let press = PRESS / zoom.max(f32::MIN_POSITIVE);
    let dot = stroke.points.iter().all(|&p| (p - first).length() < press);
    stroke.points = if dot {
        vec![first, first]
    } else if straight {
        vec![first, first + step(last - first)]
    } else {
        smooth_points(&stroke.points, zoom)
    };
    stroke.smooth = !dot && !straight;
    (stroke, dot)
}

/// `d` turned onto the nearest step of 45 degrees when it is within `STEP_SNAP` of it.
fn step(d: Vec2) -> Vec2 {
    let eighth = std::f32::consts::FRAC_PI_4;
    let angle = d.y.atan2(d.x);
    let snapped = (angle / eighth).round() * eighth;
    if (angle - snapped).abs() > STEP_SNAP.to_radians() {
        return d;
    }
    Vec2::new(snapped.cos(), snapped.sin()) * d.length()
}

/// Whether a line passes within `reach` of the ink of a drawing, tried every 4 board units along it.
fn touches(doc: &CanvasDoc, id: &str, line: &[Vec2], reach: f32) -> bool {
    let (Some(node), Some(drawing)) = (doc.node(id), doc.drawings.get(id)) else { return false };
    let card = node.rect();
    let near = |p: Vec2| drawing.touches(card, p, reach);
    line.first().copied().is_some_and(near)
        || line.array_windows().any(|&[a, b]| {
            let steps = ((b - a).length() / 4.0).ceil().max(1.0) as usize;
            (1..=steps).any(|k| near(a + (b - a) * (k as f32 / steps as f32)))
        })
}

/// Board units between two boxes; 0 when they overlap.
fn gap(a: Rect, b: Rect) -> f32 {
    let dx = (a.min.x - b.max.x).max(b.min.x - a.max.x).max(0.0);
    let dy = (a.min.y - b.max.y).max(b.min.y - a.max.y).max(0.0);
    Vec2::new(dx, dy).length()
}

pub(super) fn brush_panel(tool: Tool, palette: &Theme, cx: &mut Context<WhiteboardView>) -> Div {
    let brush = *cx.default_global::<Brushes>().brush(tool);
    let mut choices = panel(palette)
        .items_center()
        .gap(px(BAR_GAP))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    for preset in 0..=6u8 {
        let fill = palette.canvas_color(preset).unwrap_or(palette.text);
        choices = choices.child(
            div()
                .id(("ink-color", preset as usize))
                .debug_selector(move || format!("ink-color-{preset}"))
                .size(px(COLOR_FIELD))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .when(preset == brush.preset, |field| field.border_2().border_color(palette.accent))
                .child(div().size(px(COLOR_DOT)).rounded_full().bg(fill))
                .on_click(cx.listener(move |_: &mut WhiteboardView, _: &ClickEvent, _, cx| {
                    cx.default_global::<Brushes>().brush(tool).preset = preset;
                    cx.notify();
                })),
        );
    }
    choices = choices.child(div().w_full().h(px(1.0)).bg(palette.border));
    let widths = if tool == Tool::Pen { [2., 4., 8.] } else { [12., 20., 32.] };
    for width in widths {
        choices = choices.child(
            div()
                .id(("ink-width", width as usize))
                .debug_selector(move || format!("ink-width-{width}"))
                .size(px(ROW))
                .flex()
                .items_center()
                .justify_center()
                .rounded(RADIUS_S)
                .when(width == brush.width, |row| row.bg(palette.surface_hover))
                .child(div().size(px(width.min(20.0))).rounded_full().bg(palette.text))
                .on_click(cx.listener(move |_: &mut WhiteboardView, _: &ClickEvent, _, cx| {
                    cx.default_global::<Brushes>().brush(tool).width = width;
                    cx.notify();
                })),
        );
    }
    choices
}

impl Board<'_> {
    /// Stroke in SVG units first, then scale the outline, not only the centreline:
    /// a non-uniform card resize stretches even the round caps.
    pub(super) fn ink(&self, stroke: &Stroke, offset: Vec2, scale: Vec2, window: &mut Window) {
        let Some(color) = stroke.color.strip_prefix('#').and_then(|hex| u32::from_str_radix(hex, 16).ok()) else {
            return;
        };
        let mut color = rgb(color);
        color.a = stroke.opacity;
        let Some(first) = stroke.points.first() else { return };
        let mut path = Path::builder();
        path.begin(point(first.x, first.y));
        // A dot is two equal points: lyon gives a zero-length line round caps.
        if stroke.points.len() == 1 {
            path.line_to(point(first.x, first.y));
        }
        for (control, end) in stroke.pieces() {
            match control {
                Some(c) => path.quadratic_bezier_to(point(c.x, c.y), point(end.x, end.y)),
                None => path.line_to(point(end.x, end.y)),
            };
        }
        path.end(false);
        let path = path.build();
        let mut mesh = VertexBuffers::new();
        // The curves are cut finer the larger they are on the screen.
        let pixels = self.camera.zoom * scale.x.max(scale.y);
        let options = StrokeOptions::default()
            .with_line_width(stroke.width)
            .with_line_cap(LineCap::Round)
            .with_line_join(LineJoin::Round)
            .with_tolerance((0.2 / pixels).clamp(1e-3, 1.0));
        let mut output = BuffersBuilder::new(&mut mesh, |vertex: StrokeVertex| {
            let p = vertex.position();
            self.at(offset + Vec2::new(p.x * scale.x, p.y * scale.y)).into()
        });
        if StrokeTessellator::new().tessellate_path(&path, &options, &mut output).is_ok() {
            window.paint_path(PathBuilder::build_path(mesh), color);
        }
    }

    pub(super) fn eraser(&self, window: &mut Window) {
        let center = window.mouse_position();
        let radius = px(ERASER_RADIUS);
        let area = Bounds::new(
            center - to_point(Vec2::new(ERASER_RADIUS, ERASER_RADIUS)),
            gpui::size(radius * 2.0, radius * 2.0),
        );
        window.paint_quad(quad(
            area,
            radius,
            transparent_black(),
            px(1.),
            self.palette.text_muted,
            BorderStyle::default(),
        ));
    }
}
