//! The outline of the open note: its headings, indented by level, the deeper
//! ones folded under the heading above them. Contract: `docs/contracts.md`.

#[cfg(test)]
use std::cell::Cell;
use std::{collections::HashSet, ops::Range, rc::Rc};

use gpui::{
    AnyElement, Context, Div, EventEmitter, Hsla, IntoElement, Render, SharedString, Stateful, UniformListScrollHandle,
    WeakEntity, Window, div, prelude::*, px, uniform_list,
};
use olivin_core::{Heading, VaultPath};
use olivin_ui::theme;
use olivin_ui::{FONT_UI_SMALL, IconName, RADIUS_S, Theme, icon};

use crate::named;

/// The height of one row, in pixels.
const ROW_HEIGHT: f32 = 26.0;
/// How far one level below the highest level of the note moves a row in.
const INDENT: f32 = 16.0;
/// The side of a chevron.
const CHEVRON: f32 = 14.0;
/// How far the rows are kept from the edges of the panel.
const PADDING: f32 = 8.0;

/// What the outline tells the rest of the app.
#[derive(Clone, Copy, Debug)]
pub enum OutlineEvent {
    /// A row was clicked: put the caret at this offset of the note.
    Jump(usize),
}

/// One row on screen: a heading that is not folded away.
pub(crate) struct RowInfo {
    /// The heading in the note, the key of its fold state.
    pub(crate) heading: usize,
    pub(crate) text: SharedString,
    /// Its level below the highest level of the note.
    pub(crate) depth: usize,
    /// Whether the headings below it fold under it.
    pub(crate) foldable: bool,
    pub(crate) folded: bool,
    pub(crate) offset: usize,
}

/// The headings of the open note.
pub struct Outline {
    note: Option<VaultPath>,
    headings: Vec<Heading>,
    /// The headings folded away, by their place in the note.
    folded: HashSet<usize>,
    rows: Rc<Vec<RowInfo>>,
    scroll: UniformListScrollHandle,
    /// How many rows the last frame drew, for the test of a long note.
    #[cfg(test)]
    drawn: Rc<Cell<usize>>,
}

impl EventEmitter<OutlineEvent> for Outline {}

impl Outline {
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self {
            note: None,
            headings: Vec::new(),
            folded: HashSet::new(),
            rows: Rc::new(Vec::new()),
            scroll: UniformListScrollHandle::new(),
            #[cfg(test)]
            drawn: Rc::new(Cell::new(0)),
        }
    }

    /// Shows the headings of `note`, or says there is no note to outline.
    pub fn set_headings(&mut self, note: Option<VaultPath>, headings: Vec<Heading>, cx: &mut Context<Self>) {
        // A rename hands the same headings in under another path: their folds
        // stay. Another note, or other headings, fold nothing.
        // shortcut: two notes with the same headings share their folds, until
        // a fold is remembered by heading text instead of by place.
        if self.note != note && self.headings != headings {
            self.folded.clear();
        }
        self.note = note;
        self.headings = headings;
        self.refold();
        cx.notify();
    }

    /// Folds the headings under `heading` away, or shows them again.
    fn toggle(&mut self, heading: usize, cx: &mut Context<Self>) {
        if !self.folded.remove(&heading) {
            self.folded.insert(heading);
        }
        self.refold();
        cx.notify();
    }

    /// Rebuilds the rows after the headings or their folds changed.
    fn refold(&mut self) {
        self.rows = Rc::new(rows(&self.headings, &self.folded));
    }
}

/// The rows to draw: every heading, less the ones folded away.
pub(crate) fn rows(headings: &[Heading], folded: &HashSet<usize>) -> Vec<RowInfo> {
    let top = headings.iter().map(|heading| heading.level).min().unwrap_or(1);
    // The level of the folded heading whose headings are hidden, while in it.
    let mut hidden_under: Option<u8> = None;
    let mut rows = Vec::with_capacity(headings.len());
    for (index, heading) in headings.iter().enumerate() {
        if let Some(level) = hidden_under {
            if heading.level > level {
                continue;
            }
            hidden_under = None;
        }
        // A heading folds what is under it: the headings that follow it, down to
        // the next one of its own level or above.
        let foldable = headings.get(index + 1).is_some_and(|next| next.level > heading.level);
        let is_folded = foldable && folded.contains(&index);
        if is_folded {
            hidden_under = Some(heading.level);
        }
        rows.push(RowInfo {
            heading: index,
            text: heading.text.clone().into(),
            depth: usize::from(heading.level.saturating_sub(top)),
            foldable,
            folded: is_folded,
            offset: heading.offset,
        });
    }
    rows
}

