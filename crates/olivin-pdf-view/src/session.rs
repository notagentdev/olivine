//! Opening, rendering and caching on background threads (`docs/contracts.md`, "Stage 16", `session.rs`).

use std::sync::Arc;

use gpui::{Context, RenderImage};
use olivin_core::Vec2;
use olivin_pdf::model::{Annotation, OutlineItem, PageInfo, PageLink};
use olivin_pdf::text::PageText;

use crate::PdfView;

/// The open document, its page images, thumbnails, texts and per-page data. Declared by the orchestrator with stub
/// bodies; the session worker fills it and keeps every signature.
#[derive(Default)]
pub struct Session {}

impl Session {
    /// The pages of the open document; empty while it opens or after an error.
    pub fn pages(&self) -> &[PageInfo] {
        &[]
    }

    /// The rendered image of a page at the current layout scale, once ready.
    pub fn image(&self, _page: usize) -> Option<Arc<RenderImage>> {
        None
    }

    /// The thumbnail of a page; starts rendering it when missing.
    pub fn thumbnail(&mut self, _page: usize, _cx: &mut Context<PdfView>) -> Option<Arc<RenderImage>> {
        None
    }

    /// The text of a page, once its glyphs are read.
    pub fn text(&self, _page: usize) -> Option<&PageText> {
        None
    }

    /// The texts of all pages read so far, in page order (find).
    pub fn texts(&self) -> impl Iterator<Item = &PageText> {
        std::iter::empty()
    }

    pub fn links(&self, _page: usize) -> &[PageLink] {
        &[]
    }

    pub fn annotations(&self, _page: usize) -> &[Annotation] {
        &[]
    }

    pub fn outline(&self) -> &[OutlineItem] {
        &[]
    }

    /// The file is encrypted and needs a password (`unlock`).
    pub fn needs_password(&self) -> bool {
        false
    }
}

/// Starts opening the document; sets `view.layout` or `view.error` when done.
pub fn open(_view: &mut PdfView, _bytes: Vec<u8>, _cx: &mut Context<PdfView>) {}

/// Called by the surface in every frame with its size, also before the document is open: rebuilds the layout when
/// the viewport changed and starts rendering the visible pages.
pub fn refresh(_view: &mut PdfView, _viewport: Vec2, _cx: &mut Context<PdfView>) {}

/// Opens an encrypted document with a password.
pub fn unlock(_view: &mut PdfView, _password: String, _cx: &mut Context<PdfView>) {}
