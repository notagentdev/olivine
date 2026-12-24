//! The shapes of text cards in the view: the tool, the choice of a shape and the outline while one is drawn.
//!
//! How a card is painted is `card_paint.rs`. `lib.rs`, `tools.rs` and `controls.rs` call in at the places named here.

use gpui::{Context, Div, Window, prelude::*};
use olivin_canvas::Shape;
use olivin_core::{Rect, Vec2};
use olivin_ui::Theme;

use crate::controls::panel;
use crate::interact::Drag;
use crate::{Board, WhiteboardView};

/// Who opened the choice of shapes, and so what a click on a shape does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    /// The tool "Shape": the next card gets it.
    Tool,
    /// The bar over the selection: the selected cards get it.
    Selection,
}

impl WhiteboardView {
    /// A press with the tool "Shape".
    pub(crate) fn shape_press(&mut self, _shape: Shape, _world: Vec2, _cx: &mut Context<Self>) {}

    /// The drag `Drag::Shape` ends.
    pub(crate) fn shape_release(&mut self, _shape: Shape, _area: Rect, _window: &mut Window, _cx: &mut Context<Self>) {}

    /// The panel with all shapes; without a position, which its caller sets.
    pub(crate) fn shape_panel(&self, _choice: Choice, palette: &Theme, _cx: &mut Context<Self>) -> Div {
        panel(palette).debug_selector(|| "shape-panel".to_owned())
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

impl Board<'_> {
    /// The outline of the shape a drag is drawing.
    pub(crate) fn shape_outline(&self, _shape: Shape, _area: Rect, _window: &mut Window) {}
}
