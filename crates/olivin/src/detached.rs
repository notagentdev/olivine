//! A tab moved into a window of its own. Contract: `docs/contracts.md`.
//!
//! The tab stays in the workspace's list of tabs: it keeps its view, its text and its save state, which stay
//! live while the tab is away. Only its group changes, to `GroupId::DETACHED`, so that the strips, the layout
//! and the tab list of the workspace leave it out, while closing the window still writes it.
//!
//! The tab comes back to the group and the place it left when its window closes, and a tab dragged out of the
//! window is detached as well (`tab_drag.rs`). What a detached window does not have:
//!
//! - the editing toolbar and the context menu of a note: both read the width of a group and focus it;
//! - strips, so there is no second tab in it, and no drag from it to another window;
//! - a page to draw once the main window is gone: the workspace of the app dies with the root of that window,
//!   and the detached window shows an empty page.
//!
//! Crossing windows, that is dragging a tab from the main window onto a detached one, needs an operating system
//! drop target that gpui does not offer: a release outside the window only detaches.

use gpui::{
    AnyElement, App, Bounds, Context, IntoElement, Render, Subscription, WeakEntity, Window, WindowBounds,
    WindowDecorations, WindowOptions, div, prelude::*, px, size,
};
use olivin_ui::theme;

use super::groups::GroupId;
use super::{Target, Workspace, active_after_close};

/// The tabs of the workspace that are shown in a window of their own.
#[derive(Default)]
pub(super) struct DetachedTabs {
    open: Vec<Detached>,
    returning: Vec<usize>,
    next_id: usize,
}

/// A tab that left its group for a window of its own, and where that group takes it back.
struct Detached {
    id: usize,
    group: GroupId,
    place: usize,
}

impl DetachedTabs {
    /// Takes the tab out of `group`, from `place`, and answers the id of its window.
    fn push(&mut self, group: GroupId, place: usize) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        self.open.push(Detached { id, group, place });
        id
    }

    fn take(&mut self, id: usize) -> Option<Detached> {
        let at = self.open.iter().position(|detached| detached.id == id)?;
        Some(self.open.remove(at))
    }

    /// The window of tab `id` is gone: the tab goes back to the workspace on its next frame.
    fn back(&mut self, id: usize) {
        if self.open.iter().any(|entry| entry.id == id) && !self.returning.contains(&id) {
            self.returning.push(id);
        }
    }

    /// The tabs whose window closed, each one once.
    pub(super) fn returning(&mut self) -> Vec<usize> {
        std::mem::take(&mut self.returning)
    }

    #[cfg(test)]
    pub(super) fn count(&self) -> usize {
        self.open.len()
    }
}

/// The window one detached tab is shown in.
pub(super) struct DetachedWindow {
    workspace: WeakEntity<Workspace>,
    id: usize,
    /// Held so that closing the window tells the workspace to take the tab back.
    _release: Subscription,
}

impl DetachedWindow {
    fn new(workspace: WeakEntity<Workspace>, id: usize, cx: &mut Context<Self>) -> Self {
        let release = cx.on_release(move |this: &mut Self, cx: &mut App| {
            if let Some(workspace) = this.workspace.upgrade() {
                workspace.update(cx, |workspace, cx| {
                    workspace.detached.back(this.id);
                    cx.notify();
                });
            }
        });
        Self { workspace, id, _release: release }
    }
}

impl Render for DetachedWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let id = self.id;
        let document = self
            .workspace
            .upgrade()
            .and_then(|workspace| workspace.update(cx, |workspace, cx| workspace.detached_document(id, window, cx)));
        div().size_full().flex().flex_col().overflow_hidden().bg(theme(cx).background).children(document)
    }
}

/// Opens the window of tab `id`, after the frame that moved the tab out of its group: the first draw of the
/// window renders the workspace, which is busy until that frame ends.
fn open_detached(workspace: WeakEntity<Workspace>, id: usize, title: String, cx: &mut App) {
    cx.defer(move |cx: &mut App| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(900.), px(700.)), cx))),
            titlebar: Some(gpui::TitlebarOptions { title: Some(title.into()), ..Default::default() }),
            window_decorations: Some(WindowDecorations::Server),
            app_id: Some(crate::root::APP_ID.to_owned()),
            ..Default::default()
        };
        let held = workspace.clone();
        let opened = cx.open_window(options, move |_, cx| cx.new(|cx| DetachedWindow::new(held, id, cx)));
        if let Err(error) = opened
            && let Some(workspace) = workspace.upgrade()
        {
            // The tab goes back to its group on the next frame, as it does when its window is closed.
            workspace.update(cx, |workspace, cx| {
                workspace.detached.back(id);
                workspace.report(format!("a tab cannot open a window of its own: {error}"), cx);
            });
        }
    });
}

impl Workspace {
    /// Moves the tab at `index` into a window of its own: it leaves its group and keeps everything else.
    pub(super) fn detach_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(index) else { return };
        if tab.detached.is_some() || tab.parked() || matches!(tab.target, Target::Empty | Target::Panel(_)) {
            return;
        }
        let group = tab.group;
        let Some(place) = self.tab_indexes(group).position(|candidate| candidate == index) else { return };
        let len = self.tab_indexes(group).count();
        let title = tab.title();
        let was_active = self.active == Some(index);
        let id = self.detached.push(group, place);
        if let Some(tab) = self.tabs.get_mut(index) {
            tab.detached = Some(id);
            tab.group = GroupId::DETACHED;
        }
        self.forget_tab_menu(group);
        let active = active_after_close(len, self.groups.active(group), place);
        self.groups.set_active(group, active);
        if active.is_none() {
            self.groups.remove_empty(group);
        }
        if was_active {
            self.update_active(window, cx);
        } else {
            self.load_shown_tabs(window, cx);
            self.sync_active_index();
            self.refresh(cx);
        }
        self.layout_changed(cx);
        open_detached(cx.entity().downgrade(), id, title, cx);
    }

    /// Moves the tab the workspace shows into a window of its own.
    pub(super) fn detach_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.active {
            self.detach_tab(index, window, cx);
        }
    }

    /// The document of the tab detached into window `id`, for that window to draw.
    pub(super) fn detached_document(&self, id: usize, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let index = self.tabs.iter().position(|tab| tab.detached == Some(id))?;
        self.tab_document(index, window, cx)
    }

    /// Takes back the tabs whose window closed: each one at the place it left.
    pub(super) fn return_detached_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for id in self.detached.returning() {
            self.return_tab(id, window, cx);
        }
    }

    fn return_tab(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(detached) = self.detached.take(id) else { return };
        let Some(index) = self.tabs.iter().position(|tab| tab.detached == Some(id)) else { return };
        let group = if self.groups.has(detached.group) { detached.group } else { self.groups.focused() };
        let place = detached.place.min(self.tab_indexes(group).count());
        if let Some(tab) = self.tabs.get_mut(index) {
            tab.detached = None;
        }
        self.move_tab_into(index, group, place, window, cx);
    }
}
