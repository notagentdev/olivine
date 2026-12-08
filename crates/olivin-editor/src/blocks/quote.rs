//! A quote: a bar beside the text, the marker shown only while the caret is on
//! the line (rule 2).

use std::ops::Range;

use gpui::{Pixels, px};
use olivin_markdown::syntax::Line;

use super::{Caret, Drawn, Edit, Keys, Own};
use crate::display::Piece;
use crate::inline::{Face, Tone};

/// How far the text of a level is pushed in from the bar before it.
pub const INDENT: Pixels = px(16.);
/// The width of a bar.
pub const BAR: f32 = 2.0;

/// Draws one level of a quote: a bar, the text pushed in, the marker hidden.
pub fn draw(drawn: &mut Drawn, marker: &Range<usize>, line: &Line, caret: &Caret<'_>, live: bool) {
    drawn.faces.push((line.range.clone(), Face::tone(Tone::Muted)));
    drawn.faces.push((marker.clone(), Face::tone(Tone::Faint)));
    if live && !caret.touches(&line.range) {
        drawn.pieces.push(Piece { range: marker.clone(), shown: None });
    }
}

// The three points a later task plugs in (see the comment at the top of this
// module): today a quote takes no key, no right click and no space of its own.

/// What `enter`, `tab` and `shift-tab` do on a line of this kind: the
/// editor's own, on every line.
pub fn keys(_line: &Line) -> Keys {
    Keys::default()
}

/// The edit a right click on a line of this kind makes: none, the editor
/// handles the click.
pub fn right_click(_line: &Line, _offset: usize) -> Option<Edit> {
    None
}

/// What a line of this kind draws of its own: nothing, the text is the line.
pub fn own(_line: &Line) -> Option<Own> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use olivin_markdown::syntax;

    fn drawn(text: &str, cursor: usize, live: bool) -> (Drawn, Line) {
        let syntax = syntax(text);
        let line = syntax.lines.first().cloned().expect("a line");
        let mut drawn = Drawn::default();
        if let Some(olivin_markdown::syntax::Prefix::Quote { marker, .. }) = line.prefix.first() {
            draw(&mut drawn, marker, &line, &Caret { cursor, selection: None }, live);
        }
        (drawn, line)
    }

    #[test]
    fn the_marker_of_a_quote_is_hidden_away_from_the_line() {
        let (drawn, line) = drawn("> quoted\nnext", 11, true);
        assert_eq!(drawn.bars, 0, "the bar is counted by the block, not here");
        assert!(drawn.pieces.iter().any(|piece| piece.range == (0..2)), "{:?}", drawn.pieces);
        assert!(drawn.faces.iter().any(|(range, face)| range == &line.range && face.tone == Tone::Muted));
        assert!(drawn.faces.iter().any(|(range, face)| range == &(0..2) && face.tone == Tone::Faint));
    }

    #[test]
    fn the_marker_shows_while_the_caret_is_on_the_line() {
        let (drawn, _) = drawn("> quoted\nnext", 4, true);
        assert!(drawn.pieces.is_empty(), "{:?}", drawn.pieces);
    }

    #[test]
    fn source_mode_hides_nothing() {
        let (drawn, _) = drawn("> quoted", 0, false);
        assert!(drawn.pieces.is_empty());
        assert!(drawn.faces.iter().any(|(_, face)| face.tone == Tone::Muted), "the colour stays");
    }
}
