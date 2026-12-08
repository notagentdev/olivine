//! The text drawn for one line of the source, and the way back to the source.
//!
//! Live Preview leaves some of the Markdown source out and draws some of it as
//! other text, so the bytes shaped for a line are not the bytes of the line.
//! `Display` holds both and translates: every offset the editor uses (the caret,
//! a click, a selection, the IME) is an offset of the source, and every position
//! the text system gives is an offset of the drawn text.
//!
//! The mapping is not one to one, so two rules decide the lossy places: a drawn
//! offset at the place of a piece that was left out is the start of that piece,
//! and a drawn offset inside a replacing text is the nearer end of the piece.

use std::ops::Range;

/// A range of a source line drawn as other text: `shown` is drawn in its place,
/// `None` leaves it out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    /// The bytes of the source line the piece covers.
    pub range: Range<usize>,
    /// The text drawn in its place, or `None` for nothing at all.
    pub shown: Option<String>,
}

/// A piece placed in the drawn text.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Placed {
    source: Range<usize>,
    shown: Option<String>,
    shaped: Range<usize>,
    /// How much shorter the drawn text is than the source up to the end of this
    /// piece: the number every offset after it moves by.
    moved: isize,
}

/// The text drawn for one source line, and where each piece of it went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Display {
    source: String,
    text: String,
    placed: Vec<Placed>,
}

impl Display {
    /// `line` drawn with `pieces`, in any order. A piece outside the line is
    /// clipped to it, one that is empty after that or that overlaps the piece
    /// before it is dropped, and pieces are cut at character boundaries: an
    /// offset the caller got wrong never panics here.
    pub fn new(line: &str, mut pieces: Vec<Piece>) -> Self {
        pieces.sort_by_key(|piece| piece.range.start);
        let mut text = String::with_capacity(line.len());
        let mut placed = Vec::with_capacity(pieces.len());
        let mut copied = 0;
        let mut moved: isize = 0;
        for piece in pieces {
            let start = boundary(line, piece.range.start, true).max(copied);
            let end = boundary(line, piece.range.end, false);
            if start >= end {
                continue;
            }
            // Both are character boundaries of the line, and `end` is past `start`.
            if let Some(between) = line.get(copied..start) {
                text.push_str(between);
            }
            let shaped_start = text.len();
            if let Some(shown) = &piece.shown {
                text.push_str(shown);
            }
            let shaped_end = text.len();
            moved += shaped_end as isize - shaped_start as isize - (end as isize - start as isize);
            placed.push(Placed { source: start..end, shown: piece.shown, shaped: shaped_start..shaped_end, moved });
            copied = end;
        }
        if let Some(rest) = line.get(copied..) {
            text.push_str(rest);
        }
        Self { source: line.to_string(), text, placed }
    }

    /// The text to shape.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The source line this was drawn from.
    pub fn line(&self) -> &str {
        &self.source
    }

    /// Whether this is `line` drawn with exactly `pieces`, as given to `new`:
    /// what a shaped line is kept for between frames.
    pub fn drawn_from(&self, line: &str, pieces: &[Piece]) -> bool {
        // An empty piece draws nothing, so it is not built: both sides count the
        // pieces that are drawn.
        let drawn: Vec<&Piece> = pieces.iter().filter(|piece| !piece.range.is_empty()).collect();
        self.source == line
            && self.placed.len() == drawn.len()
            && self
                .placed
                .iter()
                .zip(drawn)
                .all(|(placed, piece)| placed.source == piece.range && placed.shown == piece.shown)
    }

    /// Where the source offset `offset` is drawn.
    pub fn to_display(&self, offset: usize) -> usize {
        let offset = offset.min(self.source.len());
        // The pieces are sorted, so the one before an offset is found by bisecting
        // its start, and the pieces before it all moved the rest by the same amount.
        let after = self.placed.partition_point(|placed| placed.source.start < offset);
        let moved = match after.checked_sub(1).and_then(|index| self.placed.get(index)) {
            Some(placed) if offset < placed.source.end => return placed.shaped.start,
            Some(placed) => placed.moved,
            None => 0,
        };
        offset.saturating_add_signed(moved).min(self.text.len())
    }

    /// The source offset drawn at `offset`.
    pub fn to_source(&self, offset: usize) -> usize {
        let offset = offset.min(self.text.len());
        let after = self.placed.partition_point(|placed| placed.shaped.start < offset);
        let moved = match after.checked_sub(1).and_then(|index| self.placed.get(index)) {
            Some(placed) if offset < placed.shaped.end => {
                let head = offset - placed.shaped.start;
                let tail = placed.shaped.end - offset;
                return if head <= tail { placed.source.start } else { placed.source.end };
            }
            Some(placed) => -placed.moved,
            None => 0,
        };
        offset.saturating_add_signed(moved).min(self.source.len())
    }

