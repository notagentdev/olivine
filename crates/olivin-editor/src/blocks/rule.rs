//! A rule: a line across the column while the caret is away from it, its
//! characters while the caret is on it (rule 2).

use olivin_markdown::syntax::Line;

use super::{Caret, Drawn, Edit, Keys, Own, Patch};
use crate::display::Piece;

/// Draws a rule as the line across the column, unless its characters show.
pub fn draw(drawn: &mut Drawn, line: &Line, caret: &Caret<'_>) {
    if caret.touches(&line.range) {
        return;
    }
    drawn.pieces.push(Piece { range: line.range.clone(), shown: None });
    drawn.patches.push((line.range.clone(), Patch::Rule));
}

// The three points a later task plugs in (see the comment at the top of this
// module): today a rule takes no key, no right click and no space of its own.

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
    use olivin_markdown::syntax::syntax;

    fn drawn(text: &str, cursor: usize) -> Drawn {
        let syntax = syntax(text);
        let line = syntax.lines.get(1).cloned().expect("a line");
        let mut drawn = Drawn::default();
        draw(&mut drawn, &line, &Caret { cursor, selection: None });
        drawn
    }

    #[test]
    fn away_from_the_caret_a_rule_is_a_line() {
        let drawn = drawn("a\n---\nb", 0);
        assert!(drawn.pieces.iter().any(|piece| piece.range == (2..5)));
        assert!(drawn.patches.iter().any(|(_, patch)| *patch == Patch::Rule));
    }

    #[test]
    fn on_the_line_the_rule_shows_its_characters() {
        let drawn = drawn("a\n---\nb", 3);
        assert!(drawn.pieces.is_empty());
        assert!(drawn.patches.is_empty());
    }
}
