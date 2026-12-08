//! The whiteboard view: an infinite canvas showing a [`CanvasDoc`].

use gpui::{
    App, BorderStyle, Bounds, Context, EventEmitter, FocusHandle, Focusable, Window, canvas, div, prelude::*, px, quad,
};
use olivin_canvas::{CanvasDoc, NodeType};
use olivin_core::{Camera, Rect, Vec2};
use olivin_ui::{theme, to_point, to_vec2};

pub enum WhiteboardEvent {
    /// The document was edited and should be saved.
    Changed,
    /// The user opened a file card; carries the vault path as written in the
    /// document.
    OpenFile(String),
}

pub struct WhiteboardView {
    doc: CanvasDoc,
    focus_handle: FocusHandle,
}

impl EventEmitter<WhiteboardEvent> for WhiteboardView {}

impl Focusable for WhiteboardView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl WhiteboardView {
    pub fn new(doc: CanvasDoc, cx: &mut Context<Self>) -> Self {
        Self { doc, focus_handle: cx.focus_handle() }
    }

    /// The document as it is now, including edits.
    pub fn doc(&self) -> &CanvasDoc {
        &self.doc
    }
}

impl Render for WhiteboardView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let (background, surface, border) = (theme.background, theme.surface, theme.border);
        // (rectangle, is a group) per node, in z-order.
        let nodes: Vec<(Rect, bool)> =
            self.doc.nodes.iter().map(|node| (node.rect(), node.kind == NodeType::Group)).collect();

        div().track_focus(&self.focus_handle).size_full().bg(background).child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let Some(world) = nodes.iter().map(|(rect, _)| *rect).reduce(Rect::union) else {
                        return;
                    };
                    let viewport = Vec2::new(bounds.size.width.into(), bounds.size.height.into());
                    let origin = to_vec2(bounds.origin);
                    // shortcut: always shows the whole board; replace with a
                    // camera kept in the view once pan and zoom exist.
                    let mut camera = Camera::default();
                    camera.fit(world, viewport, 40.0);
                    for (rect, is_group) in nodes {
                        let card = Bounds::from_corners(
                            to_point(camera.world_to_view(rect.min, viewport) + origin),
                            to_point(camera.world_to_view(rect.max, viewport) + origin),
                        );
                        let fill = if is_group { gpui::transparent_black() } else { surface };
                        window.paint_quad(quad(card, px(6.), fill, px(1.), border, BorderStyle::default()));
                    }
                },
            )
            .size_full(),
        )
    }
}
