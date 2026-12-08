//! A table, drawn as its source lines until a task of its own draws cells. The
//! inline elements of a cell are styled like any other span.

use std::ops::Range;

use gpui::{AnyElement, Bounds, Context, Pixels, Point, WindowTextSystem};
use olivin_markdown::syntax::Line;

use super::{Answer, Click, Drawn, Edit, Keys, Own, Painted, Space, Stage};
use crate::Editor;

/// Draws a line of a table: as it is written, so nothing to add to the line.
pub fn draw(_: &mut Drawn) {}

// The ten places a later task plugs in: see the comment at the top of this
// module. Today a table takes nothing and answers the default everywhere.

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
