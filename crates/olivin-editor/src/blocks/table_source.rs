//! The source of a table, read as a grid and written back.
//!
//! A [`Source`] is the table as it stands in the note: the byte range of every
//! line and of every cell, which is what the caret, the keys and the menu work
//! with. A [`Cells`] is the same grid as text, and [`render`] writes it back
//! padded: a `|` at both ends of every line, one space on both sides of every
//! cell, at least three `-` in a delimiter cell, and the colons the alignment
//! is written with. Reading a table and writing it back changes nothing but the
//! padding.
//!
//! Nothing here touches a window: the grid is text in, text out, so it is
//! tested on its own.

use std::ops::Range;

use olivin_markdown::syntax::{Alignment, Prefix, Syntax};

/// One line of a table with the text of its cells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The index of the line in [`Syntax::lines`].
    pub index: usize,
    /// The byte range of the line in the note, without its `\n`.
    pub line: Range<usize>,
    /// The text of the cells, head first.
    pub cells: Vec<Range<usize>>,
}

/// A table as it is written: every line and every cell of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// The byte range of the whole table, the head line up to the last row.
    pub range: Range<usize>,
    /// The byte range of the delimiter line, which is never drawn.
    pub delimiter: Range<usize>,
    /// The head first, then each body row; the delimiter is not a row.
    pub rows: Vec<Row>,
    pub alignments: Vec<Alignment>,
    /// What stands before the head line, and before every other line: a quote's `> `, or the `- ` of a list item
    /// for the head and the indent for the rest.
    prefix: Range<usize>,
    rest: Range<usize>,
}

impl Source {
    /// How many columns every row has.
    pub fn columns(&self) -> usize {
        self.rows.first().map_or(0, |row| row.cells.len())
    }

    /// The row and column of the cell holding `offset`, its very end included,
    /// so a caret after the last character of a cell still belongs to it.
    pub fn cell_at(&self, offset: usize) -> Option<(usize, usize)> {
        let row = self.rows.iter().position(|row| row.line.contains(&offset))?;
        let cells = self.rows.get(row)?.cells.as_slice();
        let column = cells.iter().position(|cell| cell.start <= offset && offset <= cell.end)?;
        Some((row, column))
    }

    pub fn cell(&self, row: usize, column: usize) -> Option<&Range<usize>> {
        self.rows.get(row)?.cells.get(column)
    }

    /// Whether `offset` is on the delimiter line, the one the caret may stand on
    /// to be shown the source of the whole table.
    pub fn in_delimiter(&self, offset: usize) -> bool {
        self.delimiter.start <= offset && offset <= self.delimiter.end
    }

    /// The cell before this one in reading order, across a row end.
    pub fn previous_cell(&self, row: usize, column: usize) -> Option<(usize, usize)> {
        if column > 0 && self.cell(row, column - 1).is_some() {
            return Some((row, column - 1));
        }
        let last = self.rows.get(row.checked_sub(1)?)?.cells.len().checked_sub(1)?;
        Some((row - 1, last))
    }

    /// The nearest place the caret may stand to `offset`, which is anywhere in
    /// the table but in a cell: the start of the next cell when going forward,
    /// the end of the previous one when going back.
    pub fn snap(&self, offset: usize, forward: bool) -> usize {
        let mut before = None;
        let mut first = None;
        let mut last = 0;
        for row in &self.rows {
            for cell in &row.cells {
                first.get_or_insert(cell.start);
                last = cell.end;
                if forward && cell.start >= offset {
                    return cell.start;
                }
                if !forward && cell.end <= offset {
                    before = Some(cell.end);
                }
            }
        }
        // Past the last cell, and before the first one, the table has no
        // neighbour to give the caret: it stays in the cell it is nearest to.
        if forward { last } else { before.or(first).unwrap_or(last) }
    }

    /// The cell after this one in reading order, across a row end.
    pub fn next_cell(&self, row: usize, column: usize) -> Option<(usize, usize)> {
        if self.cell(row, column + 1).is_some() {
            return Some((row, column + 1));
        }
        self.rows.get(row.checked_add(1)?)?.cells.first()?;
        Some((row + 1, 0))
    }
}

/// Reads the table at `index` of `syntax`.
pub fn read(syntax: &Syntax, index: usize) -> Option<Source> {
    let table = syntax.tables.get(index)?;
    let head = syntax.lines.get(table.lines.start)?.range.clone();
    let delimiter = syntax.lines.get(table.lines.start.checked_add(1)?)?.range.clone();
    let delimiter_start = delimiter.start;
    let mut rows = Vec::with_capacity(table.rows.len());
    for (row, cells) in table.rows.iter().enumerate() {
        let index = if row == 0 {
            table.lines.start
        } else {
            // The delimiter line sits between the head and the first body row.
            table.lines.start.checked_add(row)?.checked_add(1)?
        };
        let line = syntax.lines.get(index)?.range.clone();
        rows.push(Row { index, line, cells: cells.clone() });
    }
    let end = rows.last().map_or(head.end, |row| row.line.end).max(delimiter.end);
    Some(Source {
        range: head.start..end,
        delimiter,
        rows,
        alignments: table.alignments.clone(),
        prefix: head.start..head.start,
        rest: delimiter_start..delimiter_start,
    })
}

