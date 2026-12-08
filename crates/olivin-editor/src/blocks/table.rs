//! A table, drawn as a grid of cells and edited one cell at a time.
//!
//! Every line of a table keeps its own paragraph: the head, the delimiter and
//! the body rows. [`own`] gives each of them the height of its row and asks for
//! the row instead of the source line, so the layout stacks the rows of the
//! table like the lines of any other block. The delimiter line gets no height,
//! which is what makes the head touch the row below it.
//!
//! The grid itself is shaped once per frame, in [`own`], and kept in [`State`]
//! so that [`paint`], [`caret`], [`offset_at`] and [`rects`] work from the same
//! widths and the same shaped cells. What the grid is made of, and how it is
//! written back to the note, is [`super::table_source`].
//!
//! A table shows its source lines instead while the caret is in its delimiter
//! row, and where a table is written inside a quote, a callout or a list item:
//! there, the `>` or the `-` is part of every line and a grid would hide it.

use std::ops::Range;

use gpui::prelude::*;
use gpui::{
    AnyElement, Bounds, Context, FontWeight, Hsla, IntoElement, MouseButton, Pixels, Point, SharedString, TextAlign,
    TextRun, WindowTextSystem, WrappedLine, anchored, div, fill, point, px, size,
};
use olivin_markdown::syntax::{Alignment, Line, LineKind, Syntax};
use olivin_ui::{FONT_UI_SMALL, RADIUS_S, theme};

use super::table_source::{self, Rendered, Source};
use super::{Answer, Click, Drawn, Edit, Keys, Own, Painted, Space, Stage};
use crate::Editor;
use crate::Mode;
use crate::inline::{self, Face};
use crate::layout::Style;

/// The thickness of every line of the grid, round the table and between cells.
const BORDER: Pixels = px(1.);
/// The space above and below the text of a cell.
const CELL_PADDING: Pixels = px(6.);
/// The space left and right of the text of a cell.
const CELL_INSET: Pixels = px(10.);
/// How narrow a column may get before the table stops shrinking it.
const MIN_COLUMN: Pixels = px(48.);
/// How many grids are kept: a table leaves the screen, its grid stays a while.
const MAX_GRIDS: usize = 8;
/// The height of one item of the menu.
const MENU_ITEM: Pixels = px(28.);
/// The space around the items of the menu.
const MENU_PADDING: Pixels = px(6.);
const MENU_WIDTH: Pixels = px(200.);

/// Draws a line of a table: as it is written, so nothing to add to the line.
/// The grid of a table is drawn by [`paint`], over the line, not on it.
pub fn draw(_: &mut Drawn) {}

/// Which row of its table a line is: the delimiter is not a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Delimiter,
    Row(usize),
}

/// What a table keeps between frames: the grid of each table on screen, and the
/// menu the last secondary click opened.
#[derive(Default)]
pub struct State {
    grids: Vec<Grid>,
    menu: Option<Menu>,
    /// Where the row of the menu was last painted, in window pixels.
    menu_at: Option<Point<Pixels>>,
}

impl State {
    /// The grid and the row of `line`, if the line is a drawn line of a table.
    fn grid_at(&self, line: &Line) -> Option<(&Grid, Slot)> {
        let grid = self.grids.iter().find(|grid| grid.holds(&line.range))?;
        Some((grid, grid.slot(line)?))
    }

    /// The grid of the table at `index`, shaped again if anything it is drawn
    /// from changed since the last frame.
    fn grid(
        &mut self,
        syntax: &Syntax,
        text: &str,
        index: usize,
        space: &Space<'_>,
        text_system: &WindowTextSystem,
    ) -> Option<&Grid> {
        let key = Key::of(syntax, text, index, space)?;
        let known = self.grids.iter().any(|grid| grid.index == index && grid.key == key);
        if !known {
            let grid = Grid::build(syntax, text, index, key, space, text_system)?;
            match self.grids.iter().position(|grid| grid.index == index) {
                Some(position) => {
                    if let Some(slot) = self.grids.get_mut(position) {
                        *slot = grid;
                    }
                }
                None => {
                    if self.grids.len() >= MAX_GRIDS {
                        self.grids.remove(0);
                    }
                    self.grids.push(grid);
                }
            }
        }
        self.grids.iter().find(|grid| grid.index == index)
    }
}

/// What a grid is drawn from: when any of it changes, the grid is shaped again.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    written: String,
    width: Pixels,
    font_size: Pixels,
    line_height: Pixels,
    font: gpui::Font,
    colors: [Hsla; 4],
}

impl Key {
    fn of(syntax: &Syntax, text: &str, index: usize, space: &Space<'_>) -> Option<Key> {
        let source = table_source::read(syntax, index)?;
        let style = space.style;
        Some(Key {
            written: text.get(source.range)?.to_owned(),
            width: space.width,
            font_size: space.font_size,
            line_height: space.line_height,
            font: style.font.clone(),
            colors: [style.color, style.muted, style.faint, style.accent_text],
        })
    }
}

/// One row of a table: the height of the row, and the text of each of its cells
/// shaped to the width of its column.
struct Row {
    height: Pixels,
    cells: Vec<Option<WrappedLine>>,
}

/// A table on screen: where it is in the note, how wide its columns are, and the
/// text of every cell, shaped.
struct Grid {
    index: usize,
    key: Key,
    source: Source,
    widths: Vec<Pixels>,
    rows: Vec<Row>,
}

