//! Find and replace inside the open note: the bar over the text, the matches,
//! their highlights. Contract: `docs/contracts.md`; look: `docs/design.md`, "Find bar".

use std::cell::Cell;
use std::ops::Range;

use gpui::prelude::*;
use gpui::{
    App, Bounds, BoxShadow, Context, Div, Entity, KeyBinding, MouseButton, Pixels, Point, Stateful, Subscription,
    Window, actions, div, point, px,
};
use olivin_ui::{FONT_UI_SMALL, FONT_UI_SMALLER, IconName, RADIUS_M, RADIUS_S, Theme, icon, theme, tooltip};

use crate::layout::{Layout, PADDING};
use crate::{Editor, EditorEvent};

actions!(editor_find, [OpenFind, OpenReplace, FindNext, FindPrevious, CloseFind, SwitchField]);

/// The key context of the bar; its keys are deeper than those of `Editor` and win in the fields.
const CONTEXT: &str = "FindBar";
const FIELD_WIDTH: f32 = 220.;
const ROW_HEIGHT: f32 = 30.;
const BUTTON_SIZE: f32 = 26.;

/// The keys of the bar. The context `Input` gets none: a field has no bar.
pub(crate) fn bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("secondary-f", OpenFind, Some("Editor")),
        KeyBinding::new("secondary-alt-f", OpenReplace, Some("Editor")),
        KeyBinding::new("secondary-h", OpenReplace, Some("Editor")),
        KeyBinding::new("enter", FindNext, Some(CONTEXT)),
        KeyBinding::new("shift-enter", FindPrevious, Some(CONTEXT)),
        KeyBinding::new("escape", CloseFind, Some(CONTEXT)),
        KeyBinding::new("tab", SwitchField, Some(CONTEXT)),
        KeyBinding::new("shift-tab", SwitchField, Some(CONTEXT)),
    ]
}

/// What the matches were made for; they are made again when it changes.
struct Key {
    version: u64,
    query: String,
    case: bool,
    word: bool,
}

/// The state of the bar. Held by the editor from the first time it is opened on.
pub(crate) struct State {
    find: Entity<Editor>,
    replace: Entity<Editor>,
    shown: bool,
    replacing: bool,
    case: bool,
    word: bool,
    /// Sorted, not overlapping; empty while the bar is closed.
    matches: Vec<Range<usize>>,
    key: Option<Key>,
    /// Where the caret was when the bar opened: typing in the field goes to the first match from here.
    origin: usize,
    /// How many highlight rectangles the last frame painted.
    drawn: Cell<usize>,
    _changed: Subscription,
}

impl State {
    fn new(cx: &mut Context<Editor>) -> Self {
        let find = cx.new(|cx| Editor::single_line(String::new(), "Find…", cx));
        let replace = cx.new(|cx| Editor::single_line(String::new(), "Replace with…", cx));
        let changed = cx.subscribe(&find, |editor: &mut Editor, _, event: &EditorEvent, cx| {
            if matches!(event, EditorEvent::Changed) {
                editor.find_again(cx);
            }
        });
        Self {
            find,
            replace,
            shown: false,
            replacing: false,
            case: false,
            word: false,
            matches: Vec::new(),
            key: None,
            origin: 0,
            drawn: Cell::new(0),
            _changed: changed,
        }
    }
}

impl Editor {
    /// Shows the find bar (`replace`: with the replace row too) and gives its field the focus. The
    /// field takes the selected text when the selection is inside one line.
    pub fn find(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_input() {
            return;
        }
        let selected = self
            .buffer
            .selection()
            .and_then(|range| self.buffer.text().get(range))
            .filter(|text| !text.contains(['\n', '\r']))
            .map(str::to_owned);
        let origin = self.buffer.selection().map_or(self.buffer.cursor(), |range| range.start);
        let state = self.find.get_or_insert_with(|| State::new(cx));
        let fresh = !state.shown;
        state.shown = true;
        state.replacing |= replace && !crate::reading::on(self.mode);
        state.origin = origin;
        let field = state.find.clone();
        let prefilled = selected.is_some();
        field.update(cx, |field, cx| {
            if let Some(text) = selected {
                field.set_text(text, cx);
            }
            field.select_all(cx);
        });
        window.focus(&field.read(cx).focus_handle.clone());
        self.sync_find(cx);
        if fresh || prefilled {
            self.select_from_origin(cx);
        }
        cx.notify();
    }

