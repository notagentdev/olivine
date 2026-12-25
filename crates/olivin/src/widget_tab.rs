//! The tab of a widget: its bar and its frame.
//! Contract: `docs/contracts.md`, "Stage 22", "olivin (the app): the tab". Look: `docs/design.md`, "Widgets".

use gpui::{AnyElement, Context, Entity, Window, div, prelude::*};
use olivin_core::VaultPath;
use olivin_web_view::WidgetFrame;

use super::Workspace;

pub(super) struct WidgetTab {
    pub(super) frame: Entity<WidgetFrame>,
}

impl Workspace {
    pub(super) fn build_widget(&mut self, path: &VaultPath, window: &mut Window, cx: &mut Context<Self>) -> WidgetTab {
        WidgetTab { frame: self.widget_frame(path, olivin_widgets::DEFAULT_STATE, window, cx) }
    }

    pub(super) fn widget_document(&self, tab: &WidgetTab, _cx: &mut Context<Self>) -> AnyElement {
        div().size_full().child(tab.frame.clone()).into_any_element()
    }
}
