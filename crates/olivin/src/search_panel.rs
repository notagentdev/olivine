//! Full-text search, shown in place of the file tree. Contract: `docs/contracts.md`.
//!
//! The panel searches a copy of the index on a background thread, so a slow
//! query never holds the window; it shows the answer to the newest request only.

use std::collections::BTreeSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyView, App, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, HighlightStyle, KeyBinding,
    Pixels, Render, ScrollStrategy, SharedString, Stateful, StyledText, Subscription, UniformListScrollHandle,
    WeakEntity, Window, actions, deferred, div, prelude::*, px, relative, uniform_list,
};
use olivin_core::VaultPath;
use olivin_editor::{Editor, EditorEvent};
#[cfg(test)]
use olivin_index::SearchOutcome;
use olivin_index::{FieldWeights, Query, SearchIndex, SearchOptions, SearchResult, SearchSort, Stop};
use olivin_ui::{FONT_UI_SMALLER, IconName, RADIUS_S, Theme, icon, theme, tooltip};

use crate::named;
use crate::workspace::note_menu::{MENU_ITEM_HEIGHT, MENU_PADDING, menu_surface};

mod history;

use history::History;

/// The height of every row, in pixels.
const ROW_HEIGHT: f32 = 26.0;
/// The height of the field.
const FIELD_HEIGHT: f32 = 30.0;
/// The height of the row of options under the field.
const OPTIONS_HEIGHT: f32 = 28.0;
/// How far the matching lines are indented from the note row above them.
const INDENT: f32 = 16.0;
/// How far the rows are kept from the edges of the panel.
const PADDING: f32 = 8.0;
/// The side of the chevron before a note's name, and of the icons in it.
const ICON: f32 = 14.0;
/// The side of the room the check mark of a menu row takes.
const CHECK: f32 = 14.0;
/// How far a line of the explanation goes in for every two spaces it begins with.
const EXPLAIN_INDENT: f32 = 8.0;
/// How long a search may take before the count line says it is still running.
const SEARCHING_AFTER: Duration = Duration::from_millis(200);
const PLACEHOLDER: &str = "Search the vault…";
const SEARCHING: &str = "Searching…";
const CUT_SHORT: &str = "The search took too long: some notes may be missing.";
/// What the history says before a search of the vault is kept.
const NO_SEARCHES: &str = "No searches yet";
/// What the button of a search of the history says.
const REMOVE_SEARCH: &str = "Remove this search";
/// The row under the searches of the history.
const CLEAR_HISTORY: &str = "Clear search history";
/// The key context the panel registers, and every key below asks for.
const CONTEXT: &str = "SearchPanel";

actions!(search_panel, [MoveDown, MoveUp, Activate, Dismiss, RemoveQuery]);

/// Binds the panel's keys. Call once at startup.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("down", MoveDown, Some(CONTEXT)),
        KeyBinding::new("up", MoveUp, Some(CONTEXT)),
        KeyBinding::new("enter", Activate, Some(CONTEXT)),
        KeyBinding::new("escape", Dismiss, Some(CONTEXT)),
        // A plain backspace belongs to the field of the panel.
        KeyBinding::new("secondary-backspace", RemoveQuery, Some(CONTEXT)),
    ]);
}

/// How the search compares and orders, and what it shows around its results.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchPreferences {
    pub typos: bool,
    pub weights: FieldWeights,
    /// Whether a term is matched with its case.
    pub match_case: bool,
    /// The order of the results.
    pub sort: SearchSort,
    /// Whether the terms of the query are explained above the results.
    pub explain: bool,
    /// Whether the matching lines of a note are hidden.
    pub collapse: bool,
    /// Whether the line before and behind a hit are shown.
    pub more_context: bool,
}

impl Default for SearchPreferences {
    fn default() -> Self {
        Self {
            typos: true,
            weights: FieldWeights::default(),
            match_case: false,
            sort: SearchSort::default(),
            explain: false,
            collapse: false,
            more_context: false,
        }
    }
}

impl SearchPreferences {
    /// The options a search of the index runs with.
    fn options(self) -> SearchOptions {
        SearchOptions { match_case: self.match_case, sort: self.sort, typos: self.typos, weights: self.weights }
    }
}

/// The orders of the results, with the name the settings file spells them by and
/// the name the menu shows.
const SORTS: [(SearchSort, &str, &str); 7] = [
    (SearchSort::Relevance, "relevance", "Relevance"),
    (SearchSort::NameAscending, "name", "File name (A to Z)"),
    (SearchSort::NameDescending, "name-desc", "File name (Z to A)"),
    (SearchSort::ModifiedNewest, "modified", "Modified time (new to old)"),
    (SearchSort::ModifiedOldest, "modified-asc", "Modified time (old to new)"),
    (SearchSort::CreatedNewest, "created", "Created time (new to old)"),
    (SearchSort::CreatedOldest, "created-asc", "Created time (old to new)"),
];

/// The name of `sort` in the settings file.
pub(crate) fn sort_key(sort: SearchSort) -> &'static str {
    SORTS.iter().find(|(value, _, _)| *value == sort).map_or("relevance", |(_, key, _)| *key)
}

