//! One dialog for every question of Git: a discard to confirm, a password, the name of a branch, the list of branches.
//! The look and the keys of `close_question.rs`.

use gpui::{
    Context, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Render, SharedString, Window, div, prelude::*,
    px,
};
use olivin_editor::Editor;
use olivin_ui::{FONT_UI_MEDIUM, FONT_UI_SMALL, FONT_UI_SMALLER, RADIUS_L, RADIUS_S, theme};

use crate::{modal, named};

/// What the user did in the dialog.
pub(crate) enum DialogEvent {
    /// A button at the foot: its index, the text of the field and the state of "Remember".
    Button {
        index: usize,
        text: String,
        remember: bool,
    },
    /// A button of a row: the row and the button.
    Row {
        row: usize,
        button: usize,
    },
    Cancel,
}

/// A row of the list: its text and the labels of its buttons.
pub(crate) struct Row {
    pub label: String,
    pub detail: String,
    pub buttons: Vec<&'static str>,
}

pub(crate) struct GitDialog {
    title: String,
    detail: String,
    field: Option<Entity<Editor>>,
    /// `Some` shows the box "Remember".
    remember: Option<bool>,
    rows: Vec<Row>,
    buttons: Vec<&'static str>,
    pub(crate) focus: FocusHandle,
}

impl EventEmitter<DialogEvent> for GitDialog {}

impl GitDialog {
    pub(crate) fn new(title: impl Into<String>, buttons: Vec<&'static str>, cx: &mut Context<Self>) -> Self {
        Self {
            title: title.into(),
            detail: String::new(),
            field: None,
            remember: None,
            rows: Vec::new(),
            buttons,
            focus: cx.focus_handle(),
        }
    }

    pub(crate) fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }

    #[cfg(test)]
    pub(crate) fn detail_for_test(&self) -> &str {
        &self.detail
    }

    /// A field for text; `secret` hides what is typed.
    pub(crate) fn field(mut self, text: String, secret: bool, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| {
            let mut editor = if secret { Editor::password("", cx) } else { Editor::single_line(text, "", cx) };
            editor.select_all(cx);
            editor
        });
        self.focus = field.read(cx).focus_handle(cx);
        self.field = Some(field);
        self
    }

    pub(crate) fn remember(mut self) -> Self {
        self.remember = Some(false);
        self
    }

    pub(crate) fn rows(mut self, rows: Vec<Row>) -> Self {
        self.rows = rows;
        self
    }

    fn text(&self, cx: &Context<Self>) -> String {
        self.field.as_ref().map(|field| field.read(cx).text().to_owned()).unwrap_or_default()
    }

    fn press(&mut self, index: usize, cx: &mut Context<Self>) {
        let text = self.text(cx);
        cx.emit(DialogEvent::Button { index, text, remember: self.remember.unwrap_or(false) });
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            // The last button is the one that does it.
            "enter" => self.press(self.buttons.len().saturating_sub(1), cx),
            "escape" => cx.emit(DialogEvent::Cancel),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for GitDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme(cx).clone();
        let width = f32::from(window.viewport_size().width - px(32.)).min(modal::WIDTH);
        let button = |id: String, label: &'static str| {
            named(div(), id)
                .px_2()
                .py_1()
                .rounded(RADIUS_S)
                .bg(colors.control)
                .cursor_pointer()
                .hover(|style| style.bg(colors.control_hover))
                .child(label)
        };
        let rows = self.rows.iter().enumerate().map(|(row, item)| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .py_1()
                .child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .child(named(div().truncate(), format!("git-dialog-row-{row}")).child(item.label.clone()))
                        .when(!item.detail.is_empty(), |cell| {
                            cell.child(
                                div()
                                    .truncate()
                                    .text_size(FONT_UI_SMALLER)
                                    .text_color(colors.text_faint)
                                    .child(item.detail.clone()),
                            )
                        }),
                )
                .children(item.buttons.iter().enumerate().map(|(index, label)| {
                    button(format!("git-dialog-row-{row}-{label}"), label)
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(DialogEvent::Row { row, button: index })))
                }))
        });
        let remember = self.remember.map(|on| {
            named(div(), "git-dialog-remember")
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .child(
                    div()
                        .size(px(14.))
                        .rounded(RADIUS_S)
                        .border_1()
                        .border_color(colors.border)
                        .when(on, |tick| tick.bg(colors.accent)),
                )
                .child("Remember")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.remember = this.remember.map(|on| !on);
                    cx.notify();
                }))
        });
        named(div().flex().flex_col().w(px(width)).overflow_hidden(), "git-dialog")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key_down))
            .bg(colors.background)
            .text_color(colors.text)
            .text_size(FONT_UI_SMALL)
            .border_1()
            .border_color(colors.border)
            .rounded(RADIUS_L)
            .p(px(12.))
            .gap_2()
            .child(named(div().text_size(FONT_UI_MEDIUM), "git-dialog-title").child(self.title.clone()))
            .when(!self.detail.is_empty(), |dialog| {
                dialog.child(
                    named(div().text_color(colors.text_muted), "git-dialog-detail")
                        .child(SharedString::from(self.detail.clone())),
                )
            })
            .when(!self.rows.is_empty(), |dialog| {
                dialog.child(
                    named(div(), "git-dialog-rows")
                        .max_h(px(360.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .children(rows),
                )
            })
            .children(self.field.clone().map(|field| {
                named(div(), "git-dialog-field")
                    .px_2()
                    .py_1()
                    .rounded(RADIUS_S)
                    .border_1()
                    .border_color(colors.border)
                    .child(field)
            }))
            .children(remember)
            .child(div().flex().justify_end().gap_2().children(self.buttons.iter().enumerate().map(
                |(index, label)| {
                    button(format!("git-dialog-{label}"), label)
                        .on_click(cx.listener(move |this, _, _, cx| this.press(index, cx)))
                },
            )))
    }
}