impl Grid {
    fn build(
        syntax: &Syntax,
        text: &str,
        index: usize,
        key: Key,
        space: &Space<'_>,
        text_system: &WindowTextSystem,
    ) -> Option<Grid> {
        let source = table_source::read(syntax, index)?;
        let cells = table_source::cells(text, &source)?;
        let columns = source.columns();
        if columns == 0 || cells.rows.len() != source.rows.len() {
            return None;
        }
        let style = space.style;

        // A column is as wide as its widest cell, and no narrower than the least
        // a cell may be.
        let mut widths = vec![MIN_COLUMN; columns];
        for (row, cells) in cells.rows.iter().enumerate() {
            let Some(line) = syntax.lines.get(source.rows.get(row)?.index) else {
                continue;
            };
            for (column, content) in cells.iter().enumerate() {
                let Some(width) = widths.get_mut(column) else {
                    continue;
                };
                let Some(cell) = source.rows.get(row).and_then(|row| row.cells.get(column)) else {
                    continue;
                };
                let runs = runs(style, syntax, line, cell, row == 0);
                let Some(shaped) = shape(content, space.font_size, &runs, None, text_system) else {
                    continue;
                };
                *width = (*width).max(shaped.width() + CELL_INSET * 2.);
            }
        }

        // A table wider than the column shrinks every column in proportion.
        let borders = BORDER * (columns as f32 + 1.);
        let total = widths.iter().copied().fold(px(0.), |sum, width| sum + width);
        if total + borders > space.width && total > px(0.) {
            let fits = (space.width - borders).max(px(0.));
            // Every column keeps its share of the little there is left.
            let scale = fits / total;
            for width in &mut widths {
                *width *= scale;
            }
        }

        let mut rows = Vec::with_capacity(source.rows.len());
        for (row, cells) in cells.rows.iter().enumerate() {
            let line = syntax.lines.get(source.rows.get(row)?.index)?;
            let mut shaped = Vec::with_capacity(columns);
            let mut height: Pixels = px(0.);
            for column in 0..columns {
                let content = cells.get(column);
                let cell = source.rows.get(row).and_then(|row| row.cells.get(column));
                let (Some(content), Some(cell)) = (content, cell) else {
                    shaped.push(None);
                    continue;
                };
                let width = widths.get(column).copied().unwrap_or(MIN_COLUMN);
                let wraps = (width - CELL_INSET * 2.).max(px(1.));
                let runs = runs(style, syntax, line, cell, row == 0);
                let line_text = shape(content, space.font_size, &runs, Some(wraps), text_system);
                if let Some(line_text) = &line_text {
                    height = height.max(line_text.size(space.line_height).height);
                }
                shaped.push(line_text);
            }
            let top = if row == 0 { BORDER } else { px(0.) };
            rows.push(Row { height: height + CELL_PADDING * 2. + BORDER + top, cells: shaped });
        }
        Some(Grid { index, key, source, widths, rows })
    }

    /// Whether `line` is a line of this table, the delimiter included.
    fn holds(&self, line: &Range<usize>) -> bool {
        self.source.delimiter == *line || self.source.rows.iter().any(|row| row.line == *line)
    }

    fn slot(&self, line: &Line) -> Option<Slot> {
        if self.source.delimiter == line.range {
            return Some(Slot::Delimiter);
        }
        let row = self.source.rows.iter().position(|row| row.line == line.range)?;
        Some(Slot::Row(row))
    }

    /// The height of a row: its text, the padding above and below it, and the
    /// line under it.
    fn height(&self, row: usize) -> Option<Pixels> {
        self.rows.get(row).map(|row| row.height)
    }

    fn cell(&self, row: usize, column: usize) -> Option<&WrappedLine> {
        self.rows.get(row)?.cells.get(column)?.as_ref()
    }

    /// The width of a column's text, between its two insets.
    fn text_width(&self, column: usize) -> Pixels {
        self.widths.get(column).map_or(MIN_COLUMN, |width| (*width - CELL_INSET * 2.).max(px(1.)))
    }

    /// Where the text of a cell starts, from the left of the column.
    fn text_x(&self, column: usize) -> Pixels {
        let mut left = px(0.);
        for width in self.widths.iter().take(column) {
            left += BORDER + *width;
        }
        left + BORDER + CELL_INSET
    }

    /// Where the text of a row starts, from the top of its line: the head row
    /// keeps its top line inside its own height.
    fn text_y(&self, row: usize) -> Pixels {
        CELL_PADDING + if row == 0 { BORDER } else { px(0.) }
    }

    fn align(&self, column: usize) -> TextAlign {
        match self.source.alignments.get(column) {
            Some(Alignment::Centre) => TextAlign::Center,
            Some(Alignment::Right) => TextAlign::Right,
            _ => TextAlign::Left,
        }
    }

    /// The column `x` falls in, from the left of the column.
    fn column_at(&self, x: Pixels) -> Option<usize> {
        let mut left = px(0.);
        let mut last = None;
        for (column, width) in self.widths.iter().enumerate() {
            last = Some(column);
            left += BORDER;
            if x < left + *width {
                return Some(column);
            }
            left += *width;
        }
        last
    }
}

/// Where the caret of `offset` is in a cell, from the left of the column and the
/// top of the line.
fn caret_in(grid: &Grid, row: usize, column: usize, cell: &Range<usize>, offset: usize) -> Option<Point<Pixels>> {
    let shaped = grid.cell(row, column)?;
    let local = offset.clamp(cell.start, cell.end) - cell.start;
    let position = shaped.position_for_index(local, grid.key.line_height)?;
    let wrapped = wrapped_line(position.y, grid.key.line_height);
    let align = grid.align(column);
    let shift = shift(shaped, wrapped, align, grid.text_width(column));
    Some(point(grid.text_x(column) + shift + position.x, grid.text_y(row) + position.y))
}

/// The offset of a point in a cell, from the left of the column and the top of
/// the line.
fn offset_in(grid: &Grid, row: usize, column: usize, cell: &Range<usize>, at: Point<Pixels>) -> Option<usize> {
    let shaped = grid.cell(row, column)?;
    let line_height = grid.key.line_height;
    let align = grid.align(column);
    let width = grid.text_width(column);
    let above = (at.y - grid.text_y(row)).max(px(0.));
    let wrapped = wrapped_line(above, line_height).min(shaped.wrap_boundaries().len());
    let x = at.x - grid.text_x(column) - shift(shaped, wrapped, align, width);
    let index = match shaped.closest_index_for_position(point(x, line_height * wrapped as f32), line_height) {
        Ok(index) | Err(index) => index,
    };
    Some((cell.start + index.min(cell.len())).min(cell.end))
}

