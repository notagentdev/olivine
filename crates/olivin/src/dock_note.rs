//! The note beside the document: a note of the workspace, shown in the dock of the right side.
//! Contract: `docs/contracts.md`, "panels and docks".
//!
//! The note of the dock is never a copy: it is one of the tabs of the workspace, and the dock shows the editor of
//! that tab. Because the document only draws the active tab of a group, the note leaves the centre when it enters
//! the dock, and it comes back when the user asks for it. Save, autosave, renames and closing are the usual paths of
//! any tab.

use gpui::{AnyElement, Context, Div, Entity, Focusable, Window, div, prelude::*, px};
use olivin_editor::Editor;
use olivin_ui::{FONT_UI_SMALLER, IconName, theme};

use super::groups::GroupId;
use super::panels::Side;
use super::{HEADER_HEIGHT, TabKind, Target, Workspace};
use crate::{chrome_icon_button, named};

/// How much of the height the note takes when panels stand below it in the same dock.
const NOTE_SHARE: f32 = 0.5;

impl Workspace {
    /// Restore the exact tab without activating its editor or changing the focused group.
    pub(super) fn restore_docked_note(
        &mut self,
        group: GroupId,
        target: &Target,
        occurrence: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let index = self
            .tab_indexes(group)
            .filter(|index| self.tabs.get(*index).is_some_and(|tab| &tab.target == target))
            .nth(occurrence);
        let Some(index) = index else { return };
        if !self.load_tab(index, window, cx) {
            return;
        }
        let Some(TabKind::Note(view)) = self.tabs.get(index).map(|tab| &tab.kind) else { return };
        let view = view.clone();
        let local = self.tab_indexes(group).position(|candidate| candidate == index);
        if self.groups.active(group) == local {
            let sibling = self.tab_indexes(group).find(|other| *other != index && self.tab_available(*other));
            if let Some(sibling) = sibling {
                let local = self.tab_indexes(group).position(|candidate| candidate == sibling);
                self.groups.set_active(group, local);
            } else {
                let local = self.tab_indexes(group).count();
                self.tabs.push(super::Tab { kind: TabKind::Empty, ..super::Tab::new(group, Target::Empty) });
                self.groups.set_active(group, Some(local));
                self.dock_note_empty = Some(group);
            }
        }
        self.dock_note = Some(view);
    }

