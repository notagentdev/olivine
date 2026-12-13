//! Opening, rendering and caching on background threads (`docs/contracts.md`, "Stage 16", `session.rs`).

use gpui::Context;

use crate::PdfView;

/// The open document, its page images, thumbnails, texts and per-page data. Declared by the orchestrator; the
/// session worker fills it.
#[derive(Default)]
pub struct Session {}

/// Starts opening the document; sets `view.layout` or `view.error` when done. Declared; the session worker fills it.
pub fn open(_view: &mut PdfView, _bytes: Vec<u8>, _cx: &mut Context<PdfView>) {}
