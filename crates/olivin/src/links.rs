//! The links panel: what points at the open note, and what it points at.
//! Contract: `docs/contracts.md`.

use std::{ops::Range, rc::Rc};

use gpui::{
    AnyElement, Context, Div, EventEmitter, Hsla, IntoElement, Render, SharedString, Stateful, UniformListScrollHandle,
    WeakEntity, Window, div, prelude::*, px, uniform_list,
};
use olivin_core::VaultPath;
use olivin_ui::Theme;
use olivin_ui::theme;

use crate::named;

const ROW_HEIGHT: f32 = 22.0;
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
                section("Linked from", "backlinks", &self.backlinks, self.backlinks_scroll.clone(), &theme, &panel)
                    .into_any_element(),
                section("Links to", "links", &self.outgoing, self.outgoing_scroll.clone(), &theme, &panel)
                    .into_any_element(),
            ]
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme.surface)
            .text_color(theme.text)
            .text_sm()
            .border_l_1()
            .border_color(theme.border)
            .overflow_hidden()
            .children(body)
    }
}

/// What a heading says: its name and how many rows it has.
fn heading(title: &str, count: usize) -> String {
    format!("{title} ({count})")
}

/// A heading with its count and the list under it.
fn section(
    title: &'static str,
    prefix: &'static str,
    rows: &Rc<Vec<RowInfo>>,
    scroll: UniformListScrollHandle,
    theme: &Theme,
    panel: &WeakEntity<LinksPanel>,
) -> impl IntoElement {
    let count = rows.len();
    let heading = named(div().px_2().py_1().text_xs().text_color(theme.text_muted), format!("{prefix}-count"))
        .child(heading(title, count));
    let list: Div = if count == 0 {
        div().px_2().child("None")
    } else {
        let rows = rows.clone();
        let panel = panel.clone();
        let (hover, muted) = (theme.surface_hover, theme.text_muted);
        div().flex_1().overflow_hidden().child(
            // The list draws no rows without a height of its own: it is not a
            // flex item, so nothing else gives it one.
            uniform_list(SharedString::from(format!("{prefix}-rows")), count, move |range, _, _| {
                rows_in_range(&rows, range, prefix, &panel, hover, muted)
            })
            .track_scroll(scroll)
            .h_full(),
        )
    };
    div()
        .flex()
        .flex_col()
        .flex_1()
        .overflow_hidden()
        .border_b_1()
        .border_color(theme.border)
        .child(heading)
        .child(list)
}

/// The elements for `range` of the rows: only what the list shows.
fn rows_in_range(
    rows: &Rc<Vec<RowInfo>>,
    range: Range<usize>,
    prefix: &'static str,
    panel: &WeakEntity<LinksPanel>,
    hover: Hsla,
    muted: Hsla,
) -> Vec<Stateful<Div>> {
    range
        .filter_map(|index| {
            let row = rows.get(index)?;
            let path = row.path.clone();
            let panel = panel.clone();
            Some(
                named(
                    div().flex().items_center().w_full().h(px(ROW_HEIGHT)).gap_1().pr(px(PADDING)),
                    format!("{prefix}-{index}"),
                )
                .pl(px(PADDING))
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .child(div().flex_1().truncate().child(row.name.clone()))
                .when_some(row.folder.clone(), |row, folder| {
                    row.child(div().text_xs().text_color(muted).truncate().child(folder))
                })
                .on_click(move |_, _, cx| {
                    panel.update(cx, |_, cx| cx.emit(LinksPanelEvent::Open(path.clone()))).ok();
                }),
            )
        })
        .collect()
}

#[cfg(test)]
impl LinksPanel {
    /// The file whose links are shown.
    pub(crate) fn note_for_test(&self) -> Option<String> {
        self.note.as_ref().map(|note| note.as_str().to_string())
    }

    /// The names in the "Linked from" list, top to bottom.
    pub(crate) fn backlinks_for_test(&self) -> Vec<String> {
        self.backlinks.iter().map(|row| row.name.to_string()).collect()
    }

    /// The names in the "Links to" list, top to bottom.
    pub(crate) fn outgoing_for_test(&self) -> Vec<String> {
        self.outgoing.iter().map(|row| row.name.to_string()).collect()
    }

    /// The two headings as drawn, each with its count.
    pub(crate) fn headings_for_test(&self) -> (String, String) {
        (heading("Linked from", self.backlinks.len()), heading("Links to", self.outgoing.len()))
    }
}