    /// Closes the bar and its highlights, and gives the focus back to the text. The match that is
    /// current stays selected.
    pub fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(state) = self.find.as_mut().filter(|state| state.shown) {
            state.shown = false;
            state.matches = Vec::new();
            state.key = None;
            window.focus(&self.focus_handle);
            cx.notify();
        }
    }

    fn open_find(&mut self, _: &OpenFind, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_input() {
            // The field of the bar is itself an editor: the note around it takes the key.
            cx.propagate();
            return;
        }
        self.find(false, window, cx);
    }

    fn open_replace(&mut self, _: &OpenReplace, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_input() {
            cx.propagate();
            return;
        }
        self.find(true, window, cx);
    }

    fn find_next(&mut self, _: &FindNext, _: &mut Window, cx: &mut Context<Self>) {
        self.step(true, cx);
    }

    fn find_previous(&mut self, _: &FindPrevious, _: &mut Window, cx: &mut Context<Self>) {
        self.step(false, cx);
    }

    fn close_find_key(&mut self, _: &CloseFind, window: &mut Window, cx: &mut Context<Self>) {
        self.close_find(window, cx);
    }

    /// `tab`: from the find field to the replace field and back.
    fn switch_field(&mut self, _: &SwitchField, window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) =
            self.find.as_ref().filter(|state| state.shown && state.replacing && !crate::reading::on(self.mode))
        else {
            return;
        };
        let in_find = state.find.read(cx).focus_handle.is_focused(window);
        let target = if in_find { &state.replace } else { &state.find };
        let handle = target.read(cx).focus_handle.clone();
        window.focus(&handle);
        cx.notify();
    }

    /// Makes the matches again when the text, the field or a button changed since they were made.
    pub(crate) fn sync_find(&mut self, cx: &App) {
        if self.find.as_ref().is_some_and(|state| state.shown) {
            self.sync_find_matches(cx);
        }
    }

    fn sync_find_matches(&mut self, cx: &App) {
        let Some(state) = self.find.as_mut() else { return };
        let query = state.find.read(cx).text();
        let version = self.buffer.version();
        let current = state.key.as_ref().is_some_and(|key| {
            key.version == version && key.case == state.case && key.word == state.word && key.query == query
        });
        if !current {
            state.matches = find_all(self.buffer.text(), query, state.case, state.word);
            state.key = Some(Key { version, query: query.to_owned(), case: state.case, word: state.word });
        }
    }

    /// The field or a button changed: the first match from where the bar was opened is current.
    fn find_again(&mut self, cx: &mut Context<Self>) {
        self.sync_find(cx);
        self.select_from_origin(cx);
        cx.notify();
    }

    fn select_from_origin(&mut self, cx: &mut Context<Self>) {
        let Some(state) = &self.find else { return };
        let first = state.matches.partition_point(|found| found.start < state.origin);
        let found = state.matches.get(first).or(state.matches.first()).cloned();
        if let Some(found) = found {
            self.select_match(found, cx);
        }
    }

    /// Makes `found` the selection, scrolled into view. The focus stays where it is. An end the block
    /// of its line pulls away, such as the one between the two bytes of an escaped pipe in a table,
    /// goes to where the caret may stand.
    fn select_match(&mut self, found: Range<usize>, cx: &mut Context<Self>) {
        let start = self.layout.borrow_mut().allowed(self.buffer.text(), found.start, found.start);
        let end = self.layout.borrow_mut().allowed(self.buffer.text(), start, found.end);
        self.buffer.select(start..end);
        self.reveal_folds(cx);
        self.marked = None;
        self.column_x.reset();
        self.reveal.set(true);
        cx.notify();
    }

    /// The next (or previous) match from the selection, round the end of the note.
    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        self.sync_find(cx);
        let Some(state) = &self.find else { return };
        let caret = self.buffer.cursor();
        let (low, high) = self.buffer.selection().map_or((caret, caret), |range| (range.start, range.end));
        let found = if forward {
            let at = state.matches.partition_point(|found| found.start < high);
            state.matches.get(at).or(state.matches.first())
        } else {
            let at = state.matches.partition_point(|found| found.start < low);
            at.checked_sub(1).and_then(|at| state.matches.get(at)).or(state.matches.last())
        };
        if let Some(found) = found.cloned() {
            self.select_match(found, cx);
        }
    }

    /// Repeats the last search, also after its bar is closed.
    pub(crate) fn vim_find(&mut self, from: usize, forward: bool, count: usize, cx: &App) -> Option<usize> {
        self.sync_find_matches(cx);
        let matches = &self.find.as_ref()?.matches;
        let len = matches.len();
        if len == 0 {
            return None;
        }
        let at = if forward {
            matches.partition_point(|found| found.start <= from) + (count - 1) % len
        } else {
            matches.partition_point(|found| found.start < from) + len - count % len
        };
        matches.get(at % len).map(|found| found.start)
    }

    /// The index of the match that is the selection.
    fn current_match(&self) -> Option<usize> {
        let state = self.find.as_ref()?;
        let selection = self.buffer.selection()?;
        let at = state.matches.partition_point(|found| found.start < selection.start);
        (state.matches.get(at) == Some(&selection)).then_some(at)
    }

    /// Replaces the current match and goes to the next one. When the selection is no match yet, the
    /// first press goes to the next match.
    fn replace_one(&mut self, cx: &mut Context<Self>) {
        self.sync_find(cx);
        let Some(state) = &self.find else { return };
        let Some(range) = self.current_match().and_then(|at| state.matches.get(at).cloned()) else {
            self.step(true, cx);
            return;
        };
        let with = state.replace.read(cx).text().to_owned();
        let changed = self.buffer.replace_range(range, &with);
        self.after_edit(changed, cx);
        self.step(true, cx);
    }

    /// Replaces every match, from the last to the first, as one step of undo.
    fn replace_all(&mut self, cx: &mut Context<Self>) {
        self.sync_find(cx);
        let Some(state) = &self.find else { return };
        let (Some(first), Some(last)) = (state.matches.first(), state.matches.last()) else {
            return;
        };
        let with = state.replace.read(cx).text();
        let text = self.buffer.text();
        let mut built = String::new();
        let mut from = first.start;
        for found in &state.matches {
            built.push_str(text.get(from..found.start).unwrap_or_default());
            built.push_str(with);
            from = found.end;
        }
        let span = first.start..last.end;
        let changed = self.buffer.replace_range(span, &built);
        self.after_edit(changed, cx);
    }

    /// "3 of 17", "17 results", "No results"; nothing while the field is empty.
    fn count_text(&self, cx: &App) -> (String, bool) {
        let Some(state) = self.find.as_ref().filter(|state| state.shown) else {
            return (String::new(), false);
        };
        if state.find.read(cx).text().is_empty() {
            return (String::new(), false);
        }
        let total = state.matches.len();
        match (total, self.current_match()) {
            (0, _) => ("No results".to_owned(), true),
            (_, Some(at)) => (format!("{} of {total}", at + 1), false),
            (1, None) => ("1 result".to_owned(), false),
            _ => (format!("{total} results"), false),
        }
    }

    /// The highlight rectangles of the matches on screen. `scroll` is the scroll offset of the text;
    /// `origin` is the top left corner of the text in window pixels, already scrolled.
    pub(crate) fn find_rects(
        &self,
        layout: &Layout,
        origin: Point<Pixels>,
        scroll: Pixels,
        height: Pixels,
    ) -> Vec<Bounds<Pixels>> {
        let state = self.find.as_ref().filter(|state| state.shown);
        if state.is_none() && self.highlights.is_empty() {
            return Vec::new();
        }
        // The text offsets of the first and the last row on screen: only the matches between are drawn.
        let top = (scroll - px(PADDING)).max(px(0.));
        let first = layout.index_for_point(point(px(0.), top));
        let last = layout.index_for_point(point(px(1.0e6), top + height));
        let mut rects = Vec::new();
        for matches in state.map(|s| &s.matches).into_iter().chain([&self.highlights]) {
            let from = matches.partition_point(|found| found.end <= first);
            let to = matches.partition_point(|found| found.start < last);
            for found in matches.get(from..to).unwrap_or_default() {
                rects.extend(layout.selection_rects(found.clone(), origin));
            }
        }
        if let Some(state) = state {
            state.drawn.set(rects.len());
        }
        rects
    }

    /// The bar, over the top right of the text; `None` while it is closed.
    pub(crate) fn find_bar(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        self.sync_find(cx);
        let state = self.find.as_ref().filter(|state| state.shown)?;
        let theme = theme(cx).clone();
        let (count, none) = self.count_text(cx);
        let field = |key: &'static str, field: &Entity<Editor>| {
            let focused = field.read(cx).focus_handle.is_focused(window);
            named(key)
                .flex()
                .items_center()
                .w(px(FIELD_WIDTH))
                .h(px(ROW_HEIGHT))
                .px(px(8.))
                .rounded(RADIUS_S)
                .bg(theme.background)
                .border_1()
                .border_color(if focused { theme.accent } else { theme.border })
                .child(field.clone())
        };
        let find_row = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(field("find-field", &state.find))
            .child(
                named("find-count")
                    .min_w(px(56.))
                    .px(px(6.))
                    .whitespace_nowrap()
                    .text_size(FONT_UI_SMALLER)
                    .text_color(if none { theme.text_faint } else { theme.text_muted })
                    .child(count),
            )
            .child(button("find-case", IconName::CaseSensitive, "Match case", state.case, &theme).on_click(
                cx.listener(|this, _, _, cx| {
                    if let Some(state) = &mut this.find {
                        state.case = !state.case;
                    }
                    this.find_again(cx);
                }),
            ))
            .child(button("find-word", IconName::WholeWord, "Whole word", state.word, &theme).on_click(cx.listener(
                |this, _, _, cx| {
                    if let Some(state) = &mut this.find {
                        state.word = !state.word;
                    }
                    this.find_again(cx);
                },
            )))
            .child(
                button("find-previous", IconName::ArrowUp, "Previous match", false, &theme)
                    .on_click(cx.listener(|this, _, _, cx| this.step(false, cx))),
            )
            .child(
                button("find-next", IconName::ArrowDown, "Next match", false, &theme)
                    .on_click(cx.listener(|this, _, _, cx| this.step(true, cx))),
            )
            .child(
                button("find-close", IconName::Close, "Close", false, &theme)
                    .on_click(cx.listener(|this, _, window, cx| this.close_find(window, cx))),
            );
        let replace_row = (state.replacing && !crate::reading::on(self.mode)).then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(field("find-replace-field", &state.replace))
                .child(
                    text_button("find-replace", "Replace", "Replace the current match", &theme)
                        .on_click(cx.listener(|this, _, _, cx| this.replace_one(cx))),
                )
                .child(
                    text_button("find-replace-all", "Replace all", "Replace all matches", &theme)
                        .on_click(cx.listener(|this, _, _, cx| this.replace_all(cx))),
                )
        });
        Some(
            named("find-bar")
                .key_context(CONTEXT)
                .absolute()
                .top(px(8.))
                .right(px(16.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .p(px(6.))
                .bg(theme.surface)
                .text_color(theme.text)
                .text_size(FONT_UI_SMALL)
                .border_1()
                .border_color(theme.border)
                .rounded(RADIUS_M)
                .shadow(vec![BoxShadow {
                    color: theme.shadow,
                    offset: point(px(0.), px(4.)),
                    blur_radius: px(16.),
                    spread_radius: px(0.),
                }])
                .on_action(cx.listener(Self::find_next))
                .on_action(cx.listener(Self::find_previous))
                .on_action(cx.listener(Self::close_find_key))
                .on_action(cx.listener(Self::switch_field))
                // The bar takes its clicks: the text below must not take the caret or the focus.
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .child(find_row)
                .children(replace_row),
        )
    }

    /// The two handlers of the keys that open the bar, for the root of the editor.
    pub(crate) fn find_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(Self::open_find)).on_action(cx.listener(Self::open_replace))
    }

    #[cfg(test)]
    pub(crate) fn find_count_text(&self, cx: &App) -> String {
        self.count_text(cx).0
    }

    #[cfg(test)]
    pub(crate) fn find_matches(&self) -> Vec<Range<usize>> {
        self.find.as_ref().map(|state| state.matches.clone()).unwrap_or_default()
    }

    #[cfg(test)]
    pub(crate) fn find_drawn(&self) -> usize {
        self.find.as_ref().map_or(0, |state| state.drawn.get())
    }

    #[cfg(test)]
    pub(crate) fn find_shown(&self) -> bool {
        self.find.as_ref().is_some_and(|state| state.shown)
    }

    #[cfg(test)]
    pub(crate) fn find_field(&self) -> Option<Entity<Editor>> {
        self.find.as_ref().map(|state| state.find.clone())
    }
}