/// The line of the wrapped text `y` is on.
fn wrapped_line(y: Pixels, line_height: Pixels) -> usize {
    if line_height <= px(0.) {
        return 0;
    }
    let line = (y / line_height).max(0.);
    if line.is_finite() && line < usize::MAX as f32 { line as usize } else { 0 }
}

/// How far right the text of the wrapped line `line` starts inside `width`: the
/// same number the text system paints it with, so a caret meets the glyphs.
fn shift(shaped: &WrappedLine, line: usize, align: TextAlign, width: Pixels) -> Pixels {
    if align == TextAlign::Left {
        return px(0.);
    }
    let start = if line == 0 { px(0.) } else { boundary_x(shaped, line - 1).unwrap_or(px(0.)) };
    let end = boundary_x(shaped, line).unwrap_or_else(|| shaped.unwrapped_layout.width);
    let line_width = end - start;
    match align {
        TextAlign::Center => (width - line_width) / 2.,
        _ => width - line_width,
    }
}

/// Where the wrapped line `line` starts, before it was wrapped.
fn boundary_x(shaped: &WrappedLine, line: usize) -> Option<Pixels> {
    let boundary = shaped.wrap_boundaries().get(line)?;
    let run = shaped.unwrapped_layout.runs.get(boundary.run_ix)?;
    run.glyphs.get(boundary.glyph_ix).map(|glyph| glyph.position.x)
}

/// The first offset of the wrapped line `line`.
fn boundary_index(shaped: &WrappedLine, line: usize) -> Option<usize> {
    let boundary = shaped.wrap_boundaries().get(line)?;
    let run = shaped.unwrapped_layout.runs.get(boundary.run_ix)?;
    run.glyphs.get(boundary.glyph_ix).map(|glyph| glyph.index)
}

/// Shapes the text of a cell, in the runs of the faces of its part of the line.
fn shape(
    text: &str,
    font_size: Pixels,
    runs: &[TextRun],
    wraps: Option<Pixels>,
    text_system: &WindowTextSystem,
) -> Option<WrappedLine> {
    let lines = text_system.shape_text(SharedString::new(text), font_size, runs, wraps, None).ok()?;
    lines.into_iter().next()
}

/// The runs drawing the text of a cell: the faces of its part of the line, and
/// the weight of the head row.
fn runs(style: &Style, syntax: &Syntax, line: &Line, cell: &Range<usize>, head: bool) -> Vec<TextRun> {
    let length = cell.len();
    let faces: Vec<(Range<usize>, Face)> = inline::faces(syntax, line)
        .into_iter()
        .filter_map(|(range, face)| {
            let start = range.start.max(cell.start).min(cell.end) - cell.start;
            let end = range.end.min(cell.end).max(cell.start) - cell.start;
            (start < end).then_some((start..end, face))
        })
        .collect();
    inline::runs(&faces, length)
        .into_iter()
        .map(|(range, face)| {
            let mut run = inline::text_run(style, range.len(), face);
            if head {
                run.font.weight = FontWeight::SEMIBOLD;
            }
            run
        })
        .collect()
}

/// The table a line of this kind belongs to, as an index into the tables of the
/// note.
fn table_index(kind: LineKind) -> Option<usize> {
    match kind {
        LineKind::TableHead(index) | LineKind::TableDelimiter(index) | LineKind::TableRow(index) => Some(index),
        _ => None,
    }
}

/// Replacing the whole source of a table with what a key wrote, and where the
/// caret goes after it.
fn replace(source: &Source, rendered: Rendered, caret: usize) -> Edit {
    Edit::Replace { range: source.range.clone(), text: rendered.text, select: caret..caret }
}

/// Where the caret goes in a table written back to the note.
fn caret_of(source: &Source, rendered: &Rendered, row: usize, column: usize) -> usize {
    let row = row.min(rendered.cells.len().saturating_sub(1));
    let columns = rendered.cells.get(row).map_or(0, Vec::len);
    let column = column.min(columns.saturating_sub(1));
    rendered.cell(row, column).map_or(source.range.start, |cell| source.range.start + cell.start)
}

/// What `enter`, `shift-enter`, `tab`, `shift-tab`, `backspace` and `delete` do
/// on a line of a table: move cell to cell, and write the table back when a move
/// needs a row that is not there.
pub fn keys(
    syntax: &Syntax,
    text: &str,
    line: &Line,
    _state: &mut State,
    offset: usize,
    selection: Option<&Range<usize>>,
) -> Keys {
    let mut keys = Keys::default();
    let Some(index) = table_index(line.kind) else {
        return keys;
    };
    let Some(source) = table_source::read(syntax, index) else {
        return keys;
    };
    if source.in_delimiter(offset) {
        return keys;
    }
    let Some((row, column)) = source.cell_at(offset) else {
        return keys;
    };
    let Some(cell) = source.cell(row, column).cloned() else {
        return keys;
    };
    // A selection that reaches out of this cell is the editor's own.
    if selection.is_some_and(|range| range.start < cell.start || range.end > cell.end) {
        return keys;
    }
    let cells = table_source::cells(text, &source);

    // A row that is not there yet is written into the table, one undo step.
    let appended = |row: usize, column: usize| -> Option<Edit> {
        let cells = cells.as_ref()?;
        let rendered = table_source::insert_row(cells, row);
        let caret = caret_of(&source, &rendered, row, column);
        Some(replace(&source, rendered, caret))
    };

    keys.tab = match source.next_cell(row, column) {
        Some((row, column)) => source.cell(row, column).cloned().map(Edit::Select),
        // The cell after the last one is the first cell of a row that is not
        // there yet.
        None => appended(source.rows.len(), 0),
    };
    keys.shift_tab =
        source.previous_cell(row, column).and_then(|(row, column)| source.cell(row, column).cloned()).map(Edit::Select);
    let below = match source.cell(row + 1, column).cloned() {
        Some(cell) => Some(Edit::Select(cell)),
        None => appended(source.rows.len(), column),
    };
    keys.enter = below.clone();
    keys.shift_enter = below;
    // The start of a cell and the end of one have no neighbour to delete.
    if selection.is_none() && offset == cell.start {
        keys.backspace = Some(Edit::Select(offset..offset));
    }
    if selection.is_none() && offset == cell.end {
        keys.delete = Some(Edit::Select(offset..offset));
    }
    keys
}

