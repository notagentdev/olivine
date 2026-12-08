//! Full-text search, shown in place of the file tree. Contract: `docs/contracts.md`.
//!
//! It shows the results it is given and says what the user typed or picked; the
//! workspace searches and decides what opening a row means.

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    App, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding, Render, ScrollStrategy, SharedString,
    Stateful, Subscription, UniformListScrollHandle, WeakEntity, Window, actions, div, prelude::*, px, uniform_list,
};
use olivin_core::VaultPath;
use olivin_editor::{Editor, EditorEvent};
use olivin_index::SearchResult;
use olivin_ui::{Theme, theme};

use crate::named;

/// The height of every row, in pixels.
const ROW_HEIGHT: f32 = 22.0;
/// How far a line row is indented from the note row above it.
const INDENT: f32 = 14.0;
const PADDING: f32 = 8.0;
const PLACEHOLDER: &str = "Search the vault…";
/// The key context the panel registers, and every key below asks for.
const CONTEXT: &str = "SearchPanel";

actions!(search_panel, [MoveDown, MoveUp, Activate, Dismiss]);

/// Binds the panel's keys. Call once at startup.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("down", MoveDown, Some(CONTEXT)),
        KeyBinding::new("up", MoveUp, Some(CONTEXT)),
        KeyBinding::new("enter", Activate, Some(CONTEXT)),
        KeyBinding::new("escape", Dismiss, Some(CONTEXT)),
    ]);
}

/// What the search panel tells the rest of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchPanelEvent {
    /// The text of the field changed; the workspace searches for it.
    Query(String),
    /// Open this note at this byte offset.
    Open { path: VaultPath, offset: usize },
    /// The user asked for the panel to go away.
    Dismiss,
}

/// What a row shows.
enum RowKind {
    /// A matching note: its name, its folder and how often it matches.
    Note { name: String, folder: String, count: u32 },
    /// A matching line of a note, in parts, the marked ones being the matches.
    Line { parts: Vec<(SharedString, bool)> },
}

/// One row of the list: a note, or one of its matching lines.
struct Row {
    path: VaultPath,
    /// Where in the note this row opens.
    offset: usize,
    kind: RowKind,
}

pub struct SearchPanel {
    field: Entity<Editor>,
    /// The rows on screen, built when results arrive and kept for every other redraw.
    rows: Rc<Vec<Row>>,
    /// How many notes `rows` was built from.
    notes: usize,
    /// The row the keys move and `enter` opens.
    marked: Option<usize>,
    scroll: UniformListScrollHandle,
    /// Kept so the field's changes reach the panel.
    _changed: Subscription,
}

impl EventEmitter<SearchPanelEvent> for SearchPanel {}

impl Focusable for SearchPanel {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.field.read(cx).focus_handle(cx)
    }
}

impl SearchPanel {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| Editor::single_line(String::new(), PLACEHOLDER, cx));
        let changed = cx.subscribe(&field, |panel: &mut Self, _, event: &EditorEvent, cx| {
            if matches!(event, EditorEvent::Changed) {
                let text = panel.field.read(cx).text().to_owned();
                cx.emit(SearchPanelEvent::Query(text));
            }
        });
        Self {
            field,
            rows: Rc::new(Vec::new()),
            notes: 0,
            marked: None,
            scroll: UniformListScrollHandle::new(),
            _changed: changed,
        }
    }

    /// Shows the results of the last search. The mark goes back to the first row
    /// and the list to its top.
    pub fn set_results(&mut self, results: Vec<SearchResult>, cx: &mut Context<Self>) {
        let (rows, notes) = build_rows(results);
        self.rows = Rc::new(rows);
        self.notes = notes;
        self.marked = (!self.rows.is_empty()).then_some(0);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// The muted line above the list.
    #[cfg(test)]
    pub(crate) fn count_for_test(&self, cx: &App) -> Option<String> {
        count_line(self.field.read(cx).text(), self.notes)
    }

    /// Opens the row `index`, when it is still there.
    fn open(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(index) else { return };
        cx.emit(SearchPanelEvent::Open { path: row.path.clone(), offset: row.offset });
    }

    /// Moves the mark `delta` rows, stopping at either end, and scrolls it into view.
    fn move_mark(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(last) = self.rows.len().checked_sub(1) else { return };
        let current = self.marked.unwrap_or(0).min(last);
        let next = if delta < 0 {
            current.saturating_sub(delta.unsigned_abs())
        } else {
            current.saturating_add(delta.unsigned_abs()).min(last)
        };
        self.marked = Some(next);
        self.scroll.scroll_to_item(next, ScrollStrategy::Center);
        cx.notify();
    }

    fn down(&mut self, _: &MoveDown, _: &mut Window, cx: &mut Context<Self>) {
        self.move_mark(1, cx);
    }

    fn up(&mut self, _: &MoveUp, _: &mut Window, cx: &mut Context<Self>) {
        self.move_mark(-1, cx);
    }

    fn activate(&mut self, _: &Activate, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.marked {
            self.open(index, cx);
        }
    }

    fn dismiss(&mut self, _: &Dismiss, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(SearchPanelEvent::Dismiss);
    }
}

