//! What a Vim command of a note asks of the app. Contract: `docs/contracts.md`, "Stage 26".

use gpui::{Context, Entity, Window};
use olivin_editor::{Editor, VimHost};

use super::Workspace;

impl Workspace {
    pub(super) fn vim_host(
        &mut self,
        _index: usize,
        _view: &Entity<Editor>,
        request: &VimHost,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        match *request {}
    }
}
