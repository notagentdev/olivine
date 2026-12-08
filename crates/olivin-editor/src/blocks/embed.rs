//! An image or an embed, drawn as a link to its target until a task of its own
//! draws the picture.

use std::ops::Range;

use gpui::{AnyElement, Bounds, Context, Pixels, Point, WindowTextSystem};
use olivin_markdown::syntax::{Line, Span, SpanKind};

use super::{Answer, Click, Edit, Keys, Own, Painted, Space, Stage};
use crate::Editor;

use crate::display::Piece;

/// The piece that draws an image as the text of its target, if the span is one.
pub fn piece(span: &Span) -> Option<Piece> {
    match &span.kind {
        SpanKind::Image { target, .. } => Some(Piece { range: span.range.clone(), shown: Some(target.clone()) }),
        _ => None,
    }
}

// The ten places a later task plugs in: see the comment at the top of this
// module. Today a an image or an embed takes nothing and answers the default everywhere.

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
    fn an_image_becomes_the_text_of_its_target() {
        let syntax = syntax("![alt](p.png)");
        let image =
            syntax.spans.iter().find(|span| matches!(span.kind, SpanKind::Image { .. })).expect("an image span");
        let piece = piece(image).expect("a piece");
        assert_eq!(piece.shown.as_deref(), Some("p.png"));
        assert_eq!(piece.range, 0..13);
    }

    #[test]
    fn a_wiki_embed_becomes_the_text_of_its_target() {
        let syntax = syntax("![[f.png]]");
        let image =
            syntax.spans.iter().find(|span| matches!(span.kind, SpanKind::Image { .. })).expect("an image span");
        assert_eq!(piece(image).and_then(|piece| piece.shown).as_deref(), Some("f.png"));
    }

    #[test]
    fn a_link_is_not_an_image() {
        let syntax = syntax("[text](p.md)");
        let link = syntax.spans.first().expect("a span");
        assert!(piece(link).is_none());
    }
}
