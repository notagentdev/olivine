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
    prefix: Range<usize>,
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
    let end = rows.last().map_or(head.end, |row| row.line.end);
    Some(Source {
        range: head.start..end,
        delimiter,
        rows,
        alignments: table.alignments.clone(),
        prefix: head.start..head.start,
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
    if lines.iter().any(|line| {
        text.get(line.range.start..super::content_start(line)) != Some(written)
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
    Some(source)
}

/// The text of a table's cells, read out of the note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cells {
    /// The head first, then each body row.
    pub rows: Vec<Vec<String>>,
    pub alignments: Vec<Alignment>,
    prefix: String,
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
    Some(Cells { rows, alignments: source.alignments.clone(), prefix: text.get(source.prefix.clone())?.to_owned() })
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
            written.push_str(&cells.prefix);
            write_delimiter(&mut written, &cells.alignments, columns);
        }
        let mut ranges = Vec::with_capacity(columns);
        written.push_str(&cells.prefix);
        written.push('|');
        for column in 0..columns {
            written.push(' ');
            let start = written.len();
            written.push_str(texts.get(column).map_or("", String::as_str));
            ranges.push(start..written.len());
            written.push_str(" |");
        }
        written.push('\n');
        rendered.cells.push(ranges);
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
        let one_row =
            Cells { rows: vec![vec!["a".to_owned()]], alignments: vec![Alignment::None], prefix: String::new() };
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
}
