//! Full-text search, shown in place of the file tree. Contract: `docs/contracts.md`.
//!
//! It shows the results it is given and says what the user typed or picked; the
//! workspace searches and decides what opening a row means.

use std::collections::BTreeSet;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    App, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, KeyBinding, Render, ScrollStrategy,
    SharedString, Stateful, Subscription, UniformListScrollHandle, WeakEntity, Window, actions, div, prelude::*, px,
    uniform_list,
};
use olivin_core::VaultPath;
use olivin_editor::{Editor, EditorEvent};
use olivin_index::SearchResult;
use olivin_ui::{FONT_UI_SMALLER, IconName, RADIUS_S, Theme, icon, theme};

use crate::named;

/// The height of every row, in pixels.
const ROW_HEIGHT: f32 = 26.0;
/// The height of the field.
const FIELD_HEIGHT: f32 = 30.0;
/// How far the matching lines are indented from the note row above them.
const INDENT: f32 = 16.0;
/// How far the rows are kept from the edges of the panel.
const PADDING: f32 = 8.0;
/// The side of the chevron before a note's name, and of the icons in it.
const ICON: f32 = 14.0;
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
    /// A matching note: its name, its folder, how often it matches and how many
    /// lines of it are listed under it.
    Note { name: String, folder: String, count: u32, lines: usize },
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
    /// The notes whose matching lines are folded away.
    folded: BTreeSet<VaultPath>,
    /// The rows `rows` and `folded` let through, in order: what the list draws.
    visible: Rc<Vec<usize>>,
    /// How many notes `rows` was built from.
    notes: usize,
    /// The row the keys move and `enter` opens, as an index into `visible`.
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
            folded: BTreeSet::new(),
            visible: Rc::new(Vec::new()),
            notes: 0,
            marked: None,
            scroll: UniformListScrollHandle::new(),
            _changed: changed,
        }
    }

    /// Sets the query as if it had been typed into the field.
    pub fn set_query(&mut self, text: String, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| field.set_text(text.clone(), cx));
        cx.emit(SearchPanelEvent::Query(text));
    }

    /// Shows the results of the last search, every note unfolded. The mark goes
    /// back to the first row and the list to its top.
    pub fn set_results(&mut self, results: Vec<SearchResult>, cx: &mut Context<Self>) {
        let (rows, notes) = build_rows(results);
        self.rows = Rc::new(rows);
        self.notes = notes;
        self.folded.clear();
        self.rebuild_visible();
        self.marked = (!self.visible.is_empty()).then_some(0);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn query_for_test(&self, cx: &App) -> String {
        self.field.read(cx).text().to_owned()
    }

    /// The muted line above the list.
    #[cfg(test)]
    pub(crate) fn count_for_test(&self, cx: &App) -> Option<String> {
        count_line(self.field.read(cx).text(), self.notes)
    }

    /// Opens the row `index` of the list, and folds a note row's lines away (or
    /// unfolds them again).
    fn open(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(row) = self.visible.get(index).and_then(|row| self.rows.get(*row)) else { return };
        let (path, offset) = (row.path.clone(), row.offset);
        let note = matches!(row.kind, RowKind::Note { .. });
        cx.emit(SearchPanelEvent::Open { path: path.clone(), offset });
        if note {
            if !self.folded.remove(&path) {
                self.folded.insert(path);
            }
            self.rebuild_visible();
            self.marked = self.marked.map(|marked| marked.min(self.visible.len().saturating_sub(1)));
            cx.notify();
        }
    }

    /// Drops the folded notes' lines from `visible`.
    fn rebuild_visible(&mut self) {
        let mut visible = Vec::with_capacity(self.rows.len());
        let mut lines_shown = true;
        for (index, row) in self.rows.iter().enumerate() {
            match row.kind {
                RowKind::Note { .. } => {
                    lines_shown = !self.folded.contains(&row.path);
                    visible.push(index);
                }
                RowKind::Line { .. } => {
                    if lines_shown {
                        visible.push(index);
                    }
                }
            }
        }
        self.visible = Rc::new(visible);
    }

    /// Moves the mark `delta` rows, stopping at either end, and scrolls it into view.
    fn move_mark(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(last) = self.visible.len().checked_sub(1) else { return };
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let (surface, border, text, muted) = (theme.surface, theme.border, theme.text, theme.text_muted);
        let field_border = if self.field.read(cx).focus_handle(cx).is_focused(window) { theme.accent } else { border };
        let count = count_line(self.field.read(cx).text(), self.notes);
        let rows = self.rows.clone();
        let visible = self.visible.clone();
        let folded = self.folded.clone();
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
            .child(
                div().p(px(PADDING)).child(
                    named(div(), "search-field")
                        .flex()
                        .items_center()
                        .h(px(FIELD_HEIGHT))
                        .px(px(PADDING))
                        .rounded(RADIUS_S)
                        .bg(theme.background)
                        .border_1()
                        .border_color(field_border)
                        .child(self.field.clone()),
                ),
            )
            .when_some(count, |this, count| {
                this.child(
                    named(div(), "search-count")
                        .px(px(PADDING))
                        .pb(px(4.))
                        .text_size(FONT_UI_SMALLER)
                        .text_color(muted)
                        .child(count),
                )
            })
            .child(
                div().flex_1().overflow_hidden().child(
                    // The list draws no rows without a height of its own: it is
                    // not a flex item, so nothing else gives it one.
                    uniform_list("search-rows", visible.len(), move |range: Range<usize>, _, _| {
                        rows_in_range(&rows, &visible, range, marked, &folded, &entity, &row_theme)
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
        let lines = result.lines.len();
        let kind = RowKind::Note { name: result.path.stem().to_string(), folder, count: result.count, lines };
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
pub(crate) fn parts(text: &str, marks: &[Range<usize>]) -> Vec<(SharedString, bool)> {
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

/// A count at the right end of a row: capitals at 10, semibold, on a badge.
fn badge(count: u32, theme: &Theme) -> Div {
    div()
        .flex_shrink_0()
        .px(px(4.))
        .py(px(1.))
        .rounded(RADIUS_S)
        .bg(theme.badge)
        .text_size(px(10.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text_muted)
        .child(count.to_string())
}

/// One part of a matching line: the match itself in `text`.
pub(crate) fn part(text: &SharedString, marked: bool, theme: &Theme) -> Div {
    // One part per segment, so a mark is a colour and never a cut through the
    // text; the row clips what does not fit.
    div()
        .flex_shrink_0()
        .whitespace_nowrap()
        .text_color(if marked { theme.text } else { theme.text_muted })
        .child(text.clone())
}

/// The elements for `range` of the list: only what the list shows.
fn rows_in_range(
    rows: &Rc<Vec<Row>>,
    visible: &Rc<Vec<usize>>,
    range: Range<usize>,
    marked: Option<usize>,
    folded: &BTreeSet<VaultPath>,
    panel: &WeakEntity<SearchPanel>,
    theme: &Theme,
) -> Vec<Stateful<Div>> {
    range
        .filter_map(|index| {
            let row = visible.get(index).and_then(|row| rows.get(*row))?;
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
            .when(marked == Some(index), |this| this.bg(theme.surface_hover))
            .on_click(move |_, _, cx| {
                entity.update(cx, |panel, cx| panel.open(index, cx)).ok();
            });
            element = match &row.kind {
                RowKind::Note { name, folder, count, lines } => element
                    .gap_1()
                    .pl(px(PADDING))
                    .when(*lines > 0, |this| {
                        let chevron =
                            if folded.contains(&row.path) { IconName::ChevronRight } else { IconName::ChevronDown };
                        this.child(icon(chevron).size(px(ICON)).text_color(theme.text_faint))
                    })
                    .child(div().flex_shrink_0().truncate().text_color(theme.text).child(name.clone()))
                    .child(div().flex_1().truncate().text_color(theme.text_muted).child(folder.clone()))
                    .child(badge(*count, theme)),
                RowKind::Line { parts } => {
                    element.pl(px(PADDING + INDENT)).children(parts.iter().map(|(text, marked)| {
                        part(text, *marked, theme).when(*marked, |part| part.bg(theme.highlight))
                    }))
                }
            };
            Some(element)
        })
        .collect()
}

#[cfg(test)]
mod tests;
