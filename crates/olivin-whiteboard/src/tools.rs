//! The tools of the board: which one is active, their keys and the bar at the left edge.

use gpui::{ClickEvent, Context, Div, MouseButton, div, prelude::*, px};
use olivin_canvas::Shape;
use olivin_ui::{IconName, RADIUS_S, Theme, icon, tooltip};

use crate::controls::{BAR_GAP, GROUP_BORDER, GROUP_BUTTON, PANEL_AWAY, PANEL_PADDING, panel};
use crate::shapes::{Choice, LastShape};
use crate::{WhiteboardView, drawing};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Select,
    /// A drag from a card to a card links them.
    Connector,
    /// A click or a drag on the empty board makes a card of this shape.
    Shape(Shape),
    /// A click on the empty board makes the root of a mind map.
    MindMap,
    Pen,
    Highlighter,
    Eraser,
}

impl Tool {
    /// Works on drawings, which need the folder the host names for them.
    pub(crate) fn draws(self) -> bool {
        matches!(self, Tool::Pen | Tool::Highlighter | Tool::Eraser)
    }

    pub(crate) fn of_key(key: &str) -> Option<Tool> {
        Some(match key {
            "v" => Tool::Select,
            "l" => Tool::Connector,
            "s" => Tool::Shape(Shape::Card),
            "m" => Tool::MindMap,
            "p" => Tool::Pen,
            "h" => Tool::Highlighter,
            "e" => Tool::Eraser,
            _ => return None,
        })
    }
}

/// The bar: the tool, the name tests click by, its icon and its tooltip.
pub(crate) const BAR: [(Tool, &str, IconName, &str); 7] = [
    (Tool::Select, "tool-select", IconName::Cursor, "Select (V)"),
    (Tool::Connector, "tool-connector", IconName::Link, "Connect (L)"),
    (Tool::Shape(Shape::Card), "tool-shape", IconName::CircleLarge, "Shape (S)"),
    (Tool::MindMap, "tool-mind-map", IconName::TypeHierarchySub, "Mind map (M)"),
    (Tool::Pen, "tool-pen", IconName::Edit, "Pen (P)"),
    (Tool::Highlighter, "tool-highlighter", IconName::Paintcan, "Highlighter (H)"),
    (Tool::Eraser, "tool-eraser", IconName::Eraser, "Eraser (E)"),
];

impl WhiteboardView {
    pub fn tool(&self) -> Tool {
        self.tool
    }

    /// `Tool::Shape(Shape::Card)` is the tool as the key and the bar name it: it takes the shape used last.
    pub fn set_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        let tool = match tool {
            Tool::Shape(Shape::Card) => Tool::Shape(cx.default_global::<LastShape>().0),
            _ => tool,
        };
        if !self.allows(tool) {
            return;
        }
        if let Tool::Shape(shape) = tool {
            cx.set_global(LastShape(shape));
        }
        self.cancel_drawing();
        self.tool = tool;
        self.drawing_target = None;
        self.ink = Default::default();
        self.panel = None;
        if tool != Tool::Select {
            self.selected.clear();
            self.links.clear();
            self.hover = None;
        }
        cx.notify();
    }

    fn allows(&self, tool: Tool) -> bool {
        tool == Tool::Select || !self.locked() && (!tool.draws() || self.drawing_folder.is_some())
    }

    pub(super) fn tool_bar(&self, palette: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        if self.locked() {
            return None;
        }
        let mut group =
            panel(palette).gap(px(BAR_GAP)).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let mut beside = None;
        let tools = BAR.into_iter().filter(|(tool, ..)| self.allows(*tool));
        for (tool, id, name, tip) in tools {
            let active = std::mem::discriminant(&self.tool) == std::mem::discriminant(&tool);
            if active {
                beside = match tool {
                    Tool::Pen | Tool::Highlighter => Some(drawing::brush_panel(tool, palette, cx)),
                    Tool::Shape(_) => Some(self.shape_panel(Choice::Tool, palette, cx)),
                    _ => None,
                };
            }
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
        if let Some(content) = beside {
            group = group.child(
                content
                    .absolute()
                    .top(px(-GROUP_BORDER))
                    .left(px(GROUP_BUTTON + 2.0 * PANEL_PADDING + GROUP_BORDER + PANEL_AWAY)),
            );
        }
        Some(div().absolute().left(px(12.0)).top_0().bottom_0().flex().items_center().child(group))
    }
}
