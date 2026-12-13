//! The pages, selection, links and overlays (`docs/contracts.md`, "Stage 16", `surface.rs`).

use gpui::{AnyElement, Context, IntoElement, Window, div};
use olivin_pdf::layout::Position;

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
