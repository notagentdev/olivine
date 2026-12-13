//! PDFs in the app (`docs/contracts.md`, "Stage 16: PDF viewer", "olivin: the PDF tab and embeds"): commands and the
//! wiring of the reader inside the file view (`file_view.rs`). Declared by the orchestrator with stub bodies; the PDF
//! app worker fills it and keeps the signatures.

use gpui::{Context, Div, Entity, Window};

use super::Workspace;
use super::file_view::FileView;
use crate::commands::Command;

/// The commands of the PDF reader (each with an action of this file's own `gpui::actions!`).
pub(crate) static COMMANDS: &[Command] = &[];

impl Workspace {
    /// The listeners of the actions of [`COMMANDS`] on the root of the workspace.
    pub(super) fn pdf_actions(root: Div, _cx: &Context<Self>) -> Div {
        root
    }

    /// The PDF settings changed or were read (`Settings::pdf`).
    pub(super) fn pdf_settings_changed(&mut self, _cx: &mut Context<Self>) {}

    /// Subscribes to the events of a file view (a PDF reader inside it).
    pub(super) fn connect_file(&self, _view: &Entity<FileView>, _window: &mut Window, _cx: &mut Context<Self>) {}
}
