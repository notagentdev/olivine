//! Freehand tools and vector ink. The saved SVG is never rasterised by the board.

use gpui::{
    BorderStyle, Bounds, ClickEvent, Context, Div, Global, MouseButton, PathBuilder, Rgba, Window, div, prelude::*, px,
    quad, rgb, transparent_black,
};
use lyon::{
    math::point,
    path::{LineCap, LineJoin, Polygon},
    tessellation::{BuffersBuilder, StrokeOptions, StrokeTessellator, StrokeVertex, VertexBuffers},
};
use olivin_canvas::Stroke;
use olivin_core::Vec2;
use olivin_ui::{IconName, RADIUS_S, Theme, icon, theme, to_point, tooltip};

use crate::controls::{
    BAR_GAP, COLOR_DOT, COLOR_FIELD, GROUP_BORDER, GROUP_BUTTON, PANEL_AWAY, PANEL_PADDING, ROW, panel,
};
use crate::{Board, WhiteboardView, interact::Drag};

pub(crate) const ERASER_RADIUS: f32 = 8.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Select,
    Pen,
    Highlighter,
    Eraser,
}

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

impl WhiteboardView {
    pub fn tool(&self) -> Tool {
        self.tool
    }

    pub fn set_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        if tool != Tool::Select && (self.locked() || self.drawing_folder.is_none()) {
            return;
        }
        self.cancel_drawing();
        self.tool = tool;
        self.drawing_target = None;
        self.panel = None;
        if tool != Tool::Select {
            self.selected.clear();
            self.links.clear();
            self.hover = None;
        }
        cx.notify();
    }

    /// An eraser preview, unlike pen ink, has already changed the document.
    pub(super) fn cancel_drawing(&mut self) {
        if matches!(self.drag, Some(Drag::Draw { .. } | Drag::Erase { .. })) {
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

    pub(super) fn start_drawing(&mut self, world: Vec2, cx: &mut Context<Self>) {
        self.selected.clear();
        self.links.clear();
        self.drag = match self.tool {
            Tool::Select => None,
            Tool::Eraser => {
                let before = self.doc.clone();
                self.doc.erase_at(world, ERASER_RADIUS / self.camera().zoom);
                Some(Drag::Erase { last: world, before })
            }
            tool => {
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
                };
                let target = self.drawing_target.take().or_else(|| {
                    self.doc
                        .node_at(world)
                        .filter(|node| self.doc.drawings.contains_key(&node.id))
                        .map(|node| node.id.clone())
                });
                Some(Drag::Draw { stroke, target, folder: self.drawing_folder.clone().unwrap_or_default() })
            }
        };
        cx.notify();
    }

    pub(super) fn drawing_tools(&self, palette: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        if self.locked() || self.drawing_folder.is_none() {
            return None;
        }
        let mut group =
            panel(palette).gap(px(BAR_GAP)).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        for (tool, id, name, tip) in [
            (Tool::Select, "tool-select", IconName::Cursor, "Select (V)"),
            (Tool::Pen, "tool-pen", IconName::Edit, "Pen (P)"),
            (Tool::Highlighter, "tool-highlighter", IconName::Paintcan, "Highlighter (H)"),
            (Tool::Eraser, "tool-eraser", IconName::Eraser, "Eraser (E)"),
        ] {
            let active = self.tool == tool;
            let hover = palette.surface_hover;
            group = group.child(
                div()
                    .id(id)
                    .debug_selector(move || id.to_owned())
                    .tooltip(tooltip(tip))
                    .size(px(GROUP_BUTTON))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(RADIUS_S)
                    .hover(move |style| style.bg(hover))
                    .when(active, |button| button.bg(hover))
                    .child(icon(name).text_color(if active { palette.accent_text } else { palette.text_muted }))
                    .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                        view.end_edit(window, cx);
                        window.focus(&view.focus_handle);
                        view.set_tool(tool, cx);
                    })),
            );
        }
        if matches!(self.tool, Tool::Pen | Tool::Highlighter) {
            let row = if self.tool == Tool::Pen { 1.0 } else { 2.0 };
            group = group.child(
                brush_panel(self.tool, palette, cx)
                    .absolute()
                    .top(px(PANEL_PADDING + row * (GROUP_BUTTON + BAR_GAP)))
                    .left(px(GROUP_BUTTON + 2.0 * PANEL_PADDING + GROUP_BORDER + PANEL_AWAY)),
            );
        }
        Some(div().absolute().left(px(12.0)).top_0().bottom_0().flex().items_center().child(group))
    }
}

fn brush_panel(tool: Tool, palette: &Theme, cx: &mut Context<WhiteboardView>) -> Div {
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
        let mut points: Vec<_> = stroke.points.iter().map(|p| point(p.x, p.y)).collect();
        // A live press has not yet been normalised to a two-point dot.
        if let [dot] = points.as_slice() {
            points.push(*dot);
        }
        let mut mesh = VertexBuffers::new();
        let options = StrokeOptions::default()
            .with_line_width(stroke.width)
            .with_line_cap(LineCap::Round)
            .with_line_join(LineJoin::Round);
        let polygon = Polygon { points: &points, closed: false };
        let mut output = BuffersBuilder::new(&mut mesh, |vertex: StrokeVertex| {
            let p = vertex.position();
            self.at(offset + Vec2::new(p.x * scale.x, p.y * scale.y)).into()
        });
        if StrokeTessellator::new().tessellate_polygon(polygon, &options, &mut output).is_ok() {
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
