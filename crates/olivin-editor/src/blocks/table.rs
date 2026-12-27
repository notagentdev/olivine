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
//! written back to the note, is [`super::table_source`]; what the mouse does
//! with a table (handles, the buttons "+", widths, a block of cells) is
//! [`mouse`].
//!
//! A cell is a line of the note as any other: what Live Preview leaves out of
//! it and the text it draws in place of an element come from [`inline::pieces`],
//! and a [`Display`] of its own maps the caret, a click and a selection between
//! the source of the cell and the text drawn in it. A `<br>` starts a new line
//! of the cell while the caret is not in it; a picture, an embedded note and a
//! formula stand in the text of the cell as an object as wide as they are.
//!
//! A table shows its source lines instead while the caret is in its delimiter
//! row. A table inside a quote, a callout or a list item is drawn as a grid too,
//! after the `>` or the indent of its container, which every line writes back.

mod cell;
mod mouse;

use std::ops::Range;

use gpui::prelude::*;
use gpui::{
    AnyElement, Bounds, Context, Hsla, IntoElement, MouseButton, Pixels, Point, SharedString, TextAlign,
    WindowTextSystem, anchored, div, fill, point, px, size,
};
use olivin_markdown::syntax::{Alignment, Line, LineKind, Prefix, Syntax};
use olivin_ui::{FONT_TEXT, FONT_UI_SMALL, RADIUS_S, theme};

use super::table_source::{self, Rendered, Source};
use super::{Answer, Caret, Click, Drawn, Edit, Keys, Own, Painted, Space, Stage};
use crate::Editor;
use crate::display::{Display, Piece};
use crate::html::TextLine;
use crate::inline;
use cell::Object;

/// The widths the user gave to the columns of a table, which Markdown has no place for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableWidths {
    /// The text of the header cells: what a table is known by when the text around it changes.
    pub header: Vec<String>,
    /// A width for each column at scale 1, `None` for the width of its content.
    pub widths: Vec<Option<f32>>,
}

impl Editor {
    /// The widths the host kept for the tables of this note.
    pub fn set_table_widths(&mut self, widths: Vec<TableWidths>, cx: &mut Context<Self>) {
        self.state.borrow_mut().table.widths = widths;
        cx.notify();
    }

    /// The widths the tables of this note have.
    pub fn table_widths(&self) -> Vec<TableWidths> {
        self.state.borrow().table.widths.clone()
    }
}

/// The thickness of every line of the grid, round the table and between cells.
const BORDER: Pixels = px(1.);
/// The space above and below the text of a cell.
const CELL_PADDING: Pixels = px(6.);
/// The space left and right of the text of a cell.
const CELL_INSET: Pixels = px(10.);
#[cfg(test)]
pub(super) fn first_cell_x() -> Pixels {
    BORDER + CELL_INSET
}
/// How narrow a column may get before the table stops shrinking it.
const MIN_COLUMN: Pixels = px(48.);
/// How many grids are kept: a table leaves the screen, its grid stays a while. Those on screen are all kept.
const MAX_GRIDS: usize = 8;
/// The height of one item of the menu.
const MENU_ITEM: Pixels = px(28.);
/// The space around the items of the menu.
const MENU_PADDING: Pixels = px(6.);
const MENU_WIDTH: Pixels = px(220.);
/// The room above a table for the handles of its columns, and below it for the button "+": without it they would
/// lie over the lines around the table and take the clicks there.
const ABOVE: Pixels = px(13.);
const BELOW: Pixels = px(19.);

/// Draws a line of a table: as it is written, so nothing to add to the line.
/// The grid of a table is drawn by [`paint`], over the line, not on it.
pub fn draw(_: &mut Drawn) {}

/// Which row of its table a line is: the delimiter is not a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Delimiter,
    Row(usize),
}

/// What a table keeps between frames: the grid of each table on screen, the
/// menu the last secondary click opened, and what the mouse is doing.
#[derive(Default)]
pub struct State {
    grids: Vec<Grid>,
    /// Counted up by every frame: a grid shaped or used since the last one is on screen.
    frame: u64,
    menu: Option<Menu>,
    /// Where the row of the menu was last painted, in window pixels.
    menu_at: Option<Point<Pixels>>,
    /// The widths the host kept, and the ones the user dragged since.
    pub(crate) widths: Vec<TableWidths>,
    mouse: mouse::Mouse,
    /// The size of every picture a cell drew, once it loaded: `None` for one that does not load.
    pictures: std::collections::HashMap<std::path::PathBuf, Option<gpui::Size<Pixels>>>,
    /// The editor of the body of every embedded note a cell holds, by the offset of the embed in the note: its
    /// target and the text it last got or gave.
    pub(crate) live: std::collections::HashMap<usize, (String, String, crate::passage::Live)>,
    /// How high the body of each of them is, measured, with the name of its note.
    bodies: std::collections::HashMap<usize, (String, Pixels)>,
    /// The embed whose editor has the focus.
    focused: Option<usize>,
    /// The table a frame was asked for to host the editors of its notes.
    asked: Option<usize>,
    /// How many grids were shaped: what a key typed beside a table costs.
    #[cfg(test)]
    builds: usize,
}

impl State {
    /// The grid and the row of `line`, if the line is a drawn line of a table.
    fn grid_at(&self, line: &Line) -> Option<(&Grid, Slot)> {
        let grid = self.grids.iter().find(|grid| grid.holds(&line.range))?;
        Some((grid, grid.slot(line)?))
    }

    /// The widths the user gave to the table with this head, at `scale`.
    fn fixed(&self, header: &[String], scale: f32) -> Vec<Option<Pixels>> {
        self.widths
            .iter()
            .find(|kept| kept.header == header)
            .map(|kept| kept.widths.iter().map(|width| width.map(|width| px(width * scale))).collect())
            .unwrap_or_default()
    }

    /// The grid of the table at `index`, shaped again if anything it is drawn
    /// from changed since the last frame.
    fn grid(
        &mut self,
        syntax: &Syntax,
        text: &str,
        inputs: &Inputs<'_>,
        math: &mut crate::math::Cache,
        index: usize,
    ) -> Option<&Grid> {
        let Some(source) = table_source::read_editable(syntax, index, text) else {
            self.grids.retain(|grid| grid.index != index);
            return None;
        };
        let header = header(text, &source);
        let fixed = self.fixed(&header, inputs.scale());
        let objects = cell::objects(self, math, syntax, text, &source, inputs);
        let key = Key::of(syntax, text, inputs, &source, fixed, objects)?;
        let frame = self.frame;
        let mut known = false;
        if let Some(grid) = self.grids.iter_mut().find(|grid| grid.index == index && grid.key == key) {
            grid.used = frame;
            known = true;
        }
        if !known {
            #[cfg(test)]
            {
                self.builds += 1;
            }
            let mut grid = Grid::build(syntax, text, index, source, key, inputs)?;
            grid.used = frame;
            match self.grids.iter().position(|grid| grid.index == index) {
                Some(position) => {
                    if let Some(slot) = self.grids.get_mut(position) {
                        *slot = grid;
                    }
                }
                None => {
                    while self.grids.len() >= MAX_GRIDS
                        && let Some(old) = self.grids.iter().position(|grid| grid.used + 1 < frame)
                    {
                        self.grids.remove(old);
                    }
                    self.grids.push(grid);
                }
            }
        }
        self.grids.iter().find(|grid| grid.index == index)
    }
}

/// The text of the head cells of a table: what its kept widths are found by.
fn header(text: &str, source: &Source) -> Vec<String> {
    source
        .rows
        .first()
        .map(|row| row.cells.iter().map(|cell| text.get(cell.clone()).unwrap_or_default().trim().to_owned()).collect())
        .unwrap_or_default()
}

/// What a grid is shaped with besides the note: the caret, the space, the text
/// system and the embeds the host answered.
struct Inputs<'a> {
    caret: &'a Caret<'a>,
    space: &'a Space<'a>,
    text_system: &'a WindowTextSystem,
    embeds: &'a super::embed::State,
}

impl Inputs<'_> {
    /// The scale of the text: a width the user gave is kept at scale 1.
    fn scale(&self) -> f32 {
        (self.space.style.size / FONT_TEXT).max(0.01)
    }
}

