//! What the mouse does with a table, as a word processor does: a handle above
//! each column and left of each row moves it (a line shows the place) or, with
//! a click, selects it; a button "+" at the right edge and one at the foot add
//! a column and a row, and a drag of one adds or takes away as many as the
//! pointer passes; a drag of the line between two columns sets the width of the
//! left one, a double click gives back the width of its content; a drag over
//! cells selects a block of them. A selection is copied and cut as a table,
//! `delete` empties it, and text with tabs or a table from the clipboard fills
//! the cells from the caret on. `escape` ends every drag and every selection.
//!
//! Every change is the table written back in one step of undo.

use std::ops::Range;

use gpui::{
    Bounds, ClipboardItem, Context, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Window,
    fill, point, px, size,
};

use super::{BORDER, Grid, Painted, State, TableWidths, caret_in, current, table_index, write};
use crate::blocks::table_source;
use crate::{Editor, EditorEvent, reading};

/// How thick a handle is.
pub(super) const HANDLE: Pixels = px(10.);
/// The space between a handle and the table.
pub(super) const GAP: Pixels = px(3.);
/// How thick a button "+" is.
pub(super) const PLUS: Pixels = px(16.);
/// How far from the line between two columns a press still takes it.
const GRIP: Pixels = px(3.);
/// How thick the line is that shows where a row or a column goes.
const PLACE: Pixels = px(2.);
/// How far a press may move and still be a click, as on the board.
const PRESS: f32 = 3.0;

/// What a selection holds: whole rows, whole columns, or a block of cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Whole {
    Rows,
    Columns,
    Block,
}

/// The cells selected with the mouse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Selection {
    pub(super) index: usize,
    pub(super) rows: Range<usize>,
    pub(super) columns: Range<usize>,
    pub(super) whole: Whole,
}

/// A drag that is going on.
#[derive(Clone, Debug, PartialEq)]
enum Drag {
    /// A row or a column taken by its handle, and the place between two of them it would go to.
    Row {
        index: usize,
        from: usize,
        to: usize,
        press: Point<Pixels>,
        moved: bool,
    },
    Column {
        index: usize,
        from: usize,
        to: usize,
        press: Point<Pixels>,
        moved: bool,
    },
    /// A button "+": where the press was, how far one row or column is, and how many it adds (fewer than none takes
    /// empty ones away).
    Grow {
        index: usize,
        columns: bool,
        press: Point<Pixels>,
        step: Pixels,
        count: isize,
        moved: bool,
    },
    /// The line right of `column`: where the press was, the width the column had, and the widths before the drag.
    Width {
        index: usize,
        column: usize,
        start: Pixels,
        from: Pixels,
        before: Vec<TableWidths>,
    },
    /// A block of cells from the cell the press was in.
    Cells {
        index: usize,
        anchor: (usize, usize),
    },
}

/// What the mouse does to the tables of the note.
#[derive(Clone, Debug, Default)]
pub(super) struct Mouse {
    pub(super) selection: Option<Selection>,
    /// The state of the text and the caret the selection was made in: after any other edit or move it is over.
    mark: (u64, usize),
    drag: Option<Drag>,
    /// The table the pointer is over: its handles and buttons show.
    hover: Option<usize>,
    /// The cell a press landed in: a drag from it into another cell selects a block.
    press: Option<(usize, (usize, usize))>,
}

impl Mouse {
    fn selected(&self, mark: (u64, usize)) -> Option<&Selection> {
        self.selection.as_ref().filter(|_| self.mark == mark)
    }
}

/// What a point of the window is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    ColumnHandle(usize),
    RowHandle(usize),
    AddColumn,
    AddRow,
    /// The line right of a column.
    Border(usize),
    Cell(usize, usize),
}

/// A table on screen, in window pixels: copied out of the state, because the layout borrows it to tell where a
/// table is.
pub(super) struct Shape {
    pub(super) index: usize,
    pub(super) origin: Point<Pixels>,
    pub(super) lefts: Vec<Pixels>,
    pub(super) tops: Vec<Pixels>,
    pub(super) scale: f32,
    header: Vec<String>,
}

