//! The vault's tags, shown as a foldable tree.

use std::{collections::HashSet, ops::Range, rc::Rc};

use gpui::{
    AnyElement, Context, Div, EventEmitter, IntoElement, MouseButton, Pixels, Point, Render, Stateful,
    UniformListScrollHandle, WeakEntity, Window, anchored, deferred, div, prelude::*, px, uniform_list,
};
use olivin_index::TagCount;
use olivin_ui::{FONT_UI_SMALL, FONT_UI_SMALLER, IconName, RADIUS_S, Theme, icon, theme};

use crate::named;
use crate::workspace::note_menu::{menu_item, menu_surface};

#[derive(Clone, Debug)]
pub enum TagsEvent {
    Search(String),
    Rename(String),
    Delete(String),
}

struct Row {
    tag: String,
    label: String,
    depth: usize,
    notes: u32,
    foldable: bool,
    folded: bool,
}

pub struct TagsPanel {
    tags: Vec<TagCount>,
    folded: HashSet<String>,
    rows: Rc<Vec<Row>>,
    scroll: UniformListScrollHandle,
    row_menu: Option<(Point<Pixels>, String)>,
}

impl EventEmitter<TagsEvent> for TagsPanel {}

impl TagsPanel {
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self {
            tags: Vec::new(),
            folded: HashSet::new(),
            rows: Rc::new(Vec::new()),
            scroll: UniformListScrollHandle::new(),
            row_menu: None,
        }
    }

    pub fn set_tags(&mut self, mut tags: Vec<TagCount>, cx: &mut Context<Self>) {
        tags.sort_by_cached_key(|tag| tag.tag.split('/').map(str::to_lowercase).collect::<Vec<_>>());
        self.tags = tags;
        self.refold();
        cx.notify();
    }

    fn toggle(&mut self, tag: String, cx: &mut Context<Self>) {
        if !self.folded.remove(&tag) {
            self.folded.insert(tag);
        }
        self.refold();
        cx.notify();
    }

    fn refold(&mut self) {
        let mut rows = Vec::with_capacity(self.tags.len());
        let mut hidden: Option<String> = None;
        for (index, tag) in self.tags.iter().enumerate() {
            let key = tag.tag.to_lowercase();
            if hidden.as_ref().is_some_and(|parent| key.strip_prefix(parent).is_some_and(|rest| rest.starts_with('/')))
            {
                continue;
            }
            hidden = None;
            let foldable = self.tags.get(index + 1).is_some_and(|next| {
                next.tag.to_lowercase().strip_prefix(&key).is_some_and(|rest| rest.starts_with('/'))
            });
            let folded = foldable && self.folded.contains(&key);
            if folded {
                hidden = Some(key);
            }
            let depth = tag.tag.matches('/').count();
            let last = tag.tag.rsplit('/').next().unwrap_or_default();
            rows.push(Row {
                tag: tag.tag.clone(),
                label: if depth == 0 { format!("#{last}") } else { last.to_owned() },
                depth,
                notes: tag.notes,
                foldable,
                folded,
            });
        }
        self.rows = Rc::new(rows);
    }
}

impl Render for TagsPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let rows = self.rows.clone();
        let count = rows.len();
        let panel = cx.entity().downgrade();
        let scroll = self.scroll.clone();
        let row_theme = theme.clone();
        let body: AnyElement = if count == 0 {
            named(div().p(px(12.)), "no-tags").text_color(theme.text_faint).child("No tags").into_any_element()
        } else {
            div()
                .relative()
                .flex_1()
                .overflow_hidden()
                .child(
                    uniform_list("tags-rows", count, move |range: Range<usize>, _, _| {
                        rows_in_range(&rows, range, &panel, &row_theme)
                    })
                    .track_scroll(scroll)
                    .h_full(),
                )
                .child(olivin_ui::scrollbar("tags-bar", gpui::Axis::Vertical, &self.scroll))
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
            .children(self.row_menu.as_ref().map(|(position, tag)| {
                let items = [
                    ("tags-rename", "Rename tag…", theme.text, TagsEvent::Rename(tag.clone())),
                    ("tags-delete", "Delete tag…", theme.error, TagsEvent::Delete(tag.clone())),
                ];
                deferred(
                    anchored().position(*position).snap_to_window().child(
                        menu_surface(&theme)
                            .w(px(184.))
                            .on_mouse_down_out(cx.listener(|panel, _, _, cx| {
                                panel.row_menu = None;
                                cx.notify();
                            }))
                            .children(items.into_iter().map(|(id, label, color, event)| {
                                menu_item(id.into(), label, color, &theme).on_click(cx.listener(
                                    move |panel, _, _, cx| {
                                        panel.row_menu = None;
                                        cx.emit(event.clone());
                                        cx.notify();
                                    },
                                ))
                            })),
                    ),
                )
            }))
    }
}

fn rows_in_range(
    rows: &[Row],
    range: Range<usize>,
    panel: &WeakEntity<TagsPanel>,
    theme: &Theme,
) -> Vec<Stateful<Div>> {
    range
        .filter_map(|index| {
            let row = rows.get(index)?;
            let chevron = row.foldable.then(|| {
                let name = if row.folded { IconName::ChevronRight } else { IconName::ChevronDown };
                let panel = panel.clone();
                let tag = row.tag.to_lowercase();
                named(
                    div().flex().flex_none().items_center().justify_center().w(px(14.)).h_full().cursor_pointer(),
                    format!("tags-fold-{index}"),
                )
                .child(icon(name).size(px(14.)).text_color(theme.text_faint))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    panel.update(cx, |panel, cx| panel.toggle(tag.clone(), cx)).ok();
                })
            });
            let clicked = panel.clone();
            let menu = panel.clone();
            let menu_tag = row.tag.clone();
            let tag = row.tag.clone();
            let hover = theme.surface_hover;
            Some(
                named(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .w_full()
                        .h(px(26.))
                        .pl(px(8. + row.depth as f32 * 16.))
                        .pr(px(12.))
                        .rounded(RADIUS_S)
                        .cursor_pointer(),
                    format!("tags-row-{index}"),
                )
                .text_color(theme.text_muted)
                .hover(move |style| style.bg(hover))
                .children(chevron)
                .child(div().flex_1().truncate().child(row.label.clone()))
                .child(div().text_size(FONT_UI_SMALLER).text_color(theme.text_faint).child(row.notes.to_string()))
                .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                    cx.stop_propagation();
                    menu.update(cx, |panel, cx| {
                        panel.row_menu = Some((event.position, menu_tag.clone()));
                        cx.notify();
                    })
                    .ok();
                })
                .on_click(move |_, _, cx| {
                    clicked.update(cx, |_, cx| cx.emit(TagsEvent::Search(tag.clone()))).ok();
                }),
            )
        })
        .collect()
}

#[cfg(test)]
impl TagsPanel {
    pub(crate) fn rows_for_test(&self) -> Vec<(String, usize, u32)> {
        self.rows.iter().map(|row| (row.label.clone(), row.depth, row.notes)).collect()
    }
}
