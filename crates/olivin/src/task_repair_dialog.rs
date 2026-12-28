//! The dialog that asks which repair of the active task note to write (X01): one row per choice the preview
//! offers, `enter` to take the selected one, `escape` to leave without writing anything.
//!
//! The dialog writes nothing itself. A confirmed row goes to `Workspace::confirm_task_repair`, which reads the note
//! again before it hands one edit to the open note or to the file, so a preview that went out of date is refused.
//! Behaviour: `docs/features/tasks.md`, X01.

use gpui::{
    App, Context, DismissEvent, EventEmitter, FocusHandle, Focusable, KeyDownEvent, WeakEntity, Window, div,
    prelude::*, px,
};
use olivin_core::VaultPath;
use olivin_task_view::TaskEvent;
use olivin_tasks::mdbase;

use super::task_mdbase_repair::Preview;
use crate::workspace::Workspace;

pub(super) struct RepairDialog {
    path: VaultPath,
    before: String,
    preview: Preview,
    selected: usize,
    workspace: WeakEntity<Workspace>,
    focus: FocusHandle,
}

impl EventEmitter<TaskEvent> for RepairDialog {}
impl EventEmitter<DismissEvent> for RepairDialog {}

impl Focusable for RepairDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl RepairDialog {
    pub(super) fn new(
        path: VaultPath,
        before: String,
        preview: Preview,
        workspace: WeakEntity<Workspace>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self { path, before, preview, selected: 0, workspace, focus: cx.focus_handle() }
    }

    /// What one choice is called in the dialog.
    fn label(choice: &mdbase::Repair) -> String {
        match choice {
            mdbase::Repair::Created(value) => format!("Add the created time {value}"),
            mdbase::Repair::Status(value) => format!("Set the status to {value}"),
        }
    }

    /// Take the row at `index`, when it is one of the choices.
    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.preview.choices().len() {
            self.selected = index;
            cx.notify();
        }
    }

    /// Hand the selected choice to the workspace, which checks the note again before it writes.
    fn confirm(&mut self, cx: &mut Context<Self>) {
        let Some(choice) = self.preview.choices().get(self.selected).cloned() else { return };
        let path = self.path.clone();
        let before = self.before.clone();
        let preview = self.preview.clone();
        let written = self
            .workspace
            .update(cx, |this, cx| this.confirm_task_repair(&path, &before, &preview, &choice, cx))
            .unwrap_or(false);
        if written {
            cx.emit(DismissEvent);
        }
    }
}

impl Render for RepairDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = olivin_ui::theme(cx);
        let choices = self.preview.choices().to_vec();
        let count = choices.len();
        let selected = self.selected.min(count.saturating_sub(1));
        self.selected = selected;
        let rows = choices.iter().enumerate().map(|(index, choice)| {
            div()
                .id(index)
                .p_1()
                .cursor_pointer()
                .when(index == selected, |row| row.bg(colors.surface_hover))
                .child(Self::label(choice))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.select(index, cx);
                    this.confirm(cx);
                }))
        });
        let path = self.path.to_string();
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .pt(px(80.))
            .track_focus(&self.focus)
            .occlude()
            .capture_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                match event.keystroke.key.as_str() {
                    "escape" => cx.emit(DismissEvent),
                    "enter" => this.confirm(cx),
                    "up" => this.selected = this.selected.saturating_sub(1),
                    "down" => this.selected = (this.selected + 1).min(count.saturating_sub(1)),
                    _ => return,
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .child(
                div()
                    .w(px(560.))
                    .h_auto()
                    .flex_none()
                    .bg(colors.background)
                    .text_color(colors.text)
                    .p_3()
                    .rounded_lg()
                    .child(div().pb_1().child("Repair this task note with one value"))
                    .child(div().pb_2().text_xs().text_color(colors.text_faint).child(path))
                    .children(rows)
                    .child(
                        div()
                            .pt_2()
                            .text_xs()
                            .text_color(colors.text_faint)
                            .child("Enter writes the selected value · Esc writes nothing"),
                    ),
            )
    }
}

#[cfg(test)]
#[path = "task_repair_dialog_tests.rs"]
mod task_repair_dialog_tests;
