//! A callout, drawn as a quote with its type hidden until a task of its own
//! gives it a title and a colour.

use std::ops::Range;

use gpui::{AnyElement, Bounds, Context, Pixels, Point, WindowTextSystem};
use olivin_markdown::syntax::{Line, Prefix, Span};

use super::{Answer, Click, Edit, Keys, Own, Painted, Space, Stage};
use crate::Editor;

/// Whether `span` is the `[!type]- ` of the callout a line starts.
pub fn marker(line: &Line, span: &Span) -> bool {
    line.prefix.iter().any(|prefix| match prefix {
        Prefix::Quote { marker, callout } => {
            callout.as_ref().is_some_and(|callout| callout.title) && marker.end == span.range.start
        }
        _ => false,
    })
}

// The ten places a later task plugs in: see the comment at the top of this
// module. Today a callout takes nothing and answers the default everywhere.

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

    fn marked(text: &str) -> bool {
        marked_at(text, 0)
    }

    fn marked_at(text: &str, index: usize) -> bool {
        let syntax = syntax(text);
        let line = syntax.lines.get(index).cloned().expect("a line");
        let spans = syntax.spans.get(line.spans.clone()).unwrap_or_default();
        spans.iter().any(|span| marker(&line, span))
    }

    #[test]
    fn the_type_of_a_callout_is_its_marker() {
        assert!(marked("> [!tip] A title"));
        assert!(marked("> [!NOTE]- folded"));
    }

    #[test]
    fn a_plain_quote_and_a_later_line_of_a_callout_have_no_marker() {
        assert!(!marked("> quoted"));
        assert!(!marked_at("> [!tip] A title\n> more text", 1), "only the first line carries the type");
    }
}
