use std::ops::Range;

use gpui::prelude::FluentBuilder;
use gpui::{
    Context, CursorStyle, Div, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, ScrollHandle, Size, Stateful,
    StatefulInteractiveElement, Styled, Window, canvas, div, point, px,
};
use olivin_bases::expr::Value;
use olivin_bases::model::View;
use olivin_bases::query::{Row, Summary, ViewResult};
use olivin_ui::{FONT_UI_SMALLER, theme};

use crate::selection::{Cell, Edit, Selection};
use crate::values::visible_text;
use crate::{BaseMenu, BaseView, BaseViewEvent};

const BAND: Pixels = px(30.);
const GROUP: Pixels = px(32.);
const PAD: Pixels = px(8.);
const MIN_WIDTH: Pixels = px(60.);
const DEFAULT_WIDTH: Pixels = px(180.);

#[derive(Clone, Copy)]
pub(crate) struct Track {
    pub index: usize,
    pub start: Pixels,
    pub width: Pixels,
}

#[derive(Clone, Copy)]
enum LineKind {
    Row(usize),
    Group(usize),
}

#[derive(Clone, Copy)]
struct Line {
    kind: LineKind,
    top: Pixels,
    height: Pixels,
}

#[derive(Clone, Copy)]
pub(crate) struct RowAt {
    pub group: usize,
    index: usize,
    line: usize,
}

#[derive(Clone, Copy)]
struct Resize {
    column: usize,
    x: Pixels,
    width: Pixels,
}

#[derive(Default)]
pub(crate) struct Table {
    pub cols: Vec<Track>,
    pub rows: Vec<RowAt>,
    pub groups: Vec<Range<usize>>,
    pub selection: Option<Selection>,
    pub edit: Option<Edit>,
    lines: Vec<Line>,
    width: Pixels,
    height: Pixels,
    viewport: Option<Size<Pixels>>,
    #[cfg(test)]
    pub(crate) drawn: std::cell::Cell<(usize, usize)>,
    scroll: ScrollHandle,
    resize: Option<Resize>,
}

impl Table {
    pub fn reset(&mut self, view: &View, result: &ViewResult, shown: &[usize], same_view: bool) {
        if !same_view {
            *self = Self::default();
        }
        self.edit = None;
        self.resize = None;
        self.lines.clear();
        self.rows.clear();
        self.groups.clear();
        self.height = px(0.);
        self.columns(view, result, shown);
        let row_height = match view.option_text("rowHeight") {
            Some("medium") => px(44.),
            Some("tall") => px(72.),
            Some("extra-tall") => px(120.),
            _ => BAND,
        };
        for (group_index, group) in result.groups.iter().enumerate() {
            let start = self.rows.len();
            if result.grouped {
                self.push_line(LineKind::Group(group_index), GROUP);
            }
            for index in 0..group.rows.len() {
                self.rows.push(RowAt { group: group_index, index, line: self.lines.len() });
                self.push_line(LineKind::Row(self.rows.len() - 1), row_height);
            }
            self.groups.push(start..self.rows.len());
        }
        self.selection = self.selection.filter(|selection| {
            [selection.anchor, selection.head]
                .iter()
                .all(|cell| cell.row < self.rows.len() && cell.col < self.cols.len())
        });
    }

    fn columns(&mut self, view: &View, result: &ViewResult, shown: &[usize]) {
        let sizes = view
            .option_numbers("columnSize")
            .unwrap_or_default()
            .into_iter()
            .collect::<std::collections::HashMap<_, _>>();
        self.width = px(0.);
        self.cols = shown
            .iter()
            .filter_map(|index| {
                let column = result.columns.get(*index)?;
                let width = sizes
                    .get(&column.property)
                    .map(|value| *value as f32)
                    .filter(|value| value.is_finite())
                    .map_or(DEFAULT_WIDTH, |width| px(width).max(MIN_WIDTH));
                let track = Track { index: *index, start: self.width, width };
                self.width += width;
                Some(track)
            })
            .collect();
    }

    fn push_line(&mut self, kind: LineKind, height: Pixels) {
        self.lines.push(Line { kind, top: self.height, height });
        self.height += height;
    }

