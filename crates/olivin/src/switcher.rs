//! The quick switcher: a field to type a note's name, and the matches under it.
//! Contract: `docs/contracts.md`.

use std::{ops::Range, rc::Rc};

use gpui::{
    AnyElement, App, BoxShadow, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, Hsla,
    IntoElement, KeyBinding, Render, ScrollStrategy, SharedString, Stateful, Subscription, UniformListScrollHandle,
    WeakEntity, Window, actions, div, point, prelude::*, px, uniform_list,
};
use olivin_core::VaultPath;
use olivin_editor::{Editor, EditorEvent};
use olivin_ui::{FONT_UI_MEDIUM, FONT_UI_SMALL, FONT_UI_SMALLER, RADIUS_L, RADIUS_S, theme};

use crate::{FileMatch, named};

actions!(switcher, [SelectNext, SelectPrevious, OpenMarked, CreateFromText, DismissSwitcher]);

/// The key context the panel registers, and every key below asks for.
pub const CONTEXT: &str = "Switcher";

/// The width of the panel.
const WIDTH: f32 = 640.0;
/// How much room the panel leaves at each side of a narrow window.
const MARGIN: f32 = 16.0;
/// How many rows the list shows before it scrolls.
const VISIBLE_ROWS: usize = 10;
/// The height of one row.
const ROW_HEIGHT: f32 = 32.0;
/// The height of the field's row.
const FIELD_HEIGHT: f32 = 44.0;
/// How far the rows are kept from the edges of the panel.
const EDGE: f32 = 8.0;
/// The most rows the switcher shows, however many matches it is given.
const MAX_ROWS: usize = 50;
/// The text in the field while it is empty.
const PLACEHOLDER: &str = "Find or create a note…";

/// What the switcher tells the rest of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SwitcherEvent {
    /// The text of the field changed, and so did the matches wanted.
    Query(String),
    /// A row was chosen: show that file.
    Open(VaultPath),
    /// No row fits: make a note with this name.
    Create(String),
    /// The user left the switcher.
    Dismiss,
}

/// The colours rows share, copied so the element code needs no `cx`.
#[derive(Clone, Copy)]
struct RowColors {
    text: Hsla,
    muted: Hsla,
    faint: Hsla,
    hover: Hsla,
}

/// One row: a file, as the runs of its name and folder with the matches marked.
struct RowData {
    path: VaultPath,
    /// The file name without `.md`, in runs of (text, matched).
    name: Vec<(String, bool)>,
    /// The folder above it, in runs of (text, matched); empty at the root.
    folder: Vec<(String, bool)>,
}

/// A quick way to a note by name, or to a new one.
pub struct Switcher {
    input: Entity<Editor>,
    rows: Rc<Vec<RowData>>,
    marked: usize,
    scroll: UniformListScrollHandle,
    /// Whether the first `Query` has been emitted; the field's changes emit the
    /// rest.
    queried: bool,
    _input: Subscription,
}

impl EventEmitter<SwitcherEvent> for Switcher {}