/// Whether a row has a cell past the columns of the head. Such a cell is not in `Source`.
pub fn has_extra_cells(text: &str, source: &Source) -> bool {
    source.rows.iter().any(|row| {
        let after = row.cells.last().and_then(|cell| text.get(cell.end..row.line.end)).unwrap_or_default();
        after.trim_start().strip_prefix('|').is_some_and(|more| !more.trim().is_empty())
    })
}

/// The grid can only rewrite a table whose rows all have the same literal container prefix and no more cells than the
/// head.
pub fn read_editable(syntax: &Syntax, index: usize, text: &str) -> Option<Source> {
    let mut source = read(syntax, index)?;
    // Writing the grid would delete such a cell.
    if has_extra_cells(text, &source) {
        return None;
    }
    let lines = syntax.lines.get(syntax.tables.get(index)?.lines.clone())?;
    let head = lines.first()?;
    if head.prefix.is_empty() {
        return Some(source);
    }
    let prefix = head.range.start..super::content_start(head);
    let written = text.get(prefix.clone())?;
    let second = lines.get(1)?;
    let rest = second.range.start..super::content_start(second);
    let continued = text.get(rest.clone())?;
    if lines.iter().enumerate().any(|(at, line)| {
        let literal = text.get(line.range.start..super::content_start(line));
        literal != Some(if at == 0 { written } else { continued })
            || line.prefix.len() != head.prefix.len()
            || line.prefix.iter().zip(&head.prefix).any(|(actual, expected)| {
                !matches!((actual, expected),
                    (Prefix::Quote { marker, callout: a }, Prefix::Quote { callout: b, .. })
                        if !marker.is_empty() && a == b)
                    && !matches!((actual, expected), (Prefix::Item { .. }, Prefix::Item { .. }))
            })
    }) {
        return None;
    }
    source.prefix = prefix;
    source.rest = rest;
    Some(source)
}

/// The text of a table's cells, read out of the note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cells {
    /// The head first, then each body row.
    pub rows: Vec<Vec<String>>,
    pub alignments: Vec<Alignment>,
    prefix: String,
    rest: String,
}

/// Reads the text of every cell of `source` out of `text`.
pub fn cells(text: &str, source: &Source) -> Option<Cells> {
    let mut rows = Vec::with_capacity(source.rows.len());
    for row in &source.rows {
        let mut line = Vec::with_capacity(row.cells.len());
        for cell in &row.cells {
            line.push(text.get(cell.clone())?.to_owned());
        }
        rows.push(line);
    }
    Some(Cells {
        rows,
        alignments: source.alignments.clone(),
        prefix: text.get(source.prefix.clone())?.to_owned(),
        rest: text.get(source.rest.clone())?.to_owned(),
    })
}

/// A table written back to the note: the text, and where its cells are in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rendered {
    /// The source of the table, without a trailing newline.
    pub text: String,
    /// The byte range of every cell of [`Rendered::text`], head first.
    pub cells: Vec<Vec<Range<usize>>>,
}

impl Rendered {
    /// The range of a cell of the rendered table, to put the caret in it.
    pub fn cell(&self, row: usize, column: usize) -> Option<Range<usize>> {
        self.cells.get(row)?.get(column).cloned()
    }
}

/// Writes a grid back to the note, padded.
pub fn render(cells: &Cells) -> Rendered {
    let columns = cells.rows.first().map_or(0, Vec::len);
    let mut written = String::new();
    let mut rendered = Rendered::default();
    for (row, texts) in cells.rows.iter().enumerate() {
        if row == 1 {
            written.push_str(&cells.rest);
            write_delimiter(&mut written, &cells.alignments, columns);
        }
        let mut ranges = Vec::with_capacity(columns);
        written.push_str(if row == 0 { &cells.prefix } else { &cells.rest });
        written.push('|');
        for column in 0..columns {
            written.push(' ');
            let start = written.len();
            written.push_str(texts.get(column).map_or("", String::as_str));
            // The parser puts an empty cell in front of its closing pipe, and the caret goes where the parser puts it.
            ranges.push(if start == written.len() { start + 1..start + 1 } else { start..written.len() });
            written.push_str(" |");
        }
        written.push('\n');
        rendered.cells.push(ranges);
    }
    // A table without a body still has its delimiter line.
    if cells.rows.len() == 1 {
        written.push_str(&cells.rest);
        write_delimiter(&mut written, &cells.alignments, columns);
    }
    written.pop();
    rendered.text = written;
    rendered
}

fn write_delimiter(written: &mut String, alignments: &[Alignment], columns: usize) {
    written.push('|');
    for column in 0..columns {
        let dashes = match alignments.get(column).copied().unwrap_or(Alignment::None) {
            Alignment::None => "---",
            Alignment::Left => ":---",
            Alignment::Centre => ":---:",
            Alignment::Right => "---:",
        };
        written.push(' ');
        written.push_str(dashes);
        written.push_str(" |");
    }
    written.push('\n');
}

/// Whether `offset` stands between the two bytes of the `\|` that writes a pipe
/// in a cell: the one place in a table the caret may not stand, because it is a
/// character of the cell and not two.
pub fn between_escape(text: &str, offset: usize) -> bool {
    text.as_bytes().get(offset) == Some(&b'|')
        && offset.checked_sub(1).and_then(|before| text.as_bytes().get(before)) == Some(&b'\\')
        && offset.checked_sub(2).is_none_or(|before| text.as_bytes().get(before) != Some(&b'\\'))
}

