//! A rule: a line across the column while the caret is away from it, its
//! characters while the caret is on it (rule 2).

use std::ops::Range;

use gpui::{AnyElement, Bounds, Context, Pixels, Point, WindowTextSystem};
use olivin_markdown::syntax::Line;

use super::{Answer, Caret, Click, Drawn, Edit, Keys, Own, Painted, Patch, Space, Stage};
use crate::Editor;
use crate::display::Piece;

/// Draws a rule as the line across the column, unless its characters show.
pub fn draw(drawn: &mut Drawn, line: &Line, caret: &Caret<'_>) {
    if caret.touches(&line.range) {
        return;
    }
    drawn.pieces.push(Piece { range: line.range.clone(), shown: None });
    drawn.patches.push((line.range.clone(), Patch::Rule));
}

// The ten places a later task plugs in: see the comment at the top of this
// module. Today a rule takes nothing and answers the default everywhere.

/// What a line of this kind keeps between frames: nothing yet.
#[derive(Default)]
pub struct State;

/// What `enter`, `shift-enter`, `tab`, `shift-tab`, `backspace` and `delete` do
/// on a line of this kind: the editor's own, on every key.
pub fn keys(_line: &Line, _state: &mut State, _selection: Option<&Range<usize>>) -> Keys {
    Keys::default()
}

/// What typed or pasted text does in place of the selection: the editor's own,
/// on every character.
pub fn typed(_line: &Line, _state: &mut State, _text: &str, _selection: Range<usize>) -> Option<Edit> {
    None
}

/// Where the caret may go, from `from` to `to`, after a move that changes no
/// text: `to`, every move allowed.
pub fn allowed(_line: &Line, _state: &mut State, _from: usize, _to: usize) -> Option<usize> {
    None
}

/// What a line of this kind draws of its own, below its text or instead of it:
/// nothing, the text is the line.
pub fn own(_line: &Line, _state: &mut State, _space: &Space<'_>, _text_system: &WindowTextSystem) -> Option<Own> {
    None
}

/// What a line of this kind paints of its own, before or after its text:
/// nothing.
pub fn paint(_line: &Line, _state: &mut State, _stage: Stage, _painted: &mut Painted<'_>) {}

/// Where the caret for `offset` is on a line of this kind: the layout's own
/// answer, since the line is drawn as its text.
pub fn caret(_line: &Line, _state: &mut State, _space: &Space<'_>, _offset: usize) -> Option<Point<Pixels>> {
    None
}

/// The offset at `point` on a line of this kind: the layout's own answer.
pub fn offset_at(_line: &Line, _state: &mut State, _space: &Space<'_>, _point: Point<Pixels>) -> Option<usize> {
    None
}

/// The rectangles of a selected range of a line of this kind: the layout's own
/// answer.
pub fn rects(
    _line: &Line,
    _state: &mut State,
    _space: &Space<'_>,
    _range: &Range<usize>,
) -> Option<Vec<Bounds<Pixels>>> {
    None
}

/// What a click on a line of this kind does: pass, the editor handles it.
pub fn click(_line: &Line, _state: &mut State, _click: &Click) -> Answer {
    Answer::Pass
}

/// The element a line of this kind draws over the editor, a menu: none.
pub fn element(_state: &mut State, _cx: &mut Context<Editor>) -> Option<AnyElement> {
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
        draw(&mut drawn, &line, &Caret { cursor, selection: None, extra: &[] });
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