impl Focusable for Switcher {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

impl Switcher {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| Editor::single_line(String::new(), PLACEHOLDER, cx));
        let subscription = cx.subscribe(&input, |_this, input, event: &EditorEvent, cx| {
            if matches!(event, EditorEvent::Changed) {
                let text = input.read(cx).text().to_string();
                cx.emit(SwitcherEvent::Query(text));
            }
        });
        Self {
            input,
            rows: Rc::new(Vec::new()),
            marked: 0,
            scroll: UniformListScrollHandle::new(),
            queried: false,
            _input: subscription,
        }
    }

    /// Shows `matches`, most wanted first, the first row marked.
    pub fn set_matches(&mut self, matches: Vec<FileMatch>, cx: &mut Context<Self>) {
        self.rows = Rc::new(matches.iter().take(MAX_ROWS).map(row_data).collect());
        self.marked = 0;
        if !self.rows.is_empty() {
            self.scroll.scroll_to_item(0, ScrollStrategy::Center);
        }
        cx.notify();
    }

    /// The text in the field.
    pub fn query(&self, cx: &App) -> String {
        self.input.read(cx).text().to_string()
    }

    /// How many files the panel offers.
    #[cfg(test)]
    pub(crate) fn count_for_test(&self) -> usize {
        self.rows.len()
    }

    /// Moves the mark to `index`, wrapping around, and shows it.
    fn mark(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.rows.is_empty() {
            return;
        }
        self.marked = index % self.rows.len();
        self.scroll.scroll_to_item(self.marked, ScrollStrategy::Center);
        cx.notify();
    }

    fn select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        self.mark(self.marked + 1, cx);
    }

    fn select_previous(&mut self, _: &SelectPrevious, _: &mut Window, cx: &mut Context<Self>) {
        let len = self.rows.len();
        if len > 0 {
            self.mark(self.marked + len - 1, cx);
        }
    }

    fn open_marked(&mut self, _: &OpenMarked, _: &mut Window, cx: &mut Context<Self>) {
        match self.rows.get(self.marked) {
            Some(row) => cx.emit(SwitcherEvent::Open(row.path.clone())),
            None => self.create(cx),
        }
    }

    fn create_from_text(&mut self, _: &CreateFromText, _: &mut Window, cx: &mut Context<Self>) {
        self.create(cx);
    }

    fn dismiss(&mut self, _: &DismissSwitcher, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(SwitcherEvent::Dismiss);
    }

    /// Emits `Create` for the field's text, unless it is blank.
    fn create(&mut self, cx: &mut Context<Self>) {
        let name = self.query(cx).trim().to_string();
        if !name.is_empty() {
            cx.emit(SwitcherEvent::Create(name));
        }
    }
}

/// Binds the switcher keys. Call once, at startup and in its tests.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("down", SelectNext, Some(CONTEXT)),
        KeyBinding::new("up", SelectPrevious, Some(CONTEXT)),
        KeyBinding::new("enter", OpenMarked, Some(CONTEXT)),
        KeyBinding::new("shift-enter", CreateFromText, Some(CONTEXT)),
        KeyBinding::new("escape", DismissSwitcher, Some(CONTEXT)),
    ]);
}

/// What one row shows for a match: the name, and the folder above it.
fn row_data(file: &FileMatch) -> RowData {
    let full = file.path.as_str();
    let name = match file.path.extension() {
        Some(extension) if extension.eq_ignore_ascii_case("md") => file.path.stem(),
        _ => file.path.file_name(),
    };
    let folder = file.path.parent().map_or_else(String::new, |folder| folder.as_str().to_string());
    // The name is the end of the path, and the folder the start of it.
    let name_start = full.len().saturating_sub(name.len());
    let mut name_marks = Vec::new();
    let mut folder_marks = Vec::new();
    for position in &file.positions {
        match position.checked_sub(name_start) {
            Some(offset) => name_marks.push(offset),
            // A mark on the separator or inside `.md` belongs to neither.
            None if *position < folder.len() => folder_marks.push(*position),
            None => {}
        }
    }
    RowData { path: file.path.clone(), name: split(name, &name_marks), folder: split(&folder, &folder_marks) }
}

/// `text` cut into runs of (text, matched); a mark inside a character marks the
/// whole character, so no run ever cuts one.
fn split(text: &str, marks: &[usize]) -> Vec<(String, bool)> {
    let mut runs: Vec<(String, bool)> = Vec::new();
    for (offset, character) in text.char_indices() {
        let marked = marks.contains(&offset);
        match runs.last_mut() {
            Some((run, last)) if *last == marked => run.push(character),
            _ => runs.push((character.to_string(), marked)),
        }
    }
    runs
}