/// What typed text is written as inside a cell: a `|` would end the cell and a
/// newline would end the row, so both are written as a cell can hold them.
pub fn escape(typed: &str) -> String {
    let mut out = String::with_capacity(typed.len());
    for character in typed.chars() {
        match character {
            '|' => out.push_str("\\|"),
            '\n' | '\r' => out.push(' '),
            other => out.push(other),
        }
    }
    out
}

/// Replaces `range` of a cell's text with `typed`, and writes the table back.
pub fn edit(cells: &Cells, row: usize, column: usize, range: Range<usize>, typed: &str) -> Rendered {
    let mut cells = cells.clone();
    if let Some(text) = cells.rows.get_mut(row).and_then(|row| row.get_mut(column)) {
        let start = range.start.min(text.len());
        let end = range.end.min(text.len());
        if start <= end && text.is_char_boundary(start) && text.is_char_boundary(end) {
            text.replace_range(start..end, &escape(typed));
        }
    }
    render(&cells)
}

/// Inserts an empty row at `at`: above a body row, below the last one.
pub fn insert_row(cells: &Cells, at: usize) -> Rendered {
    let mut cells = cells.clone();
    let columns = cells.rows.first().map_or(0, Vec::len);
    cells.rows.insert(at.min(cells.rows.len()), vec![String::new(); columns]);
    render(&cells)
}

/// Inserts an empty column at `at`.
pub fn insert_column(cells: &Cells, at: usize) -> Rendered {
    let mut cells = cells.clone();
    for row in &mut cells.rows {
        row.insert(at.min(row.len()), String::new());
    }
    let alignment = cells.alignments.get(at).copied().unwrap_or(Alignment::None);
    cells.alignments.insert(at.min(cells.alignments.len()), alignment);
    render(&cells)
}

/// Deletes a row. A head row is deleted like any other, which gives the table
/// the row below as its head; a table with one row left is deleted whole.
pub fn delete_row(cells: &Cells, row: usize) -> Rendered {
    if cells.rows.len() <= 1 {
        return Rendered::default();
    }
    let mut cells = cells.clone();
    cells.rows.remove(row.min(cells.rows.len() - 1));
    render(&cells)
}

/// Deletes a column; a table with one column left is deleted whole.
pub fn delete_column(cells: &Cells, column: usize) -> Rendered {
    if cells.rows.first().is_none_or(|row| row.len() <= 1) {
        return Rendered::default();
    }
    let mut cells = cells.clone();
    for row in &mut cells.rows {
        row.remove(column.min(row.len().saturating_sub(1)));
    }
    cells.alignments.remove(column.min(cells.alignments.len().saturating_sub(1)));
    render(&cells)
}

/// Aligns a column, and keeps the alignment of the others.
pub fn align(cells: &Cells, column: usize, alignment: Alignment) -> Rendered {
    let mut cells = cells.clone();
    if let Some(current) = cells.alignments.get_mut(column) {
        *current = alignment;
    }
    render(&cells)
}

/// Moves the row at `from` to `to`, counted before the move: the head is a row as any other.
pub fn move_row(cells: &Cells, from: usize, to: usize) -> Rendered {
    let mut cells = cells.clone();
    if from < cells.rows.len() {
        let row = cells.rows.remove(from);
        cells.rows.insert(to.min(cells.rows.len()), row);
    }
    render(&cells)
}

/// Moves the column at `from` to `to`, with its alignment.
pub fn move_column(cells: &Cells, from: usize, to: usize) -> Rendered {
    let mut cells = cells.clone();
    for row in &mut cells.rows {
        if from < row.len() {
            let cell = row.remove(from);
            row.insert(to.min(row.len()), cell);
        }
    }
    if from < cells.alignments.len() {
        let alignment = cells.alignments.remove(from);
        cells.alignments.insert(to.min(cells.alignments.len()), alignment);
    }
    render(&cells)
}

/// Writes a copy of a row below it.
pub fn duplicate_row(cells: &Cells, row: usize) -> Rendered {
    let mut cells = cells.clone();
    if let Some(copy) = cells.rows.get(row).cloned() {
        cells.rows.insert(row + 1, copy);
    }
    render(&cells)
}

/// Writes a copy of a column right of it, with its alignment.
pub fn duplicate_column(cells: &Cells, column: usize) -> Rendered {
    let mut cells = cells.clone();
    for row in &mut cells.rows {
        if let Some(copy) = row.get(column).cloned() {
            row.insert(column + 1, copy);
        }
    }
    if let Some(alignment) = cells.alignments.get(column).copied() {
        cells.alignments.insert(column + 1, alignment);
    }
    render(&cells)
}

/// What a cell is sorted by: numbers as numbers, dates as dates, text without regard to case; empty cells last.
#[derive(Debug, PartialEq, PartialOrd)]
enum SortKey {
    Number(f64),
    Date(i64),
    Text(String),
    Empty,
}

/// What a cell is sorted by, its number read with `decimal` as the sign before the fraction.
fn sort_key(text: &str, decimal: char) -> SortKey {
    let text = text.trim();
    if text.is_empty() {
        return SortKey::Empty;
    }
    if let Some(number) = number(text, decimal) {
        return SortKey::Number(number);
    }
    if let Some(day) = date(text) {
        return SortKey::Date(day);
    }
    SortKey::Text(text.to_lowercase())
}