/// What typed or pasted text does in place of the selection: it goes into the
/// one cell the selection is in, and the table is written back padded.
pub fn typed(
    syntax: &Syntax,
    text: &str,
    line: &Line,
    _state: &mut State,
    typed: &str,
    selection: Range<usize>,
) -> Option<Edit> {
    let index = table_index(line.kind)?;
    let source = table_source::read(syntax, index)?;
    let (row, column) = source.cell_at(selection.start)?;
    if source.cell_at(selection.end)? != (row, column) {
        return None;
    }
    let cells = table_source::cells(text, &source)?;
    let cell = source.cell(row, column)?.clone();
    let local = selection.start.saturating_sub(cell.start)..selection.end.min(cell.end).saturating_sub(cell.start);
    let rendered = table_source::edit(&cells, row, column, local.clone(), typed);
    let range = rendered.cell(row, column)?;
    let caret = source.range.start + range.start + (local.start + table_source::escape(typed).len()).min(range.len());
    Some(replace(&source, rendered, caret))
}

/// Where the caret may go, from `from` to `to`: inside a cell as it is, and
/// snapped to the nearest cell from anywhere else in the table.
pub fn allowed(line: &Line, state: &mut State, from: usize, to: usize) -> Option<usize> {
    // A table drawn as its source lines takes the caret anywhere on them.
    if !line.prefix.is_empty() || matches!(line.kind, LineKind::TableDelimiter(_)) {
        return None;
    }
    let grid = state.grids.iter().find(|grid| grid.holds(&line.range))?;
    let source = &grid.source;
    // The caret in the delimiter line asks for the source of the whole table.
    if source.in_delimiter(from) || source.cell_at(to).is_some() {
        return None;
    }
    if to < source.range.start || to > source.range.end {
        return None;
    }
    Some(source.snap(to, to >= from))
}

/// What a line of a table draws of its own: its row of the grid, instead of the
/// source line, unless the caret asks for the source.
pub fn own(
    syntax: &Syntax,
    text: &str,
    caret: &super::Caret<'_>,
    line: &Line,
    state: &mut State,
    space: &Space<'_>,
    text_system: &WindowTextSystem,
) -> Option<Own> {
    if space.mode != Mode::LivePreview || space.style.single_line || !line.prefix.is_empty() {
        return None;
    }
    let index = table_index(line.kind)?;
    let grid = state.grid(syntax, text, index, space, text_system)?;
    if grid.source.in_delimiter(caret.cursor) {
        return None;
    }
    match grid.slot(line)? {
        Slot::Delimiter => Some(Own { height: px(0.), instead: true }),
        Slot::Row(row) => Some(Own { height: grid.height(row)?, instead: true }),
    }
}

/// What a row of a table paints: the surface of its head, the lines of the grid,
/// and the text of its cells.
pub fn paint(line: &Line, state: &mut State, stage: Stage, painted: &mut Painted<'_>) {
    if stage != Stage::Before {
        return;
    }
    let Some((grid, Slot::Row(row))) = state.grid_at(line) else {
        return;
    };
    let bounds = painted.own.unwrap_or(painted.bounds);
    let style = painted.style;
    let border = style.border;
    if row == 0 {
        painted.window.paint_quad(fill(bounds, style.surface));
    }

    // Round the row and under it, then a line between every two cells. Every
    // row draws the line under it, so two rows share one line, not two.
    let line_bounds = |x: Pixels, y: Pixels, width: Pixels, height: Pixels| {
        Bounds::new(point(bounds.left() + x, bounds.top() + y), size(width, height))
    };
    if row == 0 {
        painted.window.paint_quad(fill(line_bounds(px(0.), px(0.), bounds.size.width, BORDER), border));
    }
    let bottom = bounds.size.height - BORDER;
    painted.window.paint_quad(fill(line_bounds(px(0.), bottom, bounds.size.width, BORDER), border));
    let mut x = px(0.);
    for column in 0..=grid.widths.len() {
        painted.window.paint_quad(fill(line_bounds(x, px(0.), BORDER, bounds.size.height), border));
        if let Some(width) = grid.widths.get(column) {
            x += BORDER + *width;
        }
    }

    for column in 0..grid.widths.len() {
        let Some(cell) = grid.cell(row, column) else {
            continue;
        };
        let origin = point(bounds.left() + grid.text_x(column), bounds.top() + grid.text_y(row));
        let area = Bounds::new(origin, size(grid.text_width(column), cell.size(grid.key.line_height).height));
        if let Err(error) =
            cell.paint(origin, grid.key.line_height, grid.align(column), Some(area), painted.window, painted.cx)
        {
            eprintln!("olivin-editor: cannot paint a table cell: {error}");
        }
    }

    // The menu of the table stands where the row it was opened on stands now.
    let menu = state.menu.filter(|menu| menu.index == grid.index && menu.row == row);
    if let Some(menu) = menu {
        state.menu_at = Some(point(bounds.left() + menu.offset.x, bounds.top() + menu.offset.y));
    }
}

