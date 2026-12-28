//! The two directions text is read in, and where the carets of a drawn line
//! stand between its glyphs.
//!
//! The text systems of all three platforms shape a line into glyphs in visual
//! order, with the byte each glyph comes from. This module turns that order into
//! carets: one for every glyph, at the edge the script of the glyph starts from,
//! so a line read right to left keeps its carets where the eye is.

use gpui::{Pixels, px};
use unicode_bidi::BidiInfo;

/// The direction a run of text is read in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Direction {
    LeftToRight,
    RightToLeft,
}

impl Direction {
    /// The direction of the paragraph `text` is read in: that of its first
    /// strong character, left to right when it has none. Digits and punctuation
    /// are not strong, so a line of numbers keeps the default side.
    pub(crate) fn of(text: &str) -> Self {
        let info = BidiInfo::new(text, None);
        match info.paragraphs.first() {
            Some(paragraph) if paragraph.level.is_rtl() => Self::RightToLeft,
            _ => Self::LeftToRight,
        }
    }

    pub(crate) fn is_right_to_left(self) -> bool {
        matches!(self, Self::RightToLeft)
    }
}

/// The direction every byte of `text` is drawn in, once the Unicode
/// Bidirectional Algorithm has resolved it: one answer per byte, true for the
/// bytes at an odd level, the ones read from the right. Digits inside a paragraph
/// read from the right keep their own order and come out false, and the
/// punctuation and spaces between two runs take the level of the side the
/// algorithm gives them.
pub(crate) fn levels(text: &str) -> Vec<bool> {
    BidiInfo::new(text, None).levels.iter().map(|level| level.is_rtl()).collect()
}

/// One glyph of a row: the byte it comes from, the edges of its cell, and
/// whether the algorithm reads that byte from the right.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Edge {
    pub(crate) offset: usize,
    pub(crate) left: Pixels,
    pub(crate) right: Pixels,
    pub(crate) right_to_left: bool,
}

/// Where a caret stands in a row: the byte it sits in front of, and its column.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stop {
    pub(crate) offset: usize,
    pub(crate) x: Pixels,
}

/// The carets of one row of a drawn line, in the order the eye finds them.
#[derive(Clone, Debug)]
pub(crate) struct RowCarets {
    start: usize,
    pub(crate) end: usize,
    pub(crate) width: Pixels,
    stops: Vec<Stop>,
    /// The cell of every glyph: the byte it comes from, and its edges from the
    /// left of the row.
    cells: Vec<(usize, Pixels, Pixels)>,
}

/// Whether the glyph drawn at `index` of a row belongs to a run the text system
/// drew backwards: the bytes of the row then no longer ascend from one glyph to
/// the next. A text system that draws every glyph where it was written leaves
/// the bytes in order, and no run of its rows is drawn backwards.
fn drawn_backwards(offsets: &[usize], index: usize) -> bool {
    let Some(offset) = offsets.get(index).copied() else {
        return false;
    };
    let after_the_one_before =
        index.checked_sub(1).and_then(|before| offsets.get(before)).is_some_and(|before| *before > offset);
    let before_the_one_after = offsets.get(index + 1).is_some_and(|after| *after < offset);
    after_the_one_before || before_the_one_after
}

impl RowCarets {
    /// Builds the carets of a row from its glyphs, laid out from `left` to
    /// `right` as the text system drew them.
    pub(crate) fn of(start: usize, end: usize, edges: &[Edge]) -> Self {
        let origin = edges.iter().map(|edge| edge.left).min().unwrap_or(px(0.));
        let width = edges.iter().map(|edge| edge.right).max().map_or(px(0.), |right| (right - origin).max(px(0.)));
        let offsets: Vec<usize> = edges.iter().map(|edge| edge.offset).collect();
        // A caret stands where its glyph starts: at its right edge for a glyph
        // read from the right that was drawn with its run the other way round.
        // A lone glyph the algorithm reads from the right but drew in the order
        // it was written keeps the left edge, the edge it starts from there.
        let right_to_left =
            |index: usize| edges.get(index).is_some_and(|edge| edge.right_to_left) && drawn_backwards(&offsets, index);
        let mut stops: Vec<Stop> = edges
            .iter()
            .enumerate()
            .map(|(index, edge)| Stop {
                offset: edge.offset,
                x: if right_to_left(index) { edge.right - origin } else { edge.left - origin },
            })
            .collect();
        // The caret after the last character of the row closes it, at the edge
        // that character is written from: the left for a script read to the
        // right, the right for one read to the left.
        if let Some((index, last)) = edges.iter().enumerate().max_by_key(|(_, edge)| edge.offset) {
            let edge = if right_to_left(index) { last.left } else { last.right };
            stops.push(Stop { offset: end.max(last.offset), x: edge - origin });
        }
        if stops.is_empty() {
            stops.push(Stop { offset: start, x: px(0.) });
        }
        stops.sort_by(|a, b| f32::from(a.x).total_cmp(&f32::from(b.x)));
        // A selection covers text, not carets: the cell of a glyph belongs to it
        // when the byte the glyph comes from does.
        let cells = edges.iter().map(|edge| (edge.offset, edge.left - origin, edge.right - origin)).collect();
        Self { start, end, width, stops, cells }
    }

