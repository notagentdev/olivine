//! The links panel: what points at the open note, and what it points at.
//! Contract: `docs/contracts.md`.

use std::{ops::Range, rc::Rc};

use gpui::{
    AnyElement, Context, Div, EventEmitter, FontWeight, IntoElement, Pixels, Render, ScrollStrategy, SharedString,
    Stateful, UniformListScrollHandle, WeakEntity, Window, div, prelude::*, px, uniform_list,
};
use olivin_core::VaultPath;
use olivin_index::{LineHit, SearchResult};
use olivin_ui::theme;
use olivin_ui::{FONT_UI_SMALL, FONT_UI_SMALLER, IconName, RADIUS_S, Theme, icon};

use crate::{named, search_panel};

/// The height of one row, in pixels.
const ROW_HEIGHT: f32 = 26.0;
/// The height of a heading row.
const HEADING_HEIGHT: f32 = 28.0;
/// The side of a chevron, and of the icons in a row.
const ICON: f32 = 14.0;
/// How far the rows are kept from the edges of the panel.
const PADDING: f32 = 8.0;

/// What the panel tells the rest of the app.
#[derive(Clone, Debug)]
pub enum LinksPanelEvent {
    /// A row was clicked: show that file.
    Open(VaultPath),
    /// The unlinked mentions heading was folded or unfolded.
    ToggleUnlinked,
    /// Show a note at this mention.
    OpenUnlinked(VaultPath, Rc<LineHit>),
    /// Replace this mention with a link to the active note.
    LinkUnlinked(VaultPath, Rc<LineHit>),
}

/// One row on screen, owned so it can outlive the paths it was made from.
#[derive(Clone)]
struct RowInfo {
    path: VaultPath,
    name: SharedString,
    folder: Option<SharedString>,
}

#[derive(Clone)]
enum UnlinkedRow {
    Note(RowInfo),
    Line(VaultPath, Rc<LineHit>),
}

#[derive(Default)]
enum UnlinkedState {
    #[default]
    Idle,
    Searching,
    Ready {
        count: usize,
        rows: Rc<Vec<UnlinkedRow>>,
    },
}

/// The links and unlinked mentions around the open note.
pub struct LinksPanel {
    note: Option<VaultPath>,
    backlinks: Rc<Vec<RowInfo>>,
    outgoing: Rc<Vec<RowInfo>>,
    /// Whether the "Linked mentions" list is folded away.
    backlinks_folded: bool,
    /// Whether the "Outgoing links" list is folded away.
    outgoing_folded: bool,
    backlinks_scroll: UniformListScrollHandle,
    outgoing_scroll: UniformListScrollHandle,
    unlinked_folded: bool,
    unlinked: UnlinkedState,
    unlinked_scroll: UniformListScrollHandle,
}

impl EventEmitter<LinksPanelEvent> for LinksPanel {}

impl LinksPanel {
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self {
            note: None,
            backlinks: Rc::new(Vec::new()),
            outgoing: Rc::new(Vec::new()),
            backlinks_folded: false,
            outgoing_folded: false,
            backlinks_scroll: UniformListScrollHandle::new(),
            outgoing_scroll: UniformListScrollHandle::new(),
            unlinked_folded: true,
            unlinked: UnlinkedState::Idle,
            unlinked_scroll: UniformListScrollHandle::new(),
        }
    }

    /// Shows the links of `note`, or says there is no note.
    pub fn set_links(
        &mut self,
        note: Option<VaultPath>,
        backlinks: Vec<VaultPath>,
        outgoing: Vec<VaultPath>,
        cx: &mut Context<Self>,
    ) {
        self.note = note;
        self.backlinks = Rc::new(backlinks.iter().map(row).collect());
        self.outgoing = Rc::new(outgoing.iter().map(row).collect());
        cx.notify();
    }

    pub(crate) fn unlinked_folded(&self) -> bool {
        self.unlinked_folded
    }

    pub(crate) fn reset_unlinked(&mut self, searching: bool, cx: &mut Context<Self>) {
        self.unlinked = if searching { UnlinkedState::Searching } else { UnlinkedState::Idle };
        cx.notify();
    }

    pub(crate) fn set_unlinked_results(&mut self, results: Vec<SearchResult>, cx: &mut Context<Self>) {
        let count = results.len();
        let mut rows = Vec::new();
        for result in results {
            rows.push(UnlinkedRow::Note(row(&result.path)));
            rows.extend(result.lines.into_iter().map(|hit| UnlinkedRow::Line(result.path.clone(), Rc::new(hit))));
        }
        self.unlinked = UnlinkedState::Ready { count, rows: Rc::new(rows) };
        self.unlinked_scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// A frame of the previous result can still receive a click before redraw.
    pub(crate) fn has_unlinked_hit(&self, path: &VaultPath, hit: &Rc<LineHit>) -> bool {
        matches!(&self.unlinked, UnlinkedState::Ready { rows, .. } if rows.iter().any(|row| row.is_hit(path, hit)))
    }

    pub(crate) fn remove_unlinked_hit(
        &mut self,
        path: &VaultPath,
        hit: &Rc<LineHit>,
        added: usize,
        cx: &mut Context<Self>,
    ) {
        let UnlinkedState::Ready { count, rows } = &mut self.unlinked else { return };
        let rows = Rc::make_mut(rows);
        rows.retain_mut(|row| {
            if row.is_hit(path, hit) {
                return false;
            }
            if let UnlinkedRow::Line(from, next) = row
                && from == path
                && next.offset > hit.offset
            {
                Rc::make_mut(next).offset += added;
            }
            true
        });
        if !rows.iter().any(|row| matches!(row, UnlinkedRow::Line(from, _) if from == path)) {
            rows.retain(|row| {
                let keep = !matches!(row, UnlinkedRow::Note(file) if &file.path == path);
                *count -= usize::from(!keep);
                keep
            });
        }
        cx.notify();
    }
}

