//! The question a window asks before it closes (or the app quits) with text that could not be saved.

use gpui::{Context, Div, EventEmitter, FocusHandle, IntoElement, Render, Stateful, Window, div, prelude::*, px};
use olivin_ui::{FONT_UI_MEDIUM, FONT_UI_SMALL, FONT_UI_SMALLER, RADIUS_L, RADIUS_S, Theme, theme};

use super::{Workspace, WorkspaceEvent};
use crate::modal;
use crate::named;
use crate::switcher::{DismissSwitcher, OpenMarked, SelectNext, SelectPrevious};

const ROWS: [&str; 2] = ["Cancel", "Close without saving"];

pub(super) enum CloseEvent {
    Cancel,
    Discard,
}

/// Names the first file that cannot be saved, why, and how many more there are. "Cancel" is
/// the row it starts on.
pub(super) struct CloseQuestion {
    reason: String,
    more: usize,
    quit: bool,
    pub(super) focus: FocusHandle,
    marked: usize,
}

impl EventEmitter<CloseEvent> for CloseQuestion {}

impl Workspace {
    /// Writes every unsaved tab; whether the window may close now. When text is still unsaved,
    /// the window comes to the front and asks, and the answer is no.
    pub(crate) fn may_close(&mut self, quit: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.save_before_leaving(cx) {
            return true;
        }
        // A second try of each tab still unsaved says why it fails.
        let reasons: Vec<String> =
            self.dirty_documents().into_iter().filter_map(|index| self.try_save(index, cx).err()).collect();
        let mut reasons = reasons.into_iter();
        // Without a failing tab it is an edited passage of a note without one: its save reported why.
        let reason =
            reasons.next().or_else(|| self.status.clone()).unwrap_or_else(|| "An edited passage is not saved".into());
        let more = reasons.count();
        self.dismiss_modal(window, cx);
        let question = cx.new(|cx| CloseQuestion { reason, more, quit, focus: cx.focus_handle(), marked: 0 });
        cx.subscribe_in(&question, window, |this, _, event: &CloseEvent, window, cx| {
            let quit = this.close_question.as_ref().is_some_and(|question| question.read(cx).quit);
            this.dismiss_modal(window, cx);
            if let CloseEvent::Discard = event {
                cx.emit(WorkspaceEvent::CloseWithoutSaving { quit });
            }
        })
        .detach();
        window.focus(&question.read(cx).focus);
        window.activate_window();
        self.close_question = Some(question);
        cx.notify();
        false
    }
}

impl CloseQuestion {
    fn question(&self) -> &'static str {
        if self.quit { "Quit without saving?" } else { "Close the window without saving?" }
    }

    fn detail(&self) -> String {
        match self.more {
            0 => self.reason.clone(),
            1 => format!("{}, and 1 more file is not saved", self.reason),
            more => format!("{}, and {more} more files are not saved", self.reason),
        }
    }

    fn pick(&mut self, index: usize, cx: &mut Context<Self>) {
        self.marked = index;
        cx.notify();
        cx.emit(if index == 0 { CloseEvent::Cancel } else { CloseEvent::Discard });
    }

    fn row(&self, index: usize, colors: &Theme) -> Stateful<Div> {
        let hover = colors.surface_hover;
        named(div().h(px(32.)).px(px(8.)).flex().items_center().rounded(RADIUS_S).cursor_pointer(), {
            format!("close-question-row-{index}")
        })
        .when(index == self.marked, |row| row.bg(hover))
        .hover(move |style| style.bg(hover))
        .child(ROWS.get(index).copied().unwrap_or_default())
    }
}

impl Render for CloseQuestion {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme(cx).clone();
        let width = f32::from(window.viewport_size().width - px(32.)).min(modal::WIDTH);
        let entity = cx.entity();
        let rows = (0..ROWS.len()).map(|index| {
            let entity = entity.clone();
            self.row(index, &colors)
                .on_click(move |_, _, cx| entity.update(cx, |question, cx| question.pick(index, cx)))
        });
        named(div().flex().flex_col().w(px(width)).overflow_hidden(), "close-question")
            .track_focus(&self.focus)
            .key_context(crate::switcher::CONTEXT)
            .bg(colors.background)
            .text_color(colors.text)
            .text_size(FONT_UI_SMALL)
            .border_1()
            .border_color(colors.border)
            .rounded(RADIUS_L)
            .child(div().px(px(12.)).pt_2().text_size(FONT_UI_MEDIUM).child(self.question()))
            .child(named(
                div().px(px(12.)).py_1().text_color(colors.text_muted).child(self.detail()),
                "close-question-detail",
            ))
            .child(div().px(px(8.)).pb_1().children(rows))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .h(px(32.))
                    .px(px(12.))
                    .text_size(FONT_UI_SMALLER)
                    .text_color(colors.text_faint)
                    .children(["↑↓ to move", "↵ to choose", "esc to cancel"]),
            )
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| {
                this.marked = (this.marked + 1) % ROWS.len();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| {
                this.marked = (this.marked + ROWS.len() - 1) % ROWS.len();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &OpenMarked, _, cx| this.pick(this.marked, cx)))
            .on_action(cx.listener(|_, _: &DismissSwitcher, _, cx| cx.emit(CloseEvent::Cancel)))
    }
}

#[cfg(test)]
impl Workspace {
    /// The question a close asks, its detail, and the row it marks.
    pub(crate) fn close_question_for_test(&self, cx: &gpui::App) -> Option<(&'static str, String, usize)> {
        let question = self.close_question.as_ref()?.read(cx);
        Some((question.question(), question.detail(), question.marked))
    }
}