    pub fn page(&self, row: usize, down: bool) -> usize {
        let Some(line) = self.rows.get(row).and_then(|row| self.lines.get(row.line)) else { return row };
        let page = self.viewport.map_or(line.height, |viewport| viewport.height.max(line.height));
        let target = if down { line.top + page } else { line.top - page };
        let nearest = self.rows.partition_point(|row| {
            self.lines.get(row.line).is_some_and(|line| line.top < target || (down && line.top == target))
        });
        if down { nearest.saturating_sub(1) } else { nearest }
    }

    fn offset(&self, viewport: Size<Pixels>) -> Point<Pixels> {
        let offset = self.scroll.offset();
        point(
            offset.x.clamp((viewport.width - self.width).min(px(0.)), px(0.)),
            offset.y.clamp((viewport.height - self.height).min(px(0.)), px(0.)),
        )
    }

    pub fn reveal(&self, cell: Cell) {
        let Some(viewport) = self.viewport else { return };
        let Some(line) = self.rows.get(cell.row).and_then(|row| self.lines.get(row.line)) else { return };
        let Some(col) = self.cols.get(cell.col) else { return };
        let offset = self.offset(viewport);
        let reveal = |origin: Pixels, length: Pixels, offset: Pixels, limit: Pixels| {
            if origin + offset < px(0.) || length >= limit {
                -origin
            } else if origin + length + offset > limit {
                limit - origin - length
            } else {
                offset
            }
        };
        self.scroll.set_offset(point(
            reveal(col.start, col.width, offset.x, viewport.width),
            reveal(line.top, line.height, offset.y, viewport.height),
        ));
    }
}

fn band() -> Div {
    div().relative().flex_none().h(BAND).overflow_hidden()
}

fn box_at(track: Track, offset: Pixels) -> Div {
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(track.start + offset)
        .w(track.width)
        .px(PAD)
        .flex()
        .items_center()
        .overflow_hidden()
}

impl BaseView {
    pub(crate) fn table_row(&self, index: usize) -> Option<&Row> {
        let at = self.table.rows.get(index)?;
        self.result.groups.get(at.group)?.rows.get(at.index)
    }

    fn resize_column(&mut self, x: Pixels, finish: bool, cx: &mut Context<Self>) {
        let Some(resize) = self.table.resize else { return };
        let Some(track) = self.table.cols.get(resize.column).copied() else { return };
        let Some(column) = self.result.columns.get(track.index) else { return };
        let key = column.property.clone();
        let width = (resize.width + x - resize.x).max(MIN_WIDTH);
        if track.width != width {
            let mut widths = self.view.option_numbers("columnSize").unwrap_or_default();
            if let Some((_, size)) = widths.iter_mut().find(|(property, _)| *property == key) {
                *size = f64::from(f32::from(width));
            } else {
                widths.push((key, f64::from(f32::from(width))));
            }
            self.view.set_option_numbers("columnSize", &widths);
            self.table.columns(&self.view, &self.result, &self.shown);
        }
        if finish {
            self.table.resize = None;
            if width != resize.width {
                cx.emit(BaseViewEvent::ViewChanged(self.view.clone()));
            }
        }
        cx.notify();
    }