impl UnlinkedRow {
    fn is_hit(&self, path: &VaultPath, hit: &Rc<LineHit>) -> bool {
        matches!(self, Self::Line(from, item) if from == path && Rc::ptr_eq(hit, item))
    }
}

/// What one row says about a file: its name without the extension, and the
/// folder it is in when it is not at the root.
fn row(path: &VaultPath) -> RowInfo {
    RowInfo {
        path: path.clone(),
        name: path.stem().to_string().into(),
        folder: path.parent().map(|folder| folder.as_str().to_string().into()),
    }
}

impl Render for LinksPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let panel = cx.entity().downgrade();
        let body: Vec<AnyElement> = if self.note.is_none() {
            vec![named(div().p_2().text_color(theme.text_muted), "no-note").child("No note open").into_any_element()]
        } else {
            vec![
                section(
                    Section {
                        title: "Linked mentions",
                        prefix: "backlinks",
                        rows: &self.backlinks,
                        folded: self.backlinks_folded,
                        scroll: self.backlinks_scroll.clone(),
                        toggle: |panel, _| panel.backlinks_folded = !panel.backlinks_folded,
                    },
                    &theme,
                    &panel,
                )
                .into_any_element(),
                section(
                    Section {
                        title: "Outgoing links",
                        prefix: "links",
                        rows: &self.outgoing,
                        folded: self.outgoing_folded,
                        scroll: self.outgoing_scroll.clone(),
                        toggle: |panel, _| panel.outgoing_folded = !panel.outgoing_folded,
                    },
                    &theme,
                    &panel,
                )
                .into_any_element(),
                self.unlinked_section(&theme, &panel).into_any_element(),
            ]
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(crate::chrome_color(theme.surface, cx))
            .text_color(theme.text)
            .text_size(FONT_UI_SMALL)
            .overflow_hidden()
            .children(body)
    }
}

/// One of the two lists: what it says, its rows, its scroll, and whether it is
/// folded. `toggle` folds it and unfolds it again.
struct Section<'a> {
    title: &'static str,
    prefix: &'static str,
    rows: &'a Rc<Vec<RowInfo>>,
    folded: bool,
    scroll: UniformListScrollHandle,
    toggle: fn(&mut LinksPanel, &mut Context<LinksPanel>),
}

/// A heading with its count, and the list under it unless it is folded.
fn section(section: Section<'_>, theme: &Theme, panel: &WeakEntity<LinksPanel>) -> impl IntoElement {
    let Section { title, prefix, rows, folded, scroll, toggle } = section;
    let count = rows.len();
    let heading = section_heading(title, prefix, count, folded, theme, panel, toggle);
    let list: Div = if count == 0 {
        div().px(px(PADDING)).text_color(theme.text_muted).child("None")
    } else {
        let rows = rows.clone();
        let panel = panel.clone();
        let row_theme = theme.clone();
        div()
            .relative()
            .flex_1()
            .overflow_hidden()
            .child(
                // The list draws no rows without a height of its own: it is not a
                // flex item, so nothing else gives it one.
                uniform_list(SharedString::from(format!("{prefix}-rows")), count, move |range: Range<usize>, _, _| {
                    range
                        .filter_map(|index| rows.get(index).map(|row| file_row(row, prefix, index, &panel, &row_theme)))
                        .collect::<Vec<_>>()
                })
                .track_scroll(scroll.clone())
                .h_full(),
            )
            .child(olivin_ui::scrollbar(SharedString::from(format!("{prefix}-bar")), gpui::Axis::Vertical, &scroll))
    };
    section_body(heading, list, folded, theme)
}