/// The order a settings file name stands for, unless no version of the app knows it.
pub(crate) fn sort_from_key(key: &str) -> Option<SearchSort> {
    SORTS.iter().find(|(_, name, _)| *name == key).map(|(sort, _, _)| *sort)
}

/// What the search panel tells the rest of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchPanelEvent {
    /// Open this note at this byte offset.
    Open { path: VaultPath, offset: usize },
    /// The user asked for the panel to go away.
    Dismiss,
    /// A switch or the order changed: keep it in the settings file.
    Preferences(SearchPreferences),
    /// Copy the result paths as a list of links.
    CopyResults(Vec<VaultPath>),
}

/// What a row shows.
enum RowKind {
    /// A matching note: its name, its folder, how often it matches and how many
    /// lines of it are listed under it.
    Note { name: String, folder: String, count: u32, lines: usize },
    /// A matching line of a note, in parts, the marked ones being the matches.
    Line { parts: Vec<(SharedString, bool)> },
    /// A line around a matching line, in `text_faint`.
    Context { text: SharedString },
}

/// One row of the list: a note, one of its matching lines, or a line around one.
struct Row {
    path: VaultPath,
    /// Where in the note this row opens.
    offset: usize,
    kind: RowKind,
}

/// The menu the options row has open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Menu {
    Sort,
    More,
}

pub struct SearchPanel {
    /// A query fence provides its own text. Only the results are interactive.
    embedded: bool,
    field: Entity<Editor>,
    /// The index the search runs on, as the workspace last gave it: a snapshot,
    /// so a background search never reads what another thread is changing.
    index: Option<Arc<SearchIndex>>,
    /// What the field says, as the search reads it.
    text: String,
    /// The last results, kept so a switch can rebuild the rows without searching again.
    results: Vec<SearchResult>,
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
    /// The switches and the order, as the settings file has them.
    preferences: SearchPreferences,
    /// The terms of the query in plain words, when they are explained.
    explanation: Vec<String>,
    /// The search whose answer the list shows: the same one again, after a note was saved, keeps the place in the list.
    shown: Option<(String, bool, SearchSort)>,
    /// The request the panel is waiting for: an older answer is dropped.
    asked: u64,
    /// Ends the search that runs, when a newer request takes its place.
    stop: Stop,
    /// Whether an answer is still on its way.
    waiting: bool,
    /// Whether an answer took so long that the count line says so.
    slow: bool,
    /// Whether the search ran out of time and may have missed notes.
    cut_short: bool,
    /// The open menu of the options row.
    menu: Option<Menu>,
    /// The searches kept for this vault, newest first.
    history: History,
    /// Whether the list shows the history instead of the results.
    history_open: bool,
    /// The search of the history the keys move and `enter` recalls.
    history_marked: Option<usize>,
    history_scroll: UniformListScrollHandle,
    scroll: UniformListScrollHandle,
    /// Kept so the field's changes reach the panel.
    _changed: Subscription,
    /// How long a search is made to take, so a test can see the wait.
    #[cfg(test)]
    delay: Duration,
}

impl EventEmitter<SearchPanelEvent> for SearchPanel {}

impl Focusable for SearchPanel {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.field.read(cx).focus_handle(cx)
    }
}

impl SearchPanel {
    pub(crate) fn menu_open(&self) -> bool {
        self.menu.is_some()
    }