/// Where the caret for `offset` is on a line of a table: in the text of its cell.
pub fn caret(line: &Line, state: &mut State, _space: &Space<'_>, offset: usize) -> Option<Point<Pixels>> {
    let (grid, Slot::Row(row)) = state.grid_at(line)? else {
        return None;
    };
    let (found, column) = grid.source.cell_at(offset)?;
    if found != row {
        return None;
    }
    let cell = grid.source.cell(row, column)?.clone();
    caret_in(grid, row, column, &cell, offset)
}

/// The offset at `point` on a line of a table: in the cell it falls in.
pub fn offset_at(line: &Line, state: &mut State, _space: &Space<'_>, point: Point<Pixels>) -> Option<usize> {
    let (grid, Slot::Row(row)) = state.grid_at(line)? else {
        return None;
    };
    let column = grid.column_at(point.x)?;
    let cell = grid.source.cell(row, column)?.clone();
    offset_in(grid, row, column, &cell, point)
}

/// The rectangles of a selected range of a line of a table: one for the part of
/// it in each cell, and each on the line of the wrapped text it covers.
pub fn rects(line: &Line, state: &mut State, _space: &Space<'_>, range: &Range<usize>) -> Option<Vec<Bounds<Pixels>>> {
    let (grid, Slot::Row(row)) = state.grid_at(line)? else {
        return None;
    };
    let start = range.start.max(line.range.start);
    let end = range.end.min(line.range.end);
    let mut rects = Vec::new();
    if start >= end {
        return Some(rects);
    }
    for column in 0..grid.widths.len() {
        let Some(cell) = grid.source.cell(row, column) else {
            continue;
        };
        let Some(shaped) = grid.cell(row, column) else {
            continue;
        };
        if end <= cell.start || start > cell.end {
            continue;
        }
        let align = grid.align(column);
        let width = grid.text_width(column);
        let x = grid.text_x(column);
        for line_index in 0..=shaped.wrap_boundaries().len() {
            let line_start = if line_index == 0 { 0 } else { boundary_index(shaped, line_index - 1)? };
            let line_end = boundary_index(shaped, line_index).unwrap_or(shaped.len());
            // The part of the selection this line of the wrapped cell covers.
            let covers = start.max(cell.start + line_start)..end.min(cell.start + line_end);
            if covers.start >= covers.end {
                continue;
            }
            let shift = shift(shaped, line_index, align, width);
            let Some(left) = shaped.position_for_index(covers.start - cell.start, grid.key.line_height) else {
                continue;
            };
            let Some(right) = shaped.position_for_index(covers.end - cell.start, grid.key.line_height) else {
                continue;
            };
            let top = grid.text_y(row) + grid.key.line_height * line_index as f32;
            rects.push(Bounds::new(point(x + shift + left.x, top), size(right.x - left.x, grid.key.line_height)));
        }
    }
    Some(rects)
}

/// What a click on a line of a table does: a secondary click on a cell opens the
/// menu of the table, every other click is the editor's own.
pub fn click(line: &Line, state: &mut State, click: &Click) -> Answer {
    let Some(index) = table_index(line.kind) else {
        return Answer::Pass;
    };
    if click.button != MouseButton::Right {
        state.menu = None;
        return Answer::Pass;
    }
    let Some((grid, Slot::Row(row))) = state.grid_at(line) else {
        return Answer::Pass;
    };
    let Some(column) = grid.column_at(click.point.x) else {
        return Answer::Pass;
    };
    state.menu = Some(Menu { index, row, column, offset: point(click.point.x, click.point.y - click.bounds.top()) });
    state.menu_at = None;
    Answer::Repaint
}

/// What one item of the menu does to the table it was opened on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    InsertRowAbove,
    InsertRowBelow,
    InsertColumnLeft,
    InsertColumnRight,
    DeleteRow,
    DeleteColumn,
    AlignLeft,
    AlignCentre,
    AlignRight,
}

/// The cell a secondary click opened the menu on, and where in the row of that
/// cell it stands: document pixels, so that [`paint`] can place it again.
#[derive(Clone, Copy, Debug)]
struct Menu {
    index: usize,
    row: usize,
    column: usize,
    offset: Point<Pixels>,
}

/// The element a line of a table draws over the editor: the menu of the cell the
/// last secondary click landed on.
pub fn element(state: &mut State, cx: &mut Context<Editor>) -> Option<AnyElement> {
    let menu = state.menu?;
    // Where the row of the menu was last painted, in window pixels.
    let at = state.menu_at?;
    let colors = theme(cx);
    let items: [(Item, &str, bool); 9] = [
        (Item::InsertRowAbove, "Insert row above", false),
        (Item::InsertRowBelow, "Insert row below", false),
        (Item::InsertColumnLeft, "Insert column left", false),
        (Item::InsertColumnRight, "Insert column right", false),
        (Item::DeleteRow, "Delete row", true),
        (Item::DeleteColumn, "Delete column", true),
        (Item::AlignLeft, "Align left", false),
        (Item::AlignCentre, "Align centre", false),
        (Item::AlignRight, "Align right", false),
    ];
    let entries = items
        .into_iter()
        .map(|(item, name, destructive)| {
            let colour = if destructive { colors.error } else { colors.text };
            let hover = colors.surface_hover;
            let selector = name.to_owned();
            div()
                .id(SharedString::from(name))
                .debug_selector(move || selector.clone())
                .h(MENU_ITEM)
                .px(px(6.))
                .flex()
                .items_center()
                .rounded(RADIUS_S)
                .cursor_pointer()
                .text_size(FONT_UI_SMALL)
                .text_color(colour)
                .hover(move |style| style.bg(hover))
                .child(name)
                .on_click(cx.listener(move |editor: &mut Editor, _, _, cx| {
                    menu_item(editor, menu, item, cx);
                }))
        })
        .collect::<Vec<_>>();
    let menu_element = div()
        .debug_selector(|| "table-menu".to_owned())
        .w(MENU_WIDTH)
        .p(MENU_PADDING)
        .flex()
        .flex_col()
        .occlude()
        .bg(colors.surface)
        .border_1()
        .border_color(colors.border)
        .rounded(olivin_ui::RADIUS_M)
        .shadow(vec![gpui::BoxShadow {
            color: colors.shadow,
            offset: point(px(0.), px(4.)),
            blur_radius: px(12.),
            spread_radius: px(0.),
        }])
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .on_mouse_down_out(cx.listener(|editor: &mut Editor, _, _, cx| {
            editor.state.borrow_mut().table.menu = None;
            cx.notify();
        }))
        .children(entries);
    Some(anchored().position(at).snap_to_window_with_margin(px(8.)).child(menu_element).into_any_element())
}