fn section_heading(
    title: &'static str,
    prefix: &'static str,
    count: usize,
    folded: bool,
    theme: &Theme,
    panel: &WeakEntity<LinksPanel>,
    toggle: fn(&mut LinksPanel, &mut Context<LinksPanel>),
) -> Stateful<Div> {
    let chevron = if folded { IconName::ChevronRight } else { IconName::ChevronDown };
    let toggled = panel.clone();
    named(
        div().flex().items_center().gap_1().w_full().h(px(HEADING_HEIGHT)).px(px(PADDING)).cursor_pointer(),
        format!("{prefix}-heading"),
    )
    .flex_shrink_0()
    .hover(|style| style.bg(theme.surface_hover))
    .child(icon(chevron).size(px(ICON)).text_color(theme.text_faint))
    .child(
        div()
            .flex_1()
            .truncate()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.text_muted)
            .child(SharedString::from(title)),
    )
    .child(badge(count, prefix, theme))
    .on_click(move |_, _, cx| {
        toggled
            .update(cx, |panel, cx| {
                toggle(panel, cx);
                cx.notify();
            })
            .ok();
    })
}

fn section_body(heading: Stateful<Div>, list: Div, folded: bool, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .when(!folded, |this| this.flex_1())
        .overflow_hidden()
        .border_b_1()
        .border_color(theme.border)
        .child(heading)
        .when(!folded, |this| this.child(list))
}