    pub fn new(preferences: SearchPreferences, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| Editor::single_line(String::new(), PLACEHOLDER, cx));
        let changed = cx.subscribe(&field, |panel: &mut Self, _, event: &EditorEvent, cx| {
            if matches!(event, EditorEvent::Changed) {
                panel.text = panel.field.read(cx).text().to_owned();
                panel.request(cx);
            }
        });
        Self {
            field,
            embedded: false,
            index: None,
            text: String::new(),
            results: Vec::new(),
            rows: Rc::new(Vec::new()),
            folded: BTreeSet::new(),
            visible: Rc::new(Vec::new()),
            notes: 0,
            marked: None,
            preferences,
            explanation: Vec::new(),
            shown: None,
            asked: 0,
            stop: Stop::default(),
            waiting: false,
            slow: false,
            cut_short: false,
            menu: None,
            history: History::new(None),
            history_open: false,
            history_marked: None,
            history_scroll: UniformListScrollHandle::new(),
            scroll: UniformListScrollHandle::new(),
            _changed: changed,
            #[cfg(test)]
            delay: Duration::ZERO,
        }
    }

    pub(crate) fn embedded(
        query: String,
        preferences: SearchPreferences,
        index: Arc<SearchIndex>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut panel = Self::new(preferences, cx);
        panel.embedded = true;
        panel.text = query;
        panel.refresh_embedded(preferences, index, cx);
        panel
    }

    pub(crate) fn refresh_embedded(
        &mut self,
        preferences: SearchPreferences,
        index: Arc<SearchIndex>,
        cx: &mut Context<Self>,
    ) {
        self.preferences = preferences;
        self.index = Some(index);
        self.request(cx);
    }

    pub(crate) fn apply_search_settings(
        &mut self,
        settings: &crate::settings::Search,
        index: SearchIndex,
        cx: &mut Context<Self>,
    ) {
        self.preferences.typos = settings.typos;
        self.preferences.weights = settings.weights;
        self.set_index(index, cx);
    }

    /// Takes a snapshot of the index to search, and searches again when the
    /// field is not empty. The workspace calls this when the panel opens and
    /// whenever a note changed.
    pub fn set_index(&mut self, index: SearchIndex, cx: &mut Context<Self>) {
        self.index = Some(Arc::new(index));
        if !self.text.trim().is_empty() {
            self.request(cx);
        }
    }

    /// Sets the query as if it had been typed into the field, and hides the history.
    pub fn set_query(&mut self, text: String, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| field.set_text(text.clone(), cx));
        self.text = text;
        self.history_open = false;
        self.history_marked = None;
        self.request(cx);
    }

    /// Points the history at the searches kept for the vault at `root`. A test
    /// keeps them in memory only, so nothing of the user's is written.
    pub(crate) fn set_vault(&mut self, root: &Path, cx: &mut Context<Self>) {
        self.set_history_file(if cfg!(test) { None } else { history::file(root) }, cx);
    }

    pub(crate) fn set_history_file(&mut self, file: Option<PathBuf>, cx: &mut Context<Self>) {
        self.history.set_file(file);
        self.clamp_history_mark();
        cx.notify();
    }

    /// Keeps the mark inside the history, and on none of it while it is empty.
    fn clamp_history_mark(&mut self) {
        self.history_marked =
            self.history.entries().len().checked_sub(1).map(|last| self.history_marked.unwrap_or(0).min(last));
    }

    #[cfg(test)]
    pub(crate) fn history_for_test(&self) -> Vec<String> {
        self.history.entries().to_vec()
    }

    #[cfg(test)]
    pub(crate) fn history_file_for_test(&self) -> Option<&Path> {
        self.history.file()
    }

    /// Shows an answer at once, as a search of the index would have.
    #[cfg(test)]
    pub(crate) fn set_outcome_for_test(&mut self, outcome: SearchOutcome, cx: &mut Context<Self>) {
        self.waiting = false;
        self.slow = false;
        self.show(outcome.results, outcome.cut_short);
        cx.notify();
    }

    /// The text of the field, as the search reads it.
    pub(crate) fn query(&self) -> &str {
        &self.text
    }

    /// The muted line beside the options.
    #[cfg(test)]
    pub(crate) fn count_for_test(&self) -> Option<String> {
        count_line(&self.text, self.notes, self.searching())
    }

    /// The lines of the explanation, when they are shown.
    #[cfg(test)]
    pub(crate) fn explanation_for_test(&self) -> Vec<String> {
        self.explanation.clone()
    }

    /// Makes the next search take `delay` to answer, so the wait is visible.
    #[cfg(test)]
    pub(crate) fn delay_next_search_for_test(&mut self, delay: Duration) {
        self.delay = delay;
    }

    /// Whether the count line says a search is still running.
    fn searching(&self) -> bool {
        self.waiting && self.slow
    }

    /// Searches the snapshot on a background thread, and shows only the answer
    /// to the newest request.
    fn request(&mut self, cx: &mut Context<Self>) {
        self.asked += 1;
        let asked = self.asked;
        std::mem::take(&mut self.stop).stop();
        let stop = self.stop.clone();
        self.explanation = explanation(&self.text, self.preferences.match_case);
        let text = self.text.trim().to_owned();
        let Some(index) = self.index.clone().filter(|_| !text.is_empty()) else {
            self.waiting = false;
            self.slow = false;
            self.shown = None;
            self.show(Vec::new(), false);
            cx.notify();
            return;
        };
        let search = (text.clone(), self.preferences.match_case, self.preferences.sort);
        self.waiting = true;
        self.slow = false;
        let options = self.preferences.options();

        // The count line says the search is slow only while it is still running.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCHING_AFTER).await;
            this.update(cx, |panel, cx| {
                if panel.asked == asked && panel.waiting {
                    panel.slow = true;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();

        #[cfg(test)]
        let delay = std::mem::take(&mut self.delay);
        cx.spawn(async move |this, cx| {
            #[cfg(test)]
            if !delay.is_zero() {
                cx.background_executor().timer(delay).await;
            }
            let outcome = cx
                .background_executor()
                .spawn(async move { index.search_until(&text, options, usize::MAX, &stop) })
                .await;
            this.update(cx, |panel, cx| {
                if panel.asked != asked {
                    return;
                }
                panel.waiting = false;
                panel.slow = false;
                if panel.shown.as_ref() == Some(&search) {
                    panel.refresh(outcome.results, outcome.cut_short);
                } else {
                    panel.shown = Some(search);
                    panel.show(outcome.results, outcome.cut_short);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The rows for these results, the mark on the first of them and the list
    /// back at its top.
    fn show(&mut self, results: Vec<SearchResult>, cut_short: bool) {
        self.folded.clear();
        self.set_rows(results, cut_short);
        self.marked = (!self.visible.is_empty()).then_some(0);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    /// The rows for a new answer to the search that is shown: the folded notes, the mark and the place in the list
    /// stay.
    fn refresh(&mut self, results: Vec<SearchResult>, cut_short: bool) {
        let marked = self.marked.and_then(|at| self.rows.get(*self.visible.get(at)?));
        let marked = marked.map(|row| (row.path.clone(), matches!(row.kind, RowKind::Note { .. }), row.offset));
        self.set_rows(results, cut_short);
        self.folded.retain(|path| self.rows.iter().any(|row| row.path == *path));
        let last = self.visible.len().checked_sub(1);
        let place =
            |same: &dyn Fn(&Row) -> bool| self.visible.iter().position(|row| self.rows.get(*row).is_some_and(same));
        let found = marked.and_then(|(path, note, offset)| {
            let same_kind = |row: &Row| row.path == path && matches!(row.kind, RowKind::Note { .. }) == note;
            // An edit moves the lines behind it: the note is the next best place.
            place(&|row| same_kind(row) && (note || row.offset == offset)).or_else(|| place(&|row| row.path == path))
        });
        self.marked = found.or_else(|| Some(self.marked.unwrap_or_default().min(last?)));
    }

    fn set_rows(&mut self, results: Vec<SearchResult>, cut_short: bool) {
        let (rows, notes) = build_rows(&results, self.preferences.more_context, self.index.as_deref());
        self.results = results;
        self.rows = Rc::new(rows);
        self.notes = notes;
        self.cut_short = cut_short;
        self.rebuild_visible();
    }

    /// Opens the row `index` of the list, and folds a note row's lines away (or
    /// unfolds them again).
    fn open(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(row) = self.visible.get(index).and_then(|row| self.rows.get(*row)) else { return };
        let (path, offset) = (row.path.clone(), row.offset);
        let note = matches!(row.kind, RowKind::Note { .. });
        self.keep_query();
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

    /// Drops the folded notes' lines and the collapsed results from `visible`.
    fn rebuild_visible(&mut self) {
        let mut visible = Vec::with_capacity(self.rows.len());
        let mut lines_shown = true;
        for (index, row) in self.rows.iter().enumerate() {
            match row.kind {
                RowKind::Note { .. } => {
                    lines_shown = !self.folded.contains(&row.path);
                    visible.push(index);
                }
                RowKind::Line { .. } | RowKind::Context { .. } => {
                    if lines_shown && !self.preferences.collapse {
                        visible.push(index);
                    }
                }
            }
        }
        self.visible = Rc::new(visible);
    }

    /// Turns a switch or the order, says so in the settings file, and does what
    /// the new value asks for: a search again when the answer would differ, the
    /// rows again when only their look does.
    fn set_preferences(&mut self, change: impl FnOnce(&mut SearchPreferences), cx: &mut Context<Self>) {
        let before = self.preferences;
        change(&mut self.preferences);
        if self.preferences == before {
            return;
        }
        cx.emit(SearchPanelEvent::Preferences(self.preferences));
        if before.match_case != self.preferences.match_case || before.sort != self.preferences.sort {
            self.request(cx);
        } else if before.more_context != self.preferences.more_context {
            let (results, cut_short) = (self.results.clone(), self.cut_short);
            self.show(results, cut_short);
            cx.notify();
        } else if before.collapse != self.preferences.collapse {
            self.rebuild_visible();
            self.marked = self.marked.map(|marked| marked.min(self.visible.len().saturating_sub(1)));
            cx.notify();
        } else {
            cx.notify();
        }
    }

    /// Opens a menu of the options row, or closes the one that is open.
    fn toggle_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.menu = (self.menu != Some(menu)).then_some(menu);
        cx.notify();
    }

    /// Puts one link per note of the results on the clipboard, and says how many.
    fn copy(&mut self, cx: &mut Context<Self>) {
        cx.emit(SearchPanelEvent::CopyResults(self.results.iter().map(|result| result.path.clone()).collect()));
        self.menu = None;
        cx.notify();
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
        if self.history_open {
            self.move_history(1, cx);
        } else {
            self.move_mark(1, cx);
        }
    }

    fn up(&mut self, _: &MoveUp, _: &mut Window, cx: &mut Context<Self>) {
        if self.history_open {
            self.move_history(-1, cx);
        } else {
            self.move_mark(-1, cx);
        }
    }

    fn activate(&mut self, _: &Activate, _: &mut Window, cx: &mut Context<Self>) {
        if self.history_open {
            if let Some(index) = self.history_marked {
                self.recall(index, cx);
            }
            return;
        }
        self.keep_query();
        if let Some(index) = self.marked {
            self.open(index, cx);
        }
    }

    fn dismiss(&mut self, _: &Dismiss, _: &mut Window, cx: &mut Context<Self>) {
        if self.history_open {
            self.history_open = false;
            self.history_marked = None;
            cx.notify();
            return;
        }
        cx.emit(SearchPanelEvent::Dismiss);
    }

    fn remove_query(&mut self, _: &RemoveQuery, _: &mut Window, cx: &mut Context<Self>) {
        if !self.history_open {
            cx.propagate();
            return;
        }
        if let Some(index) = self.history_marked {
            self.remove_history(index, cx);
        }
    }

    /// Shows the history in place of the results, or the results again.
    fn toggle_history(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        self.history_open = !self.history_open;
        if self.history_open {
            self.clamp_history_mark();
            self.history_scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        cx.notify();
    }

    /// Moves the mark `delta` searches, stopping at either end.
    fn move_history(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(last) = self.history.entries().len().checked_sub(1) else { return };
        let current = self.history_marked.unwrap_or(0).min(last);
        let next = if delta < 0 {
            current.saturating_sub(delta.unsigned_abs())
        } else {
            current.saturating_add(delta.unsigned_abs()).min(last)
        };
        self.history_marked = Some(next);
        self.history_scroll.scroll_to_item(next, ScrollStrategy::Center);
        cx.notify();
    }

    /// Puts a search of the history into the field, where it can be edited and
    /// run again.
    fn recall(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(query) = self.history.entries().get(index).cloned() else { return };
        self.set_query(query, cx);
    }

    /// Keeps the query of the field, if it is not blank and not already newest.
    fn keep_query(&mut self) {
        self.history.record(&self.text);
    }

    fn remove_history(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.history.remove(index) {
            return;
        }
        self.clamp_history_mark();
        cx.notify();
    }

    fn clear_history(&mut self, cx: &mut Context<Self>) {
        if !self.history.clear() {
            return;
        }
        self.history_marked = None;
        cx.notify();
    }

    /// "Search history": a button whose icon is in `accent` while the history is open.
    fn history_button(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        div().relative().flex_none().child(
            option_button("search-history", IconName::History, self.history_open, theme, "Search history")
                .on_click(cx.listener(|this, _, _, cx| this.toggle_history(cx))),
        )
    }

    /// The searches kept for the vault, newest first, and the row that clears them.
    fn history_view(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::AnyElement {
        let entries = Rc::new(self.history.entries().to_vec());
        if entries.is_empty() {
            return named(
                div().h_full().p(px(PADDING)).text_size(FONT_UI_SMALLER).text_color(theme.text_muted),
                "search-history-empty",
            )
            .child(NO_SEARCHES)
            .into_any_element();
        }
        let marked = self.history_marked;
        let entity = cx.entity().downgrade();
        let row_theme = theme.to_owned();
        let scroll = self.history_scroll.clone();
        div()
            .h_full()
            .child(
                uniform_list("search-history-rows", entries.len() + 1, move |range: Range<usize>, _, _| {
                    range.map(|index| history_row(&entries, index, marked, &entity, &row_theme)).collect()
                })
                .track_scroll(scroll)
                .h_full(),
            )
            .into_any_element()
    }

    /// "Match case": a button whose icon is in `accent` while the switch is on.
    fn match_case_button(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let on = self.preferences.match_case;
        div().relative().flex_none().child(
            option_button("search-match-case", IconName::CaseSensitive, on, theme, "Match case").on_click(cx.listener(
                |this, _, _, cx| {
                    this.menu = None;
                    this.set_preferences(|preferences| preferences.match_case = !preferences.match_case, cx);
                },
            )),
        )
    }

    /// The order of the results, with the one in use checked.
    fn sort_button(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let button = option_button("search-sort", IconName::SortPrecedence, false, theme, "Change result sort order")
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(Menu::Sort, cx)));
        let items: Vec<Stateful<Div>> = SORTS
            .iter()
            .map(|(sort, key, label)| {
                let sort = *sort;
                menu_row(format!("search-sort-{key}"), label, sort == self.preferences.sort, theme).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.menu = None;
                        this.set_preferences(|preferences| preferences.sort = sort, cx);
                    }),
                )
            })
            .collect();
        let menu = (self.menu == Some(Menu::Sort))
            .then(|| deferred(self.menu_element(theme, cx, "search-sort-menu", items.into_iter())));
        div().relative().flex_none().child(button).children(menu)
    }

    /// "More options": the three switches and the copy of the results.
    fn more_button(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let button = option_button("search-more", IconName::Ellipsis, false, theme, "More options")
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(Menu::More, cx)));
        let preferences = self.preferences;
        let switches = [
            ("explain", "Explain search term", preferences.explain),
            ("collapse", "Collapse results", preferences.collapse),
            ("context", "Show more context", preferences.more_context),
        ];
        let items: Vec<Stateful<Div>> = switches
            .into_iter()
            .map(|(id, label, on)| {
                menu_row(format!("search-more-{id}"), label, on, theme).on_click(cx.listener(move |this, _, _, cx| {
                    this.menu = None;
                    match id {
                        "explain" => this.set_preferences(|preferences| preferences.explain = !preferences.explain, cx),
                        "collapse" => {
                            this.set_preferences(|preferences| preferences.collapse = !preferences.collapse, cx)
                        }
                        _ => {
                            this.set_preferences(|preferences| preferences.more_context = !preferences.more_context, cx)
                        }
                    }
                }))
            })
            .chain(std::iter::once(
                menu_row("search-more-copy".to_owned(), "Copy search results", false, theme)
                    .on_click(cx.listener(|this, _, _, cx| this.copy(cx))),
            ))
            .collect();
        let menu = (self.menu == Some(Menu::More))
            .then(|| deferred(self.menu_element(theme, cx, "search-more-menu", items.into_iter())));
        div().relative().flex_none().child(button).children(menu)
    }

    /// A menu of the options row: the look of a tab's menu, at the right of its button.
    fn menu_element(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
        id: &'static str,
        items: impl Iterator<Item = Stateful<Div>> + 'static,
    ) -> Stateful<Div> {
        named(menu_surface(theme).w(px(220.)).absolute().top(relative(1.)).right_0(), id)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.menu = None;
                cx.notify();
            }))
            .children(items)
    }
}

impl Render for SearchPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let (surface, border, text, muted) = (theme.surface, theme.border, theme.text, theme.text_muted);
        let field_border = if self.field.read(cx).focus_handle(cx).is_focused(window) { theme.accent } else { border };
        let count = count_line(&self.text, self.notes, self.searching());
        let explanation =
            if self.preferences.explain && !self.history_open { self.explanation.clone() } else { Vec::new() };
        let rows = self.rows.clone();
        let visible = self.visible.clone();
        let folded = self.folded.clone();
        let marked = self.marked;
        let scroll = self.scroll.clone();
        let place = self.scroll.clone();
        let entity = cx.entity().downgrade();
        let row_theme = theme.clone();
        let results = div()
            .relative()
            .flex_1()
            .overflow_hidden()
            .child(
                // The list draws no rows without a height of its own: it is
                // not a flex item, so nothing else gives it one.
                uniform_list("search-rows", visible.len(), move |range: Range<usize>, window, _| {
                    let width = drawn_width(&place, window);
                    let shown = range.filter_map(|index| Some((index, rows.get(*visible.get(index)?)?)));
                    rows_in_range(shown, marked, &folded, &entity, width, &row_theme)
                })
                .track_scroll(scroll)
                .h_full(),
            )
            .child(olivin_ui::scrollbar("search-bar", gpui::Axis::Vertical, &self.scroll));
        if self.embedded {
            // Short answers fit their rows. A long answer scrolls in the note without laying out every hit.
            let height = (px(ROW_HEIGHT) * self.visible.len() as f32).min(window.viewport_size().height * 0.5);
            let label = if self.text.trim().is_empty() {
                "Empty query".to_owned()
            } else if self.waiting {
                SEARCHING.to_owned()
            } else {
                count.unwrap_or_default()
            };
            return div()
                .flex()
                .flex_col()
                .flex_none()
                .w_full()
                .h(height + px(OPTIONS_HEIGHT + 2.))
                .rounded(RADIUS_S)
                .border_1()
                .border_color(border)
                .bg(surface)
                .text_color(text)
                .text_sm()
                .overflow_hidden()
                .child(
                    named(div(), "query-block")
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .h(px(OPTIONS_HEIGHT))
                        .px(px(PADDING))
                        .text_size(FONT_UI_SMALLER)
                        .text_color(muted)
                        .child(div().truncate().child(self.text.trim().replace(['\n', '\r'], " ")))
                        .child(div().flex_none().child(label)),
                )
                .when(!self.visible.is_empty(), |view| view.child(results));
        }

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
            .on_action(cx.listener(Self::remove_query))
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
            .child(
                named(div(), "search-options")
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(OPTIONS_HEIGHT))
                    .px(px(PADDING))
                    .gap_2()
                    .child(
                        named(div(), "search-count")
                            .flex_shrink_0()
                            .truncate()
                            .text_size(FONT_UI_SMALLER)
                            .text_color(muted)
                            .children(count),
                    )
                    .child(div().flex().flex_none().items_center().gap_1().children([
                        self.history_button(&theme, cx),
                        self.match_case_button(&theme, cx),
                        self.sort_button(&theme, cx),
                        self.more_button(&theme, cx),
                    ])),
            )
            .when(self.cut_short, |this| {
                this.child(
                    named(div(), "search-cut-short")
                        .px(px(PADDING))
                        .pb(px(4.))
                        .text_size(FONT_UI_SMALLER)
                        .text_color(muted)
                        .child(CUT_SHORT),
                )
            })
            .children(explanation.into_iter().enumerate().map(|(index, line)| {
                let depth = (line.len() - line.trim_start().len()) / 2;
                named(
                    div()
                        .flex()
                        .items_center()
                        .h(px(ROW_HEIGHT))
                        .pl(px(PADDING + EXPLAIN_INDENT * depth as f32))
                        .pr(px(PADDING))
                        .truncate()
                        .text_size(FONT_UI_SMALLER)
                        .text_color(muted),
                    format!("search-explain-{index}"),
                )
                .child(line)
            }))
            .child(if self.history_open {
                div()
                    .relative()
                    .flex_1()
                    .overflow_hidden()
                    .child(self.history_view(&theme, cx))
                    .child(olivin_ui::scrollbar("search-history-bar", gpui::Axis::Vertical, &self.history_scroll))
            } else {
                results
            })
    }
}