    /// [`to_display`], one piece at a time; kept to check the bisection against.
    #[cfg(test)]
    fn to_display_steps(&self, offset: usize) -> usize {
        let offset = offset.min(self.source.len());
        let mut moved: isize = 0;
        for placed in &self.placed {
            if offset <= placed.source.start {
                break;
            }
            if offset < placed.source.end {
                return placed.shaped.start;
            }
            moved += placed.shaped.len() as isize - placed.source.len() as isize;
        }
        offset.saturating_add_signed(moved).min(self.text.len())
    }

    /// [`to_source`], one piece at a time; kept to check the bisection against.
    #[cfg(test)]
    fn to_source_steps(&self, offset: usize) -> usize {
        let offset = offset.min(self.text.len());
        let mut moved: isize = 0;
        for placed in &self.placed {
            if offset <= placed.shaped.start {
                break;
            }
            if offset < placed.shaped.end {
                let head = offset - placed.shaped.start;
                let tail = placed.shaped.end - offset;
                return if head <= tail { placed.source.start } else { placed.source.end };
            }
            moved += placed.source.len() as isize - placed.shaped.len() as isize;
        }
        offset.saturating_add_signed(moved).min(self.source.len())
    }

    /// Where the source range `range` is drawn, or `None` when nothing of it is
    /// drawn: a style run that was left out entirely.
    pub fn range(&self, range: Range<usize>) -> Option<Range<usize>> {
        let start = self.to_display(range.start);
        let end = self.to_display(range.end.max(range.start));
        (start < end).then_some(start..end)
    }
}