impl Render for SearchPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let (surface, border, text, muted) = (theme.surface, theme.border, theme.text, theme.text_muted);
        let count = count_line(self.field.read(cx).text(), self.notes);
        let rows = self.rows.clone();
        let marked = self.marked;
        let scroll = self.scroll.clone();
        let entity = cx.entity().downgrade();
        let row_theme = theme.clone();

        div()
            .key_context(CONTEXT)
            .flex()
            .flex_col()
            .size_full()
            .bg(surface)
            .text_color(text)
            .text_sm()
            .border_r_1()
            .border_color(border)
            .overflow_hidden()
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::activate))
            .on_action(cx.listener(Self::dismiss))
            .child(named(div(), "search-field").p_2().border_b_1().border_color(border).child(self.field.clone()))
            .when_some(count, |this, count| {
                this.child(named(div(), "search-count").px_2().py_1().text_color(muted).child(count))
            })
            .child(
                div().flex_1().overflow_hidden().child(
                    // The list draws no rows without a height of its own: it is
                    // not a flex item, so nothing else gives it one.
                    uniform_list("search-rows", rows.len(), move |range: Range<usize>, _, _| {
                        rows_in_range(&rows, range, marked, &entity, &row_theme)
                    })
                    .track_scroll(scroll)
                    .h_full(),
                ),
            )
    }
}

/// The muted line above the list: how many notes were found, `None` for a blank text.
fn count_line(text: &str, notes: usize) -> Option<String> {
    if text.trim().is_empty() {
        return None;
    }
    Some(match notes {
        0 => "No results".to_owned(),
        1 => "1 note".to_owned(),
        notes => format!("{notes} notes"),
    })
}

/// The rows for `results`: a note row, then one row per line hit, in order.
fn build_rows(results: Vec<SearchResult>) -> (Vec<Row>, usize) {
    let notes = results.len();
    let mut rows = Vec::new();
    for result in results {
        let folder = result.path.parent().map_or_else(String::new, |parent| parent.as_str().to_string());
        let kind = RowKind::Note { name: result.path.stem().to_string(), folder, count: result.count };
        let path = result.path;
        rows.push(Row { offset: 0, kind, path: path.clone() });
        for hit in result.lines {
            let parts = parts(&hit.text, &hit.matches);
            rows.push(Row { path: path.clone(), offset: hit.offset, kind: RowKind::Line { parts } });
        }
    }
    (rows, notes)
}

/// `text` in parts, the marked ones being the ranges of `marks`.
///
/// The ranges are clamped to character boundaries, so bogus ones never cut a
/// character in two and the parts always join back to `text`.
fn parts(text: &str, marks: &[Range<usize>]) -> Vec<(SharedString, bool)> {
    let mut parts: Vec<(SharedString, bool)> = Vec::new();
    let mut last = 0;
    for mark in marks {
        let start = boundary(text, mark.start.max(last));
        let end = boundary(text, mark.end.max(start));
        if start > last {
            push(&mut parts, text.get(last..start), false);
        }
        if end > start {
            push(&mut parts, text.get(start..end), true);
        }
        last = last.max(end);
    }
    if last < text.len() {
        push(&mut parts, text.get(last..), false);
    }
    parts
}

fn push(parts: &mut Vec<(SharedString, bool)>, text: Option<&str>, marked: bool) {
    if let Some(text) = text.filter(|text| !text.is_empty()) {
        parts.push((text.to_owned().into(), marked));
    }
}

/// `index`, moved back to the nearest character boundary of `text`.
fn boundary(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

/// The elements for `range` of the rows: only what the list shows.
fn rows_in_range(
    rows: &Rc<Vec<Row>>,
    range: Range<usize>,
    marked: Option<usize>,
    panel: &WeakEntity<SearchPanel>,
    theme: &Theme,
) -> Vec<Stateful<Div>> {
    let (muted, accent, hover) = (theme.text_muted, theme.accent, theme.surface_hover);
    range
        .filter_map(|index| {
            let row = rows.get(index)?;
            let entity = panel.clone();
            let mut element = named(
                div()
                    .flex()
                    .items_center()
                    .h(px(ROW_HEIGHT))
                    .w_full()
                    .pr(px(PADDING))
                    .overflow_hidden()
                    .cursor_pointer(),
                format!("search-row-{index}"),
            )
            .when(marked == Some(index), |this| this.bg(hover))
            .on_click(move |_, _, cx| {
                entity.update(cx, |panel, cx| panel.open(index, cx)).ok();
            });
            element = match &row.kind {
                RowKind::Note { name, folder, count } => element
                    .gap_2()
                    .pl(px(PADDING))
                    .child(div().truncate().child(name.clone()))
                    .child(div().flex_1().truncate().text_color(muted).child(folder.clone()))
                    .child(div().flex_shrink_0().text_color(muted).child(count.to_string())),
                RowKind::Line { parts } => element.pl(px(INDENT)).children(parts.iter().map(|(text, marked)| {
                    // One part per segment, so a mark is a colour and never a cut
                    // through the text; the row clips what does not fit.
                    div()
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .when(*marked, |part| part.text_color(accent))
                        .child(text.clone())
                })),
            };
            Some(element)
        })
        .collect()
}

#[cfg(test)]
mod tests;
