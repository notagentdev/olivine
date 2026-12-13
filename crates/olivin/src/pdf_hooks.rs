//! Hooks of PDFs in the workspace (`docs/contracts.md`, "Stage 16", "olivin: the PDF tab and embeds"): the readers
//! of file tabs and embeds, fragments of links, embeds in notes, highlights from notes. Declared by the orchestrator
//! with stub bodies; the PDF app worker fills them and keeps the signatures.

use gpui::Context;
use olivin_core::{Link, VaultPath};
use olivin_editor::Embed;

use super::Workspace;

/// The readers the workspace keeps (weak file views for embeds, the window handle). Declared; the worker fills it.
#[derive(Default)]
pub(crate) struct Readers {}

impl Readers {
    /// Whether no reader is open.
    pub(crate) fn is_empty(&self) -> bool {
        true
    }
}

impl Workspace {
    /// A link to a PDF was opened: shows its fragment (`#page=…`, `#selection=…`) in the reader of `path`.
    pub(super) fn open_pdf_fragment(&mut self, _path: &VaultPath, _fragment: Option<&str>, _cx: &mut Context<Self>) {}

    /// Answers the PDF embeds of the note of tab `index` with readers (L9–L13).
    pub(super) fn refresh_pdf_embeds(&mut self, _index: usize, _embeds: &mut [(Link, Embed)], _cx: &mut Context<Self>) {
    }

    /// Notes changed: the highlights of open readers are made again from the notes that link to them (A2–A10).
    pub(super) fn refresh_pdf_highlights(&mut self, _cx: &mut Context<Self>) {
        if self.pdf.is_empty() {}
    }
}
