//! The footnotes of the open note: one row for each footnote it defines, then
//! one for each label it refers to and does not define. Contract:
//! `docs/contracts.md`; the look is `docs/design.md`, "Footnotes".

#[cfg(test)]
use std::cell::Cell;
use std::{collections::HashMap, ops::Range, rc::Rc};

use gpui::{
    AnyElement, Context, Div, Entity, EventEmitter, Focusable, Hsla, IntoElement, KeyDownEvent, Render, Stateful,
    UniformListScrollHandle, WeakEntity, Window, div, prelude::*, px, uniform_list,
};
use olivin_editor::{Editor, Mode};
use olivin_markdown::syntax::{LineKind, Prefix, SpanKind, Syntax, inline_footnote};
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
    let mut number = 0;
    for span in syntax.spans.iter().filter(|span| matches!(span.kind, SpanKind::FootnoteRef)) {
        let Some(body) = text.get(span.range.clone()).and_then(inline_footnote) else { continue };
        number += 1;
        rows.push(FootnoteRow {
            label: format!("^{number}"),
            text: body.to_owned(),
            definition: Some(span.range.start + 2),
            reference: Some(span.range.start),
        });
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
    rows.sort_by_key(|row| row.definition);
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
        drawn.extend(spans.iter().map(|span| span.range.clone()));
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

struct Draft {
    field: Entity<Editor>,
    original: FootnoteRow,
    range: Range<usize>,
    before: String,
    problem: Option<&'static str>,
}

/// The footnotes of the open note.
pub struct Footnotes {
    source: Option<WeakEntity<Editor>>,
    draft: Option<Draft>,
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
            source: None,
            draft: None,
            scroll: UniformListScrollHandle::new(),
            #[cfg(test)]
            drawn: Rc::new(Cell::new(0)),
            #[cfg(test)]
            computed: Rc::new(Cell::new(0)),
        }
    }

    fn begin(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(index).cloned() else { return };
        let Some(start) = row.definition else { return };
        let Some(note) = self.source.as_ref().and_then(WeakEntity::upgrade) else { return };
        let source = note.read(cx);
        if source.mode() == Mode::Reading {
            return;
        }
        let text = source.text();
        let mut end = start + row.text.len();
        let inline = row.label.starts_with('^');
        if !inline {
            let syntax = olivin_markdown::syntax(text);
            let line = syntax.lines.partition_point(|line| line.range.end < start);
            for next in syntax.lines.iter().skip(line + 1) {
                if !next.prefix.iter().any(|prefix| matches!(prefix, Prefix::Footnote {marker} if marker.is_empty())) {
                    break;
                }
                end = next.range.end;
            }
        }
        let range = start..end;
        let Some(before) = text.get(range.clone()).filter(|body| body.starts_with(&row.text)).map(str::to_owned) else {
            return;
        };
        let field = cx.new(|cx| {
            if inline {
                Editor::single_line(before.clone(), "Footnote", cx)
            } else {
                let mut editor = Editor::new(before.clone(), cx);
                editor.set_mode(Mode::Source, cx);
                editor
            }
        });
        field.update(cx, |field, cx| field.select_all(cx));
        window.focus(&field.read(cx).focus_handle(cx));
        self.draft = Some(Draft { field, original: row, range, before, problem: None });
        cx.notify();
    }

    fn finish(&mut self, save: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut draft) = self.draft.take() else { return };
        cx.notify();
        let Some(note) = self.source.as_ref().and_then(WeakEntity::upgrade) else { return };
        if save {
            // Validate this submission independently of a previous rejected edit.
            draft.problem = None;
            let text = draft.field.read(cx).text().to_owned();
            let inline = draft.original.label.starts_with('^');
            let source = note.read(cx);
            if source.mode() == Mode::Reading
                || source.text().get(draft.range.clone()) != Some(&draft.before)
                || !rows(source.text()).contains(&draft.original)
            {
                draft.problem = Some("The note changed. Reopen this footnote.");
            } else if inline && inline_footnote(&format!("^[{text}]")) != Some(text.as_str()) {
                draft.problem = Some("Enter text with balanced brackets.");
            } else if text != draft.before {
                let text = if inline {
                    text
                } else {
                    text.split('\n')
                        .enumerate()
                        .map(|(i, line)| {
                            if i == 0 || line.is_empty() || line.starts_with("    ") || line.starts_with('\t') {
                                line.to_owned()
                            } else {
                                format!("    {line}")
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                let edit = olivin_core::Edit { range: draft.range.clone(), text };
                if !note.update(cx, |note, cx| note.edit(&edit, cx)) {
                    draft.problem = Some("Could not edit this footnote.");
                }
            }
            if draft.problem.is_some() {
                self.draft = Some(draft);
                return;
            }
        }
        // Return keyboard actions to the source before the draft editor leaves the window.
        window.focus(&note.focus_handle(cx));
        cx.emit(FootnotesEvent::Jump(draft.range.start));
    }

    /// Shows the footnotes of `note`.
    pub(crate) fn set_rows(
        &mut self,
        rows: Vec<FootnoteRow>,
        source: Option<WeakEntity<Editor>>,
        cx: &mut Context<Self>,
    ) {
        if self.source != source {
            self.draft = None;
        }
        self.source = source;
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
        let editable = self
            .source
            .as_ref()
            .and_then(WeakEntity::upgrade)
            .is_some_and(|note| note.read(cx).mode() != Mode::Reading);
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
                        rows_in_range(&rows, range, &panel, hover, &row_theme, editable)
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
            .when_some(self.draft.as_ref(), |this, draft| {
                let inline = draft.original.label.starts_with('^');
                this.child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .gap_1()
                        .p(px(PADDING))
                        .child(div().h(px(if inline { 28. } else { 96. })).bg(theme.control).child(draft.field.clone()))
                        .when_some(draft.problem, |this, text| this.child(div().text_color(theme.error).child(text)))
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .child(
                                    named(div().cursor_pointer().text_color(theme.text), "footnote-save")
                                        .child("Save")
                                        .on_click(cx.listener(|this, _, window, cx| this.finish(true, window, cx))),
                                )
                                .child(
                                    named(div().cursor_pointer().text_color(theme.text_muted), "footnote-cancel")
                                        .child("Cancel")
                                        .on_click(cx.listener(|this, _, window, cx| this.finish(false, window, cx))),
                                ),
                        )
                        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                            let key = event.keystroke.key.as_str();
                            if key == "escape" || (inline && key == "enter") {
                                cx.stop_propagation();
                                this.finish(key == "enter", window, cx);
                            }
                        })),
                )
            })
    }
}

/// The elements for `range` of the rows: only what the list shows.
fn rows_in_range(
    rows: &Rc<Vec<FootnoteRow>>,
    range: Range<usize>,
    panel: &WeakEntity<Footnotes>,
    hover: Hsla,
    theme: &Theme,
    editable: bool,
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
            let edit = (editable && row.definition.is_some()).then(|| {
                let panel = panel.clone();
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
                    format!("footnote-edit-{index}"),
                )
                .child(icon(IconName::Edit).size(px(ICON)).text_color(theme.text_muted))
                .tooltip(olivin_ui::tooltip("Edit footnote"))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    panel.update(cx, |panel, cx| panel.begin(index, window, cx)).ok();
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
                .children(edit)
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
    pub(crate) fn editing_for_test(&self) -> bool {
        self.draft.is_some()
    }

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