    fn table_head(&self, range: Range<usize>, left: Pixels, cx: &Context<Self>) -> Div {
        let colors = theme(cx);
        band()
            .bg(colors.surface)
            .border_b_1()
            .border_color(colors.border)
            .text_color(colors.text_muted)
            .debug_selector(|| "base-table-head".into())
            .children(range.filter_map(|index| {
                let track = *self.table.cols.get(index)?;
                let column = self.result.columns.get(track.index)?;
                let property = column.property.clone();
                let dragging = self.table.resize.is_some_and(|resize| resize.column == index);
                Some(
                    box_at(track, left)
                        .id(("base-head", index))
                        .border_r_1()
                        .border_color(colors.border)
                        .debug_selector(|| format!("base-head-{index}"))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |_, e: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                cx.emit(BaseViewEvent::Menu {
                                    menu: BaseMenu::Column(property.clone()),
                                    position: e.position,
                                });
                            }),
                        )
                        .child(div().min_w_0().truncate().child(column.name.clone()))
                        .child(
                            div()
                                .id("width-handle")
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .right_0()
                                .w(px(5.))
                                .cursor(CursorStyle::ResizeLeftRight)
                                .debug_selector(|| format!("base-width-{index}"))
                                .when(dragging, |d| d.bg(colors.accent))
                                .hover(|d| d.bg(colors.accent))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                                        cx.stop_propagation();
                                        window.prevent_default();
                                        this.table.resize =
                                            Some(Resize { column: index, x: e.position.x, width: track.width });
                                        cx.notify();
                                    }),
                                ),
                        ),
                )
            }))
    }

    fn table_summaries(&self, range: Range<usize>, left: Pixels, cx: &Context<Self>) -> Div {
        let colors = theme(cx);
        band()
            .bg(colors.surface)
            .border_t_1()
            .border_color(colors.border)
            .debug_selector(|| "base-table-summary".into())
            .children(range.filter_map(|index| {
                let track = *self.table.cols.get(index)?;
                let summary = self.result.summaries.get(track.index)?.as_ref()?;
                let property = self.result.columns.get(track.index)?.property.clone();
                Some(
                    box_at(track, left)
                        .id(("base-summary", index))
                        .debug_selector(|| format!("base-summary-{index}"))
                        .gap_1()
                        .cursor_pointer()
                        .border_r_1()
                        .border_color(colors.border)
                        .child(
                            div()
                                .text_size(FONT_UI_SMALLER)
                                .text_color(colors.text_faint)
                                .truncate()
                                .child(summary.name.clone()),
                        )
                        .child(summary_value(summary, cx))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |_, e: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                cx.emit(BaseViewEvent::Menu {
                                    menu: BaseMenu::Summary(property.clone()),
                                    position: e.position,
                                });
                            }),
                        ),
                )
            }))
    }

    fn table_line(&self, line: Line, range: Range<usize>, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let colors = theme(cx);
        let root = div().absolute().top(line.top).left_0().w_full().h(line.height);
        match line.kind {
            LineKind::Row(index) => {
                let row = self.table_row(index)?;
                Some(
                    root.id(("base-table-row", index))
                        .debug_selector(|| format!("base-row-{index}"))
                        .border_b_1()
                        .border_color(colors.border)
                        .hover(|d| d.bg(colors.surface_hover))
                        .children(range.filter_map(|col| {
                            Some(self.table_cell(row, Cell { row: index, col }, *self.table.cols.get(col)?, cx))
                        })),
                )
            }
            LineKind::Group(index) => {
                let group = self.result.groups.get(index)?;
                Some(
                    root.id(("base-table-group", index))
                        .debug_selector(|| format!("base-group-{index}"))
                        .bg(colors.background)
                        .children(range.filter_map(|col| {
                            let track = *self.table.cols.get(col)?;
                            let summary = group.summaries.get(track.index).and_then(Option::as_ref);
                            Some(
                                box_at(track, px(0.))
                                    .gap_1()
                                    .when(col == 0, |d| {
                                        d.child(
                                            div()
                                                .font_weight(FontWeight::BOLD)
                                                .truncate()
                                                .child(group_name(&group.key)),
                                        )
                                        .child(
                                            div()
                                                .flex_none()
                                                .text_color(colors.text_faint)
                                                .child(group.rows.len().to_string()),
                                        )
                                    })
                                    .children(summary.map(|summary| summary_value(summary, cx))),
                            )
                        })),
                )
            }
        }
    }

    fn table_cell(&self, row: &Row, at: Cell, track: Track, cx: &Context<Self>) -> Stateful<Div> {
        let colors = theme(cx);
        let selected = self.table.selection.filter(|selection| selection.contains(at));
        let active = selected.is_some_and(|selection| selection.head == at);
        let span = selected.is_some_and(|selection| selection.anchor != selection.head);
        let body = box_at(track, px(0.))
            .id(("base-cell", at.col))
            .border_r_1()
            .border_color(colors.border)
            .debug_selector(|| format!("base-cell-{}-{}", at.row, at.col))
            .when(span, |d| d.bg(colors.selection));
        let body = if let Some(edit) = self.table.edit.as_ref().filter(|edit| edit.at == at) {
            body.px(px(0.))
                .bg(colors.background)
                .child(div().size_full().debug_selector(|| "base-cell-editor".into()).child(edit.field.clone()))
                .when(edit.error, |d| {
                    d.child(
                        div()
                            .absolute()
                            .inset_0()
                            .px(PAD)
                            .flex()
                            .items_center()
                            .bg(colors.background)
                            .text_color(colors.error)
                            .truncate()
                            .debug_selector(|| "base-cell-error".into())
                            .child(edit.field.read(cx).text().to_owned()),
                    )
                })
        } else {
            body.child(self.value(row.cells.get(track.index).unwrap_or(&Value::Null), &row.path, false, cx))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, e: &MouseDownEvent, window, cx| this.press_cell(at, e, window, cx)),
                )
        };
        body.when(active, |d| d.child(div().absolute().inset_0().border_2().border_color(colors.accent))).on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, e: &MouseDownEvent, window, cx| this.cell_menu(at, e.position, window, cx)),
        )
    }

    /// The room of the rows: what the view has, or what the rows need in a view as high as its content.
    fn table_room(&self) -> Div {
        if !self.fit {
            return div().flex_1().min_h_0();
        }
        let rows = if self.table.rows.is_empty() { BAND * 2. } else { self.table.height };
        div().flex_none().h(rows.min(crate::FIT_HEIGHT)).when(rows > crate::FIT_HEIGHT, |room| room.occlude())
    }

    pub(crate) fn render_table(&self, window: &Window, cx: &Context<Self>) -> Div {
        let with_summaries =
            self.shown.iter().any(|index| self.result.summaries.get(*index).is_some_and(Option::is_some));
        let mut viewport = self.table.viewport.unwrap_or_else(|| window.viewport_size());
        if self.table.viewport.is_none() {
            viewport.height -= if with_summaries { BAND * 2. } else { BAND };
        }
        let offset = self.table.offset(viewport);
        let columns = self.table.cols.partition_point(|track| track.start + track.width <= -offset.x)
            ..self.table.cols.partition_point(|track| track.start < viewport.width - offset.x);
        let lines = self.table.lines.partition_point(|line| line.top + line.height <= -offset.y)
            ..self.table.lines.partition_point(|line| line.top < viewport.height - offset.y);
        #[cfg(test)]
        self.table.drawn.set((lines.len(), columns.len()));
        let entity = cx.weak_entity();
        let measure = canvas(
            move |bounds, window, cx| {
                if Some(bounds.size) != entity.upgrade().and_then(|e| e.read(cx).table.viewport) {
                    window.defer(cx, move |_, cx| {
                        let _ = entity.update(cx, |this, cx| {
                            this.table.viewport = Some(bounds.size);
                            cx.notify();
                        });
                    });
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0();
        let viewport_body =
            div().id("base-table-scroll").size_full().overflow_scroll().track_scroll(&self.table.scroll).child(
                div().relative().flex_none().w(self.table.width.max(viewport.width)).h(self.table.height).children(
                    self.table
                        .lines
                        .get(lines)
                        .unwrap_or_default()
                        .iter()
                        .filter_map(|line| self.table_line(*line, columns.clone(), cx)),
                ),
            );
        div()
            .flex()
            .flex_col()
            .size_full()
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                if this.table.resize.is_some() {
                    this.resize_column(e.position.x, false, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, e: &MouseUpEvent, _, cx| this.resize_column(e.position.x, true, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, e: &MouseUpEvent, _, cx| this.resize_column(e.position.x, true, cx)),
            )
            .child(self.table_head(columns.clone(), offset.x, cx))
            .child(self.table_room().relative().overflow_hidden().child(measure).child(if self.table.rows.is_empty() {
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(theme(cx).text_faint)
                    .child("No files match")
                    .into_any_element()
            } else {
                div()
                    .relative()
                    .size_full()
                    .child(viewport_body)
                    .child(olivin_ui::scrollbar("table-y", gpui::Axis::Vertical, &self.table.scroll))
                    .child(olivin_ui::scrollbar("table-x", gpui::Axis::Horizontal, &self.table.scroll))
                    .into_any_element()
            }))
            .when(with_summaries, |d| d.child(self.table_summaries(columns, offset.x, cx)))
    }
}

fn summary_value(summary: &Summary, cx: &Context<BaseView>) -> Div {
    div()
        .min_w_0()
        .truncate()
        .text_color(theme(cx).text_muted)
        .debug_selector(|| format!("base-summary-value-{}", summary.value.display()))
        .child(visible_text(&summary.value))
}

pub(crate) fn group_name(key: &Value) -> String {
    if matches!(key, Value::Null) { "None".to_owned() } else { visible_text(key) }
}
