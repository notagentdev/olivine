//! The pages, selection, links and overlays (`docs/contracts.md`, "Stage 16", `surface.rs`).

use gpui::{AnyElement, Context, IntoElement, KeyDownEvent, Window, div};
use olivin_pdf::layout::{Position, Spread, Zoom};
use olivin_pdf::model::Destination;

use crate::PdfView;

/// Selection, hover and drag state of the page surface. Declared by the orchestrator; the surface worker fills it.
#[derive(Default)]
pub struct State {}

/// The scrolling pages. Declared; the surface worker fills it.
pub fn render(_view: &mut PdfView, _window: &mut Window, _cx: &mut Context<PdfView>) -> AnyElement {
    div().into_any_element()
}

/// Jumps to `view.pending` when the document is open. Declared; the surface worker fills it.
pub fn show_pending(_view: &mut PdfView, _cx: &mut Context<PdfView>) {}

/// Restores a page, zoom and scroll. Declared; the surface worker fills it.
pub fn set_position(_view: &mut PdfView, _position: Position, _cx: &mut Context<PdfView>) {}

/// Keys of the page surface: arrows, Page Up/Down, Home/End, `secondary-=`/`-`/`0`. Wired on the root of the view;
/// handles only these keys and stops propagation for them.
pub fn key_down(_view: &mut PdfView, _event: &KeyDownEvent, _window: &mut Window, _cx: &mut Context<PdfView>) {}

/// Sets the zoom, rebuilds the layout and keeps the current page in place. Used by the toolbar too.
pub fn set_zoom(_view: &mut PdfView, _zoom: Zoom, _cx: &mut Context<PdfView>) {}

/// Sets single or two-page display and rebuilds the layout.
pub fn set_spread(_view: &mut PdfView, _spread: Spread, _cx: &mut Context<PdfView>) {}

/// Jumps to a page (0-based), recorded in the history.
pub fn go_to_page(_view: &mut PdfView, _page: usize, _cx: &mut Context<PdfView>) {}

/// Jumps to a destination (outline, link), recorded in the history.
pub fn go_to(_view: &mut PdfView, _target: &Destination, _cx: &mut Context<PdfView>) {}

/// Back and forward in the history.
pub fn back(_view: &mut PdfView, _cx: &mut Context<PdfView>) {}

pub fn forward(_view: &mut PdfView, _cx: &mut Context<PdfView>) {}

/// The page most visible now (0-based).
pub fn current_page(_view: &PdfView) -> Option<usize> {
    None
}

/// Scrolls the current match of `view.find` into view.
pub fn reveal_match(_view: &mut PdfView, _cx: &mut Context<PdfView>) {}