impl Shape {
    pub(super) fn width(&self) -> Pixels {
        self.lefts.last().copied().unwrap_or_default() + BORDER
    }

    pub(super) fn height(&self) -> Pixels {
        self.tops.last().copied().unwrap_or_default()
    }

    fn columns(&self) -> usize {
        self.lefts.len().saturating_sub(1)
    }

    /// The column or row `at` falls in, of the edges `edges`.
    fn slot(edges: &[Pixels], at: Pixels) -> usize {
        edges.iter().skip(1).position(|edge| at < *edge).unwrap_or(edges.len().saturating_sub(2))
    }

    /// The place between two rows or columns nearest to `at`: 0 before the first, their count after the last.
    fn place(edges: &[Pixels], at: Pixels) -> usize {
        let mut best = 0;
        for (place, edge) in edges.iter().enumerate() {
            let distance = (at - *edge).abs();
            if edges.get(best).is_none_or(|old| distance < (at - *old).abs()) {
                best = place;
            }
        }
        best
    }

    /// What `at`, in window pixels, is over, if it is over the table or one of its handles and buttons.
    fn hit(&self, at: Point<Pixels>) -> Option<Hit> {
        let x = at.x - self.origin.x;
        let y = at.y - self.origin.y;
        let (width, height) = (self.width(), self.height());
        let across = x >= px(0.) && x < width;
        let along = y >= px(0.) && y < height;
        if across && y < -GAP && y >= -GAP - HANDLE {
            return Some(Hit::ColumnHandle(Self::slot(&self.lefts, x)));
        }
        if along && x < -GAP && x >= -GAP - HANDLE {
            return Some(Hit::RowHandle(Self::slot(&self.tops, y)));
        }
        if along && x >= width + GAP && x < width + GAP + PLUS {
            return Some(Hit::AddColumn);
        }
        if across && y >= height + GAP && y < height + GAP + PLUS {
            return Some(Hit::AddRow);
        }
        if !(across && along) {
            return None;
        }
        if let Some(column) = self.lefts.iter().skip(1).position(|left| (x - *left).abs() <= GRIP) {
            return Some(Hit::Border(column));
        }
        Some(Hit::Cell(Self::slot(&self.tops, y), Self::slot(&self.lefts, x)))
    }
}

/// Where the tables of the grids are on screen now.
pub(super) fn shapes(editor: &Editor) -> Vec<Shape> {
    let text = editor.buffer.text();
    let cursor = editor.buffer.cursor();
    let found: Vec<(Shape, usize, Point<Pixels>)> = {
        let state = editor.state.borrow();
        state
            .table
            .grids
            .iter()
            .filter(|grid| {
                !grid.source.in_delimiter(cursor)
                    && text.get(grid.source.range.clone()) == Some(grid.key.written.as_str())
            })
            .filter_map(|grid| {
                let first = grid.source.cell(0, 0)?.clone();
                let inner = caret_in(grid, 0, 0, &first, first.start)?;
                let lefts = (0..=grid.widths.len()).map(|column| grid.column_left(column)).collect();
                let tops = (0..=grid.rows.len()).map(|row| grid.row_top(row)).collect();
                let header = super::header(text, &grid.source);
                let shape =
                    Shape { index: grid.index, origin: Point::default(), lefts, tops, scale: grid.scale, header };
                Some((shape, first.start, inner))
            })
            .collect()
    };
    let origin = editor.text_origin(editor.column.get());
    let layout = editor.layout.borrow();
    found
        .into_iter()
        .map(|(mut shape, first, inner)| {
            let caret = layout.caret(first);
            shape.origin = point(origin.x + caret.x - inner.x, origin.y + caret.y - inner.y);
            shape
        })
        .collect()
}

/// The table under `at` and what of it, in window pixels.
fn hit(editor: &Editor, at: Point<Pixels>) -> Option<(Shape, Hit)> {
    shapes(editor).into_iter().find_map(|shape| shape.hit(at).map(|hit| (shape, hit)))
}