/// An element with an id and, in tests, the selector a headless test finds it by.
fn named(key: &'static str) -> Stateful<Div> {
    div().id(key).debug_selector(|| key.to_owned())
}

/// A button of the bar with an icon: `accent_text` on `control` while it is on.
fn button(key: &'static str, name: IconName, tip: &'static str, on: bool, theme: &Theme) -> Stateful<Div> {
    let colour = if on { theme.accent_text } else { theme.text_muted };
    named(key)
        .flex()
        .items_center()
        .justify_center()
        .size(px(BUTTON_SIZE))
        .rounded(RADIUS_S)
        .cursor_pointer()
        .when(on, |button| button.bg(theme.control))
        .hover(|style| style.bg(theme.control_hover))
        .child(icon(name).text_color(colour))
        .tooltip(tooltip(tip))
}

/// A plain button of the replace row.
fn text_button(key: &'static str, label: &'static str, tip: &'static str, theme: &Theme) -> Stateful<Div> {
    named(key)
        .px(px(10.))
        .py(px(4.))
        .rounded(RADIUS_S)
        .cursor_pointer()
        .bg(theme.control)
        .hover(|style| style.bg(theme.control_hover))
        .text_size(FONT_UI_SMALL)
        .whitespace_nowrap()
        .child(label)
        .tooltip(tooltip(tip))
}

