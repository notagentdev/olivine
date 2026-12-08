//! A table, drawn as its source lines until a task of its own draws cells. The
//! inline elements of a cell are styled like any other span.

use olivin_markdown::syntax::Line;

use super::{Drawn, Edit, Keys, Own};

/// Draws a line of a table: as it is written, so nothing to add to the line.
pub fn draw(_: &mut Drawn) {}

// The three points a later task plugs in (see the comment at the top of this
// module): today a table takes no key, no right click and no space of its own.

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

    #[test]
    fn a_table_line_adds_nothing_of_its_own() {
        let syntax = syntax("| a | b |\n| - | - |\n| 1 | 2 |");
        for index in 0..3 {
            let line = syntax.lines.get(index).cloned().expect("a line");
            let mut drawn = Drawn::default();
            draw(&mut drawn);
            assert!(drawn.pieces.is_empty());
            assert!(drawn.patches.is_empty());
            assert!(line.kind != olivin_markdown::syntax::LineKind::Blank);
        }
    }
}