impl Editor {
    fn mouse(&self) -> Mouse {
        self.state.borrow().table.mouse.clone()
    }

    fn set_mouse(&self, mut mouse: Mouse) {
        let mark = self.table_mark();
        let mut state = self.state.borrow_mut();
        if mouse.selection.is_some() && mouse.selection != state.table.mouse.selection {
            mouse.mark = mark;
        }
        state.table.mouse = mouse;
    }

    fn table_mark(&self) -> (u64, usize) {
        (self.buffer.version(), self.buffer.cursor())
    }

    /// The selected cells, while neither the text nor the caret has moved since they were selected.
    fn table_selection(&self) -> Option<Selection> {
        let mark = self.table_mark();
        self.state.borrow().table.mouse.selected(mark).cloned()
    }

    /// Lets go of a selection of cells that is over, so that it is not painted either.
    pub(crate) fn table_forget(&self) {
        if self.table_selection().is_none() {
            self.state.borrow_mut().table.mouse.selection = None;
        }
    }

    /// A press on a handle, a button "+" or the line between two columns starts a drag of the table; a press in a
    /// cell may become a drag over cells. Any press ends the selection of cells.
    pub(crate) fn table_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut mouse = self.mouse();
        let had = mouse.selection.take().is_some();
        mouse.press = None;
        mouse.drag = None;
        let found = (event.button == MouseButton::Left && !reading::on(self.mode)).then(|| hit(self, event.position));
        let Some((shape, hit)) = found.flatten() else {
            self.set_mouse(mouse);
            if had {
                cx.notify();
            }
            return false;
        };
        let index = shape.index;
        mouse.drag = match hit {
            Hit::ColumnHandle(column) => {
                Some(Drag::Column { index, from: column, to: column, press: event.position, moved: false })
            }
            Hit::RowHandle(row) => Some(Drag::Row { index, from: row, to: row, press: event.position, moved: false }),
            Hit::AddColumn => {
                let step = shape.lefts.windows(2).last().map_or(px(48.), |pair| match pair {
                    [left, right] => *right - *left,
                    _ => px(48.),
                });
                Some(Drag::Grow { index, columns: true, press: event.position, step, count: 0, moved: false })
            }
            Hit::AddRow => {
                let step = shape.tops.windows(2).last().map_or(px(24.), |pair| match pair {
                    [top, bottom] => *bottom - *top,
                    _ => px(24.),
                });
                Some(Drag::Grow { index, columns: false, press: event.position, step, count: 0, moved: false })
            }
            Hit::Border(column) if event.click_count >= 2 => {
                self.set_mouse(mouse);
                self.set_width(&shape, column, None, cx);
                self.emit_widths(cx);
                window.focus(&self.focus_handle);
                return true;
            }
            Hit::Border(column) => {
                let from = shape.lefts.get(column + 1).copied().unwrap_or_default()
                    - shape.lefts.get(column).copied().unwrap_or_default()
                    - BORDER;
                let before = self.state.borrow().table.widths.clone();
                Some(Drag::Width { index, column, start: event.position.x, from, before })
            }
            Hit::Cell(row, column) => {
                mouse.press = Some((index, (row, column)));
                self.set_mouse(mouse);
                if had {
                    cx.notify();
                }
                return false;
            }
        };
        self.set_mouse(mouse);
        window.focus(&self.focus_handle);
        cx.notify();
        true
    }

    /// A drag of a table follows the pointer; without one, the table under the pointer shows its handles.
    pub(crate) fn table_mouse_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) -> bool {
        let mut mouse = self.mouse();
        let shapes = shapes(self);
        let shapes = if reading::on(self.mode) { Vec::new() } else { shapes };
        let over = shapes.iter().find(|shape| shape.hit(event.position).is_some()).map(|shape| shape.index);
        let hovered = over.or(mouse.drag.as_ref().map(drag_index));
        if mouse.hover != hovered {
            mouse.hover = hovered;
            cx.notify();
        }
        if event.pressed_button != Some(MouseButton::Left) {
            mouse.press = None;
            self.set_mouse(mouse);
            return false;
        }
        let shape_of = |index: usize| shapes.iter().find(|shape| shape.index == index);
        let local = |shape: &Shape| point(event.position.x - shape.origin.x, event.position.y - shape.origin.y);
        let handled = match mouse.drag.clone() {
            Some(Drag::Row { index, from, press, moved, .. }) => shape_of(index).map(|shape| {
                let to = Shape::place(&shape.tops, local(shape).y);
                let moved = moved || dragged(press, event.position);
                mouse.drag = Some(Drag::Row { index, from, to, press, moved });
            }),
            Some(Drag::Column { index, from, press, moved, .. }) => shape_of(index).map(|shape| {
                let to = Shape::place(&shape.lefts, local(shape).x);
                let moved = moved || dragged(press, event.position);
                mouse.drag = Some(Drag::Column { index, from, to, press, moved });
            }),
            Some(Drag::Grow { index, columns, press, step, moved, .. }) => {
                let by = event.position - press;
                let by = if columns { by.x } else { by.y };
                let count = (by / step.max(px(1.))).round();
                let count = if count.is_finite() { count as isize } else { 0 };
                let moved = moved || dragged(press, event.position);
                mouse.drag = Some(Drag::Grow { index, columns, press, step, count, moved });
                Some(())
            }
            Some(Drag::Width { index, column, start, from, before }) => {
                if let Some(shape) = shape_of(index) {
                    let width = (from + event.position.x - start).max(px(1.));
                    self.set_width(shape, column, Some(width), cx);
                }
                mouse.drag = Some(Drag::Width { index, column, start, from, before });
                Some(())
            }
            Some(Drag::Cells { index, anchor }) => {
                if let Some(Hit::Cell(row, column)) = shape_of(index).and_then(|shape| shape.hit(event.position)) {
                    mouse.selection = Some(block(index, anchor, (row, column)));
                }
                Some(())
            }
            None => match mouse.press {
                Some((index, anchor)) => match shape_of(index).and_then(|shape| shape.hit(event.position)) {
                    Some(Hit::Cell(row, column)) if (row, column) != anchor => {
                        mouse.drag = Some(Drag::Cells { index, anchor });
                        mouse.selection = Some(block(index, anchor, (row, column)));
                        // The cells are selected, not the text between them.
                        self.selecting = false;
                        let cursor = self.buffer.cursor();
                        self.buffer.move_to(cursor, false);
                        Some(())
                    }
                    _ => None,
                },
                None => None,
            },
        };
        self.set_mouse(mouse);
        if handled.is_some() {
            cx.notify();
        }
        handled.is_some()
    }

    /// The end of a drag: a row or a column goes to its place, a click on a handle selects it, a button "+" adds,
    /// a new width goes to the host.
    pub(crate) fn table_mouse_up(&mut self, _: &MouseUpEvent, cx: &mut Context<Self>) -> bool {
        let mut mouse = self.mouse();
        mouse.press = None;
        let Some(drag) = mouse.drag.take() else {
            self.set_mouse(mouse);
            return false;
        };
        self.selecting = false;
        let mut change: Option<(usize, Box<Rewrite>)> = None;
        match drag {
            Drag::Row { index, from, moved: false, .. } => {
                let columns = current(self, index).map_or(0, |(source, _)| source.columns());
                mouse.selection =
                    Some(Selection { index, rows: from..from + 1, columns: 0..columns, whole: Whole::Rows });
            }
            Drag::Column { index, from, moved: false, .. } => {
                let rows = current(self, index).map_or(0, |(source, _)| source.rows.len());
                mouse.selection =
                    Some(Selection { index, rows: 0..rows, columns: from..from + 1, whole: Whole::Columns });
            }
            Drag::Row { index, from, to, .. } if to != from && to != from + 1 => {
                let to = if to > from { to - 1 } else { to };
                change = Some((index, Box::new(move |cells| (table_source::move_row(cells, from, to), to, 0))));
            }
            Drag::Column { index, from, to, .. } if to != from && to != from + 1 => {
                let to = if to > from { to - 1 } else { to };
                change = Some((index, Box::new(move |cells| (table_source::move_column(cells, from, to), 0, to))));
            }
            Drag::Grow { index, columns, count, moved, .. } => {
                let count = if moved { count } else { 1 };
                if count != 0 {
                    change = Some((
                        index,
                        Box::new(move |cells| {
                            let rows = cells.rows.len();
                            let width = cells.rows.first().map_or(0, Vec::len);
                            if columns {
                                (table_source::grow_columns(cells, count), 0, width)
                            } else {
                                (table_source::grow_rows(cells, count), rows, 0)
                            }
                        }),
                    ));
                }
            }
            Drag::Width { .. } => self.emit_widths(cx),
            _ => {}
        }
        self.set_mouse(mouse);
        if let Some((index, change)) = change
            && let Some((source, cells)) = current(self, index)
        {
            let (rendered, row, column) = change(&cells);
            write(self, &source, rendered, row, column, cx);
        }
        cx.notify();
        true
    }

    /// `escape` ends a drag of a table, which changes nothing, and then the selection of cells.
    pub(crate) fn table_escape(&mut self, cx: &mut Context<Self>) -> bool {
        let mut mouse = self.mouse();
        mouse.press = None;
        let handled = if let Some(drag) = mouse.drag.take() {
            match drag {
                Drag::Width { before, .. } => self.state.borrow_mut().table.widths = before,
                Drag::Cells { .. } => mouse.selection = None,
                _ => {}
            }
            true
        } else {
            mouse.selection.take().is_some()
        };
        self.set_mouse(mouse);
        if handled {
            cx.notify();
        }
        handled
    }

    /// Copy and cut of a selection of cells: the block as a table. A cut takes whole rows and columns away and
    /// empties a block.
    pub(crate) fn table_copy(&mut self, cut: bool, cx: &mut Context<Self>) -> bool {
        let Some(selection) = self.table_selection() else { return false };
        let Some((source, cells)) = current(self, selection.index) else { return false };
        let copied = table_source::copy(&cells, selection.rows.clone(), selection.columns.clone());
        cx.write_to_clipboard(ClipboardItem::new_string(copied));
        if cut {
            let (rows, columns) = (selection.rows.clone(), selection.columns.clone());
            let rendered = match selection.whole {
                Whole::Rows => table_source::delete_rows(&cells, rows.clone()),
                Whole::Columns => table_source::delete_columns(&cells, columns.clone()),
                Whole::Block => table_source::clear(&cells, rows.clone(), columns.clone()),
            };
            self.state.borrow_mut().table.mouse.selection = None;
            let row = rows.start.min(rendered.cells.len().saturating_sub(1));
            write(self, &source, rendered, row, columns.start, cx);
        }
        true
    }

    /// `delete` and `backspace` empty the selected cells.
    pub(crate) fn table_clear(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(selection) = self.table_selection() else { return false };
        let Some((source, cells)) = current(self, selection.index) else { return false };
        let rendered = table_source::clear(&cells, selection.rows.clone(), selection.columns.clone());
        write(self, &source, rendered, selection.rows.start, selection.columns.start, cx);
        // The cells stay selected over their own change.
        let mark = self.table_mark();
        self.state.borrow_mut().table.mouse.mark = mark;
        true
    }

    /// Text with tabs or a table from the clipboard fills the cells from the selection, or from the cell of the
    /// caret, on, and adds the rows and columns it needs.
    pub(crate) fn table_paste(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else { return false };
        let Some(grid) = table_source::clipboard(&text) else { return false };
        let target = match self.table_selection() {
            Some(selection) => Some((selection.index, selection.rows.start, selection.columns.start)),
            None => {
                let note = self.buffer.text();
                let syntax = olivin_markdown::syntax(note);
                let cursor = self.buffer.cursor();
                let line = syntax.lines.get(syntax.lines.partition_point(|line| line.range.end < cursor));
                line.and_then(|line| table_index(line.kind)).and_then(|index| {
                    let source = table_source::read_editable(&syntax, index, note)?;
                    let (row, column) = source.cell_at(cursor)?;
                    Some((index, row, column))
                })
            }
        };
        let Some((index, row, column)) = target else { return false };
        let Some((source, cells)) = current(self, index) else { return false };
        let rendered = table_source::paste(&cells, row, column, &grid);
        self.state.borrow_mut().table.mouse.selection = None;
        write(self, &source, rendered, row, column, cx);
        true
    }

    /// Sets the width of a column of the table `shape`, at scale 1, or gives back the width of its content.
    fn set_width(&self, shape: &Shape, column: usize, width: Option<Pixels>, cx: &mut Context<Self>) {
        let mut state = self.state.borrow_mut();
        let widths = &mut state.table.widths;
        let position = match widths.iter().position(|kept| kept.header == shape.header) {
            Some(position) => position,
            None => {
                widths.push(TableWidths { header: shape.header.clone(), widths: Vec::new() });
                widths.len() - 1
            }
        };
        if let Some(kept) = widths.get_mut(position) {
            kept.widths.resize(shape.columns().max(kept.widths.len()), None);
            if let Some(slot) = kept.widths.get_mut(column) {
                *slot = width.map(|width| f32::from(width) / shape.scale);
            }
            if kept.widths.iter().all(Option::is_none) {
                widths.remove(position);
            }
        }
        cx.notify();
    }

    /// Tells the host the widths of the tables of this note, which it keeps.
    fn emit_widths(&self, cx: &mut Context<Self>) {
        let widths = self.state.borrow().table.widths.clone();
        cx.emit(EditorEvent::TableWidths(widths));
    }
}