/// The muted line beside the options: how many notes were found, `None` for a
/// blank text, and what the search is doing while it has no answer yet.
fn count_line(text: &str, notes: usize, searching: bool) -> Option<String> {
    if text.trim().is_empty() {
        return None;
    }
    if searching {
        return Some(SEARCHING.to_owned());
    }
    Some(match notes {
        0 => "No results".to_owned(),
        1 => "1 note".to_owned(),
        notes => format!("{notes} notes"),
    })
}

/// The terms of `text` in plain words, one line per term and per group.
fn explanation(text: &str, match_case: bool) -> Vec<String> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    Query::parse_with(text, match_case).explain()
}

/// The rows for `results`: a note row, then one row per line hit, in order, with
/// the line before and behind each hit when `context` asks for them.
fn build_rows(results: &[SearchResult], context: bool, index: Option<&SearchIndex>) -> (Vec<Row>, usize) {
    let notes = results.len();
    let mut rows = Vec::new();
    for result in results {
        let path = &result.path;
        let folder = path.parent().map_or_else(String::new, |parent| parent.as_str().to_string());
        let lines = result.lines.len();
        let kind = RowKind::Note { name: path.stem().to_string(), folder, count: result.count, lines };
        rows.push(Row { path: path.clone(), offset: 0, kind });
        let text = context.then(|| index.and_then(|index| index.text(path))).flatten();
        for hit in &result.lines {
            // A line of context opens the note where the hit it surrounds is.
            if let Some(line) = text.as_deref().and_then(|text| around(text, hit.line, -1)) {
                rows.push(Row { path: path.clone(), offset: hit.offset, kind: RowKind::Context { text: line.into() } });
            }
            let parts = parts(&hit.text, &hit.matches);
            rows.push(Row { path: path.clone(), offset: hit.offset, kind: RowKind::Line { parts } });
            if let Some(line) = text.as_deref().and_then(|text| around(text, hit.line, 1)) {
                rows.push(Row { path: path.clone(), offset: hit.offset, kind: RowKind::Context { text: line.into() } });
            }
        }
    }
    (rows, notes)
}

