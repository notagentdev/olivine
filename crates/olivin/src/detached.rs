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
//!
//! Crossing windows, that is dragging a tab from the main window onto a detached one, needs an operating system
//! drop target that gpui does not offer: a release outside the window only detaches.

use gpui::{
    AnyElement, AnyWindowHandle, App, Context, Entity, EntityId, IntoElement, Render, Subscription, Window,
    WindowDecorations, WindowOptions, div, prelude::*,
};
use olivin_ui::theme;

use super::groups::GroupId;
use super::{TabKind, Target, Workspace, active_after_close};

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
    workspace: Entity<Workspace>,
    parent: AnyWindowHandle,
    id: usize,
    /// Held so that closing the window tells the workspace to take the tab back.
    _release: Subscription,
}

fn parent_owns_workspace(parent: AnyWindowHandle, workspace: EntityId, cx: &App) -> bool {
    parent
        .downcast::<crate::root::Root>()
        .and_then(|handle| handle.read(cx).ok())
        .and_then(crate::root::Root::workspace)
        .is_some_and(|owned| owned.entity_id() == workspace)
}

impl DetachedWindow {
    fn new(
        workspace: Entity<Workspace>,
        parent: AnyWindowHandle,
        id: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let workspace_id = workspace.entity_id();
        cx.observe(&workspace, |_, _, cx| cx.notify()).detach();
        let editor = workspace
            .read(cx)
            .tabs
            .iter()
            .find(|tab| tab.detached == Some(id))
            .and_then(|tab| if let TabKind::Note(editor) = &tab.kind { Some(editor.clone()) } else { None });
        if let Some(editor) = editor {
            workspace.update(cx, |_, cx| {
                cx.subscribe_in(&editor, window, move |workspace, editor, event, window, cx| {
                    if !parent_owns_workspace(parent, workspace_id, cx) {
                        workspace.editor_event(editor, event, window, cx);
                    }
                })
                .detach();
            });
        }
        let held = workspace.downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            if parent_owns_workspace(parent, workspace_id, cx) {
                return true;
            }
            held.update(cx, |workspace, cx| {
                let Some(index) = workspace.tabs.iter().position(|tab| tab.detached == Some(id)) else { return true };
                match workspace.try_save(index, cx) {
                    Ok(()) => workspace.conflict_element(window, cx).is_none(),
                    Err(error) => {
                        workspace.report(error, cx);
                        false
                    }
                }
            })
            .unwrap_or(true)
        });
        let release = cx.on_release(move |this: &mut Self, cx: &mut App| {
            if parent_owns_workspace(this.parent, this.workspace.entity_id(), cx) {
                this.workspace.update(cx, |workspace, cx| {
                    workspace.detached.back(this.id);
                    cx.notify();
                });
            }
        });
        Self { workspace, parent, id, _release: release }
    }
}

impl Render for DetachedWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let id = self.id;
        let (document, conflict, status) = self.workspace.update(cx, |workspace, cx| {
            (
                workspace.detached_document(id, window, cx),
                workspace.conflict_element(window, cx),
                workspace.status.clone(),
            )
        });
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(theme(cx).background)
            .children(document)
            .children(status)
            .children(conflict)
    }
}

/// Opens the window of tab `id`, after the frame that moved the tab out of its group: the first draw of the
/// window renders the workspace, which is busy until that frame ends.
fn open_detached(workspace: Entity<Workspace>, parent: AnyWindowHandle, id: usize, title: String, cx: &mut App) {
    cx.defer(move |cx: &mut App| {
        let file = workspace.read(cx).settings.as_ref().map(|(file, _)| file.with_file_name("detached-window.json"));
        let options = WindowOptions {
            titlebar: Some(gpui::TitlebarOptions { title: Some(title.into()), ..Default::default() }),
            window_decorations: Some(WindowDecorations::Server),
            app_id: Some(crate::root::APP_ID.to_owned()),
            ..crate::window_placement::options(file.as_deref(), (900, 700), cx)
        };
        let held = workspace.clone();
        let opened = cx.open_window(options, move |window, cx| {
            cx.new(|cx| {
                if let Some(file) = file {
                    crate::window_placement::watch(file, window, cx);
                }
                DetachedWindow::new(held, parent, id, window, cx)
            })
        });
        if let Err(error) = opened {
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
        open_detached(cx.entity(), window.window_handle(), id, title, cx);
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