/// A number whose fraction follows `decimal`; the other of `.` and `,` may part its thousands, as may blanks.
fn number(text: &str, decimal: char) -> Option<f64> {
    let group = if decimal == '.' { ',' } else { '.' };
    let text = text.trim().replace(['\u{a0}', ' '], "");
    let (whole, fraction) = match text.split_once(decimal) {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (text.as_str(), None),
    };
    if fraction.is_some_and(|fraction| fraction.contains(group)) {
        return None;
    }
    if whole.contains(group) {
        let mut groups = whole.trim_start_matches(['+', '-']).split(group);
        let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
        let head = groups.next()?;
        if !(1..=3).contains(&head.len()) || head.starts_with('0') || !digits(head) {
            return None;
        }
        if !groups.all(|part| part.len() == 3 && digits(part)) {
            return None;
        }
    }
    let mut plain = whole.replace(group, "");
    if let Some(fraction) = fraction {
        plain.push('.');
        plain.push_str(fraction);
    }
    plain.parse::<f64>().ok().filter(|number| number.is_finite())
}

/// The decimal sign of a column: the one under which more of its cells are numbers, `.` if neither has more.
fn decimal_sign<'a>(cells: impl Iterator<Item = &'a str> + Clone) -> char {
    let numbers = |sign| cells.clone().filter(|cell| number(cell, sign).is_some()).count();
    if numbers(',') > numbers('.') { ',' } else { '.' }
}

/// A date as a day number: `2026-12-27` (a time may follow), `2026/12/27` and `27.12.2026`.
fn date(text: &str) -> Option<i64> {
    let day = text.split([' ', 'T']).next()?;
    let parts: Vec<&str> = day.split(['-', '/', '.']).collect();
    let [a, b, c] = parts.as_slice() else { return None };
    let number = |part: &str| part.parse::<i64>().ok().filter(|_| part.bytes().all(|byte| byte.is_ascii_digit()));
    let (year, month, day) =
        if a.len() == 4 { (number(a)?, number(b)?, number(c)?) } else { (number(c)?, number(b)?, number(a)?) };
    ((1..=12).contains(&month) && (1..=31).contains(&day)).then_some(year * 372 + month * 31 + day)
}

/// Sorts the body rows by a column, A to Z or Z to A; equal rows keep their order and the head stays.
pub fn sort(cells: &Cells, column: usize, descending: bool) -> Rendered {
    let mut cells = cells.clone();
    if cells.rows.len() > 2 {
        let mut body = cells.rows.split_off(1);
        let decimal = decimal_sign(body.iter().filter_map(|row| row.get(column).map(String::as_str)));
        body.sort_by(|one, other| {
            let one = sort_key(one.get(column).map_or("", String::as_str), decimal);
            let other = sort_key(other.get(column).map_or("", String::as_str), decimal);
            let order = one.partial_cmp(&other).unwrap_or(std::cmp::Ordering::Equal);
            // Empty cells stay last both ways.
            if descending && one != SortKey::Empty && other != SortKey::Empty { order.reverse() } else { order }
        });
        cells.rows.extend(body);
    }
    render(&cells)
}

/// Empties the cells of a block of rows and columns.
pub fn clear(cells: &Cells, rows: Range<usize>, columns: Range<usize>) -> Rendered {
    let mut cells = cells.clone();
    for row in cells.rows.iter_mut().take(rows.end).skip(rows.start) {
        for cell in row.iter_mut().take(columns.end).skip(columns.start) {
            cell.clear();
        }
    }
    render(&cells)
}

/// Deletes the rows of a range; a table left without rows is deleted whole.
pub fn delete_rows(cells: &Cells, rows: Range<usize>) -> Rendered {
    let mut cells = cells.clone();
    let end = rows.end.min(cells.rows.len());
    cells.rows.drain(rows.start.min(end)..end);
    if cells.rows.is_empty() { Rendered::default() } else { render(&cells) }
}

/// Deletes the columns of a range; a table left without columns is deleted whole.
pub fn delete_columns(cells: &Cells, columns: Range<usize>) -> Rendered {
    let mut cells = cells.clone();
    for row in &mut cells.rows {
        let end = columns.end.min(row.len());
        row.drain(columns.start.min(end)..end);
    }
    let end = columns.end.min(cells.alignments.len());
    cells.alignments.drain(columns.start.min(end)..end);
    if cells.rows.first().is_none_or(Vec::is_empty) { Rendered::default() } else { render(&cells) }
}

/// A block of cells as a table of its own, for the clipboard: its first row is its head.
pub fn copy(cells: &Cells, rows: Range<usize>, columns: Range<usize>) -> String {
    let block = Cells {
        rows: cells
            .rows
            .iter()
            .take(rows.end)
            .skip(rows.start)
            .map(|row| row.iter().take(columns.end).skip(columns.start).cloned().collect())
            .collect(),
        alignments: cells.alignments.iter().take(columns.end).skip(columns.start).copied().collect(),
        prefix: String::new(),
        rest: String::new(),
    };
    render(&block).text
}

