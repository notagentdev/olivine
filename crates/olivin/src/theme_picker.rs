//! The theme picker: every theme with a filter, shown as you move down the
//! list and kept with enter. Leaving any other way puts back the theme that was
//! on screen: the workspace asks `origin` when it closes the picker.
//!
//! It changes nothing itself: it says what to show and the workspace decides,
//! so a preview costs no setting and no file.

use gpui::{
    App, Context, Div, EventEmitter, FocusHandle, Focusable, IntoElement, Render, Stateful, Window, prelude::*,
};
use olivin_ui::{Theme, ThemeMode, theme_catalog};

use crate::modal::{self, Modal};
use crate::switcher::{DismissSwitcher, OpenMarked, SelectNext, SelectPrevious};

/// Where the picker is in the screen, for tests and the workspace.
const NAME: &str = "theme-picker";

/// One row: a theme, with the letters the filter matched.
pub struct ThemeRow {
    /// What the row says: `System`, `dracula`, `my-theme`.
    pub title: String,
    /// What Settings and the settings file call it.
    pub mode: ThemeMode,
    /// The offsets of `title` the filter matched.
    pub positions: Vec<usize>,
}

/// What the picker tells the workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThemePickerEvent {
    /// The text of the filter changed.
    Query(String),
    /// Show this theme while the list moves.
    Preview(ThemeMode),
    /// Keep this theme: it is the setting now.
    Keep(ThemeMode),
    /// Leave without a keeping: the workspace puts back the theme it had.
    Dismiss,
}

pub struct ThemePicker {
    modal: Modal<ThemeRow>,
    /// The theme to go back to on escape.
    origin: ThemeMode,
}

impl EventEmitter<ThemePickerEvent> for ThemePicker {}

impl Focusable for ThemePicker {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.modal.focus_handle(cx)
    }
}

impl ThemePicker {
    /// A picker that goes back to `origin` when it is left without a choice.
    /// Filled with every theme at once: the workspace only replaces the rows
    /// when the filter changes.
    pub fn new(origin: ThemeMode, cx: &mut Context<Self>) -> Self {
        let mut picker = Self { modal: Modal::new("Change theme…", ThemePickerEvent::Query, cx), origin };
        let all = rows("", cx);
        picker.set_rows(all, cx);
        picker
    }

    pub fn set_rows(&mut self, rows: Vec<ThemeRow>, cx: &mut Context<Self>) {
        self.modal.set_rows(rows, cx);
    }

    /// The theme to put back when this leaves the screen without a choice.
    pub fn origin(&self) -> ThemeMode {
        self.origin.clone()
    }

    /// Moves the mark and previews what it lands on.
    fn move_by(&mut self, next: bool, cx: &mut Context<Self>) {
        self.modal.navigate(next, cx);
        if let Some(row) = self.modal.selected() {
            cx.emit(ThemePickerEvent::Preview(row.mode.clone()));
        }
    }

    #[cfg(test)]
    pub(crate) fn rows_for_test(&self) -> &[ThemeRow] {
        self.modal.rows()
    }
}

impl Render for ThemePicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.modal.first_query(ThemePickerEvent::Query, cx);
        self.modal
            .render(NAME, "↵ to keep", keep, content, window, cx)
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.move_by(true, cx)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.move_by(false, cx)))
            .on_action(cx.listener(|this, _: &OpenMarked, _, cx| {
                if let Some(row) = this.modal.selected() {
                    cx.emit(ThemePickerEvent::Keep(row.mode.clone()));
                }
            }))
            .on_action(cx.listener(|_, _: &DismissSwitcher, _, cx| cx.emit(ThemePickerEvent::Dismiss)))
    }
}

/// The system's own look first, then every theme the catalog offers.
fn every_theme(cx: &App) -> Vec<(ThemeMode, String)> {
    let mut all = vec![(ThemeMode::System, "System".to_owned())];
    all.extend(theme_catalog(cx).names().map(|name| (ThemeMode::Named(name.to_owned()), name.to_owned())));
    all
}

/// The rows a filter leaves, in the order of the catalog.
pub(crate) fn rows(query: &str, cx: &App) -> Vec<ThemeRow> {
    let all = every_theme(cx);
    if query.trim().is_empty() {
        return all.into_iter().map(|(mode, title)| ThemeRow { title, mode, positions: Vec::new() }).collect();
    }
    let titles: Vec<&str> = all.iter().map(|(_, title)| title.as_str()).collect();
    olivin_index::match_names(query, &titles, usize::MAX)
        .into_iter()
        .filter_map(|found| {
            all.get(found.index).map(|(mode, title)| ThemeRow {
                title: title.clone(),
                mode: mode.clone(),
                positions: found.positions,
            })
        })
        .collect()
}

fn keep(row: &ThemeRow) -> ThemePickerEvent {
    ThemePickerEvent::Keep(row.mode.clone())
}

fn content(line: Stateful<Div>, row: &ThemeRow, colors: &Theme) -> Stateful<Div> {
    line.child(modal::title(&modal::split(&row.title, &row.positions), colors))
}

#[cfg(test)]
#[path = "theme_picker_tests.rs"]
mod tests;
