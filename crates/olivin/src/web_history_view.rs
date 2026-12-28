//! The web history: the pages the viewer has shown, by day, and a field to find one of them.
//! Contract: `docs/contracts.md`, "Stage 26: the web viewer", history.

use gpui::{
    App, Context, Div, EventEmitter, FocusHandle, Focusable, IntoElement, KeyDownEvent, Render, SharedString, Stateful,
    Window, div, prelude::*,
};
use olivin_ui::Theme;

use crate::modal::{self, Modal, ModalChrome};
use crate::switcher::DismissSwitcher;

use crate::web_history::{self, Page};

/// What the dialog tells the workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum HistoryEvent {
    /// The text in the field changed, and so did the rows wanted.
    Query(String),
    /// A row was chosen: show that page.
    Open(Page),
    /// Forget the marked visit.
    Remove(Page),
    /// Forget every visit.
    Clear,
    /// A day's name was clicked: nothing happens.
    Nothing,
    /// The user left the history.
    Dismiss,
}

/// A row: the name of a day, or one visit of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    Day(String),
    Page(Page),
}

/// The rows `query` finds, by day, newest day first.
pub(crate) fn rows(pages: &[Page], query: &str, now: i64) -> Vec<Row> {
    let mut rows = Vec::new();
    for day in web_history::by_day(&web_history::matching(pages, query), now) {
        rows.push(Row::Day(day.label));
        rows.extend(day.pages.into_iter().map(Row::Page));
    }
    rows
}

fn choose(row: &Row) -> HistoryEvent {
    match row {
        Row::Page(page) => HistoryEvent::Open(page.clone()),
        Row::Day(_) => HistoryEvent::Nothing,
    }
}

fn content(line: Stateful<Div>, row: &Row, colors: &Theme) -> Stateful<Div> {
    match row {
        Row::Day(label) => {
            line.child(div().flex_shrink_0().text_color(colors.text_muted).child(SharedString::from(label.clone())))
        }
        Row::Page(page) => line.child(modal::title(&[(page.name().to_owned(), false)], colors)).child(
            div().flex_shrink_0().text_color(colors.text_faint).child(SharedString::from(web_history::clock(page.at))),
        ),
    }
}

pub(crate) struct WebHistoryView {
    modal: Modal<Row>,
}

impl EventEmitter<HistoryEvent> for WebHistoryView {}

impl Focusable for WebHistoryView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.modal.focus_handle(cx)
    }
}

impl WebHistoryView {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        Self { modal: Modal::new("Search the web history…", HistoryEvent::Query, cx) }
    }

    pub(crate) fn focus_handle_in(&self, cx: &App) -> FocusHandle {
        self.modal.focus_handle(cx)
    }

    /// The rows the field of the dialog asks for, over `pages`.
    pub(crate) fn set_pages(&mut self, pages: &[Page], now: i64, cx: &mut Context<Self>) {
        let query = self.modal.query(cx);
        self.modal.set_rows(rows(pages, &query, now), cx);
    }

    fn marked_page(&self) -> Option<Page> {
        match self.modal.selected()? {
            Row::Page(page) => Some(page.clone()),
            Row::Day(_) => None,
        }
    }

    /// `secondary-backspace` forgets the marked visit, with `shift` every one of them.
    fn forget(&mut self, all: bool, cx: &mut Context<Self>) {
        if all {
            cx.emit(HistoryEvent::Clear);
        } else if let Some(page) = self.marked_page() {
            cx.emit(HistoryEvent::Remove(page));
        }
    }
}

/// What the footer of the dialog says.
fn chrome() -> ModalChrome {
    let delete = key_chips("secondary-backspace");
    let clear = key_chips("secondary-shift-backspace");
    ModalChrome {
        name: "web-history",
        footer: vec![
            "↑↓ to move".to_owned(),
            "↵ to open".to_owned(),
            format!("{delete} to forget"),
            format!("{clear} to forget all"),
            "esc to close".to_owned(),
        ],
        question: None,
    }
}

/// The name of a key combination as the system shows it, `⌘⌫` on a Mac.
fn key_chips(keystroke: &str) -> String {
    let chips = crate::palette::key_chips(keystroke).join(if cfg!(target_os = "macos") { "" } else { "+" });
    if chips.is_empty() { keystroke.to_owned() } else { chips }
}

impl Render for WebHistoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.modal.first_query(HistoryEvent::Query, cx);
        self.modal
            .render_with(chrome(), choose, content, window, cx)
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let modifiers = event.keystroke.modifiers;
                if modifiers.secondary() && event.keystroke.key == "backspace" {
                    cx.stop_propagation();
                    this.forget(modifiers.shift, cx);
                }
            }))
            .on_action(cx.listener(|_, _: &DismissSwitcher, _, cx| cx.emit(HistoryEvent::Dismiss)))
    }
}

#[cfg(test)]
#[path = "web_history_view_tests.rs"]
mod web_history_view_tests;