/// The cells of text from the clipboard: a Markdown table, or lines of cells parted by tabs. `None` for other text,
/// which goes into one cell as typed text does.
pub fn clipboard(text: &str) -> Option<Vec<Vec<String>>> {
    let syntax = olivin_markdown::syntax::syntax(text);
    // Text around the table would be lost in the cells: then the whole is pasted as text.
    let blank = |range: Range<usize>| text.get(range).is_some_and(|around| around.trim().is_empty());
    let alone = |source: &Source| blank(0..source.range.start) && blank(source.range.end..text.len());
    if let Some(source) = read(&syntax, 0).filter(alone)
        && let Some(mut cells) = cells(text, &source)
    {
        // The parser leaves out the cells a row has beyond the head.
        for (row, source) in cells.rows.iter_mut().zip(&source.rows) {
            let end = source.cells.last().map_or(source.line.end, |cell| cell.end);
            row.extend(extra_cells(text.get(end..source.line.end).unwrap_or_default()));
        }
        return Some(cells.rows);
    }
    if !text.contains('\t') {
        return None;
    }
    let text = text.strip_suffix('\n').unwrap_or(text);
    Some(
        text.split('\n')
            .map(|line| line.trim_end_matches('\r').split('\t').map(|cell| escape(cell.trim())).collect())
            .collect(),
    )
}

/// The cells of `after`, what stands on a row behind its last cell: parted by every `|` without a `\` before it.
fn extra_cells(after: &str) -> Vec<String> {
    let Some(more) = after.trim().strip_prefix('|') else { return Vec::new() };
    if more.is_empty() {
        return Vec::new();
    }
    let mut cells = vec![String::new()];
    let mut escaped = false;
    for character in more.chars() {
        match cells.last_mut() {
            Some(cell) if character != '|' || escaped => cell.push(character),
            _ => cells.push(String::new()),
        }
        escaped = !escaped && character == '\\';
    }
    // The pipe that closes the row opens no cell.
    if cells.last().is_some_and(|cell| cell.trim().is_empty()) && more.ends_with('|') {
        cells.pop();
    }
    cells.iter().map(|cell| cell.trim().to_owned()).collect()
}

/// Writes a grid of cells into the table from `row` and `column` on, and adds the rows and columns it needs.
pub fn paste(cells: &Cells, row: usize, column: usize, grid: &[Vec<String>]) -> Rendered {
    let mut cells = cells.clone();
    let wide = grid.iter().map(Vec::len).max().unwrap_or(0);
    let columns = cells.rows.first().map_or(0, Vec::len).max(column + wide);
    for line in &mut cells.rows {
        line.resize(columns, String::new());
    }
    cells.alignments.resize(columns, Alignment::None);
    while cells.rows.len() < row + grid.len() {
        cells.rows.push(vec![String::new(); columns]);
    }
    for (offset, texts) in grid.iter().enumerate() {
        for (shift, text) in texts.iter().enumerate() {
            if let Some(cell) = cells.rows.get_mut(row + offset).and_then(|line| line.get_mut(column + shift)) {
                text.clone_into(cell);
            }
        }
    }
    render(&cells)
}

/// Adds `count` empty rows at the foot, or with a negative count takes away as many empty rows from the foot as
/// there are, the head never.
pub fn grow_rows(cells: &Cells, count: isize) -> Rendered {
    let mut cells = cells.clone();
    let columns = cells.rows.first().map_or(0, Vec::len);
    for _ in 0..count.max(0) {
        cells.rows.push(vec![String::new(); columns]);
    }
    for _ in 0..count.min(0).unsigned_abs() {
        if cells.rows.len() > 1 && cells.rows.last().is_some_and(|row| row.iter().all(|cell| cell.trim().is_empty())) {
            cells.rows.pop();
        }
    }
    render(&cells)
}

/// Adds `count` empty columns at the right, or with a negative count takes away as many empty columns from the right
/// as there are, the last one never.
pub fn grow_columns(cells: &Cells, count: isize) -> Rendered {
    let mut cells = cells.clone();
    for _ in 0..count.max(0) {
        for row in &mut cells.rows {
            row.push(String::new());
        }
        cells.alignments.push(Alignment::None);
    }
    for _ in 0..count.min(0).unsigned_abs() {
        let columns = cells.rows.first().map_or(0, Vec::len);
        let empty = cells.rows.iter().all(|row| row.last().is_none_or(|cell| cell.trim().is_empty()));
        if columns > 1 && empty {
            for row in &mut cells.rows {
                row.pop();
            }
            cells.alignments.pop();
        }
    }
    render(&cells)
}

#[cfg(test)]
mod tests {
    use super::*;
    use olivin_markdown::syntax::syntax;

    const TABLE: &str = "| a | b |\n| :-: | --: |\n| 1 | 2 |\n| 3 | |";

    fn source() -> (String, Source) {
        let text = TABLE.to_owned();
        let syntax = syntax(&text);
        let source = read(&syntax, 0).expect("a table");
        (text, source)
    }

    #[test]
    fn every_line_and_cell_of_a_table_is_read() {
        let (_, source) = source();
        assert_eq!(source.rows.len(), 3);
        assert_eq!(source.columns(), 2);
        assert_eq!(source.alignments, vec![Alignment::Centre, Alignment::Right]);
        assert!(source.in_delimiter(source.delimiter.start));
    }

    #[test]
    fn an_offset_belongs_to_the_cell_it_is_in_its_end_included() {
        let (_, source) = source();
        let cell = source.cell(1, 1).expect("a cell");
        assert_eq!(source.cell_at(cell.start), Some((1, 1)));
        assert_eq!(source.cell_at(cell.end), Some((1, 1)));
        // The empty cell of the last row is at its place on the line.
        let empty = source.cell(2, 1).expect("a cell");
        assert_eq!(source.cell_at(empty.start), Some((2, 1)));
    }