    /// Whether the bytes of the row are drawn in the order they are written:
    /// the case where the text system's own answers are already right.
    fn is_left_to_right(&self) -> bool {
        let mut last = 0;
        for stop in &self.stops {
            if stop.offset < last {
                return false;
            }
            last = stop.offset;
        }
        true
    }

    /// The caret in front of `offset`: the one there, else the next one, else
    /// the last of the row. Every glyph offers a caret, so the exact match is
    /// the one asked for, whichever side of the row its column is on.
    fn stop(&self, offset: usize) -> Option<&Stop> {
        if let Some(stop) = self.stops.iter().find(|stop| stop.offset == offset) {
            return Some(stop);
        }
        if let Some(stop) = self.stops.iter().find(|stop| stop.offset >= offset) {
            return Some(stop);
        }
        if offset >= self.end { self.stops.last() } else { None }
    }

    fn index(&self, x: Pixels) -> usize {
        let mut best: Option<&Stop> = None;
        for stop in &self.stops {
            let distance = (f32::from(stop.x) - f32::from(x)).abs();
            let kept = best.map_or(f32::INFINITY, |kept| (f32::from(kept.x) - f32::from(x)).abs());
            if distance < kept {
                best = Some(stop);
            }
        }
        best.map_or(self.start, |stop| stop.offset)
    }

    /// The parts of `start..end` this row draws, left to right: one for text
    /// written one way, one for every run when the selection crosses a change of
    /// direction.
    fn rects(&self, start: usize, end: usize) -> Vec<(Pixels, Pixels)> {
        let mut rects: Vec<(Pixels, Pixels)> = Vec::new();
        for &(offset, left, right) in &self.cells {
            if offset < start || offset >= end {
                continue;
            }
            match rects.last_mut() {
                Some(last) if last.1 >= left => last.1 = last.1.max(right),
                _ => rects.push((left, right)),
            }
        }
        rects
    }
}

/// The carets of every row of a drawn line.
#[derive(Clone, Debug)]
pub(crate) struct Carets {
    rows: Vec<RowCarets>,
}

impl Carets {
    /// Builds the carets of the rows `(start, end, glyphs)` of a drawn line.
    pub(crate) fn of(rows: Vec<(usize, usize, Vec<Edge>)>) -> Self {
        let rows = rows.into_iter().map(|(start, end, edges)| RowCarets::of(start, end, &edges)).collect::<Vec<_>>();
        Self { rows }
    }

    /// Whether every row is drawn in the order it is written, so the fast paths
    /// of the text system can answer for it.
    pub(crate) fn is_left_to_right(&self) -> bool {
        self.rows.iter().all(RowCarets::is_left_to_right)
    }

    /// The row `offset` stands on: the caret in front of a row's end stands at
    /// the end of that row, the way the text system places it, not at the start
    /// of the row the byte opens.
    pub(crate) fn row_of(&self, offset: usize) -> usize {
        self.rows.partition_point(|row| row.end < offset).min(self.rows.len().saturating_sub(1))
    }

    /// The number of rows the line was drawn in.
    pub(crate) fn rows(&self) -> usize {
        self.rows.len()
    }

    pub(crate) fn row_width(&self, row: usize) -> Pixels {
        self.rows.get(row).map_or(px(0.), |row| row.width)
    }

    /// Where the caret in front of `offset` stands in its row, from its left.
    pub(crate) fn x(&self, offset: usize) -> Option<Pixels> {
        let row = self.rows.get(self.row_of(offset))?;
        row.stop(offset).map(|stop| stop.x)
    }

    /// The byte one column right (or left) of the caret in front of `offset` on
    /// `row`, as the eye finds it; `None` when the row has no such column.
    pub(crate) fn neighbour(&self, row: usize, offset: usize, right: bool) -> Option<usize> {
        let row = self.rows.get(row)?;
        // A boundary between two scripts holds one caret for each side: the
        // rightmost when the step goes right, the leftmost when it goes left.
        let mut candidates = row.stops.iter().enumerate().filter(|(_, stop)| stop.offset == offset);
        let (mut position, _) = candidates.next()?;
        for (at, stop) in candidates {
            let better = row.stops.get(position).is_none_or(|kept| {
                if right { f32::from(stop.x) > f32::from(kept.x) } else { f32::from(stop.x) < f32::from(kept.x) }
            });
            if better {
                position = at;
            }
        }
        let neighbour = if right { position + 1 } else { position.checked_sub(1)? };
        row.stops.get(neighbour).map(|stop| stop.offset)
    }

    /// The byte closest to `x` on `row`.
    pub(crate) fn index(&self, row: usize, x: Pixels) -> usize {
        self.rows.get(row).map_or(0, |row| row.index(x))
    }

    /// The parts of `start..end` that `row` draws, left to right: one for text
    /// written one way, two or more when the selection crosses a change of
    /// direction.
    pub(crate) fn rects(&self, row: usize, start: usize, end: usize) -> Vec<(Pixels, Pixels)> {
        self.rows.get(row).map_or_else(Vec::new, |row| row.rects(start, end))
    }
}