/// The whole line `step` lines from `line` of `text`, unless there is none or it is blank.
fn around(text: &str, line: u32, step: i64) -> Option<String> {
    let wanted = usize::try_from(i64::from(line) + step).ok()?;
    let line = text.lines().nth(wanted)?;
    (!line.trim().is_empty()).then(|| line.to_owned())
}

/// What a row of this width draws of a line: from its start, or from a little before the first match when that would
/// be out of view, to past the end of the row. No row draws a line of a megabyte.
pub(crate) fn in_view(parts: &[(SharedString, bool)], width: Pixels) -> Vec<(SharedString, bool)> {
    let width = f32::from(width).max(0.);
    // A character is about 7 wide, and none is under 2.
    let (fits, most) = ((width / 7.) as usize, (width / 2.) as usize);
    let mut shown = Vec::new();
    let mut drawn = 0;
    for (index, (text, marked)) in parts.iter().enumerate() {
        if drawn >= most {
            break;
        }
        let mut text = text.as_ref();
        if index == 0
            && !marked
            && parts.len() > 1
            && text.chars().nth(fits * 2 / 3).is_some()
            && let Some((at, _)) = text.char_indices().rev().nth(fits / 3)
        {
            shown.push(("…".into(), false));
            text = text.get(at..).unwrap_or_default();
        }
        let end = text.char_indices().nth(most - drawn).map_or(text.len(), |(at, _)| at);
        let text = text.get(..end).unwrap_or_default();
        drawn += text.chars().count();
        shown.push((text.to_owned().into(), *marked));
    }
    shown
}