/// Runs one item of the menu on the table it was opened on: one change of the
/// source of the whole table, one undo step.
fn menu_item(editor: &mut Editor, menu: Menu, item: Item, cx: &mut Context<Editor>) {
    editor.state.borrow_mut().table.menu = None;
    let text = editor.buffer.text().to_owned();
    let syntax = olivin_markdown::syntax(&text);
    let Some(source) = table_source::read(&syntax, menu.index) else {
        cx.notify();
        return;
    };
    let Some(cells) = table_source::cells(&text, &source) else {
        cx.notify();
        return;
    };
    let rows = cells.rows.len();
    let columns = source.columns();
    let (rendered, row, column) = match item {
        Item::InsertRowAbove => (table_source::insert_row(&cells, menu.row), menu.row, menu.column),
        Item::InsertRowBelow => (table_source::insert_row(&cells, menu.row + 1), menu.row + 1, menu.column),
        Item::InsertColumnLeft => (table_source::insert_column(&cells, menu.column), menu.row, menu.column),
        Item::InsertColumnRight => (table_source::insert_column(&cells, menu.column + 1), menu.row, menu.column + 1),
        Item::DeleteRow if rows <= 1 => (Rendered::default(), 0, menu.column),
        Item::DeleteRow => {
            let row = menu.row.min(rows.saturating_sub(2));
            (table_source::delete_row(&cells, menu.row), row, menu.column)
        }
        Item::DeleteColumn if columns <= 1 => (Rendered::default(), menu.row, 0),
        Item::DeleteColumn => {
            let column = menu.column.min(columns.saturating_sub(2));
            (table_source::delete_column(&cells, menu.column), menu.row, column)
        }
        Item::AlignLeft => (table_source::align(&cells, menu.column, Alignment::Left), menu.row, menu.column),
        Item::AlignCentre => (table_source::align(&cells, menu.column, Alignment::Centre), menu.row, menu.column),
        Item::AlignRight => (table_source::align(&cells, menu.column, Alignment::Right), menu.row, menu.column),
    };
    let caret = caret_of(&source, &rendered, row, column);
    let changed = editor.apply(replace(&source, rendered, caret));
    editor.after_edit(changed, cx);
    cx.notify();
}

#[cfg(test)]
mod tests {
    use super::*;
    use olivin_markdown::syntax::syntax;

    const TABLE: &str = "| a | b |\n| --- | :-: |\n| 1 | 2 |\n| 3 | 4 |";

    fn source(text: &str) -> (Syntax, Source) {
        let syntax = syntax(text);
        let source = table_source::read(&syntax, 0).expect("a table");
        (syntax, source)
    }

    #[test]
    fn every_line_of_a_table_is_a_line_of_a_table() {
        let (syntax, _) = source(TABLE);
        assert_eq!(syntax.lines.len(), 4);
        for (index, line) in syntax.lines.iter().enumerate() {
            let expected = if index == 1 {
                LineKind::TableDelimiter(0)
            } else if index == 0 {
                LineKind::TableHead(0)
            } else {
                LineKind::TableRow(0)
            };
            assert_eq!(line.kind, expected);
            assert_eq!(table_index(line.kind), Some(0));
        }
    }

    #[test]
    fn the_keys_move_cell_to_cell_and_write_a_row_where_there_is_none() {
        let (syntax, source) = source(TABLE);
        let mut state = State::default();
        let head = syntax.lines.first().expect("a line");
        let first = source.cell(0, 0).expect("a cell").clone();
        // Tab goes to the next cell, and selects it.
        let pressed = keys(&syntax, TABLE, head, &mut state, first.start, None);
        assert_eq!(pressed.tab, Some(Edit::Select(source.cell(0, 1).expect("a cell").clone())));
        // Shift-tab goes back, and stays at the first cell.
        let second = source.cell(0, 1).expect("a cell").clone();
        let pressed = keys(&syntax, TABLE, head, &mut state, second.start, None);
        assert_eq!(pressed.shift_tab, Some(Edit::Select(first.clone())));
        let pressed = keys(&syntax, TABLE, head, &mut state, first.start, None);
        assert_eq!(pressed.shift_tab, None);
        // Tab in the last cell adds a row, and selects the cell below.
        let last = source.cell(2, 1).expect("a cell").clone();
        let key = keys(&syntax, TABLE, head, &mut state, last.start, None).tab;
        let Some(Edit::Replace { range, text, select }) = key else {
            panic!("a table is written back");
        };
        assert_eq!(range, source.range);
        assert_eq!(text.lines().count(), 5);
        assert_eq!(text.get(select.start - range.start..select.end - range.start), Some(""));
        assert!(text.get(select.start - range.start..).is_some());
    }

