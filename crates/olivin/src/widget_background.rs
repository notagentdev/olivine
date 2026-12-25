//! Widgets that run while no place shows them: which ones, how many, and the question for one more.
//! Contract: `docs/contracts.md`, "Stage 24", "In the background".

use gpui::{Context, Entity, Window};
use olivin_core::VaultPath;
use olivin_web_view::WidgetFrame;

use super::Workspace;
use crate::settings::DEFAULT_BACKGROUND_WIDGETS;

#[derive(Default)]
pub(super) struct Background {}

impl Workspace {
    pub(super) fn max_background_widgets(&self) -> u32 {
        self.settings.as_ref().map_or(DEFAULT_BACKGROUND_WIDGETS, |(_, settings)| settings.max_background_widgets)
    }

    /// Work of every frame: the widgets that run in the background are started and kept.
    pub(super) fn background_frame(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}

    /// `olivine.background(on)` of the widget in `frame`. The message `id` is settled now, or when the user answered.
    pub(super) fn widget_background(
        &mut self,
        _path: &VaultPath,
        _state: &str,
        frame: &Entity<WidgetFrame>,
        id: u64,
        _on: bool,
        cx: &mut Context<Self>,
    ) {
        frame.update(cx, |frame, cx| frame.settle(id, Err("Not built yet".to_owned()), cx));
    }

    /// Widgets moved, one entry per file: they run on.
    pub(super) fn widget_background_moved(&mut self, _moves: &[(VaultPath, VaultPath)], _cx: &mut Context<Self>) {}

    /// `path` was deleted, a widget or a folder: the widgets in it run no more.
    pub(super) fn widget_background_deleted(&mut self, _path: &VaultPath, _cx: &mut Context<Self>) {}
}