/// What a drag makes of a table: its new text, and the row and the column the caret goes to.
type Rewrite = dyn Fn(&table_source::Cells) -> (table_source::Rendered, usize, usize);

/// Whether the pointer went far enough from the press to drag.
fn dragged(press: Point<Pixels>, now: Point<Pixels>) -> bool {
    let by = now - press;
    f32::from(by.x).hypot(f32::from(by.y)) >= PRESS
}

/// The table a drag is on.
fn drag_index(drag: &Drag) -> usize {
    match drag {
        Drag::Row { index, .. }
        | Drag::Column { index, .. }
        | Drag::Grow { index, .. }
        | Drag::Width { index, .. }
        | Drag::Cells { index, .. } => *index,
    }
}

/// The block of cells between two corners.
fn block(index: usize, one: (usize, usize), other: (usize, usize)) -> Selection {
    Selection {
        index,
        rows: one.0.min(other.0)..one.0.max(other.0) + 1,
        columns: one.1.min(other.1)..one.1.max(other.1) + 1,
        whole: Whole::Block,
    }
}

/// Paints the selected cells of a row, under its text.
pub(super) fn paint_selection(
    grid: &Grid,
    mouse: &Mouse,
    row: usize,
    bounds: Bounds<Pixels>,
    painted: &mut Painted<'_>,
) {
    let Some(selection) = mouse.selection.as_ref().filter(|selection| selection.index == grid.index) else { return };
    if !selection.rows.contains(&row) {
        return;
    }
    let left = grid.column_left(selection.columns.start);
    let right = grid.column_left(selection.columns.end) + BORDER;
    let rect = Bounds::new(point(bounds.left() + left, bounds.top()), size(right - left, bounds.size.height));
    painted.window.paint_quad(fill(rect, painted.style.accent.opacity(0.18)));
}