    #[test]
    fn an_offset_between_cells_snaps_to_the_nearest_one_it_may_stand_on() {
        let (_, source) = source();
        let first = source.cell(0, 0).expect("a cell").clone();
        let second = source.cell(0, 1).expect("a cell").clone();
        // The space between two cells, and the space after one.
        assert_eq!(source.snap(first.end + 1, true), second.start);
        assert_eq!(source.snap(second.start - 1, false), first.end);
        // Before the first cell and past the last one the table keeps the caret.
        assert_eq!(source.snap(source.range.start, false), first.start);
        let last = source.cell(2, 1).expect("a cell").clone();
        assert_eq!(source.snap(source.range.end, true), last.end);
    }

    #[test]
    fn the_cells_of_a_row_are_chained_in_reading_order() {
        let (_, source) = source();
        assert_eq!(source.next_cell(0, 0), Some((0, 1)));
        assert_eq!(source.next_cell(0, 1), Some((1, 0)));
        assert_eq!(source.next_cell(2, 1), None);
        assert_eq!(source.previous_cell(1, 0), Some((0, 1)));
        assert_eq!(source.previous_cell(0, 0), None);
    }

    #[test]
    fn writing_a_table_back_changes_nothing_but_the_padding() {
        let (text, source) = source();
        let grid = cells(&text, &source).expect("cells");
        let rendered = render(&grid);
        assert_eq!(rendered.text, "| a | b |\n| :---: | ---: |\n| 1 | 2 |\n| 3 |  |");
        let again = olivin_markdown::syntax::syntax(&rendered.text);
        let source = read(&again, 0).expect("a table");
        assert_eq!(source.columns(), 2);
        assert_eq!(source.rows.len(), 3);
        assert_eq!(cells(&rendered.text, &source), Some(grid));
    }

    #[test]
    fn typed_text_cannot_end_a_cell_or_a_row() {
        assert_eq!(escape("a|b\nc"), "a\\|b c");
    }

    #[test]
    fn an_escaped_pipe_is_one_character_of_a_cell() {
        let text = "| a\\|b | c |";
        // The `|` of the pair, the one place the caret may not stand.
        assert!(between_escape(text, 4));
        assert!(!between_escape(text, 3));
        assert!(!between_escape(text, 5));
        // Two backslashes escape one backslash, so the pipe after them ends the cell.
        assert!(!between_escape("| a\\\\| b |", 5));
        assert!(!between_escape("| b |", 0));
        assert!(!between_escape("| b |", 5));
    }

    #[test]
    fn an_edit_splitting_a_codepoint_leaves_the_cell_intact() {
        let (text, source) = source();
        let mut grid = cells(&text, &source).unwrap();
        grid.rows[1][0] = "é".into();
        assert_eq!(edit(&grid, 1, 0, 0..1, "x"), render(&grid));
    }

    #[test]
    fn editing_a_cell_writes_the_caret_after_the_text_it_inserted() {
        let (text, source) = source();
        let grid = cells(&text, &source).expect("cells");
        let rendered = edit(&grid, 1, 0, 0..0, "hello");
        let caret = rendered.cell(1, 0).expect("a cell");
        assert_eq!(rendered.text.get(caret.start + 5..caret.end), Some("1"));
        let again = olivin_markdown::syntax::syntax(&rendered.text);
        let source = read(&again, 0).expect("a table");
        let grid = cells(&rendered.text, &source).expect("cells");
        assert_eq!(grid.rows.get(1).and_then(|row| row.first()), Some(&"hello1".to_owned()));
    }

    #[test]
    fn a_row_and_a_column_are_added_where_asked() {
        let (text, source) = source();
        let grid = cells(&text, &source).expect("cells");
        let rendered = insert_row(&grid, 3);
        assert_eq!(rendered.text.lines().count(), 5);
        let rendered = insert_column(&grid, 1);
        assert_eq!(rendered.cells.first().map(Vec::len), Some(3));
        let again = olivin_markdown::syntax::syntax(&rendered.text);
        assert_eq!(read(&again, 0).map(|source| source.columns()), Some(3));
    }

    #[test]
    fn deleting_the_last_row_or_column_deletes_the_table() {
        let (text, source) = source();
        let grid = cells(&text, &source).expect("cells");
        assert_eq!(delete_row(&grid, 0).text.lines().count(), 3);
        let one_row = Cells {
            rows: vec![vec!["a".to_owned()]],
            alignments: vec![Alignment::None],
            prefix: String::new(),
            rest: String::new(),
        };
        assert_eq!(delete_row(&one_row, 0), Rendered::default());
        assert_eq!(delete_column(&one_row, 0), Rendered::default());
    }

    #[test]
    fn aligning_a_column_keeps_the_others() {
        let (text, source) = source();
        let grid = cells(&text, &source).expect("cells");
        let rendered = align(&grid, 0, Alignment::Left);
        assert!(rendered.text.contains("| :--- | ---: |"));
    }

    fn grid(text: &str) -> Cells {
        let syntax = syntax(text);
        let source = read(&syntax, 0).expect("a table");
        cells(text, &source).expect("cells")
    }

    /// What a rendered table reads back as.
    fn rows(rendered: &Rendered) -> Vec<Vec<String>> {
        grid(&rendered.text).rows
    }