    #[test]
    fn enter_goes_to_the_cell_below_and_adds_a_row_below_the_last() {
        let (syntax, source) = source(TABLE);
        let mut state = State::default();
        let head = syntax.lines.first().expect("a line");
        let first = source.cell(0, 0).expect("a cell").clone();
        let pressed = keys(&syntax, TABLE, head, &mut state, first.start, None);
        assert_eq!(pressed.enter, Some(Edit::Select(source.cell(1, 0).expect("a cell").clone())));
        assert_eq!(pressed.enter, pressed.shift_enter);
        let last = source.cell(2, 0).expect("a cell").clone();
        let pressed = keys(&syntax, TABLE, head, &mut state, last.start, None);
        assert!(matches!(pressed.enter, Some(Edit::Replace { .. })));
    }

    #[test]
    fn the_start_of_a_cell_and_the_end_of_one_take_no_delete() {
        let (syntax, source) = source(TABLE);
        let mut state = State::default();
        let head = syntax.lines.first().expect("a line");
        let cell = source.cell(0, 0).expect("a cell").clone();
        let pressed = keys(&syntax, TABLE, head, &mut state, cell.start, None);
        assert_eq!(pressed.backspace, Some(Edit::Select(cell.start..cell.start)));
        assert_eq!(pressed.delete, None);
        let pressed = keys(&syntax, TABLE, head, &mut state, cell.end, None);
        assert_eq!(pressed.delete, Some(Edit::Select(cell.end..cell.end)));
        // In the middle of a cell both keys are the editor's own.
        let text = "| abc | b |\n| --- | --- |";
        let syntax = olivin_markdown::syntax::syntax(text);
        let source = table_source::read(&syntax, 0).expect("a table");
        let head = syntax.lines.first().expect("a line");
        let cell = source.cell(0, 0).expect("a cell").clone();
        let pressed = keys(&syntax, text, head, &mut state, cell.start + 1, None);
        assert_eq!(pressed.backspace, None);
        assert_eq!(pressed.delete, None);
    }

    #[test]
    fn the_delimiter_row_takes_no_key_of_its_own() {
        let (syntax, source) = source(TABLE);
        let mut state = State::default();
        let delimiter = syntax.lines.get(1).expect("a line");
        let pressed = keys(&syntax, TABLE, delimiter, &mut state, source.delimiter.start + 2, None);
        assert_eq!(pressed.tab, None);
        assert_eq!(pressed.enter, None);
        assert_eq!(pressed.backspace, None);
    }

    #[test]
    fn typed_text_goes_into_the_one_cell_of_the_selection() {
        let (syntax, source) = source(TABLE);
        let mut state = State::default();
        let head = syntax.lines.first().expect("a line");
        let cell = source.cell(0, 0).expect("a cell").clone();
        let edit = typed(&syntax, TABLE, head, &mut state, "x", cell.clone());
        let Some(Edit::Replace { range, text, select }) = edit else {
            panic!("a table is written back");
        };
        assert_eq!(range, source.range);
        assert_eq!(text, "| x | b |\n| --- | :---: |\n| 1 | 2 |\n| 3 | 4 |");
        assert_eq!(text.get(select.start - range.start..select.end - range.start), Some(""));
        // The caret is after the one character that was typed into the cell.
        assert_eq!(select.start - range.start, 3);
        // A selection that reaches out of one cell is the editor's own.
        let whole = 0..TABLE.len();
        assert_eq!(typed(&syntax, TABLE, head, &mut state, "x", whole), None);
    }

    #[test]
    fn a_pipe_typed_in_a_cell_cannot_end_it() {
        let (syntax, source) = source(TABLE);
        let mut state = State::default();
        let head = syntax.lines.first().expect("a line");
        let cell = source.cell(0, 0).expect("a cell").clone();
        let edit = typed(&syntax, TABLE, head, &mut state, "|", cell.start..cell.start);
        let Some(Edit::Replace { text, .. }) = edit else {
            panic!("a table is written back");
        };
        assert_eq!(text.lines().next(), Some("| \\|a | b |"));
    }

    // The seams of a table in a real editor: the grid is drawn by the layout, a
    // click and the keys go through it, and the menu is an element over it.

    use gpui::{AnyView, Entity, Modifiers, TestAppContext, VisualTestContext};

    /// The editor fills the window, so window coordinates are view coordinates.
    const WIDTH: f32 = 800.0;
    const HEIGHT: f32 = 600.0;