/// The whole line of a row that is too narrow for it, wrapped in a box beside the pointer.
pub(crate) fn whole_line(
    parts: &[(SharedString, bool)],
    width: Pixels,
) -> Option<impl Fn(&mut Window, &mut App) -> AnyView + 'static> {
    let long =
        parts.iter().map(|(text, _)| text.chars().take(4096).count()).sum::<usize>() as f32 * 5. > f32::from(width);
    let parts = parts.to_vec();
    long.then_some(move |_: &mut Window, cx: &mut App| AnyView::from(cx.new(|_| WholeLine(parts.clone()))))
}

struct WholeLine(Vec<(SharedString, bool)>);

impl Render for WholeLine {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let window = window.viewport_size();
        // More than the window can show is not shaped: a character takes at least 30 square points.
        let mut room = (f32::from(window.width) * f32::from(window.height) / 30.) as usize;
        let (mut text, mut marks) = (String::new(), Vec::new());
        let mark = HighlightStyle { background_color: Some(theme.highlight), ..Default::default() };
        for (part, marked) in &self.0 {
            let start = text.len();
            text.extend(part.chars().take(room));
            room -= part.chars().take(room).count();
            if *marked {
                marks.push((start..text.len(), mark));
            }
        }
        named(div(), "search-whole-line")
            .max_w((window.width * 0.6).min(px(640.)))
            .p(px(PADDING))
            .rounded(RADIUS_S)
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .text_size(FONT_UI_SMALLER)
            .text_color(theme.text)
            .child(StyledText::new(text).with_highlights(marks))
    }
}