    fn row(cells: &[&str]) -> Vec<String> {
        cells.iter().map(|cell| (*cell).to_owned()).collect()
    }

    const WORDS: &str = "| name | n |\n| --- | --- |\n| Zoë | 10 |\n| äpfel | 9 |\n| 日本語 | |\n| Ärger | 2 |";

    #[test]
    fn a_row_moves_with_the_cells_it_holds() {
        let moved = move_row(&grid(WORDS), 1, 3);
        assert_eq!(
            rows(&moved).iter().map(|row| row[0].as_str()).collect::<Vec<_>>(),
            ["name", "äpfel", "日本語", "Zoë", "Ärger"]
        );
        // The head is a row as any other.
        let moved = move_row(&grid(WORDS), 0, 1);
        assert_eq!(rows(&moved).first().map(|row| row[0].as_str()), Some("Zoë"));
    }

    #[test]
    fn a_column_moves_with_its_alignment() {
        let moved = move_column(&grid("| a | b |\n| :-- | --: |\n| 1 | 2 |"), 0, 1);
        assert_eq!(moved.text, "| b | a |\n| ---: | :--- |\n| 2 | 1 |");
    }

    #[test]
    fn a_row_and_a_column_are_duplicated_beside_the_original() {
        let doubled = duplicate_row(&grid(WORDS), 2);
        assert_eq!(rows(&doubled).get(3), rows(&doubled).get(2));
        assert_eq!(rows(&doubled).len(), 6);
        let doubled = duplicate_column(&grid("| a | b |\n| :-: | --- |\n| 1 | 2 |"), 0);
        assert_eq!(doubled.text, "| a | a | b |\n| :---: | :---: | --- |\n| 1 | 1 | 2 |");
    }

    #[test]
    fn sorting_reads_numbers_as_numbers_and_leaves_the_head() {
        let up = sort(&grid(WORDS), 1, false);
        assert_eq!(rows(&up).iter().map(|row| row[1].as_str()).collect::<Vec<_>>(), ["n", "2", "9", "10", ""]);
        let down = sort(&grid(WORDS), 1, true);
        assert_eq!(rows(&down).iter().map(|row| row[1].as_str()).collect::<Vec<_>>(), ["n", "10", "9", "2", ""]);
    }

    #[test]
    fn sorting_text_ignores_case_and_keeps_equal_rows_in_order() {
        let text = "| k | v |\n| --- | --- |\n| b | 1 |\n| A | 2 |\n| a | 3 |\n| B | 4 |";
        let up = sort(&grid(text), 0, false);
        assert_eq!(rows(&up).iter().map(|row| row[1].as_str()).collect::<Vec<_>>(), ["v", "2", "3", "1", "4"]);
        let down = sort(&grid(text), 0, true);
        assert_eq!(rows(&down).iter().map(|row| row[1].as_str()).collect::<Vec<_>>(), ["v", "1", "4", "2", "3"]);
    }

    #[test]
    fn d1fix_a_column_is_sorted_by_its_way_of_writing_numbers() {
        let sorted = |values: &[&str]| {
            let text = format!("| n |\n| --- |\n{}", values.iter().map(|v| format!("| {v} |\n")).collect::<String>());
            let up = sort(&grid(&text), 0, false);
            rows(&up).iter().skip(1).map(|row| row[0].clone()).collect::<Vec<_>>()
        };
        assert_eq!(sorted(&["10,5", "9,5"]), ["9,5", "10,5"]);
        assert_eq!(sorted(&["1.000,50", "9,5", "1.000"]), ["9,5", "1.000", "1.000,50"]);
        assert_eq!(sorted(&["1,000", "250"]), ["250", "1,000"]);
        assert_eq!(sorted(&["1,000.50", "250", "9.5"]), ["9.5", "250", "1,000.50"]);
        // One column has one way: here `.` stands before the fraction.
        assert_eq!(sorted(&["1.500", "1.25", "0.5"]), ["0.5", "1.25", "1.500"]);
    }

    #[test]
    fn d1fix_a_pasted_table_keeps_the_cells_beyond_its_head() {
        let pasted = clipboard("| a | b |\n| --- | --- |\n| 1 | 2 | 3 | x\\|y |\n| 4 | 5 | 6\n").expect("a table");
        assert_eq!(pasted, [vec!["a", "b"], vec!["1", "2", "3", "x\\|y"], vec!["4", "5", "6"]]);
    }

    #[test]
    fn sorting_reads_dates_as_dates() {
        let text = "| d |\n| --- |\n| 2026-12-27 |\n| 2026-02-03 |\n| 2025-12-31 |\n| 03.01.2026 |";
        let up = sort(&grid(text), 0, false);
        assert_eq!(
            rows(&up).iter().map(|row| row[0].as_str()).collect::<Vec<_>>(),
            ["d", "2025-12-31", "03.01.2026", "2026-02-03", "2026-12-27"]
        );
    }

    #[test]
    fn a_table_of_one_body_row_is_sorted_as_it_is() {
        let text = "| a |\n| --- |\n| z |";
        assert_eq!(sort(&grid(text), 0, false).text, "| a |\n| --- |\n| z |");
    }