/// What a grid is drawn from: when any of it changes, the grid is shaped again.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    written: String,
    /// How long the note is: the last offset of the last line, so that a move
    /// off the bottom of a table knows whether there is a line to go to.
    note: usize,
    /// What Live Preview leaves out or draws as other text, row by row, as the
    /// caret asks for it: a cell is drawn differently under the caret.
    pieces: Vec<Vec<Piece>>,
    /// The cell the caret is in: its `<br>`s show as their tags.
    caret_cell: Option<(usize, usize)>,
    width: Pixels,
    font_size: Pixels,
    line_height: Pixels,
    font: gpui::Font,
    colors: [Hsla; 4],
    /// The widths the user gave to the columns.
    fixed: Vec<Option<Pixels>>,
    /// The pictures, notes and formulas of the cells, where they stand and how big they are.
    objects: Vec<Object>,
    /// The mouse can change the table: it has room for its handles.
    handles: bool,
}

impl Key {
    fn of(
        syntax: &Syntax,
        text: &str,
        inputs: &Inputs<'_>,
        source: &Source,
        fixed: Vec<Option<Pixels>>,
        objects: Vec<Object>,
    ) -> Option<Key> {
        let space = inputs.space;
        let style = space.style;
        let pieces = source
            .rows
            .iter()
            .map(|row| syntax.lines.get(row.index).map(|line| inline::pieces(syntax, line, inputs.caret)))
            .collect::<Option<Vec<_>>>()?;
        let caret = inputs.caret;
        // A selection inside that cell, as `tab` makes one, keeps its tags; one that leaves it does not.
        let caret_cell = source.cell_at(caret.cursor).filter(|cell| {
            caret.selection.is_none_or(|range| {
                source.cell_at(range.start) == Some(*cell) && source.cell_at(range.end) == Some(*cell)
            })
        });
        Some(Key {
            written: text.get(source.range.clone())?.to_owned(),
            note: text.len(),
            pieces,
            caret_cell,
            width: space.width,
            font_size: space.font_size,
            line_height: space.line_height,
            font: style.font.clone(),
            colors: [style.color, style.muted, style.faint, style.accent_text],
            fixed,
            objects,
            handles: !crate::reading::on(space.mode),
        })
    }
}

/// The text of a cell: what Live Preview draws of it, and that text shaped to
/// the width of the column.
struct Cell {
    /// The source of the cell, with the syntax of the elements the caret is not
    /// in left out or drawn as other text.
    display: Display,
    shaped: Option<TextLine>,
    /// The height of each line of the cell: a picture makes them taller.
    line_height: Pixels,
    /// The objects of the cell, at their place in [`Cell::display`].
    objects: Vec<(usize, Object)>,
}

impl Cell {
    /// Where each line of the cell starts in its drawn text, and how wide it is.
    fn rows(&self) -> Vec<(usize, Pixels)> {
        match &self.shaped {
            Some(TextLine::Mixed(mixed)) => mixed.rows().collect(),
            _ => vec![(0, px(0.))],
        }
    }

    fn height(&self) -> Pixels {
        self.line_height * self.rows().len().max(1) as f32
    }
}

/// One row of a table: the height of the row, and the text of each of its cells.
struct Row {
    height: Pixels,
    cells: Vec<Option<Cell>>,
}

/// A table on screen: where it is in the note, how wide its columns are, and the
/// text of every cell, shaped.
struct Grid {
    index: usize,
    key: Key,
    source: Source,
    widths: Vec<Pixels>,
    rows: Vec<Row>,
    scale: f32,
    /// The [`State::frame`] that last asked for it.
    used: u64,
}

impl Grid {
    fn build(syntax: &Syntax, text: &str, index: usize, source: Source, key: Key, inputs: &Inputs<'_>) -> Option<Grid> {
        let cells = table_source::cells(text, &source)?;
        let columns = source.columns();
        if columns == 0 || cells.rows.len() != source.rows.len() {
            return None;
        }
        let space = inputs.space;

        // The text drawn in every cell first: what Live Preview leaves out of it
        // depends on the caret, and a column is as wide as what is seen, not as
        // wide as the source behind it.
        let mut contents: Vec<Vec<Option<cell::Content>>> = Vec::with_capacity(source.rows.len());
        let mut content = vec![MIN_COLUMN; columns];
        for row in 0..source.rows.len() {
            let line = syntax.lines.get(source.rows.get(row)?.index)?;
            let mut row_drawn = Vec::with_capacity(columns);
            for column in 0..columns {
                let Some(range) = source.rows.get(row).and_then(|row| row.cells.get(column)) else {
                    row_drawn.push(None);
                    continue;
                };
                let Some(drawn) = cell::content(syntax, text, line, range, &key, (row, column)) else {
                    row_drawn.push(None);
                    continue;
                };
                if let Some(width) = content.get_mut(column)
                    && let Some(shaped) = drawn.shape(space, None, inputs.text_system)
                {
                    let widest = shaped.rows().map(|(_, width)| width).fold(px(0.), Pixels::max);
                    *width = (*width).max(widest + CELL_INSET * 2.);
                }
                row_drawn.push(Some(drawn));
            }
            contents.push(row_drawn);
        }

        // A width the user gave wins over the content; a table wider than the
        // column then shrinks every column in proportion.
        let mut widths: Vec<Pixels> = content
            .iter()
            .enumerate()
            .map(|(column, width)| {
                key.fixed.get(column).copied().flatten().map_or(*width, |fixed| fixed.max(MIN_COLUMN))
            })
            .collect();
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
        for (row, drawn) in contents.into_iter().enumerate() {
            let mut shaped = Vec::with_capacity(columns);
            let mut height: Pixels = px(0.);
            for (column, content) in drawn.into_iter().enumerate() {
                let Some(content) = content else {
                    shaped.push(None);
                    continue;
                };
                let width = widths.get(column).copied().unwrap_or(MIN_COLUMN);
                let wraps = (width - CELL_INSET * 2.).max(px(1.));
                let cell = content.into_cell(space, wraps, inputs.text_system);
                height = height.max(cell.height());
                shaped.push(Some(cell));
            }
            let top = if row == 0 { BORDER } else { px(0.) };
            rows.push(Row { height: height + CELL_PADDING * 2. + BORDER + top, cells: shaped });
        }
        Some(Grid { index, key, source, widths, rows, scale: inputs.scale(), used: 0 })
    }

    /// Whether `line` is a line of this table, the delimiter included.
    fn holds(&self, line: &Range<usize>) -> bool {
        self.source.delimiter == *line || self.source.rows.iter().any(|row| row.line == *line)
    }