/// The ranges, in bytes of `text`, of `query` in it: not overlapping, in order. Without `case`
/// the text and the query are compared in Unicode lower case; with `word` a match must not have a
/// letter, a digit or `_` directly before or after it. An empty query has no matches.
pub(crate) fn find_all(text: &str, query: &str, case: bool, word: bool) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    let (lowered, lower_query);
    let (haystack, needle, shifts): (&str, &str, &[Shift]) = if case {
        (text, query, &[])
    } else {
        lowered = Lowered::new(text);
        lower_query = query.to_lowercase();
        (&lowered.text, &lower_query, &lowered.shifts)
    };
    let is_word = |ch: char| ch.is_alphanumeric() || ch == '_';
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = haystack.get(from..).and_then(|rest| rest.find(needle)) {
        let start = from + at;
        let end = start + needle.len();
        let (first, last) = (source(shifts, start, false), source(shifts, end, true));
        let before = text.get(..first).and_then(|head| head.chars().next_back());
        let after = text.get(last..).and_then(|tail| tail.chars().next());
        if word && (before.is_some_and(is_word) || after.is_some_and(is_word)) {
            // One character on, so a match that fails does not hide one that starts inside it.
            from = start + haystack.get(start..).and_then(|rest| rest.chars().next()).map_or(1, char::len_utf8);
            continue;
        }
        found.push(first..last);
        from = end;
    }
    found
}