/// Paints what the mouse shows over a row: the handles and the buttons "+" of the table under the pointer, the line
/// where a row or a column goes, and the rows and columns a button adds or takes away.
pub(super) fn paint_overlay(grid: &Grid, mouse: &Mouse, row: usize, bounds: Bounds<Pixels>, painted: &mut Painted<'_>) {
    let index = grid.index;
    let shown = mouse.hover == Some(index)
        || mouse.drag.as_ref().is_some_and(|drag| drag_index(drag) == index)
        || mouse.selection.as_ref().is_some_and(|selection| selection.index == index);
    if !shown {
        return;
    }
    let style = painted.style;
    let handle = style.border;
    let accent = style.accent;
    let top = bounds.top();
    let height = bounds.size.height;
    let width = grid.total_width();
    let last = row + 1 == grid.rows.len();
    let rect = |x: Pixels, y: Pixels, w: Pixels, h: Pixels| Bounds::new(point(bounds.left() + x, top + y), size(w, h));
    let selected = |rows: bool, at: usize| {
        mouse.selection.as_ref().is_some_and(|selection| {
            selection.index == index
                && match selection.whole {
                    super::mouse::Whole::Rows => rows && selection.rows.contains(&at),
                    super::mouse::Whole::Columns => !rows && selection.columns.contains(&at),
                    super::mouse::Whole::Block => false,
                }
        })
    };
    // Left of the row, its handle.
    let colour = if selected(true, row) { accent } else { handle };
    painted.window.paint_quad(
        fill(rect(-GAP - HANDLE, px(2.), HANDLE, (height - px(4.)).max(px(1.))), colour).corner_radii(px(3.)),
    );
    // Above the table, a handle for every column.
    if row == 0 {
        for column in 0..grid.widths.len() {
            let left = grid.column_left(column) + BORDER + px(2.);
            let right = grid.column_left(column + 1) - px(2.);
            let colour = if selected(false, column) { accent } else { handle };
            painted.window.paint_quad(
                fill(rect(left, -GAP - HANDLE, (right - left).max(px(1.)), HANDLE), colour).corner_radii(px(3.)),
            );
        }
    }
    // The button "+" at the right edge, a piece of it beside every row, and the one at the foot.
    painted.window.paint_quad(fill(rect(width + GAP, px(0.), PLUS, height), handle.opacity(0.5)));
    if last {
        painted.window.paint_quad(fill(rect(px(0.), height + GAP, width, PLUS), handle.opacity(0.5)));
    }
    match &mouse.drag {
        Some(Drag::Row { index: dragged, to, moved: true, .. }) if *dragged == index => {
            let place = if *to == row {
                Some(px(0.))
            } else if *to == row + 1 && last {
                Some(height - PLACE)
            } else {
                None
            };
            if let Some(y) = place {
                painted.window.paint_quad(fill(rect(px(0.), y, width, PLACE), accent));
            }
        }
        Some(Drag::Column { index: dragged, to, moved: true, .. }) if *dragged == index => {
            let x = grid.column_left(*to).min(width - PLACE);
            painted.window.paint_quad(fill(rect(x, px(0.), PLACE, height), accent));
        }
        Some(Drag::Grow { index: dragged, columns, count, step, .. }) if *dragged == index && *count != 0 => {
            let reach = *step * (count.unsigned_abs() as f32);
            let colour = if *count > 0 { accent.opacity(0.25) } else { style.error.opacity(0.25) };
            if *columns {
                let x = if *count > 0 { width } else { (width - reach).max(px(0.)) };
                painted.window.paint_quad(fill(rect(x, px(0.), reach, height), colour));
            } else if last {
                let y = if *count > 0 { height } else { (height - reach).max(px(0.)) };
                painted.window.paint_quad(fill(rect(px(0.), y, width, reach), colour));
            }
        }
        _ => {}
    }
}

impl State {
    #[cfg(test)]
    pub(super) fn selection(&self) -> Option<Selection> {
        self.mouse.selection.clone()
    }

    #[cfg(test)]
    pub(super) fn dragging(&self) -> bool {
        self.mouse.drag.is_some()
    }

    #[cfg(test)]
    pub(super) fn hovered(&self) -> Option<usize> {
        self.mouse.hover
    }
}