    /// Whether `offset` of the note is between the two bytes of an escaped pipe
    /// of a cell, the one place in the grid the caret may not stand.
    fn between_escape(&self, offset: usize) -> bool {
        let Some(local) = offset.checked_sub(self.source.range.start) else { return false };
        table_source::between_escape(&self.key.written, local)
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

    /// The free room above a row and below it, which belongs to the handles.
    fn room(&self, row: usize) -> (Pixels, Pixels) {
        let above = if self.key.handles && row == 0 { ABOVE } else { px(0.) };
        let below = if self.key.handles && row + 1 == self.rows.len() { BELOW } else { px(0.) };
        (above, below)
    }

    /// How wide the whole table is, its lines included.
    fn total_width(&self) -> Pixels {
        self.widths.iter().fold(BORDER, |sum, width| sum + *width + BORDER)
    }

    /// Where the row starts, from the top of the table.
    fn row_top(&self, row: usize) -> Pixels {
        self.rows.iter().take(row).map(|row| row.height).fold(px(0.), |sum, height| sum + height)
    }

    /// Where the line left of a column is, from the left of the table; one past the last column is its right edge.
    fn column_left(&self, column: usize) -> Pixels {
        self.widths.iter().take(column).fold(px(0.), |sum, width| sum + BORDER + *width)
    }

    fn cell(&self, row: usize, column: usize) -> Option<&Cell> {
        self.rows.get(row)?.cells.get(column)?.as_ref()
    }

    /// The width of a column's text, between its two insets.
    fn text_width(&self, column: usize) -> Pixels {
        self.widths.get(column).map_or(MIN_COLUMN, |width| (*width - CELL_INSET * 2.).max(px(1.)))
    }

    /// Where the text of a cell starts, from the left of the column.
    fn text_x(&self, column: usize) -> Pixels {
        self.column_left(column) + BORDER + CELL_INSET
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

/// How far right the line `line` of a cell starts inside `width`: the same
/// number the text is painted with, so a caret meets the glyphs.
fn shift(rows: &[(usize, Pixels)], line: usize, align: TextAlign, width: Pixels) -> Pixels {
    let line_width = rows.get(line).map_or(px(0.), |(_, width)| *width);
    match align {
        TextAlign::Left => px(0.),
        TextAlign::Center => (width - line_width) / 2.,
        TextAlign::Right => width - line_width,
    }
}

/// The line of a cell the drawn index `index` is on.
fn line_of(rows: &[(usize, Pixels)], index: usize) -> usize {
    let mut line = 0;
    for (number, (start, _)) in rows.iter().enumerate().skip(1) {
        if index > *start || (index == *start && index > 0) {
            line = number;
        }
    }
    line
}

/// Where the caret of `offset` is in a cell, from the left of the column and the
/// top of the line.
fn caret_in(grid: &Grid, row: usize, column: usize, cell: &Range<usize>, offset: usize) -> Option<Point<Pixels>> {
    let text = grid.cell(row, column)?;
    let local = offset.clamp(cell.start, cell.end) - cell.start;
    let index = text.display.to_display(local);
    let rows = text.rows();
    let line = line_of(&rows, index);
    let x = text
        .shaped
        .as_ref()
        .and_then(|shaped| shaped.position_for_index(index, text.line_height))
        .map_or(px(0.), |position| position.x);
    let shift = shift(&rows, line, grid.align(column), grid.text_width(column));
    Some(point(grid.text_x(column) + shift + x, grid.text_y(row) + text.line_height * line as f32))
}

/// The offset of a point in a cell, from the left of the column and the top of
/// the line.
fn offset_in(grid: &Grid, row: usize, column: usize, cell: &Range<usize>, at: Point<Pixels>) -> Option<usize> {
    let text = grid.cell(row, column)?;
    let rows = text.rows();
    let above = (at.y - grid.text_y(row)).max(px(0.));
    let line = wrapped_line(above, text.line_height).min(rows.len().saturating_sub(1));
    let x = at.x - grid.text_x(column) - shift(&rows, line, grid.align(column), grid.text_width(column));
    let index = match text.shaped.as_ref() {
        Some(shaped) => {
            match shaped.closest_index_for_position(point(x, text.line_height * line as f32), text.line_height) {
                Ok(index) => index,
                Err(index) => index.max(rows.get(line).map_or(0, |(start, _)| *start)),
            }
        }
        None => 0,
    };
    Some((cell.start + text.display.to_source(index)).min(cell.end))
}

/// The line of the wrapped text `y` is on.
fn wrapped_line(y: Pixels, line_height: Pixels) -> usize {
    if line_height <= px(0.) {
        return 0;
    }
    let line = (y / line_height).max(0.);
    if line.is_finite() && line < usize::MAX as f32 { line as usize } else { 0 }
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
/// needs a row that is not there. `shift-enter` writes a `<br>`.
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
    let Some(source) = table_source::read_editable(syntax, index, text) else {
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
    keys.enter = match source.cell(row + 1, column).cloned() {
        Some(cell) => Some(Edit::Select(cell)),
        None => appended(source.rows.len(), column),
    };
    // A new line inside the cell is a `<br>`, the one way a cell holds one.
    keys.shift_enter = cells.as_ref().and_then(|cells| {
        let local = selection.map_or(offset..offset, Clone::clone);
        let local = local.start - cell.start..local.end - cell.start;
        let rendered = table_source::edit(cells, row, column, local.clone(), "<br>");
        let range = rendered.cell(row, column)?;
        Some(replace(&source, rendered, source.range.start + range.start + local.start + "<br>".len()))
    });
    // The start of a cell and the end of one have no neighbour to delete.
    if selection.is_none() && offset == cell.start {
        keys.backspace = Some(Edit::Select(offset..offset));
    }
    if selection.is_none() && offset == cell.end {
        keys.delete = Some(Edit::Select(offset..offset));
    }
    // An escaped pipe is one character of a cell: `backspace` behind it and
    // `delete` in front of it take both of its bytes.
    if selection.is_none() {
        if text.get(offset.saturating_sub(2)..offset) == Some("\\|") {
            keys.backspace = Some(Edit::DeleteBefore(2));
        }
        if text.get(offset..offset.saturating_add(2)) == Some("\\|") {
            keys.delete =
                Some(Edit::Replace { range: offset..offset + 2, text: String::new(), select: offset..offset });
        }
    }
    keys
}

/// What typed or pasted text does in place of the selection: it goes into the
/// one cell the selection is in, and the table is written back padded.
pub fn typed(
    syntax: &Syntax,
    text: &str,
    line: &Line,
    state: &mut State,
    typed: &str,
    selection: Range<usize>,
) -> Option<Edit> {
    // Text typed over a block of cells is typed into the cell of the caret.
    state.mouse.selection = None;
    let index = table_index(line.kind)?;
    let source = table_source::read_editable(syntax, index, text)?;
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

/// Where the caret may go, from `from` to `to`: inside a cell as it is, snapped
/// to the nearest cell from anywhere else in the table, and off the table at
/// its first and last cell, which is a line of the note like any other.
pub fn allowed(line: &Line, state: &mut State, from: usize, to: usize) -> Option<usize> {
    // A table drawn as its source lines takes the caret anywhere on them.
    if matches!(line.kind, LineKind::TableDelimiter(_)) {
        return None;
    }
    let grid = state.grids.iter().find(|grid| grid.holds(&line.range))?;
    let source = &grid.source;
    // The caret in the delimiter line asks for the source of the whole table.
    if source.in_delimiter(from) {
        return None;
    }
    if source.cell_at(to).is_some() {
        // `\|` is one character of a cell: the caret never stands between its two
        // bytes, going behind the pipe forwards and in front of the `\` back.
        return grid.between_escape(to).then(|| if to >= from { to + 1 } else { to - 1 });
    }
    let first = source.rows.first()?.cells.first()?.clone();
    let last = source.rows.last()?.cells.last()?.clone();
    // Before the first cell of the table is the line above it, and after the
    // last cell the line below: the table holds the caret no more than a line.
    if to < first.start && to < from {
        // The end of the line above, which the table starts after; on the first
        // line of the note there is none and the caret stays.
        return Some(source.range.start.checked_sub(1).filter(|above| *above > 0).unwrap_or(first.start));
    }
    if to > last.end && to > from {
        let below = source.range.end.saturating_add(1);
        return Some(if below <= grid.key.note { below } else { last.end });
    }
    Some(source.snap(to, to >= from))
}

/// What a line of a table draws of its own: its row of the grid, instead of the
/// source line, unless the caret asks for the source.
pub fn own(
    syntax: &Syntax,
    text: &str,
    caret: &Caret<'_>,
    line: &Line,
    blocks: &mut super::State,
    space: &Space<'_>,
    text_system: &WindowTextSystem,
) -> Option<Own> {
    let super::State { table: state, embed: embeds, math, .. } = blocks;
    if !crate::reading::formats(space.mode) || space.style.single_line {
        return None;
    }
    let index = table_index(line.kind)?;
    let space = Space { width: super::room(line, space.width), ..*space };
    let inputs = Inputs { caret, space: &space, text_system, embeds };
    let grid = state.grid(syntax, text, &inputs, math, index)?;
    if grid.source.in_delimiter(caret.cursor) {
        return None;
    }
    match grid.slot(line)? {
        Slot::Delimiter => Some(Own { height: px(0.), instead: true }),
        Slot::Row(row) => {
            let (above, mut below) = grid.room(row);
            // Without the room of the handles a table would stand on the lower edge of its callout.
            if below == px(0.)
                && row + 1 == grid.rows.len()
                && matches!(line.prefix.last(), Some(Prefix::Quote { callout: Some(_), .. }))
            {
                below = super::callout::GAP;
            }
            Some(Own { height: above + grid.height(row)? + below, instead: true })
        }
    }
}

/// What a row of a table paints: the surface of its head, the lines of the grid,
/// the text and the objects of its cells, and what the mouse is doing to it.
pub fn paint(line: &Line, state: &mut State, stage: Stage, painted: &mut Painted<'_>) {
    if stage != Stage::Before {
        return;
    }
    let Some((grid, Slot::Row(row))) = state.grid_at(line) else {
        return;
    };
    let Some(mut bounds) = painted.own else { return };
    bounds.origin.x += super::container_inset(line);
    bounds.size.width = grid.total_width();
    bounds.origin.y += grid.room(row).0;
    bounds.size.height = grid.height(row).unwrap_or(bounds.size.height);
    let style = painted.style;
    let border = style.border;
    if row == 0 {
        painted.window.paint_quad(fill(bounds, style.surface));
    }
    mouse::paint_selection(grid, &state.mouse, row, bounds, painted);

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
    for column in 0..=grid.widths.len() {
        painted
            .window
            .paint_quad(fill(line_bounds(grid.column_left(column), px(0.), BORDER, bounds.size.height), border));
    }

    let mut learned = Vec::new();
    for column in 0..grid.widths.len() {
        let Some(cell) = grid.cell(row, column) else {
            continue;
        };
        let origin = point(bounds.left() + grid.text_x(column), bounds.top() + grid.text_y(row));
        let width = grid.text_width(column);
        if let Some(shaped) = cell.shaped.as_ref() {
            let area = Bounds::new(origin, size(width, cell.height()));
            if let Err(error) =
                shaped.paint(origin, cell.line_height, grid.align(column), Some(area), painted.window, painted.cx)
            {
                eprintln!("olivin-editor: cannot paint a table cell: {error}");
            }
        }
        for (at, object) in &cell.objects {
            if let Some(mut place) = cell::place(grid, row, column, *at, object) {
                place.origin += bounds.origin;
                let edited = state.live.contains_key(&object.range.start);
                learned.extend(object.paint(place, painted, edited));
            }
        }
    }
    mouse::paint_overlay(grid, &state.mouse, row, bounds, painted);
    let start = grid.source.range.start;
    let wants_notes = row == 0
        && state.asked != Some(start)
        && cell::sites(grid).iter().any(|site| !state.live.contains_key(&site.at));

    // The menu of the table stands where the row it was opened on stands now.
    let menu = state.menu.filter(|menu| menu.index == grid.index && menu.row == row);
    if let Some(menu) = menu {
        state.menu_at = Some(point(bounds.left() + menu.offset.x, bounds.top() + menu.offset.y));
    }
    // The editors of embedded notes are hosted by a layer that exists from the next frame on.
    if wants_notes {
        state.asked = Some(start);
        painted.cx.notify(painted.window.current_view());
    }
    for (path, size) in learned {
        if let std::collections::hash_map::Entry::Vacant(entry) = state.pictures.entry(path) {
            entry.insert(size);
            painted.cx.notify(painted.window.current_view());
        }
    }
}

/// The free room above and below the row of `line`, for the handles of the mouse.
pub(crate) fn room(line: &Line, state: &State) -> (Pixels, Pixels) {
    match state.grid_at(line) {
        Some((grid, Slot::Row(row))) => grid.room(row),
        _ => (px(0.), px(0.)),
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
    let mut point = caret_in(grid, row, column, &cell, offset)?;
    point.x += super::container_inset(line);
    point.y += grid.room(row).0;
    Some(point)
}

/// The offset at `point` on a line of a table: in the cell it falls in.
pub fn offset_at(line: &Line, state: &mut State, _space: &Space<'_>, mut point: Point<Pixels>) -> Option<usize> {
    point.x -= super::container_inset(line);
    let (grid, Slot::Row(row)) = state.grid_at(line)? else {
        return None;
    };
    point.y -= grid.room(row).0;
    let column = grid.column_at(point.x)?;
    let cell = grid.source.cell(row, column)?.clone();
    offset_in(grid, row, column, &cell, point)
}

/// The rectangles of a selected range of a line of a table: one for the part of
/// it in each cell, and each on the line of the cell it covers.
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
        let Some(cell) = grid.source.cell(row, column).cloned() else {
            continue;
        };
        let Some(text) = grid.cell(row, column) else {
            continue;
        };
        let Some(shaped) = text.shaped.as_ref() else {
            continue;
        };
        if end <= cell.start || start > cell.end {
            continue;
        }
        // The part of the selection the cell holds, where it is drawn.
        let from = start.max(cell.start) - cell.start;
        let to = end.min(cell.end) - cell.start;
        let Some(drawn) = text.display.range(from..to) else {
            continue;
        };
        let align = grid.align(column);
        let width = grid.text_width(column);
        let x = super::container_inset(line) + grid.text_x(column);
        let lines = text.rows();
        for (line_index, (line_start, _)) in lines.iter().enumerate() {
            let line_end = lines.get(line_index + 1).map_or(text.display.text().len(), |(start, _)| *start);
            // The part of the selection this line of the cell covers.
            let covers = drawn.start.max(*line_start)..drawn.end.min(line_end);
            if covers.start >= covers.end {
                continue;
            }
            let shift = shift(&lines, line_index, align, width);
            let left = shaped.position_for_index(covers.start, text.line_height).map_or(px(0.), |at| at.x);
            let right = match shaped.position_for_index(covers.end, text.line_height) {
                Some(at) if at.y <= text.line_height * line_index as f32 => at.x,
                _ => lines.get(line_index).map_or(px(0.), |(_, width)| *width),
            };
            let top = grid.room(row).0 + grid.text_y(row) + text.line_height * line_index as f32;
            rects.push(Bounds::new(point(x + shift + left, top), size(right - left, text.line_height)));
        }
    }
    Some(rects)
}

/// What a click on a line of a table does: a secondary click on a cell opens the
/// menu of the table, a click on an embedded note in a cell opens it, every
/// other click is the editor's own.
pub fn click(line: &Line, state: &mut State, click: &Click) -> Answer {
    let Some(index) = table_index(line.kind) else {
        return Answer::Pass;
    };
    let Some((grid, Slot::Row(row))) = state.grid_at(line) else {
        state.menu = None;
        return Answer::Pass;
    };
    let Some(bounds) = click.own else { return Answer::Pass };
    let x = click.point.x - bounds.left() - super::container_inset(line);
    let y = click.point.y - bounds.top() - grid.room(row).0;
    if click.button == MouseButton::Left
        && let Some(answer) = cell::click(grid, row, point(x, y))
    {
        state.menu = None;
        return answer;
    }
    // The menu of a table edits it.
    if crate::reading::on(click.mode) || click.button != MouseButton::Right {
        state.menu = None;
        return Answer::Pass;
    }
    if x < px(0.) || x > grid.total_width() {
        return Answer::Pass;
    }
    let Some(column) = grid.column_at(x) else {
        return Answer::Pass;
    };
    state.menu = Some(Menu { index, row, column, offset: point(x, y) });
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
    MoveRowUp,
    MoveRowDown,
    MoveColumnLeft,
    MoveColumnRight,
    DuplicateRow,
    DuplicateColumn,
    SortAscending,
    SortDescending,
    DeleteRow,
    DeleteColumn,
    AlignLeft,
    AlignCentre,
    AlignRight,
}

/// The items of the menu, in their order, and whether each one destroys.
const ITEMS: [(Item, &str, bool); 17] = [
    (Item::InsertRowAbove, "Insert row above", false),
    (Item::InsertRowBelow, "Insert row below", false),
    (Item::InsertColumnLeft, "Insert column left", false),
    (Item::InsertColumnRight, "Insert column right", false),
    (Item::MoveRowUp, "Move row up", false),
    (Item::MoveRowDown, "Move row down", false),
    (Item::MoveColumnLeft, "Move column left", false),
    (Item::MoveColumnRight, "Move column right", false),
    (Item::DuplicateRow, "Duplicate row", false),
    (Item::DuplicateColumn, "Duplicate column", false),
    (Item::SortAscending, "Sort by column (A to Z)", false),
    (Item::SortDescending, "Sort by column (Z to A)", false),
    (Item::DeleteRow, "Delete row", true),
    (Item::DeleteColumn, "Delete column", true),
    (Item::AlignLeft, "Align left", false),
    (Item::AlignCentre, "Align centre", false),
    (Item::AlignRight, "Align right", false),
];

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
    // Called by every frame before its lines are laid out.
    state.frame += 1;
    let notes = state.grids.iter().any(|grid| !cell::sites(grid).is_empty()) || !state.live.is_empty();
    let layer = notes.then(|| {
        let entity = cx.entity();
        crate::passage::layer(move |bounds, window, cx| {
            entity.update(cx, |host, cx| host.prepaint_cell_notes(bounds, window, cx))
        })
    });
    match (layer, menu_element(state, cx)) {
        (Some(layer), Some(menu)) => {
            Some(div().absolute().top_0().left_0().size_full().child(layer).child(menu).into_any_element())
        }
        (layer, menu) => layer.or(menu),
    }
}

fn menu_element(state: &mut State, cx: &mut Context<Editor>) -> Option<AnyElement> {
    let menu = state.menu?;
    // Where the row of the menu was last painted, in window pixels.
    let at = state.menu_at?;
    let colors = theme(cx);
    let entries = ITEMS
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

impl Editor {
    /// Hosts the editors of the bodies of the embedded notes in the cells that are on screen, in the boxes the grids
    /// drew.
    fn prepaint_cell_notes(
        &mut self,
        viewport: Bounds<Pixels>,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> Vec<crate::passage::LayerItem> {
        let viewport = viewport.intersect(&window.content_mask().bounds);
        let shapes = mouse::shapes(self);
        // Every body that is to be shown: where it is in window pixels.
        let mut wanted = Vec::new();
        {
            let state = self.state.borrow();
            for shape in &shapes {
                let Some(grid) = state.table.grids.iter().find(|grid| grid.index == shape.index) else { continue };
                for site in cell::sites(grid) {
                    let top = shape.origin.y + site.body.top();
                    let body = Bounds::new(point(shape.origin.x + site.body.left(), top), site.body.size);
                    wanted.push((site, body));
                }
            }
        }
        let mut items = Vec::new();
        let mut keep = std::collections::HashSet::new();
        let mut changed = false;
        for (site, body) in wanted {
            let focused = self.state.borrow().table.focused == Some(site.at);
            if !body.intersects(&viewport) && !focused {
                continue;
            }
            let known = self.state.borrow().table.live.get(&site.at).map(|(target, _, _)| target.clone());
            // The answer as it is now: a grid can still hold the text of the frame before.
            let text = match self.state.borrow().embed.answer(&site.target) {
                Some((_, super::embed::Embed::Note { text, .. })) => text.clone(),
                _ => continue,
            };
            if known.as_ref() != Some(&site.target) {
                let at = site.at;
                let target = site.target.clone();
                let live = crate::passage::Live::new(
                    self,
                    text.clone(),
                    crate::passage::PassageSource::Embed(site.link.clone()),
                    move |host, text, cx| host.cell_note_edited(&target, at, text, cx),
                    cx,
                );
                self.state.borrow_mut().table.live.insert(site.at, (site.target.clone(), text.clone(), live));
            }
            let mut state = self.state.borrow_mut();
            let table = &mut state.table;
            let Some((_, seen, live)) = table.live.get_mut(&site.at) else { continue };
            // The host answers an edit with the text it saved: only a text that is new to this editor goes in.
            if *seen != text {
                text.clone_into(seen);
                live.set_text(&text, cx);
            }
            let (item, height) = live.prepaint(body, window, cx);
            items.push(item);
            keep.insert(site.at);
            let previous = table.bodies.insert(site.at, (site.name.clone(), height));
            changed |= previous.is_none_or(|(_, old)| old != height);
        }
        let mut state = self.state.borrow_mut();
        let table = &mut state.table;
        table.focused = table.live.iter().find(|(_, (_, _, live))| live.focus.is_focused(window)).map(|(at, _)| *at);
        if table.focused.is_some_and(|at| !keep.contains(&at)) {
            window.focus(&self.focus_handle);
            table.focused = None;
        }
        table.live.retain(|at, _| keep.contains(at));
        table.bodies.retain(|at, _| keep.contains(at));
        if changed {
            window.request_animation_frame();
        }
        items
    }

    /// The body of an embedded note in a cell was edited: the host saves the note.
    fn cell_note_edited(&mut self, target: &str, at: usize, text: String, cx: &mut Context<Self>) {
        if let Some((_, seen, _)) = self.state.borrow_mut().table.live.get_mut(&at) {
            seen.clone_from(&text);
        }
        self.embed_edited(target, at, text, cx);
    }

    /// The editor of the body of the embedded note at `at` and where it is, in window pixels.
    #[cfg(test)]
    pub(crate) fn cell_passage(&self, at: usize) -> Option<(Bounds<Pixels>, gpui::Entity<Self>)> {
        let shapes = mouse::shapes(self);
        let state = self.state.borrow();
        let (_, _, live) = state.table.live.get(&at)?;
        for shape in &shapes {
            let grid = state.table.grids.iter().find(|grid| grid.index == shape.index)?;
            if let Some(site) = cell::sites(grid).into_iter().find(|site| site.at == at) {
                let origin = point(shape.origin.x + site.body.left(), shape.origin.y + site.body.top());
                return Some((Bounds::new(origin, site.body.size), live.view.clone()));
            }
        }
        None
    }
}

/// The table at `index` of the note as it is now: its source and its cells.
fn current(editor: &Editor, index: usize) -> Option<(Source, table_source::Cells)> {
    let text = editor.buffer.text();
    let syntax = olivin_markdown::syntax(text);
    let source = table_source::read_editable(&syntax, index, text)?;
    let cells = table_source::cells(text, &source)?;
    Some((source, cells))
}

/// Writes a table back in one step of undo, with the caret in the cell at `row` and `column`.
fn write(
    editor: &mut Editor,
    source: &Source,
    rendered: Rendered,
    row: usize,
    column: usize,
    cx: &mut Context<Editor>,
) {
    let caret = caret_of(source, &rendered, row, column);
    let changed = editor.apply(replace(source, rendered, caret));
    editor.after_edit(changed, cx);
    cx.notify();
}

/// Runs one item of the menu on the table it was opened on: one change of the
/// source of the whole table, one undo step.
fn menu_item(editor: &mut Editor, menu: Menu, item: Item, cx: &mut Context<Editor>) {
    editor.state.borrow_mut().table.menu = None;
    let Some((source, cells)) = current(editor, menu.index) else {
        cx.notify();
        return;
    };
    let rows = cells.rows.len();
    let columns = source.columns();
    let (row, column) = (menu.row, menu.column);
    let (rendered, row, column) = match item {
        Item::InsertRowAbove => (table_source::insert_row(&cells, row), row, column),
        Item::InsertRowBelow => (table_source::insert_row(&cells, row + 1), row + 1, column),
        Item::InsertColumnLeft => (table_source::insert_column(&cells, column), row, column),
        Item::InsertColumnRight => (table_source::insert_column(&cells, column + 1), row, column + 1),
        Item::MoveRowUp => {
            let to = row.saturating_sub(1);
            (table_source::move_row(&cells, row, to), to, column)
        }
        Item::MoveRowDown => {
            let to = (row + 1).min(rows.saturating_sub(1));
            (table_source::move_row(&cells, row, to), to, column)
        }
        Item::MoveColumnLeft => {
            let to = column.saturating_sub(1);
            (table_source::move_column(&cells, column, to), row, to)
        }
        Item::MoveColumnRight => {
            let to = (column + 1).min(columns.saturating_sub(1));
            (table_source::move_column(&cells, column, to), row, to)
        }
        Item::DuplicateRow => (table_source::duplicate_row(&cells, row), row + 1, column),
        Item::DuplicateColumn => (table_source::duplicate_column(&cells, column), row, column + 1),
        Item::SortAscending => (table_source::sort(&cells, column, false), row, column),
        Item::SortDescending => (table_source::sort(&cells, column, true), row, column),
        Item::DeleteRow if rows <= 1 => (Rendered::default(), 0, column),
        Item::DeleteRow => (table_source::delete_row(&cells, row), row.min(rows.saturating_sub(2)), column),
        Item::DeleteColumn if columns <= 1 => (Rendered::default(), row, 0),
        Item::DeleteColumn => (table_source::delete_column(&cells, column), row, column.min(columns.saturating_sub(2))),
        Item::AlignLeft => (table_source::align(&cells, column, Alignment::Left), row, column),
        Item::AlignCentre => (table_source::align(&cells, column, Alignment::Centre), row, column),
        Item::AlignRight => (table_source::align(&cells, column, Alignment::Right), row, column),
    };
    write(editor, &source, rendered, row, column, cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use olivin_markdown::syntax::syntax;

    const TABLE: &str = "| a | b |\n| --- | :-: |\n| 1 | 2 |\n| 3 | 4 |";
    /// A cell that holds an escaped pipe: `\|` at the offsets 3 and 4.
    const ESCAPED: &str = "| a\\|b | c |\n| --- | --- |\n| 1 | 2 |";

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
        // `shift-enter` writes a `<br>` into the cell and puts the caret behind it.
        let Some(Edit::Replace { text, select, .. }) = pressed.shift_enter else { panic!("a replacement") };
        assert_eq!(text.lines().next(), Some("| <br>a | b |"));
        assert_eq!(select, first.start + 4..first.start + 4);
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
    fn the_two_bytes_of_an_escaped_pipe_go_in_one_key() {
        let text = "| a\\|b | c |\n| --- | --- |";
        let syntax = olivin_markdown::syntax::syntax(text);
        let source = table_source::read(&syntax, 0).expect("a table");
        let mut state = State::default();
        let head = syntax.lines.first().expect("a line");
        let cell = source.cell(0, 0).expect("a cell").clone();
        assert_eq!(cell, 2..6);
        // Behind the pipe, `backspace` takes the `\` and the `|` both.
        let pressed = keys(&syntax, text, head, &mut state, cell.start + 3, None);
        assert_eq!(pressed.backspace, Some(Edit::DeleteBefore(2)));
        assert_eq!(pressed.delete, None);
        // In front of it, `delete` does.
        let pressed = keys(&syntax, text, head, &mut state, cell.start + 1, None);
        assert_eq!(
            pressed.delete,
            Some(Edit::Replace {
                range: cell.start + 1..cell.start + 3,
                text: String::new(),
                select: cell.start + 1..cell.start + 1
            })
        );
        assert_eq!(pressed.backspace, None);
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
    fn a_cross_cell_selection_belongs_to_the_editor_not_the_grid() {
        let (syntax, source) = source(TABLE);
        let mut state = State::default();
        let head = &syntax.lines[0];
        let range = source.cell(0, 0).unwrap().start..source.cell(0, 1).unwrap().end;
        let actions = keys(&syntax, TABLE, head, &mut state, range.start, Some(&range));
        assert!(actions.tab.is_none() && actions.enter.is_none());
        assert!(typed(&syntax, TABLE, head, &mut state, "x", range).is_none());
        assert!(keys(&syntax, TABLE, head, &mut state, 0, None).tab.is_none());
        let plain = olivin_markdown::syntax("plain");
        assert!(keys(&plain, "plain", &plain.lines[0], &mut state, 1, None).enter.is_none());
        assert!(keys(&plain, "plain", head, &mut state, 1, None).enter.is_none());
        assert_eq!(wrapped_line(px(10.), px(0.)), 0);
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

    mod cell_tests;
    mod mouse_tests;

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

    /// Places the caret the way the host does, which the block of the line may pull away.
    fn host_move(view: &Entity<Editor>, cx: &mut TestAppContext, offset: usize) {
        view.update(cx, |view, cx| view.move_to(offset, cx));
    }

    fn resize(view: &Entity<Editor>, cx: &mut VisualTestContext, width: f32, height: f32) {
        cx.simulate_resize(size(px(width), px(height)));
        cx.draw(point(px(0.), px(0.)), size(px(width), px(height)), |_, _| AnyView::from(view.clone()));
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
        assert_eq!(head, ABOVE + row + BORDER);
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
        assert_eq!(placed, point(BORDER + CELL_INSET, ABOVE + CELL_PADDING + BORDER));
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
    fn typing_beside_a_cell_past_the_head_deletes_nothing(cx: &mut TestAppContext) {
        let (view, cx) = open("| a | b |\n| --- | --- |\n| 1 | 2 | extra |", cx);
        focus(&view, cx);
        move_caret(&view, cx, 3);
        press(&view, cx, "x");
        assert_eq!(text(&view, cx), "| ax | b |\n| --- | --- |\n| 1 | 2 | extra |");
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
        assert_eq!(caret(&view, cx), text.len() - 4);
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
    fn cell_menu_edits_the_clicked_row_or_column_in_one_step(cx: &mut TestAppContext) {
        let (view, cx) = open(TABLE, cx);
        focus(&view, cx);
        for (command, line, expected) in [
            ("Insert row below", 3, "|  |  |"),
            ("Insert column left", 2, "|  | 1 | 2 |"),
            ("Insert column right", 2, "| 1 |  | 2 |"),
            ("Delete row", 2, "| 3 | 4 |"),
            ("Delete column", 2, "| 2 |"),
            ("Align left", 1, "| :--- | :---: |"),
            ("Align centre", 1, "| :---: | :---: |"),
            ("Align right", 1, "| ---: | :---: |"),
        ] {
            let at = point_at(&view, cx, 26);
            cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
            paint(&view, cx);
            let item = cx.debug_bounds(command).unwrap();
            cx.simulate_click(item.center(), Modifiers::none());
            paint(&view, cx);
            assert_eq!(text(&view, cx).lines().nth(line), Some(expected), "{command}");
            press(&view, cx, "secondary-z");
            assert_eq!(text(&view, cx), TABLE);
        }
    }

    #[gpui::test]
    fn deleting_the_only_row_or_column_removes_the_table(cx: &mut TestAppContext) {
        let source = "| a |\n| --- |";
        let (view, cx) = open(source, cx);
        focus(&view, cx);
        for command in ["Delete row", "Delete column"] {
            let at = point_at(&view, cx, 2);
            cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
            paint(&view, cx);
            let item = cx.debug_bounds(command).unwrap();
            cx.simulate_click(item.center(), Modifiers::none());
            paint(&view, cx);
            assert_eq!(text(&view, cx), "");
            press(&view, cx, "secondary-z");
            assert_eq!(text(&view, cx), source);
        }
    }

    #[gpui::test]
    fn a_stale_cell_menu_does_not_edit_a_reloaded_note(cx: &mut TestAppContext) {
        let (view, cx) = open(TABLE, cx);
        focus(&view, cx);
        let at = point_at(&view, cx, 26);
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        paint(&view, cx);
        let item = cx.debug_bounds("Delete row").unwrap();
        view.update(cx, |v, cx| v.set_text("reloaded".into(), cx));
        cx.simulate_click(item.center(), Modifiers::none());
        paint(&view, cx);
        assert_eq!(text(&view, cx), "reloaded");
        assert!(view.read_with(cx, |v, _| v.state.borrow().table.menu.is_none()));
    }

    #[gpui::test]
    fn clicking_outside_the_cell_menu_dismisses_without_editing(cx: &mut TestAppContext) {
        let (view, cx) = open(TABLE, cx);
        focus(&view, cx);
        let at = point_at(&view, cx, 26);
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        paint(&view, cx);
        assert!(view.read_with(cx, |v, _| v.state.borrow().table.menu.is_some()));
        let outside = point_at(&view, cx, 2);
        cx.simulate_click(outside, Modifiers::none());
        paint(&view, cx);
        assert!(view.read_with(cx, |v, _| v.state.borrow().table.menu.is_none()));
        assert_eq!(text(&view, cx), TABLE);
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
    fn the_caret_never_stops_between_the_two_bytes_of_an_escaped_pipe(cx: &mut TestAppContext) {
        let source = table_source::read(&syntax(ESCAPED), 0).expect("a table");
        let cell = source.cell(0, 0).expect("a cell").clone();
        let escape = cell.start + 1;
        let between = escape + 1;
        let behind = escape + 2;
        let (view, cx) = open(ESCAPED, cx);
        focus(&view, cx);
        // Right from the `\` jumps the `|`, left from behind it jumps back.
        move_caret(&view, cx, escape);
        press(&view, cx, "right");
        assert_eq!(caret(&view, cx), behind);
        move_caret(&view, cx, behind);
        press(&view, cx, "left");
        assert_eq!(caret(&view, cx), escape);
        // With `shift` the selection covers the two bytes as one character.
        move_caret(&view, cx, escape);
        press(&view, cx, "shift-right");
        assert_eq!(view.read_with(cx, |view, _| view.buffer.selection()), Some(escape..behind));
        press(&view, cx, "shift-left");
        assert_eq!(view.read_with(cx, |view, _| view.buffer.selection()), None);
        assert_eq!(caret(&view, cx), escape);
        // No arrow, and no move by word, stops there either way.
        for key in ["right", "alt-right", "alt-left", "left"] {
            let (view, cx) = open(ESCAPED, cx);
            focus(&view, cx);
            move_caret(&view, cx, cell.start);
            for _ in 0..6 {
                press(&view, cx, key);
                assert_ne!(caret(&view, cx), between, "{key} stopped between the two bytes");
            }
        }
    }

    #[gpui::test]
    fn a_click_or_a_drag_never_lands_between_the_two_bytes_of_an_escaped_pipe(cx: &mut TestAppContext) {
        let source = table_source::read(&syntax(ESCAPED), 0).expect("a table");
        let cell = source.cell(0, 0).expect("a cell").clone();
        let (view, cx) = open(ESCAPED, cx);
        focus(&view, cx);
        // The point of the caret between the two bytes is a click in the cell.
        let at = point_at(&view, cx, cell.start + 2);
        cx.simulate_click(at, Modifiers::none());
        assert_ne!(caret(&view, cx), cell.start + 2, "the click landed between the two bytes");
        assert!(cell.contains(&caret(&view, cx)));
        // A drag is a click that keeps going: it never ends between the two bytes.
        let far = point(at.x - px(4.), at.y);
        cx.simulate_mouse_move(far, MouseButton::Left, Modifiers::none());
        assert_ne!(caret(&view, cx), cell.start + 2, "the drag ended between the two bytes");
        cx.simulate_mouse_up(far, MouseButton::Left, Modifiers::none());
    }

    #[gpui::test]
    fn a_place_between_the_two_bytes_of_an_escaped_pipe_puts_the_caret_behind_it(cx: &mut TestAppContext) {
        let source = table_source::read(&syntax(ESCAPED), 0).expect("a table");
        let cell = source.cell(0, 0).expect("a cell").clone();
        let (view, cx) = open(ESCAPED, cx);
        focus(&view, cx);
        // The host places the caret between the two bytes: it goes behind the pipe.
        host_move(&view, cx, cell.start + 2);
        assert_eq!(caret(&view, cx), cell.start + 3);
        // A place in front of them, and one behind them, are kept.
        host_move(&view, cx, cell.start + 1);
        assert_eq!(caret(&view, cx), cell.start + 1);
        host_move(&view, cx, cell.start + 3);
        assert_eq!(caret(&view, cx), cell.start + 3);
    }

    #[gpui::test]
    fn a_find_match_ending_between_the_two_bytes_of_an_escaped_pipe_ends_behind_it(cx: &mut TestAppContext) {
        let source = table_source::read(&syntax(ESCAPED), 0).expect("a table");
        let cell = source.cell(0, 0).expect("a cell").clone();
        let (view, cx) = open(ESCAPED, cx);
        focus(&view, cx);
        press(&view, cx, "secondary-f");
        // A query whose match is the `\` and the `|` both: it ends between them.
        cx.simulate_input("a\\");
        paint(&view, cx);
        assert_eq!(view.read_with(cx, |view, _| view.buffer.selection()), Some(cell.start..cell.start + 3));
    }

    #[gpui::test]
    fn the_keys_of_an_escaped_pipe_take_its_two_bytes(cx: &mut TestAppContext) {
        let (view, cx) = open(ESCAPED, cx);
        focus(&view, cx);
        // `backspace` behind the pipe leaves the cell, not an empty one.
        move_caret(&view, cx, 5);
        press(&view, cx, "backspace");
        assert_eq!(text(&view, cx), ESCAPED.replace("a\\|b", "ab"));
        let (view, cx) = open(ESCAPED, cx);
        focus(&view, cx);
        // `delete` in front of it does the same.
        move_caret(&view, cx, 3);
        press(&view, cx, "delete");
        assert_eq!(text(&view, cx), ESCAPED.replace("a\\|b", "ab"));
        assert_eq!(table_source::read(&syntax(&text(&view, cx)), 0).map(|source| source.columns()), Some(2));
    }

    #[gpui::test]
    fn typing_around_an_escaped_pipe_keeps_the_cell_in_one_piece(cx: &mut TestAppContext) {
        let (view, cx) = open(ESCAPED, cx);
        focus(&view, cx);
        move_caret(&view, cx, 5);
        press(&view, cx, "x");
        assert_eq!(text(&view, cx), ESCAPED.replace("a\\|b", "a\\|xb"));
        let (view, cx) = open(ESCAPED, cx);
        focus(&view, cx);
        move_caret(&view, cx, 3);
        press(&view, cx, "x");
        assert_eq!(text(&view, cx), ESCAPED.replace("a\\|b", "ax\\|b"));
    }

    #[gpui::test]
    fn source_mode_keeps_the_two_bytes_of_an_escaped_pipe_apart(cx: &mut TestAppContext) {
        let (view, cx) = open(ESCAPED, cx);
        focus(&view, cx);
        view.update(cx, |view, cx| view.set_mode(crate::Mode::Source, cx));
        paint(&view, cx);
        let source = table_source::read(&syntax(ESCAPED), 0).expect("a table");
        let cell = source.cell(0, 0).expect("a cell").clone();
        move_caret(&view, cx, cell.start + 2);
        press(&view, cx, "left");
        assert_eq!(caret(&view, cx), cell.start + 1);
    }

    #[gpui::test]
    fn a_table_in_a_quote_is_drawn_as_a_grid(cx: &mut TestAppContext) {
        let (view, cx) = open("> | a | b |\n> | --- | --- |", cx);
        focus(&view, cx);
        assert_eq!(shaped(&view, cx, 0), None);
        assert_eq!(heights(&view, cx).get(1), Some(&px(0.)));
    }

    /// The text drawn in the cell of a drawn table.
    fn drawn(view: &Entity<Editor>, cx: &mut TestAppContext, row: usize, column: usize) -> Option<String> {
        view.read_with(cx, |view, _| {
            let state = view.state.borrow();
            let grid = state.table.grids.first()?;
            Some(grid.cell(row, column)?.display.text().to_owned())
        })
    }

    /// How many lines the text of a cell wrapped to.
    fn wraps(view: &Entity<Editor>, cx: &mut TestAppContext, row: usize, column: usize) -> usize {
        view.read_with(cx, |view, _| {
            let state = view.state.borrow();
            let grid = state.table.grids.first()?;
            let cell = grid.cell(row, column)?;
            Some(cell.rows().len())
        })
        .unwrap_or(0)
    }

    /// The top left corner of the text of a cell, in the layout.
    fn cell_start(view: &Entity<Editor>, cx: &mut TestAppContext, row: usize, column: usize) -> Point<Pixels> {
        view.read_with(cx, |view, _| {
            let state = view.state.borrow();
            let grid = state.table.grids.first().expect("a grid");
            point(grid.text_x(column), grid.text_y(row))
        })
    }

    /// The caret at `offset` is inside a cell of the table `source`.
    fn in_a_cell(source: &Source, offset: usize) -> bool {
        source.cell_at(offset).is_some()
    }

    #[gpui::test]
    fn the_arrows_from_the_line_above_never_stop_inside_the_source_of_the_table(cx: &mut TestAppContext) {
        let note = "above\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n\nbelow";
        let source = table_source::read(&syntax(note), 0).expect("a table");
        for key in ["down", "right"] {
            let (view, cx) = open(note, cx);
            focus(&view, cx);
            move_caret(&view, cx, 5);
            for _ in 0..12 {
                press(&view, cx, key);
                let offset = caret(&view, cx);
                // A `|`, a padding space and the delimiter row are no place for
                // the caret: every stop inside the table is in a cell.
                if source.range.contains(&offset) {
                    assert!(in_a_cell(&source, offset), "{key} stopped at {offset} of the source");
                    assert!(!source.in_delimiter(offset), "{key} stopped in the delimiter row");
                }
                if offset > source.range.end {
                    break;
                }
            }
            // And it left the table for the line below it.
            assert!(caret(&view, cx) > source.range.end, "{key} never left the table");
        }
    }

    #[gpui::test]
    fn up_and_down_walk_the_wrapped_lines_of_a_cell_before_leaving_it(cx: &mut TestAppContext) {
        let long = "one two three four five six seven eight nine ten";
        let note = format!("| h | {long} |\n| --- | --- |\n| 1 | 2 |");
        let source = table_source::read(&syntax(&note), 0).expect("a table");
        let cell = source.cell(0, 1).expect("a cell").clone();
        let (view, cx) = open(&note, cx);
        focus(&view, cx);
        resize(&view, cx, 320.0, HEIGHT);
        let lines = wraps(&view, cx, 0, 1);
        assert!(lines > 1, "the cell did not wrap");
        // At the end of the cell the caret is on its last wrapped line.
        move_caret(&view, cx, cell.end);
        paint(&view, cx);
        let mut y = view.read_with(cx, |view, _| view.layout.borrow().caret(cell.end).y);
        // Every line of the cell above the last one takes one `up`, and none of
        // them leaves the cell.
        for above in 1..lines {
            press(&view, cx, "up");
            let offset = caret(&view, cx);
            assert!(cell.contains(&offset), "{above} leaves the cell at {offset}");
            let higher = view.read_with(cx, |view, _| view.layout.borrow().caret(offset).y);
            assert!(higher < y, "{above} did not move up a line");
            y = higher;
        }
        // And from the first line it goes up out of the cell.
        press(&view, cx, "up");
        let offset = caret(&view, cx);
        assert!(!cell.contains(&offset), "{offset} is still in the cell");
        // `down` comes back into the first line of the cell.
        press(&view, cx, "down");
        assert!(cell.contains(&caret(&view, cx)), "down did not come back");
    }

    #[gpui::test]
    fn a_cell_at_the_top_or_the_bottom_of_a_table_reaches_the_line_around_it(cx: &mut TestAppContext) {
        let note = "above\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n\nbelow";
        let source = table_source::read(&syntax(note), 0).expect("a table");
        let first = source.cell(0, 0).expect("a cell").clone();
        let last = source.cell(1, 1).expect("a cell").clone();
        let (view, cx) = open(note, cx);
        focus(&view, cx);
        // Left at the start of the first cell is the end of the line above.
        move_caret(&view, cx, first.start);
        press(&view, cx, "left");
        assert_eq!(caret(&view, cx), source.range.start - 1);
        // Right at the end of the last cell is the start of the line below.
        move_caret(&view, cx, last.end);
        press(&view, cx, "right");
        assert_eq!(caret(&view, cx), source.range.end + 1);
        // On the first and the last line of the note the caret stays put.
        let (view, cx) = open("| a | b |\n| --- | --- |\n| 1 | 2 |", cx);
        focus(&view, cx);
        let source = table_source::read(&syntax("| a | b |\n| --- | --- |\n| 1 | 2 |"), 0).expect("a table");
        let first = source.cell(0, 0).expect("a cell").clone();
        let last = source.cell(1, 1).expect("a cell").clone();
        move_caret(&view, cx, first.start);
        press(&view, cx, "left");
        assert_eq!(caret(&view, cx), first.start);
        move_caret(&view, cx, last.end);
        press(&view, cx, "right");
        assert_eq!(caret(&view, cx), last.end);
    }

    #[gpui::test]
    fn a_right_aligned_column_ends_its_cells_at_the_same_x(cx: &mut TestAppContext) {
        let note = "| a | b |\n| --- | ---: |\n| 1 | 22 |\n| 333 | 4 |";
        let source = table_source::read(&syntax(note), 0).expect("a table");
        let (view, cx) = open(note, cx);
        focus(&view, cx);
        let ends = (0..source.rows.len())
            .map(|row| {
                let cell = source.cell(row, 1).expect("a cell").clone();
                view.read_with(cx, |view, _| view.layout.borrow().caret(cell.end).x)
            })
            .collect::<Vec<_>>();
        let right = view.read_with(cx, |view, _| {
            let state = view.state.borrow();
            let grid = state.table.grids.first().expect("a grid");
            grid.text_x(1) + grid.text_width(1)
        });
        // Every cell of the column ends on its right edge, whatever its text.
        for (row, end) in ends.iter().enumerate() {
            assert!((*end - right).abs() < px(1.), "row {row} ends at {end:?}, not {right:?}");
        }
    }

    #[gpui::test]
    fn only_selected_wraps_in_a_cell_get_selection_rectangles(cx: &mut TestAppContext) {
        let note = format!("| h | {} |\n| --- | --- |\n| 1 | 2 |", "word ".repeat(12));
        let source = table_source::read(&syntax(&note), 0).unwrap();
        let cell = source.cell(0, 1).unwrap();
        let (view, cx) = open(&note, cx);
        resize(&view, cx, 320., HEIGHT);
        let lines = wraps(&view, cx, 0, 1);
        assert!(lines > 1);
        view.read_with(cx, |v, _| {
            let layout = v.layout.borrow();
            let all = layout.selection_rects(cell.clone(), Point::default());
            assert_eq!(all.len(), lines);
            let part = layout.selection_rects(cell.start..cell.start + 1, Point::default());
            assert_eq!(part.len(), 1);
            assert_eq!(part[0].top(), all[0].top());
            assert!(part[0].size.width < all[0].size.width);
        });
    }

    #[gpui::test]
    fn d1fix_every_table_on_screen_keeps_its_grid(cx: &mut TestAppContext) {
        let note = "| a | b |\n| --- | --- |\n| c | d |\n\n".repeat(MAX_GRIDS + 2);
        let (view, cx) = open(&note, cx);
        resize(&view, cx, WIDTH, 2000.);
        view.read_with(cx, |v, _| {
            assert_eq!(mouse::shapes(v).len(), MAX_GRIDS + 2);
            assert!(v.state.borrow().table.grids.iter().any(|grid| grid.index == 0));
        });
    }

    #[gpui::test]
    fn a_table_wider_than_the_column_wraps_and_its_rows_grow(cx: &mut TestAppContext) {
        let wide = "word ".repeat(8);
        let note = format!("| {wide} | {wide} |\n| --- | --- |\n| 1 | 2 |");
        let (view, cx) = open(&note, cx);
        focus(&view, cx);
        resize(&view, cx, 360.0, HEIGHT);
        let height = view.read_with(cx, |view, _| view.layout.borrow().line_height());
        let heights = heights(&view, cx);
        // The head wraps to more than one line of text, so its row is taller
        // than one line of the editor.
        let head = heights.first().copied().unwrap_or_default();
        assert!(head > height * 2.0 + CELL_PADDING * 2.0, "{head:?} is a row of one line");
        // And every column kept its share of the width of the text column.
        let total = view.read_with(cx, |view, _| {
            let state = view.state.borrow();
            let grid = state.table.grids.first().expect("a grid");
            grid.widths.iter().copied().fold(px(0.), |sum, width| sum + width) + BORDER * 3.
        });
        let column = px(crate::layout::text_width(360.0));
        assert!(total <= column + px(1.), "{total:?} does not fit {column:?}");
    }

    #[gpui::test]
    fn source_mode_draws_the_exact_source_of_a_table(cx: &mut TestAppContext) {
        let (view, cx) = open(TABLE, cx);
        focus(&view, cx);
        view.update(cx, |view, cx| view.set_mode(crate::Mode::Source, cx));
        paint(&view, cx);
        let lines = TABLE.lines().map(str::to_owned).collect::<Vec<_>>();
        for (index, line) in lines.iter().enumerate() {
            assert_eq!(shaped(&view, cx, index).as_deref(), Some(line.as_str()), "line {index}");
        }
    }

    #[gpui::test]
    fn one_undo_brings_back_the_source_of_a_change_made_from_the_menu(cx: &mut TestAppContext) {
        let (view, cx) = open(TABLE, cx);
        focus(&view, cx);
        let at = point_at(&view, cx, 26);
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        paint(&view, cx);
        let item = cx.debug_bounds("Insert row above").expect("an item");
        cx.simulate_click(item.center(), Modifiers::none());
        paint(&view, cx);
        assert_ne!(text(&view, cx), TABLE);
        // The whole table was one change, so one undo step brings it back.
        press(&view, cx, "secondary-z");
        assert_eq!(text(&view, cx), TABLE);
    }

    #[gpui::test]
    fn a_cell_draws_an_inline_element_as_the_caret_asks(cx: &mut TestAppContext) {
        let note = "| **b** | c |\n| --- | --- |";
        let source = table_source::read(&syntax(note), 0).expect("a table");
        let bold = source.cell(0, 0).expect("a cell").clone();
        let other = source.cell(0, 1).expect("a cell").clone();
        let (view, cx) = open(note, cx);
        focus(&view, cx);
        // Away from the element its marks are left out: only `b` is drawn, and
        // the cell is as wide as that.
        move_caret(&view, cx, other.start);
        paint(&view, cx);
        assert_eq!(drawn(&view, cx, 0, 0).as_deref(), Some("b"));
        // A click on the `b` is a click on the element, at its left edge, which
        // is where its marks are revealed.
        let start = cell_start(&view, cx, 0, 0);
        cx.simulate_click(point(start.x + px(2.), start.y + px(3.)), Modifiers::none());
        assert_eq!(caret(&view, cx), bold.start);
        // With the caret in the element the marks it is made of show.
        paint(&view, cx);
        assert_eq!(drawn(&view, cx, 0, 0).as_deref(), Some("**b**"));
    }
}