/// One row of an options menu: its label, and a check in `accent` while it is on.
fn menu_row(id: String, label: &'static str, on: bool, theme: &Theme) -> Stateful<Div> {
    let hover = theme.surface_hover;
    named(
        div()
            .h(px(MENU_ITEM_HEIGHT))
            .px(px(MENU_PADDING))
            .flex()
            .items_center()
            .gap_1()
            .rounded(RADIUS_S)
            .cursor_pointer(),
        id,
    )
    .text_color(theme.text)
    .hover(move |style| style.bg(hover))
    .child(
        div()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .size(px(CHECK))
            .when(on, |this| this.child(icon(IconName::Check).size(px(CHECK)).text_color(theme.accent_text))),
    )
    .child(label)
}

/// One icon button of the options row, in `accent` while its option is on.
fn option_button(id: &'static str, name: IconName, on: bool, theme: &Theme, label: &'static str) -> Stateful<Div> {
    let color = if on { theme.accent } else { theme.text_muted };
    let hover = theme.text;
    crate::chrome_icon_button(id, name, theme, color, hover).tooltip(tooltip(label))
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

/// The width of the rows of a list: the one it was drawn with, before that the whole window.
pub(crate) fn drawn_width(scroll: &UniformListScrollHandle, window: &Window) -> Pixels {
    let width = scroll.0.borrow().base_handle.bounds().size.width;
    if width > px(0.) { width } else { window.viewport_size().width }
}

/// The elements for the rows the list shows, each with its place in the list.
fn rows_in_range<'a>(
    shown: impl Iterator<Item = (usize, &'a Row)>,
    marked: Option<usize>,
    folded: &BTreeSet<VaultPath>,
    panel: &WeakEntity<SearchPanel>,
    width: Pixels,
    theme: &Theme,
) -> Vec<Stateful<Div>> {
    shown
        .map(|(index, row)| {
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
            .on_hover(crate::workspace::preview::file_hover(panel, &row.path))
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
                    let drawn = in_view(parts, width);
                    element
                        .pl(px(PADDING + INDENT))
                        .children(drawn.iter().map(|(text, marked)| {
                            part(text, *marked, theme).when(*marked, |part| part.bg(theme.highlight))
                        }))
                        .when_some(whole_line(parts, width), |row, line| row.tooltip(line))
                }
                RowKind::Context { text } => {
                    let parts = [(text.clone(), false)];
                    element
                        .pl(px(PADDING + INDENT))
                        .truncate()
                        .text_color(theme.text_faint)
                        .children(in_view(&parts, width).into_iter().map(|(text, _)| text))
                        .when_some(whole_line(&parts, width), |row, line| row.tooltip(line))
                }
            };
            element
        })
        .collect()
}