/// The pieces of a row's text: the matched ones in `marked`, the rest in `plain`.
fn parts(runs: &[(String, bool)], plain: Hsla, marked: Hsla) -> Vec<AnyElement> {
    runs.iter()
        .map(|(text, matched)| {
            div()
                .flex_shrink_0()
                .text_color(if *matched { marked } else { plain })
                .when(*matched, |run| run.font_weight(FontWeight::SEMIBOLD))
                .child(SharedString::from(text.clone()))
                .into_any_element()
        })
        .collect()
}

impl Render for Switcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        // The app answers the first query with the files it knows. Emitted here,
        // not in `new`: a view is made before anyone subscribes to it.
        if !self.queried {
            self.queried = true;
            cx.emit(SwitcherEvent::Query(self.query(cx)));
        }
        let colors = RowColors {
            text: theme.text,
            muted: theme.text_muted,
            faint: theme.text_faint,
            hover: theme.surface_hover,
        };
        let count = self.rows.len();

        let panel = cx.entity().downgrade();
        let (rows, marked) = (self.rows.clone(), self.marked);
        let list = div().px(px(EDGE)).h(px(count.min(VISIBLE_ROWS) as f32 * ROW_HEIGHT)).overflow_hidden().child(
            uniform_list("switcher-rows", count, move |range, _, _| {
                rows_in_range(&rows, range, marked, &panel, colors)
            })
            .track_scroll(self.scroll.clone())
            .h_full(),
        );

        let width = f32::from(window.viewport_size().width - px(2. * MARGIN)).min(WIDTH);
        named(div().flex().flex_col().w(px(width)).overflow_hidden(), "switcher")
            .key_context(CONTEXT)
            .bg(theme.background)
            .text_color(theme.text)
            .text_size(FONT_UI_SMALL)
            .border_1()
            .border_color(theme.border)
            .rounded(RADIUS_L)
            .shadow(vec![BoxShadow {
                color: theme.shadow,
                offset: point(px(0.), px(8.)),
                blur_radius: px(24.),
                spread_radius: px(0.),
            }])
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::open_marked))
            .on_action(cx.listener(Self::create_from_text))
            .on_action(cx.listener(Self::dismiss))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(FIELD_HEIGHT))
                    .px(px(EDGE + 4.))
                    .text_size(FONT_UI_MEDIUM)
                    .border_b_1()
                    .border_color(theme.border)
                    .child(self.input.clone()),
            )
            .when(count > 0, |panel| panel.child(list))
            .child(footer(theme.text_faint))
    }
}

/// The line under the rows: the keys the switcher answers to.
fn footer(faint: Hsla) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap_3()
        .h(px(32.))
        .px(px(EDGE + 4.))
        .text_size(FONT_UI_SMALLER)
        .text_color(faint)
        .children(["↑↓ to move", "↵ to open", "esc to close"])
}

/// The rows for `range` of the matches: only what the list shows.
fn rows_in_range(
    rows: &Rc<Vec<RowData>>,
    range: Range<usize>,
    marked: usize,
    panel: &WeakEntity<Switcher>,
    colors: RowColors,
) -> Vec<Stateful<Div>> {
    range
        .filter_map(|index| {
            let row = rows.get(index)?;
            let path = row.path.clone();
            let panel = panel.clone();
            let folder = (!row.folder.is_empty())
                .then(|| div().flex_shrink_0().children(parts(&row.folder, colors.faint, colors.text)));
            Some(
                named(
                    div().flex().flex_row().items_center().gap_2().w_full().h(px(ROW_HEIGHT)),
                    format!("switcher-row-{index}"),
                )
                .px(px(EDGE))
                .rounded(RADIUS_S)
                .cursor_pointer()
                .when(index == marked, |line| line.bg(colors.hover))
                .hover(move |style| style.bg(colors.hover))
                .child(div().flex().flex_row().flex_1().overflow_hidden().children(parts(
                    &row.name,
                    colors.muted,
                    colors.text,
                )))
                .children(folder)
                .on_click(move |_, _, cx| {
                    panel.update(cx, |_, cx| cx.emit(SwitcherEvent::Open(path.clone()))).ok();
                }),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests;
