//! The footnotes of the open note: one row for each footnote it defines, then
//! one for each label it refers to and does not define. Contract:
//! `docs/contracts.md`; the look is `docs/design.md`, "Footnotes".

#[cfg(test)]
use std::cell::Cell;
use std::{collections::HashMap, ops::Range, rc::Rc};

use gpui::{
    AnyElement, Context, Div, EventEmitter, Hsla, IntoElement, Render, Stateful, UniformListScrollHandle, WeakEntity,
    Window, div, prelude::*, px, uniform_list,
};
use olivin_markdown::syntax::{LineKind, Prefix, SpanKind, Syntax};
use olivin_ui::theme;
use olivin_ui::{FONT_UI_SMALL, IconName, RADIUS_S, Theme, icon};

use crate::named;

/// The height of one row, in pixels.
const ROW_HEIGHT: f32 = 26.0;
/// How far the rows are kept from the edges of the panel.
const PADDING: f32 = 12.0;
/// The width of the column the label stands in.
const LABEL_WIDTH: f32 = 32.0;
/// The side of the button at the end of a row.
const BUTTON: f32 = 22.0;
/// The side of the icon in that button.
const ICON: f32 = 14.0;
/// The text a row shows in place of the text of a definition the note lacks.
const NO_DEFINITION: &str = "No definition";

/// What the panel tells the rest of the app.
#[derive(Clone, Copy, Debug)]
pub enum FootnotesEvent {
    /// A row was clicked: put the caret at this offset of the note.
    Jump(usize),
}

/// One footnote of the note.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FootnoteRow {
    /// The label, as the note writes it.
    pub(crate) label: String,
    /// The first line of the text of its definition.
    pub(crate) text: String,
    /// Where the text of its definition starts; `None` when nothing defines it.
    pub(crate) definition: Option<usize>,
    /// Where its first reference starts; `None` when nothing refers to it.
    pub(crate) reference: Option<usize>,
}

impl FootnoteRow {
    /// Whether nothing refers to the row's footnote.
    pub(crate) fn unused(&self) -> bool {
        self.definition.is_some() && self.reference.is_none()
    }

    /// What a click on the row goes to: the definition, else the reference it lacks.
    fn target(&self) -> Option<usize> {
        self.definition.or(self.reference)
    }

    /// The text the row shows: the first line of the definition, or that there is none.
    pub(crate) fn shown(&self) -> &str {
        if self.definition.is_some() { &self.text } else { NO_DEFINITION }
    }
}

/// The footnotes of a note: its definitions in the order of the note, then the
/// labels it refers to and does not define, in the order of their first reference.
pub(crate) fn rows(text: &str) -> Vec<FootnoteRow> {
    let syntax = olivin_markdown::syntax(text);
    // A label is compared without case, as the editor compares it.
    let mut rows: Vec<FootnoteRow> = Vec::new();
    let mut defined: HashMap<String, usize> = HashMap::new();
    for line in &syntax.lines {
        for prefix in &line.prefix {
            let Prefix::Footnote { marker } = prefix else { continue };
            // A continuation line of a definition has an empty marker.
            let Some(label) = text.get(marker.clone()).and_then(label_of) else { continue };
            let key = label.to_lowercase();
            if defined.contains_key(&key) {
                continue;
            }
            let text = text.get(marker.end..line.range.end).unwrap_or_default().trim_end();
            defined.insert(key, rows.len());
            rows.push(FootnoteRow {
                label: label.to_owned(),
                text: text.to_owned(),
                definition: Some(marker.end),
                reference: None,
            });
        }
    }
    let mut undefined: Vec<FootnoteRow> = Vec::new();
    let mut referred: HashMap<String, ()> = HashMap::new();
    for (start, label) in references(text, &syntax) {
        let key = label.to_lowercase();
        if let Some(index) = defined.get(&key) {
            if let Some(row) = rows.get_mut(*index)
                && row.reference.is_none()
            {
                row.reference = Some(start);
            }
        } else if referred.insert(key, ()).is_none() {
            undefined.push(FootnoteRow { label, text: String::new(), definition: None, reference: Some(start) });
        }
    }
    rows.append(&mut undefined);
    rows
}

