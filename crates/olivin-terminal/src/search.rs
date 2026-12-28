//! Search over the grid and the whole scrollback. A line that wraps is searched as one.

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::Term;
use alacritty_terminal::term::cell::Flags;
use regex::RegexBuilder;

/// One match: its first and last cell, both part of it. Lines below 0 are scrollback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchMatch {
    pub start: Point,
    pub end: Point,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SearchOptions {
    pub case_sensitive: bool,
    pub regex: bool,
}

/// Every match of `query`, oldest first; an error for a regular expression that does not compile.
pub(crate) fn search<T>(term: &Term<T>, query: &str, options: SearchOptions) -> Result<Vec<SearchMatch>, String> {
    let mut matches = Vec::new();
    if query.is_empty() {
        return Ok(matches);
    }
    let pattern = if options.regex { query.to_owned() } else { regex::escape(query) };
    let regex = RegexBuilder::new(&pattern)
        .case_insensitive(!options.case_sensitive)
        .build()
        .map_err(|error| error.to_string())?;
    let grid = term.grid();
    let mut text = String::new();
    // The byte of each character in `text`, with its cell and the last cell it covers.
    let mut cells: Vec<(usize, Point, Point)> = Vec::new();
    // `iter_from` starts after its point: here the last cell above the first line.
    let above = Point::new(Line(grid.topmost_line().0 - 1), grid.last_column());
    for indexed in grid.iter_from(above) {
        let (point, cell) = (indexed.point, indexed.cell);
        if !cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
            let end = point.column.0 + usize::from(cell.flags.contains(Flags::WIDE_CHAR));
            cells.push((text.len(), point, Point::new(point.line, Column(end))));
            // A tab is stored in its first cell, the cells it jumps over are spaces.
            text.push(if cell.c == '\t' { ' ' } else { cell.c });
        }
        let ends_row = point.column == grid.last_column();
        if !ends_row || (cell.flags.contains(Flags::WRAPLINE) && point.line < grid.bottommost_line()) {
            continue;
        }
        text.truncate(text.trim_end_matches(' ').len());
        for found in regex.find_iter(&text).filter(|found| !found.is_empty()) {
            let first = cells.partition_point(|(at, _, _)| *at < found.start());
            let after = cells.partition_point(|(at, _, _)| *at < found.end());
            let last = after.checked_sub(1).and_then(|at| cells.get(at));
            if let (Some(first), Some(last)) = (cells.get(first), last) {
                matches.push(SearchMatch { start: first.1, end: last.2 });
            }
        }
        text.clear();
        cells.clear();
    }
    Ok(matches)
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term::Config;
    use alacritty_terminal::vte::ansi::Processor;

    use super::*;
    use crate::TerminalSize;

    fn term(output: &str) -> Term<VoidListener> {
        let size = TerminalSize { cols: 10, rows: 3, ..TerminalSize::default() };
        let mut term = Term::new(Config::default(), &size, VoidListener);
        let mut processor: Processor = Processor::new();
        processor.advance(&mut term, output.as_bytes());
        term
    }

    fn found(term: &Term<VoidListener>, query: &str, case_sensitive: bool, regex: bool) -> Vec<[i32; 4]> {
        search(term, query, SearchOptions { case_sensitive, regex })
            .unwrap()
            .iter()
            .map(|m| [m.start.line.0, m.start.column.0 as i32, m.end.line.0, m.end.column.0 as i32])
            .collect()
    }

    #[test]
    fn none_one_and_many_matches_in_grid_and_scrollback() {
        // Five lines on three rows: the first two are scrollback.
        let term = term("Alpha\r\nbeta\r\ngamma\r\nalpha\r\nend");
        assert!(found(&term, "delta", false, false).is_empty());
        assert!(found(&term, "", false, false).is_empty());
        assert_eq!(found(&term, "gam", false, false), [[0, 0, 0, 2]]);
        assert_eq!(found(&term, "alpha", false, false), [[-2, 0, -2, 4], [1, 0, 1, 4]]);
        assert_eq!(found(&term, "alpha", true, false), [[1, 0, 1, 4]]);
        assert_eq!(found(&term, "a$", false, true), [[-2, 4, -2, 4], [-1, 3, -1, 3], [0, 4, 0, 4], [1, 4, 1, 4]]);
        assert!(found(&term, "a.p", false, false).is_empty(), "a plain search takes a dot as a dot");
    }

    #[test]
    fn a_match_over_a_wrapped_line_and_over_wide_characters() {
        let term = term("12345678needle\r\n漢字x");
        assert_eq!(found(&term, "needle", false, false), [[0, 8, 1, 3]]);
        assert_eq!(found(&term, "字x", false, false), [[2, 2, 2, 4]]);
        assert_eq!(found(&term, "漢", false, false), [[2, 0, 2, 1]]);
    }

    #[test]
    fn a_broken_regular_expression_is_an_error() {
        let term = term("(x");
        assert!(search(&term, "(", SearchOptions { regex: true, ..Default::default() }).is_err());
        assert_eq!(found(&term, "(", false, false), [[0, 0, 0, 0]]);
    }
}