    /// Puts the note of the document beside it, in the dock of the right side.
    pub(super) fn dock_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let note = self.panel_note_index().and_then(|index| {
            let tab = self.tabs.get(index)?;
            let TabKind::Note(view) = &tab.kind else { return None };
            Some((index, tab.group, view.clone()))
        });
        let Some((index, group, view)) = note else {
            self.report("There is no note to put beside the document", cx);
            return;
        };
        if self.is_docked_note(&view) {
            self.dock_note_in_centre(window, cx);
            return;
        }
        // The note leaves the centre, so that no editor is drawn twice: a sibling takes its place, or a new tab.
        let sibling = self.tab_indexes(group).find(|other| *other != index && self.tab_available(*other));
        match sibling {
            Some(sibling) => self.activate(sibling, window, cx),
            None => {
                let reused = self.index_in_group(group, &Target::Empty).is_some();
                self.new_tab(group, window, cx);
                if !reused {
                    self.dock_note_empty = Some(group);
                }
            }
        }
        self.dock_note = Some(view.clone());
        self.links_shown = true;
        self.panels_changed(cx);
        window.focus(&view.focus_handle(cx));
    }

    /// Whether this editor is the note of the dock.
    pub(super) fn is_docked_note(&self, view: &Entity<Editor>) -> bool {
        self.dock_note.as_ref().is_some_and(|docked| docked == view)
    }

    /// Whether the tab at `index` is the note of the dock.
    pub(super) fn is_docked_index(&self, index: usize) -> bool {
        let Some(docked) = self.dock_note.as_ref() else { return false };
        self.tabs.get(index).is_some_and(|tab| matches!(&tab.kind, TabKind::Note(view) if view == docked))
    }

    /// Where in `tabs` the note of the dock is.
    pub(super) fn docked_note_index(&self) -> Option<usize> {
        let docked = self.dock_note.as_ref()?;
        self.tabs.iter().position(|tab| matches!(&tab.kind, TabKind::Note(view) if view == docked))
    }

    /// Forgets the dock, without closing tabs: the note the dock showed keeps standing where it is.
    pub(super) fn release_dock(&mut self) {
        self.dock_note = None;
        self.dock_note_empty = None;
    }

    /// The height the note takes in the dock of `side`, zero when no note is there.
    pub(super) fn note_dock_height(&self, side: Side, window: &Window) -> f32 {
        if side != Side::Right || self.docked_note_index().is_none() {
            return 0.;
        }
        let total = super::groups::centre_height(window);
        // A dock that shows no panel gives all of its height to the note.
        if self.links_shown && self.dock_top(side).is_some() { (total * NOTE_SHARE).min(total) } else { total }
    }

    /// The row the note takes in the dock, when the dock of `side` should show one.
    pub(super) fn note_dock_row(&self, side: Side, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let height = self.note_dock_height(side, window);
        if height <= 0. {
            return None;
        }
        let index = self.docked_note_index()?;
        let tab = self.tabs.get(index)?;
        let TabKind::Note(view) = &tab.kind else { return None };
        let theme = theme(cx).clone();
        // Read from the tab every frame, so the rename of a note moves the title of the dock with it.
        let title: String = super::crumbs(&tab.target).into_iter().map(|(_, part)| part).collect();
        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .flex_none()
            .h(px(HEADER_HEIGHT))
            .pl(px(12.))
            .pr(px(6.))
            .gap_1()
            .border_b_1()
            .border_color(theme.border)
            .text_size(FONT_UI_SMALLER)
            .text_color(theme.text_muted)
            .child(named(div().flex_1().min_w(px(0.)).truncate().child(title), "dock-note-title"))
            .child(
                chrome_icon_button("dock-note-centre", IconName::ScreenFull, &theme, theme.text_muted, theme.text)
                    .tooltip(olivin_ui::tooltip("Show the note in the document"))
                    .on_click(cx.listener(|this, _, window, cx| this.dock_note_in_centre(window, cx))),
            )
            .child(
                chrome_icon_button("dock-note-close", IconName::Close, &theme, theme.text_muted, theme.text)
                    .tooltip(olivin_ui::tooltip("Close the note dock"))
                    .on_click(cx.listener(|this, _, window, cx| this.close_dock_note(window, cx))),
            );
        let body = named(div().flex_1().min_h(px(0.)).overflow_hidden().child(view.clone()), "dock-note-body");
        let row: Div = div()
            .flex()
            .flex_col()
            .flex_none()
            .h(px(height))
            .w_full()
            .overflow_hidden()
            .border_b_1()
            .border_color(theme.border)
            .child(header)
            .child(body);
        Some(named(row, "dock-note").into_any_element())
    }

    /// Shows the note of the dock in the document again, and empties the dock.
    pub(super) fn dock_note_in_centre(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.docked_note_index() else {
            self.close_dock_note(window, cx);
            return;
        };
        let placeholder = self.dock_note_empty;
        self.activate(index, window, cx);
        self.release_dock();
        if let Some(group) = placeholder {
            self.close_empty_tab(group, window, cx);
        }
        self.layout_changed(cx);
        cx.notify();
    }

    /// Empties the dock; the note it showed keeps its tab.
    pub(super) fn close_dock_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dock_note.is_none() {
            return;
        }
        let placeholder = self.dock_note_empty;
        self.release_dock();
        if let Some(group) = placeholder {
            self.close_empty_tab(group, window, cx);
        }
        self.layout_changed(cx);
        cx.notify();
    }

    /// The dock empties when the tab of its note is closed, or when the user showed that note in the document.
    pub(super) fn forget_missing_dock_note(&mut self) {
        let Some(docked) = self.dock_note.as_ref().map(|view| view.entity_id()) else { return };
        let found =
            self.tabs.iter().position(|tab| matches!(&tab.kind, TabKind::Note(view) if view.entity_id() == docked));
        let shown = found.is_some_and(|index| self.tabs.get(index).is_some_and(|tab| self.tab_is_shown(index, tab)));
        if found.is_none() || shown {
            self.release_dock();
        }
    }

    /// Closes the empty tab that took the place of the note in the centre, when one was made.
    fn close_empty_tab(&mut self, group: GroupId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.index_in_group(group, &Target::Empty) else { return };
        self.close(index, window, cx);
    }
}

#[cfg(test)]
impl Workspace {
    pub(crate) fn dock_row_for_test(&self, window: &Window, cx: &mut Context<Self>) -> bool {
        self.note_dock_row(Side::Right, window, cx).is_some()
    }

    /// The path of the note of the dock, as the user reads it.
    pub(crate) fn dock_note_for_test(&self) -> Option<String> {
        let tab = self.tabs.get(self.docked_note_index()?)?;
        Some(super::crumbs(&tab.target).into_iter().map(|(_, part)| part).collect())
    }

    /// The editor the dock draws: the same entity as the tab of the note, never a copy.
    pub(crate) fn dock_note_view_for_test(&self) -> Option<Entity<Editor>> {
        let tab = self.tabs.get(self.docked_note_index()?)?;
        match &tab.kind {
            TabKind::Note(view) => Some(view.clone()),
            _ => None,
        }
    }

    /// The note the panels beside the dock describe.
    pub(crate) fn panel_note_for_test(&self) -> Option<String> {
        self.panel_note().and_then(|tab| tab.path()).map(|path| path.as_str().to_string())
    }
}