/// `offset`, moved to the character boundary of `text` before it or, with `up`,
/// after it.
fn boundary(text: &str, offset: usize, up: bool) -> usize {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset = if up { offset + 1 } else { offset - 1 };
    }
    offset
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::ops::RangeInclusive;

    use crate::random::Lcg;

    /// One of the lines the editor draws, with the pieces Live Preview would
    /// leave out of it.
    fn sample_lines() -> Vec<(&'static str, Vec<Piece>)> {
        vec![
            ("", Vec::new()),
            ("a", vec![hide(0..1)]),
            ("some **bold** and `code` text", vec![hide(5..7), hide(11..13), hide(18..19), hide(23..24)]),
            ("a[^1] b &amp; ![alt](p.png)", vec![replace(1..5, "[1]"), replace(7..12, "&"), hide(13..14)]),
            ("日本 **語** 語", vec![hide(0..3), replace(4..13, "word")]),
            ("abcdef", vec![hide(2..4), hide(0..2), replace(2..3, ""), hide(10..20), hide(1..1)]),
            ("**a****b**", vec![hide(0..2), hide(3..9), hide(4..6)]),
            ("a **bold** z", vec![hide(0..2), replace(3..9, "**bold**"), hide(9..11)]),
        ]
    }

    /// Every offset of both texts, drawn and read back; kept to check the
    /// bisection against the one-piece-at-a-time walk it replaced.
    fn every_offset_matches_the_steps(display: &Display) {
        for offset in 0..=display.line().len() + 2 {
            assert_eq!(display.to_display(offset), display.to_display_steps(offset), "{offset} source");
        }
        for offset in 0..=display.text().len() + 2 {
            assert_eq!(display.to_source(offset), display.to_source_steps(offset), "{offset} drawn");
        }
    }

    fn piece_of(rng: &mut Lcg, len: usize) -> Piece {
        let start = rng.below(len + 3);
        let end = start + rng.below(len + 3 - start);
        let shown = match rng.below(3) {
            0 => Some(String::new()),
            1 => Some("xy".to_string()),
            _ => None,
        };
        Piece { range: start..end, shown }
    }

    #[test]
    fn every_offset_of_a_sample_line_is_mapped_as_the_steps_mapped_it() {
        for (line, pieces) in sample_lines() {
            let display = Display::new(line, pieces);
            every_offset_matches_the_steps(&display);
        }
    }

    #[test]
    fn every_offset_of_generated_lines_is_mapped_as_the_steps_mapped_it() {
        let mut rng = Lcg::new(0x5A17_2C3D);
        let alphabet = ['a', 'b', 'c', '*', '`', ' ', '日', '本'];
        for _ in 0..5000 {
            let mut line = String::new();
            for _ in 0..rng.below(60) {
                if let Some(character) = alphabet.get(rng.below(alphabet.len())) {
                    line.push(*character);
                }
            }
            let mut pieces = Vec::new();
            for _ in 0..rng.below(6) {
                pieces.push(piece_of(&mut rng, line.len()));
            }
            let display = Display::new(&line, pieces.clone());
            every_offset_matches_the_steps(&display);
            assert_eq!(display.text(), display.clone().text(), "the drawn text is stable");
            for offset in 0..=line.len() {
                assert!(display.to_display(offset) <= display.text().len(), "{offset} of {line:?}");
            }
            for offset in 0..=display.text().len() {
                assert!(display.to_source(offset) <= line.len(), "{offset} of {line:?}");
            }
        }
    }

    fn hide(range: Range<usize>) -> Piece {
        Piece { range, shown: None }
    }

    fn replace(range: Range<usize>, shown: &str) -> Piece {
        Piece { range, shown: Some(shown.to_string()) }
    }

    /// Every offset comes back as itself when nothing is drawn differently.
    fn identity(display: &Display, length: usize) {
        for offset in 0..=length {
            assert_eq!(display.to_display(offset), offset, "{offset} source → drawn");
            assert_eq!(display.to_source(offset), offset, "{offset} drawn → source");
        }
    }

    fn drawn(display: &Display, offsets: RangeInclusive<usize>) -> Vec<usize> {
        offsets.map(|offset| display.to_display(offset)).collect()
    }

    fn source(display: &Display, offsets: RangeInclusive<usize>) -> Vec<usize> {
        offsets.map(|offset| display.to_source(offset)).collect()
    }

    #[test]
    fn a_line_without_pieces_is_drawn_as_it_is() {
        let display = Display::new("plain line", Vec::new());
        assert_eq!(display.text(), "plain line");
        assert_eq!(display.line(), "plain line");
        identity(&display, "plain line".len());
        assert!(display.drawn_from("plain line", &[]), "nothing to draw differently");
        assert!(!display.drawn_from("other line", &[]), "the line changed");
        assert!(!display.drawn_from("plain line", &[hide(0..1)]), "the pieces changed");
    }

    #[test]
    fn a_piece_at_the_start_pulls_the_rest_left() {
        let display = Display::new("~~struck", vec![hide(0..2)]);
        assert_eq!(display.text(), "struck");
        assert_eq!(display.to_display(0), 0);
        assert_eq!(display.to_display(2), 0, "a piece left out collapses to where it was");
        assert_eq!(display.to_display(3), 1);
        assert_eq!(display.to_display(8), 6);
        assert_eq!(display.to_source(0), 0);
        assert_eq!(display.to_source(6), 8, "the end of the line");
    }

    #[test]
    fn a_piece_in_the_middle() {
        let display = Display::new("abcdef", vec![hide(2..4)]);
        assert_eq!(display.text(), "abef");
        assert_eq!(drawn(&display, 0..=6), [0, 1, 2, 2, 2, 3, 4]);
        assert_eq!(source(&display, 0..=4), [0, 1, 2, 5, 6]);
    }

    #[test]
    fn a_piece_at_the_end() {
        let display = Display::new("struck ~~out", vec![hide(7..9)]);
        assert_eq!(display.text(), "struck out");
        assert_eq!(display.to_display(7), 7);
        assert_eq!(display.to_display(12), 10, "the end of the line, drawn short");
        assert_eq!(display.to_source(7), 7);
    }

    #[test]
    fn two_pieces_side_by_side() {
        let display = Display::new("a**b**c", vec![hide(1..3), hide(4..6)]);
        assert_eq!(display.text(), "abc");
        assert_eq!(display.to_display(1), 1);
        assert_eq!(display.to_display(3), 1, "the marks before `b` are gone");
        assert_eq!(display.to_display(4), 2, "`b` is drawn second");
        assert_eq!(display.to_display(6), 2);
        assert_eq!(display.to_source(2), 4);
        assert_eq!(display.to_source(3), 7, "the end of the line");

        // Two pieces that touch each other hide one run of the line.
        let display = Display::new("abcde", vec![hide(1..2), hide(2..3)]);
        assert_eq!(display.text(), "ade");
        assert_eq!(display.to_source(1), 1, "the collapse of both pieces");
        assert_eq!(display.to_source(2), 4);
    }

    #[test]
    fn a_shorter_replacement_maps_both_of_its_ends() {
        let display = Display::new("hello **bold** world", vec![replace(6..14, "bold")]);
        assert_eq!(display.text(), "hello bold world");
        assert_eq!(display.to_display(6), 6, "the start of the piece is where it starts");
        assert_eq!(display.to_display(14), 10, "and its end where it ends");
        assert_eq!(display.to_source(6), 6);
        assert_eq!(display.to_source(10), 14);
        // Inside the shorter text, the nearer end of the piece wins.
        assert_eq!(display.to_source(7), 6, "nearer the start");
        assert_eq!(display.to_source(9), 14, "nearer the end");
        assert_eq!(display.to_source(8), 6, "halfway is the start");
    }

    #[test]
    fn a_longer_replacement_maps_both_of_its_ends() {
        let display = Display::new("a`x`b", vec![replace(1..4, "code")]);
        assert_eq!(display.text(), "acodeb");
        assert_eq!(display.to_display(1), 1);
        assert_eq!(display.to_display(4), 5);
        assert_eq!(display.to_source(1), 1);
        assert_eq!(display.to_source(5), 4);
        assert_eq!(display.to_source(3), 1, "nearer the start");
        assert_eq!(display.to_source(4), 4, "nearer the end");
    }

    #[test]
    fn every_offset_of_a_sample_line_goes_both_ways() {
        let line = "some **bold** and `code` text";
        let pieces = vec![hide(5..7), hide(11..13), hide(18..19), hide(23..24)];
        let display = Display::new(line, pieces.clone());
        assert_eq!(display.text(), "some bold and code text");
        for offset in 0..=line.len() {
            let drawn = display.to_display(offset);
            assert!(drawn <= display.text().len(), "{offset} is drawn inside the text");
            // A source offset inside or at the end of a piece left out has no
            // drawn offset of its own: it collapses into the place of the piece.
            let collapse = pieces.iter().any(|piece| piece.range.start < offset && offset <= piece.range.end);
            if !collapse {
                assert_eq!(display.to_source(drawn), offset, "{offset} → {drawn}");
            }
        }
        // And every drawn offset is drawn where it means to be.
        for offset in 0..=display.text().len() {
            let source = display.to_source(offset);
            assert!(source <= line.len(), "{offset} → {source} is inside the line");
            assert_eq!(display.to_display(source), offset, "{offset} → {source} → drawn");
        }
    }

    #[test]
    fn a_style_run_that_loses_its_start_middle_or_end() {
        // The line hides 3..7; a run of the source is mapped through it.
        let display = Display::new("abcdefgh", vec![hide(3..7)]);
        assert_eq!(display.text(), "abch");
        assert_eq!(display.range(3..7), None, "a run that is left out entirely");
        assert_eq!(display.range(1..5), Some(1..3), "a run that loses its end");
        assert_eq!(display.range(5..8), Some(3..4), "a run that loses its start");
        assert_eq!(display.range(0..8), Some(0..4), "a run that loses its middle");
        assert_eq!(display.range(2..3), Some(2..3), "a run that keeps all of itself");
        assert_eq!(display.range(3..3), None, "an empty run");
    }

    #[test]
    fn wide_characters_are_cut_at_their_own_boundaries() {
        // `日本` is bytes 0..6: a piece that starts inside the first character
        // begins after it, and one that ends inside the second stops before it.
        let line = "日本語";
        let display = Display::new(line, vec![hide(1..6)]);
        assert_eq!(display.text(), "日語");
        assert_eq!(display.to_display(3), 3);
        assert_eq!(display.to_display(6), 3);
        assert_eq!(display.to_source(3), 3);

        // A piece wholly inside one character is dropped, not cut into it.
        let display = Display::new(line, vec![hide(1..2)]);
        assert_eq!(display.text(), line);
        identity(&display, line.len());

        // A replacement of a whole character by another works like any other.
        let display = Display::new(line, vec![replace(0..3, "に")]);
        assert_eq!(display.text(), "に本語");
        assert_eq!(display.to_display(3), 3);
        assert_eq!(display.to_source(3), 3);
    }

    #[test]
    fn pieces_out_of_order_overlapping_or_outside_the_line() {
        // Out of order and past the end: sorted, and the piece past the end is dropped.
        let line = "abcdefghij";
        let display = Display::new(line, vec![hide(6..8), hide(0..2), hide(20..30)]);
        assert_eq!(display.text(), "cdefij");
        assert_eq!(drawn(&display, 0..=2), [0, 0, 0]);
        assert_eq!(display.to_display(6), 4);
        assert_eq!(display.to_display(10), 6);
        assert_eq!(display.to_source(4), 6);
        assert_eq!(display.to_source(6), 10);

        // A piece that overlaps the one before it is trimmed to what is left.
        let display = Display::new(line, vec![hide(0..2), hide(1..4)]);
        assert_eq!(display.text(), "efghij");

        // A replacement and a piece left out, the wrong way round.
        let display = Display::new("abcdef", vec![hide(4..6), replace(0..1, "xy")]);
        assert_eq!(display.text(), "xybcd");
        assert_eq!(display.to_display(1), 2);
        assert_eq!(display.to_display(4), 5);
        assert_eq!(display.to_display(6), 5);
        assert_eq!(display.to_source(2), 1);
        assert_eq!(display.to_source(5), 4);

        // Every offset past the end is the end.
        assert_eq!(display.to_display(100), 5);
        assert_eq!(display.to_source(100), 4);
    }
}
