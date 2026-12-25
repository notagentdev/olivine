//! Widgets inside a note: `![[Trip.widget]]` and `![[Trip.widget#Name of a state]]`.
//! Contract: `docs/contracts.md`, "Stage 22", "olivin (the app): in a note".

use gpui::{Context, Entity};
use olivin_core::Link;
use olivin_editor::Embed;
use olivin_web_view::WidgetFrame;

use super::Workspace;

/// The widgets one note shows.
#[derive(Default)]
pub(super) struct NoteWidgets {}

impl NoteWidgets {
    pub(super) fn frames(&self) -> impl Iterator<Item = &Entity<WidgetFrame>> {
        std::iter::empty()
    }
}

impl Workspace {
    /// The wheel over a widget: scrolls the note `frame` stands in; nothing for a frame in a tab.
    pub(super) fn scroll_widget_host(
        &mut self,
        _frame: &Entity<WidgetFrame>,
        _dx: f32,
        _dy: f32,
        _cx: &mut Context<Self>,
    ) {
    }

    pub(super) fn refresh_widget_embeds(
        &mut self,
        _index: usize,
        _embeds: &mut [(Link, Embed)],
        _cx: &mut Context<Self>,
    ) {
    }
}