/// One row of the history: the search at `index`, or the row that clears them
/// when `index` is past the last of them.
fn history_row(
    entries: &[String],
    index: usize,
    marked: Option<usize>,
    panel: &WeakEntity<SearchPanel>,
    theme: &Theme,
) -> Stateful<Div> {
    let entry = entries.get(index);
    let selector = match entry {
        Some(_) => format!("search-history-{index}"),
        None => "search-history-clear".to_owned(),
    };
    let row = named(
        div().flex().items_center().h(px(ROW_HEIGHT)).w_full().pr(px(PADDING)).overflow_hidden().cursor_pointer(),
        selector,
    )
    .when(marked == Some(index), |this| this.bg(theme.surface_hover));
    let Some(query) = entry else {
        let clear = panel.clone();
        return row.pl(px(PADDING)).text_color(theme.text_muted).child(CLEAR_HISTORY).on_click(move |_, _, cx| {
            clear.update(cx, |panel, cx| panel.clear_history(cx)).ok();
        });
    };
    let recall = panel.clone();
    let remove = panel.clone();
    row.pl(px(PADDING))
        .gap_1()
        .child(div().flex_1().truncate().text_color(theme.text).child(query.clone()))
        .on_click(move |_, _, cx| {
            recall.update(cx, |panel, cx| panel.recall(index, cx)).ok();
        })
        .child(
            crate::chrome_icon_button(
                format!("search-history-remove-{index}"),
                IconName::Close,
                theme,
                theme.text_faint,
                theme.text,
            )
            .tooltip(tooltip(REMOVE_SEARCH))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                remove.update(cx, |panel, cx| panel.remove_history(index, cx)).ok();
            }),
        )
}

#[test]
fn options_carry_typos_and_weights() {
    let weights = FieldWeights { tags: 20, ..FieldWeights::default() };
    for typos in [true, false] {
        let options = SearchPreferences { typos, weights, ..Default::default() }.options();
        assert_eq!(options.typos, typos);
        assert_eq!(options.weights, weights);
    }
}

#[cfg(test)]
mod tests;
