//! The links panel: what points at the open note, and what it points at.
//! Contract: `docs/contracts.md`.

use std::{ops::Range, rc::Rc};

use gpui::{
    AnyElement, Context, Div, EventEmitter, FontWeight, Hsla, IntoElement, Render, SharedString, Stateful,
    UniformListScrollHandle, WeakEntity, Window, div, prelude::*, px, uniform_list,
};
use olivin_core::VaultPath;
use olivin_ui::theme;
use olivin_ui::{FONT_UI_SMALL, IconName, RADIUS_S, Theme, icon};

use crate::named;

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
}

/// One row on screen, owned so it can outlive the paths it was made from.
struct RowInfo {
    path: VaultPath,
    name: SharedString,
    folder: Option<SharedString>,
}

/// The two lists of files around the open note.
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
                        toggle: |panel| panel.backlinks_folded = !panel.backlinks_folded,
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
                        toggle: |panel| panel.outgoing_folded = !panel.outgoing_folded,
                    },
                    &theme,
                    &panel,
                )
                .into_any_element(),
            ]
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme.surface)
            .text_color(theme.text)
            .text_size(FONT_UI_SMALL)
            .border_l_1()
            .border_color(theme.border)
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
    toggle: fn(&mut LinksPanel),
}

/// A heading with its count, and the list under it unless it is folded.
fn section(section: Section<'_>, theme: &Theme, panel: &WeakEntity<LinksPanel>) -> impl IntoElement {
    let Section { title, prefix, rows, folded, scroll, toggle } = section;
    let count = rows.len();
    let chevron = if folded { IconName::ChevronRight } else { IconName::ChevronDown };
    let toggled = panel.clone();
    let heading = named(
        div().flex().items_center().gap_1().w_full().h(px(HEADING_HEIGHT)).px(px(PADDING)).cursor_pointer(),
        format!("{prefix}-heading"),
    )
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
                toggle(panel);
                cx.notify();
            })
            .ok();
    });
    let list: Div = if count == 0 {
        div().px(px(PADDING)).text_color(theme.text_muted).child("None")
    } else {
        let rows = rows.clone();
        let panel = panel.clone();
        let (hover, row_theme) = (theme.surface_hover, theme.clone());
        div().flex_1().overflow_hidden().child(
            // The list draws no rows without a height of its own: it is not a
            // flex item, so nothing else gives it one.
            uniform_list(SharedString::from(format!("{prefix}-rows")), count, move |range, _, _| {
                rows_in_range(&rows, range, prefix, &panel, hover, &row_theme)
            })
            .track_scroll(scroll)
            .h_full(),
        )
    };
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

/// The elements for `range` of the rows: only what the list shows.
fn rows_in_range(
    rows: &Rc<Vec<RowInfo>>,
    range: Range<usize>,
    prefix: &'static str,
    panel: &WeakEntity<LinksPanel>,
    hover: Hsla,
    theme: &Theme,
) -> Vec<Stateful<Div>> {
    range
        .filter_map(|index| {
            let row = rows.get(index)?;
            let path = row.path.clone();
            let panel = panel.clone();
            Some(
                named(
                    div().flex().items_center().w_full().h(px(ROW_HEIGHT)).gap_1().px(px(PADDING)).rounded(RADIUS_S),
                    format!("{prefix}-{index}"),
                )
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .child(div().flex_1().truncate().text_color(theme.text_muted).child(row.name.clone()))
                .when_some(row.folder.clone(), |row, folder| {
                    row.child(div().text_color(theme.text_faint).truncate().child(folder))
                })
                .on_click(move |_, _, cx| {
                    panel.update(cx, |_, cx| cx.emit(LinksPanelEvent::Open(path.clone()))).ok();
                }),
            )
        })
        .collect()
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

    /// Whether each list is folded away, in the order of its heading.
    pub(crate) fn folded_for_test(&self) -> (bool, bool) {
        (self.backlinks_folded, self.outgoing_folded)
    }
}

#[cfg(test)]
mod tests;