/// Every reference of the note, with its offset, in the order of the note.
fn references(text: &str, syntax: &Syntax) -> Vec<(usize, String)> {
    let mut found: Vec<(usize, String)> = Vec::new();
    for line in &syntax.lines {
        // Code and every other block that shows its text as it is holds no reference.
        if matches!(
            line.kind,
            LineKind::Fence
                | LineKind::Code
                | LineKind::FrontMatter
                | LineKind::FrontMatterEdge
                | LineKind::Math
                | LineKind::MathEdge
                | LineKind::Html
        ) {
            continue;
        }
        let spans = syntax.spans.get(line.spans.clone()).unwrap_or(&[]);
        // A label no definition matches is no reference to the syntax: its `[^x]`
        // is in no span, so the text is read where the syntax draws it as it is.
        for span in spans.iter().filter(|span| matches!(span.kind, SpanKind::FootnoteRef)) {
            if let Some(label) = text.get(span.range.clone()).and_then(label_of_ref) {
                found.push((span.range.start, label.to_owned()));
            }
        }
        let mut drawn = line.prefix.iter().map(prefix_range).collect::<Vec<_>>();
        drawn.extend(
            spans.iter().filter(|span| !matches!(span.kind, SpanKind::FootnoteRef)).map(|span| span.range.clone()),
        );
        let prefix = line.range.start;
        let line_text = text.get(line.range.clone()).unwrap_or_default();
        let mut at = 0;
        while let Some(found_at) = line_text.get(at..).and_then(|rest| rest.find("[^")) {
            let open = at + found_at;
            let Some(close) = line_text.get(open + 2..).and_then(|rest| rest.find(']')) else { break };
            let start = prefix + open;
            let label = line_text.get(open + 2..open + 2 + close).unwrap_or_default();
            let escaped = open > 0 && line_text.as_bytes().get(open - 1) == Some(&b'\\');
            if !escaped && is_label(label) && !drawn.iter().any(|range| range.contains(&start)) {
                found.push((start, label.to_owned()));
            }
            at = open + 2 + close + 1;
        }
    }
    found
}

/// The range a block's marker takes from a line.
fn prefix_range(prefix: &Prefix) -> Range<usize> {
    match prefix {
        Prefix::Quote { marker, .. } | Prefix::Item { marker, .. } | Prefix::Footnote { marker } => marker.clone(),
    }
}

/// Whether a label could be a footnote's: footnote labels hold no space.
fn is_label(label: &str) -> bool {
    !label.is_empty() && label.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_')
}

/// The label of a `[^label]: ` marker, without its brackets and colon.
fn label_of(marker: &str) -> Option<&str> {
    let label = marker.strip_prefix("[^")?.split_once("]:")?.0;
    (!label.is_empty()).then_some(label)
}

/// The label of a `[^label]` reference, without its brackets.
fn label_of_ref(reference: &str) -> Option<&str> {
    let label = reference.strip_prefix("[^")?.strip_suffix(']')?;
    is_label(label).then_some(label)
}

/// The footnotes of the open note.
pub struct Footnotes {
    rows: Rc<Vec<FootnoteRow>>,
    scroll: UniformListScrollHandle,
    /// How many rows the last frame drew, for the test of a long note.
    #[cfg(test)]
    drawn: Rc<Cell<usize>>,
    /// How many times the rows were worked out, for the test of a frame or a key
    /// that changes nothing.
    #[cfg(test)]
    computed: Rc<Cell<usize>>,
}

impl EventEmitter<FootnotesEvent> for Footnotes {}

impl Footnotes {
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self {
            rows: Rc::new(Vec::new()),
            scroll: UniformListScrollHandle::new(),
            #[cfg(test)]
            drawn: Rc::new(Cell::new(0)),
            #[cfg(test)]
            computed: Rc::new(Cell::new(0)),
        }
    }

    /// Shows the footnotes of `note`.
    pub(crate) fn set_rows(&mut self, rows: Vec<FootnoteRow>, cx: &mut Context<Self>) {
        self.rows = Rc::new(rows);
        #[cfg(test)]
        self.computed.set(self.computed.get() + 1);
        cx.notify();
    }
}