    #[test]
    fn a_block_is_copied_as_a_table_and_cleared() {
        let block = copy(&grid(WORDS), 2..4, 0..2);
        assert_eq!(block, "| äpfel | 9 |\n| --- | --- |\n| 日本語 |  |");
        let cleared = clear(&grid(WORDS), 1..3, 1..2);
        assert_eq!(rows(&cleared).get(1), Some(&row(&["Zoë", ""])));
        assert_eq!(rows(&cleared).get(2), Some(&row(&["äpfel", ""])));
        assert_eq!(rows(&cleared).get(3), Some(&row(&["日本語", ""])));
    }

    #[test]
    fn a_cell_with_an_escaped_pipe_is_copied_whole() {
        let text = "| a\\|b | c |\n| --- | --- |\n| 1 | 2 |";
        let block = copy(&grid(text), 0..2, 0..1);
        assert_eq!(block, "| a\\|b |\n| --- |\n| 1 |");
        let again = grid(&block);
        assert_eq!(again.rows.first(), Some(&row(&["a\\|b"])));
    }

    #[test]
    fn whole_rows_and_columns_are_deleted_and_the_last_ones_take_the_table() {
        let text = "| a | b | c |\n| --- | --- | --- |\n| 1 | 2 | 3 |\n| 4 | 5 | 6 |";
        assert_eq!(rows(&delete_rows(&grid(text), 1..2)), vec![row(&["a", "b", "c"]), row(&["4", "5", "6"])]);
        assert_eq!(rows(&delete_columns(&grid(text), 0..2)), vec![row(&["c"]), row(&["3"]), row(&["6"])]);
        assert_eq!(delete_rows(&grid(text), 0..3), Rendered::default());
        assert_eq!(delete_columns(&grid(text), 0..3), Rendered::default());
        // A table with one column.
        let one = "| a |\n| --- |\n| 1 |\n| 2 |";
        assert_eq!(rows(&delete_rows(&grid(one), 2..3)), vec![row(&["a"]), row(&["1"])]);
        assert_eq!(delete_columns(&grid(one), 0..1), Rendered::default());
    }

    #[test]
    fn text_with_tabs_is_cells_and_a_table_is_its_own() {
        assert_eq!(clipboard("a\tb\n1\t2\n"), Some(vec![row(&["a", "b"]), row(&["1", "2"])]));
        assert_eq!(clipboard("x\t\ty"), Some(vec![row(&["x", "", "y"])]));
        assert_eq!(clipboard("a\t|\n"), Some(vec![row(&["a", "\\|"])]));
        assert_eq!(clipboard("日本\tä\r\nx\ty"), Some(vec![row(&["日本", "ä"]), row(&["x", "y"])]));
        assert_eq!(clipboard("| a | b |\n| --- | --- |\n| 1 | 2 |"), Some(vec![row(&["a", "b"]), row(&["1", "2"])]));
        assert_eq!(clipboard("plain text"), None);
        assert_eq!(clipboard("| a | b |\n| --- | --- |\n| 1 | 2 |\n\nText after it"), None, "nothing is left out");
    }

    #[test]
    fn a_paste_fills_from_the_cell_and_adds_the_rows_and_columns_it_needs() {
        let text = "| a | b |\n| :-: | --- |\n| 1 | 2 |";
        let pasted = paste(&grid(text), 1, 1, &[row(&["x", "y", "z"]), row(&["p", "q", "r"])]);
        assert_eq!(pasted.text, "| a | b |  |  |\n| :---: | --- | --- | --- |\n| 1 | x | y | z |\n|  | p | q | r |");
        // The table reads back whole.
        assert_eq!(rows(&pasted).len(), 3);
        assert!(rows(&pasted).iter().all(|row| row.len() == 4));
    }

    #[test]
    fn a_button_adds_empty_rows_and_columns_and_takes_only_empty_ones_away() {
        let text = "| a | b |\n| --- | --- |\n| 1 | 2 |\n|  |  |\n|  |  |";
        assert_eq!(rows(&grow_rows(&grid(text), 2)).len(), 6);
        assert_eq!(rows(&grow_rows(&grid(text), -1)).len(), 3);
        // Two are empty: the row with `1` stays.
        assert_eq!(rows(&grow_rows(&grid(text), -5)).len(), 2);
        assert_eq!(rows(&grow_columns(&grid(text), 1)).first().map(Vec::len), Some(3));
        // `b` is not empty: no column goes.
        assert_eq!(rows(&grow_columns(&grid(text), -1)).first().map(Vec::len), Some(2));
        let one = "| a |\n| --- |";
        assert_eq!(rows(&grow_columns(&grid(one), -3)).first().map(Vec::len), Some(1));
    }

    #[test]
    fn a_br_is_written_into_a_cell_and_stays_one_cell() {
        let grid = grid("| a | b |\n| --- | --- |\n| 1 | 2 |");
        let rendered = edit(&grid, 1, 0, 1..1, "<br>");
        assert_eq!(rendered.text, "| a | b |\n| --- | --- |\n| 1<br> | 2 |");
        assert_eq!(rows(&rendered).get(1), Some(&row(&["1<br>", "2"])));
    }

    #[test]
    fn a_table_inside_a_quote_is_written_back_with_its_prefix() {
        let text = "> | a | b |\n> | --- | --- |\n> | 1 | 2 |";
        let syntax = syntax(text);
        let source = read_editable(&syntax, 0, text).expect("an editable table");
        let rendered = insert_row(&cells(text, &source).expect("cells"), 1);
        assert_eq!(rendered.text, "> | a | b |\n> | --- | --- |\n> |  |  |\n> | 1 | 2 |");
    }
}