/// The count at the right end of a heading: the number alone, on a badge.
fn badge(count: usize, prefix: &'static str, theme: &Theme) -> Stateful<Div> {
    named(
        div()
            .flex_shrink_0()
            .px(px(4.))
            .py(px(1.))
            .rounded(RADIUS_S)
            .bg(theme.badge)
            .text_size(px(10.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.text_muted),
        format!("{prefix}-count"),
    )
    .child(count.to_string())
}

fn file_row(
    row: &RowInfo,
    prefix: &'static str,
    index: usize,
    panel: &WeakEntity<LinksPanel>,
    theme: &Theme,
) -> Stateful<Div> {
    let path = row.path.clone();
    let panel = panel.clone();
    named(
        div().flex().items_center().w_full().h(px(ROW_HEIGHT)).gap_1().px(px(PADDING)).rounded(RADIUS_S),
        format!("{prefix}-{index}"),
    )
    .cursor_pointer()
    .hover(|style| style.bg(theme.surface_hover))
    .on_hover(crate::workspace::preview::file_hover(&panel, &path))
    .child(div().flex_1().truncate().text_color(theme.text_muted).child(row.name.clone()))
    .when_some(row.folder.clone(), |row, folder| row.child(div().text_color(theme.text_faint).truncate().child(folder)))
    .on_click(move |_, _, cx| {
        panel.update(cx, |_, cx| cx.emit(LinksPanelEvent::Open(path.clone()))).ok();
    })
}

impl LinksPanel {
    fn unlinked_section(&self, theme: &Theme, panel: &WeakEntity<Self>) -> Div {
        let count = match &self.unlinked {
            UnlinkedState::Ready { count, .. } => *count,
            _ => 0,
        };
        let heading =
            section_heading("Unlinked mentions", "unlinked", count, self.unlinked_folded, theme, panel, |panel, cx| {
                panel.unlinked_folded = !panel.unlinked_folded;
                cx.emit(LinksPanelEvent::ToggleUnlinked);
            });
        let list = match &self.unlinked {
            UnlinkedState::Idle => div(),
            UnlinkedState::Searching => div().child(
                named(div().px(px(PADDING)).text_color(theme.text_faint), "unlinked-searching").child("Searching…"),
            ),
            UnlinkedState::Ready { rows, .. } if rows.is_empty() => {
                div().px(px(PADDING)).text_color(theme.text_muted).child("None")
            }
            UnlinkedState::Ready { rows, .. } => {
                let (rows, panel, theme) = (rows.clone(), panel.clone(), theme.clone());
                let place = self.unlinked_scroll.clone();
                div()
                    .relative()
                    .flex_1()
                    .overflow_hidden()
                    .child(
                        uniform_list("unlinked-rows", rows.len(), move |range: Range<usize>, window, _| {
                            let width = search_panel::drawn_width(&place, window);
                            range
                                .filter_map(|index| {
                                    Some(match rows.get(index)? {
                                        UnlinkedRow::Note(row) => {
                                            file_row(row, "unlinked-note", index, &panel, &theme).into_any_element()
                                        }
                                        UnlinkedRow::Line(path, hit) => {
                                            unlinked_line(path, hit, index, width, &panel, &theme).into_any_element()
                                        }
                                    })
                                })
                                .collect::<Vec<_>>()
                        })
                        .track_scroll(self.unlinked_scroll.clone())
                        .h_full(),
                    )
                    .child(olivin_ui::scrollbar("unlinked-bar", gpui::Axis::Vertical, &self.unlinked_scroll))
            }
        };
        section_body(heading, list, self.unlinked_folded, theme)
    }
}

fn unlinked_line(
    path: &VaultPath,
    hit: &Rc<LineHit>,
    index: usize,
    width: Pixels,
    panel: &WeakEntity<LinksPanel>,
    theme: &Theme,
) -> Div {
    let (open, link) = (
        LinksPanelEvent::OpenUnlinked(path.clone(), hit.clone()),
        LinksPanelEvent::LinkUnlinked(path.clone(), hit.clone()),
    );
    let (open_panel, link_panel) = (panel.clone(), panel.clone());
    let parts = search_panel::parts(&hit.text, &hit.matches);
    div()
        .flex()
        .items_center()
        .h(px(ROW_HEIGHT))
        .w_full()
        .pr(px(PADDING))
        .text_size(FONT_UI_SMALLER)
        .child(
            named(
                div().flex().flex_1().items_center().h_full().pl(px(PADDING + 16.)).overflow_hidden().cursor_pointer(),
                format!("unlinked-line-{index}"),
            )
            .hover(|style| style.bg(theme.surface_hover))
            .children(search_panel::in_view(&parts, width).iter().map(|(text, marked)| {
                search_panel::part(text, *marked, theme).when(*marked, |part| part.font_weight(FontWeight::SEMIBOLD))
            }))
            .when_some(search_panel::whole_line(&parts, width), |row, line| row.tooltip(line))
            .on_click(move |_, _, cx| {
                open_panel.update(cx, |_, cx| cx.emit(open.clone())).ok();
            }),
        )
        .child(
            named(
                div().flex_shrink_0().px_1().rounded(RADIUS_S).cursor_pointer().text_color(theme.accent_text),
                format!("unlinked-link-{index}"),
            )
            .hover(|style| style.bg(theme.surface_hover))
            .child("Link")
            .on_click(move |_, _, cx| {
                link_panel.update(cx, |_, cx| cx.emit(link.clone())).ok();
            }),
        )
}

/// What a heading says in the tests: its name and how many rows it has.
#[cfg(test)]
fn heading(title: &str, count: usize) -> String {
    format!("{title} ({count})")
}

#[cfg(test)]
impl LinksPanel {
    /// The file whose links are shown.
    pub(crate) fn note_for_test(&self) -> Option<String> {
        self.note.as_ref().map(|note| note.as_str().to_string())
    }

    /// The names in the "Linked mentions" list, top to bottom.
    pub(crate) fn backlinks_for_test(&self) -> Vec<String> {
        self.backlinks.iter().map(|row| row.name.to_string()).collect()
    }

    /// The names in the "Outgoing links" list, top to bottom.
    pub(crate) fn outgoing_for_test(&self) -> Vec<String> {
        self.outgoing.iter().map(|row| row.name.to_string()).collect()
    }

    /// The two headings as drawn, each with its count.
    pub(crate) fn headings_for_test(&self) -> (String, String) {
        (heading("Linked mentions", self.backlinks.len()), heading("Outgoing links", self.outgoing.len()))
    }

    pub(crate) fn unlinked_for_test(&self) -> Option<(usize, Vec<String>)> {
        let UnlinkedState::Ready { count, rows } = &self.unlinked else { return None };
        let labels = rows
            .iter()
            .map(|row| match row {
                UnlinkedRow::Note(file) => file.name.to_string(),
                UnlinkedRow::Line(_, hit) => hit.text.clone(),
            })
            .collect();
        Some((*count, labels))
    }

    /// Whether each of the first two lists is folded away, in order.
    pub(crate) fn folded_for_test(&self) -> (bool, bool) {
        (self.backlinks_folded, self.outgoing_folded)
    }
}

#[cfg(test)]
mod tests;