impl Render for Footnotes {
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
            named(div().p(px(PADDING)), "no-footnotes")
                .text_color(theme.text_faint)
                .child("No footnotes")
                .into_any_element()
        } else {
            let (hover, row_theme) = (theme.surface_hover, theme.clone());
            div()
                .relative()
                .flex_1()
                .overflow_hidden()
                .child(
                    // The list draws no rows without a height of its own, as in the outline.
                    uniform_list("footnotes-rows", count, move |range: Range<usize>, _, _| {
                        #[cfg(test)]
                        drawn.set(drawn.get().max(range.len()));
                        rows_in_range(&rows, range, &panel, hover, &row_theme)
                    })
                    .track_scroll(scroll)
                    .h_full(),
                )
                .child(olivin_ui::scrollbar("footnotes-bar", gpui::Axis::Vertical, &self.scroll))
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
    rows: &Rc<Vec<FootnoteRow>>,
    range: Range<usize>,
    panel: &WeakEntity<Footnotes>,
    hover: Hsla,
    theme: &Theme,
) -> Vec<Stateful<Div>> {
    range
        .filter_map(|index| {
            let row = rows.get(index)?;
            let button = row.reference.map(|offset| {
                let jumped = panel.clone();
                named(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(BUTTON))
                        .rounded(RADIUS_S)
                        .cursor_pointer()
                        .opacity(0.)
                        .group_hover("footnotes-row", |style| style.opacity(1.))
                        .hover(|style| style.bg(theme.control)),
                    format!("footnote-reference-{index}"),
                )
                .child(icon(IconName::ArrowUp).size(px(ICON)).text_color(theme.text_muted))
                .tooltip(olivin_ui::tooltip("Go to the reference"))
                .on_click(move |_, _, cx| {
                    // The button goes to the reference; the row's own click jumps to it.
                    cx.stop_propagation();
                    jumped.update(cx, |_, cx| cx.emit(FootnotesEvent::Jump(offset))).ok();
                })
            });
            let colour = if row.definition.is_none() {
                theme.error
            } else if row.unused() {
                theme.text_faint
            } else {
                theme.text_muted
            };
            let target = row.target();
            let jumped = panel.clone();
            Some(
                named(
                    div()
                        .group("footnotes-row")
                        .flex()
                        .items_center()
                        .gap_1()
                        .w_full()
                        .h(px(ROW_HEIGHT))
                        .px(px(PADDING))
                        .rounded(RADIUS_S)
                        .cursor_pointer(),
                    format!("footnote-row-{index}"),
                )
                .hover(move |style| style.bg(hover))
                .child(
                    div()
                        .w(px(LABEL_WIDTH))
                        .flex_none()
                        .truncate()
                        .text_color(theme.text_faint)
                        .child(format!("{}.", row.label)),
                )
                .child(div().flex_1().truncate().text_color(colour).child(row.shown().to_owned()))
                .children(button)
                .on_click(move |_, _, cx| {
                    if let Some(target) = target {
                        jumped.update(cx, |_, cx| cx.emit(FootnotesEvent::Jump(target))).ok();
                    }
                }),
            )
        })
        .collect()
}

#[cfg(test)]
impl Footnotes {
    /// The rows on screen: the label, the text drawn under it, whether the
    /// footnote is unused.
    pub(crate) fn rows_for_test(&self) -> Vec<(String, String, bool)> {
        self.rows.iter().map(|row| (row.label.clone(), row.shown().to_owned(), row.unused())).collect()
    }

    /// How many rows the last frame drew.
    pub(crate) fn drawn_for_test(&self) -> usize {
        self.drawn.get()
    }

    /// How many times the rows were worked out since the panel was made.
    pub(crate) fn computed_for_test(&self) -> usize {
        self.computed.get()
    }
}