impl Render for Outline {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let count = self.rows.len();
        let panel = cx.entity().downgrade();
        let rows = self.rows.clone();
        let scroll = self.scroll.clone();
        #[cfg(test)]
        let drawn = self.drawn.clone();
        #[cfg(test)]
        drawn.set(0);
        let body: AnyElement = if count == 0 {
            named(div().p(px(12.)), "no-headings").text_color(theme.text_faint).child("No headings").into_any_element()
        } else {
            let (hover, row_theme) = (theme.surface_hover, theme.clone());
            div()
                .relative()
                .flex_1()
                .overflow_hidden()
                .child(
                    // The list draws no rows without a height of its own: it is
                    // not a flex item, so nothing else gives it one.
                    uniform_list("outline-rows", count, move |range: Range<usize>, _, _| {
                        #[cfg(test)]
                        drawn.set(drawn.get().max(range.len()));
                        rows_in_range(&rows, range, &panel, hover, &row_theme)
                    })
                    .track_scroll(scroll)
                    .h_full(),
                )
                .child(olivin_ui::scrollbar("outline-bar", gpui::Axis::Vertical, &self.scroll))
                .into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(crate::chrome_color(theme.surface, cx))
            .text_color(theme.text)
            .text_size(FONT_UI_SMALL)
            .overflow_hidden()
            .child(body)
    }
}

/// The elements for `range` of the rows: only what the list shows.
fn rows_in_range(
    rows: &Rc<Vec<RowInfo>>,
    range: Range<usize>,
    panel: &WeakEntity<Outline>,
    hover: Hsla,
    theme: &Theme,
) -> Vec<Stateful<Div>> {
    range
        .filter_map(|index| {
            let row = rows.get(index)?;
            let chevron = row.foldable.then(|| {
                let name = if row.folded { IconName::ChevronRight } else { IconName::ChevronDown };
                let toggled = panel.clone();
                let heading = row.heading;
                named(
                    div().flex().flex_none().items_center().justify_center().w(px(CHEVRON)).h_full().cursor_pointer(),
                    format!("outline-fold-{index}"),
                )
                .child(icon(name).size(px(CHEVRON)).text_color(theme.text_faint))
                .on_click(move |_, _, cx| {
                    // The chevron folds the heading; the row's own click jumps to it.
                    cx.stop_propagation();
                    toggled.update(cx, |outline, cx| outline.toggle(heading, cx)).ok();
                })
            });
            let indent = PADDING + row.depth as f32 * INDENT;
            let offset = row.offset;
            let jumped = panel.clone();
            Some(
                named(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .w_full()
                        .h(px(ROW_HEIGHT))
                        .pl(px(indent))
                        .pr(px(PADDING))
                        .rounded(RADIUS_S)
                        .cursor_pointer(),
                    format!("outline-row-{index}"),
                )
                .text_color(theme.text_muted)
                .hover(move |style| style.bg(hover))
                .children(chevron)
                .child(div().flex_1().truncate().child(row.text.clone()))
                .on_click(move |_, _, cx| {
                    jumped.update(cx, |_, cx| cx.emit(OutlineEvent::Jump(offset))).ok();
                }),
            )
        })
        .collect()
}

#[cfg(test)]
impl Outline {
    /// The rows on screen: the text of each heading and how far it is indented.
    pub(crate) fn rows_for_test(&self) -> Vec<(String, usize)> {
        self.rows.iter().map(|row| (row.text.to_string(), row.depth)).collect()
    }

    /// The note whose headings are shown.
    pub(crate) fn note_for_test(&self) -> Option<String> {
        self.note.as_ref().map(|note| note.as_str().to_string())
    }

    /// Whether the heading at `index` in the note is folded away.
    pub(crate) fn folded_for_test(&self, index: usize) -> bool {
        self.folded.contains(&index)
    }

    /// How many rows the last frame drew.
    pub(crate) fn drawn_for_test(&self) -> usize {
        self.drawn.get()
    }
}