    fn open<'a>(source: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
        cx.update(crate::init);
        let (view, cx) = cx.add_window_view(|_, cx| Editor::new(source.to_owned(), cx));
        cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
        paint(&view, cx);
        (view, cx)
    }

    fn paint(view: &Entity<Editor>, cx: &mut VisualTestContext) {
        cx.draw(point(px(0.), px(0.)), size(px(WIDTH), px(HEIGHT)), |_, _| AnyView::from(view.clone()));
    }

    fn focus(view: &Entity<Editor>, cx: &mut VisualTestContext) {
        let handle = view.read_with(cx, |view, _| view.focus_handle.clone());
        cx.update(|window, _| window.focus(&handle));
        paint(view, cx);
    }

    fn press(view: &Entity<Editor>, cx: &mut VisualTestContext, keys: &str) {
        paint(view, cx);
        cx.simulate_keystrokes(keys);
        paint(view, cx);
    }

    fn text(view: &Entity<Editor>, cx: &mut TestAppContext) -> String {
        view.read_with(cx, |view, _| view.text().to_owned())
    }

    fn caret(view: &Entity<Editor>, cx: &mut TestAppContext) -> usize {
        view.read_with(cx, |view, _| view.buffer.cursor())
    }

    fn move_caret(view: &Entity<Editor>, cx: &mut TestAppContext, offset: usize) {
        view.update(cx, |view, _| view.buffer.move_to(offset, false));
    }

    fn heights(view: &Entity<Editor>, cx: &mut TestAppContext) -> Vec<Pixels> {
        view.read_with(cx, |view, _| view.layout.borrow().paragraph_heights())
    }

    /// The text the layout drew for the paragraph at `index`: none for a row of
    /// a grid, which draws its own text.
    fn shaped(view: &Entity<Editor>, cx: &mut TestAppContext, index: usize) -> Option<String> {
        view.read_with(cx, |view, _| view.layout.borrow().paragraph_text(index).map(str::to_owned))
    }

    /// The window point of the caret at `offset`.
    fn point_at(view: &Entity<Editor>, cx: &mut TestAppContext, offset: usize) -> Point<Pixels> {
        view.read_with(cx, |view, _| {
            let column = view.column.get();
            let caret = view.layout.borrow().caret(offset);
            point(
                column.left() - view.scroll_x.get() + caret.x + px(2.),
                column.top() + px(crate::layout::PADDING) - view.scroll.get() + caret.y + px(3.),
            )
        })
    }

    #[gpui::test]
    fn a_table_is_drawn_as_rows_of_a_grid_not_as_its_source_lines(cx: &mut TestAppContext) {
        let (view, cx) = open(TABLE, cx);
        focus(&view, cx);
        let heights = heights(&view, cx);
        assert_eq!(heights.len(), 4);
        // The head, the delimiter and the two body rows: the delimiter has no
        // line of its own, and the head is one line taller, its top line.
        assert_eq!(heights.get(1), Some(&px(0.)));
        let head = heights.first().copied().unwrap_or_default();
        let row = heights.get(2).copied().unwrap_or_default();
        assert_eq!(head, row + BORDER);
        assert!(row > CELL_PADDING);
        // No line of the table draws its source.
        for index in 0..4 {
            assert_eq!(shaped(&view, cx, index), None);
        }
    }

    #[gpui::test]
    fn the_caret_of_a_cell_sits_at_the_start_of_its_text(cx: &mut TestAppContext) {
        let (view, cx) = open(TABLE, cx);
        focus(&view, cx);
        // The first cell of the head row is `a`, and its top left corner is one
        // line of the grid, then the padding of the cell.
        let placed = view.read_with(cx, |view, _| view.layout.borrow().caret(2));
        assert_eq!(placed, point(BORDER + CELL_INSET, CELL_PADDING + BORDER));
        // And a click on the text of a cell of a body row lands in it.
        let at = point_at(&view, cx, 26);
        cx.simulate_click(at, Modifiers::none());
        assert_eq!(caret(&view, cx), 26);
    }

    #[gpui::test]
    fn typing_in_a_cell_writes_the_table_back_padded(cx: &mut TestAppContext) {
        let (view, cx) = open(TABLE, cx);
        focus(&view, cx);
        move_caret(&view, cx, 2);
        press(&view, cx, "x");
        assert_eq!(text(&view, cx), "| xa | b |\n| --- | :---: |\n| 1 | 2 |\n| 3 | 4 |");
        assert_eq!(caret(&view, cx), 3);
    }

    #[gpui::test]
    fn tab_in_the_last_cell_writes_a_row_below_the_table(cx: &mut TestAppContext) {
        let (view, cx) = open(TABLE, cx);
        focus(&view, cx);
        move_caret(&view, cx, 40);
        press(&view, cx, "tab");
        let text = text(&view, cx);
        assert_eq!(text.lines().count(), 5);
        assert_eq!(text.lines().last(), Some("|  |  |"));
        assert_eq!(caret(&view, cx), text.len() - 5);
    }

    #[gpui::test]
    fn enter_goes_to_the_cell_below(cx: &mut TestAppContext) {
        let (view, cx) = open(TABLE, cx);
        focus(&view, cx);
        move_caret(&view, cx, 2);
        press(&view, cx, "enter");
        // The cell below, selected.
        assert_eq!(view.read_with(cx, |view, _| view.buffer.selection()), Some(26..27));
        assert_eq!(caret(&view, cx), 27);
        assert_eq!(text(&view, cx), TABLE);
    }

    #[gpui::test]
    fn a_secondary_click_on_a_cell_opens_the_menu_of_the_table(cx: &mut TestAppContext) {
        let (view, cx) = open(TABLE, cx);
        focus(&view, cx);
        let at = point_at(&view, cx, 26);
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        paint(&view, cx);
        let menu = cx.debug_bounds("table-menu").expect("the menu of the table");
        assert!(menu.size.width > px(0.));
        // Its first item brings a row above the row of the click.
        let item = cx.debug_bounds("Insert row above").expect("an item");
        cx.simulate_click(item.center(), Modifiers::none());
        paint(&view, cx);
        let text = text(&view, cx);
        assert_eq!(text.lines().count(), 5);
        // The head, the delimiter, then the new row above the row of the click.
        assert_eq!(text.lines().nth(2), Some("|  |  |"));
        assert_eq!(text.lines().nth(3), Some("| 1 | 2 |"));
        // The menu is gone: the item closed it.
        assert!(view.read_with(cx, |view, _| view.state.borrow().table.menu.is_none()));
    }

    #[gpui::test]
    fn the_delimiter_row_shows_the_source_of_the_table(cx: &mut TestAppContext) {
        let (view, cx) = open(TABLE, cx);
        focus(&view, cx);
        move_caret(&view, cx, 13);
        paint(&view, cx);
        assert_eq!(shaped(&view, cx, 0).as_deref(), Some("| a | b |"));
        assert_eq!(shaped(&view, cx, 1).as_deref(), Some("| --- | :-: |"));
        assert!(heights(&view, cx).iter().all(|height| *height > px(0.)));
    }

    #[gpui::test]
    fn a_table_in_a_quote_shows_its_source_lines(cx: &mut TestAppContext) {
        let (view, cx) = open("> | a | b |\n> | --- | --- |", cx);
        focus(&view, cx);
        // A prefix on every line keeps the source lines: a grid would hide it.
        assert_eq!(shaped(&view, cx, 0).as_deref(), Some("> | a | b |"));
        assert!(heights(&view, cx).iter().all(|height| *height > px(0.)));
    }
}