/// A character whose lower case is not as long as it: where it is in the text and in its lower case.
struct Shift {
    lower: Range<usize>,
    source: Range<usize>,
}

/// The text in Unicode lower case, and where its length differs from the source.
struct Lowered {
    text: String,
    shifts: Vec<Shift>,
}

impl Lowered {
    fn new(source: &str) -> Self {
        if source.is_ascii() {
            return Self { text: source.to_ascii_lowercase(), shifts: Vec::new() };
        }
        let mut text = String::with_capacity(source.len());
        let mut shifts = Vec::new();
        for (at, ch) in source.char_indices() {
            let before = text.len();
            text.extend(ch.to_lowercase());
            if text.len() - before != ch.len_utf8() {
                shifts.push(Shift { lower: before..text.len(), source: at..at + ch.len_utf8() });
            }
        }
        Self { text, shifts }
    }
}

/// The offset of the source for the offset `pos` of the lower case text. A place inside a
/// character that changed length goes to the start of it, or to the end of it when `end`.
fn source(shifts: &[Shift], pos: usize, end: bool) -> usize {
    let before = shifts.partition_point(|shift| shift.lower.end <= pos);
    if let Some(shift) = shifts.get(before).filter(|shift| shift.lower.start < pos) {
        return if end { shift.source.end } else { shift.source.start };
    }
    // Every character before `pos` that changed length moved it; the last one has the whole sum.
    before
        .checked_sub(1)
        .and_then(|at| shifts.get(at))
        .map_or(pos, |shift| (pos + shift.source.end).saturating_sub(shift.lower.end))
}
