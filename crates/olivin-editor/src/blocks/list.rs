//! A list: the marker of an item is never hidden (rule 4). A bullet is drawn as
//! a dot, a number and a task box as the characters typed, and each level is
//! pushed in further so that the text of an item wraps under its own text.

use std::ops::Range;

use gpui::{AnyElement, Bounds, Context, Pixels, Point, WindowTextSystem, px};
use olivin_markdown::syntax::{Line, Task};

use super::{Answer, Caret, Click, Drawn, Edit, Keys, Own, Painted, Space, Stage};
use crate::Editor;
use crate::display::Piece;
use crate::inline::{Face, Tone};

/// How far the text of a level is pushed in.
pub const INDENT: Pixels = px(24.);
/// The diameter of a bullet.
pub const DOT: f32 = 5.0;

/// Draws one level of a list item: a bullet as a dot, a number as typed.
pub fn item(
    drawn: &mut Drawn,
    marker: &Range<usize>,
    number: Option<u64>,
    task: Option<&Task>,
    left: Pixels,
    caret: &Caret<'_>,
    live: bool,
) {
    if marker.is_empty() {
        // A continuation line has no marker of its own: the level is counted by the block.
        return;
    }
    drawn.faces.push((marker.clone(), Face::tone(Tone::Faint)));
    if !live {
        return;
    }
    // A number stays as typed, a task box is drawn as its characters, and the
    // source shows while the caret is in the marker.
    if number.is_some() || task.is_some() || caret.touches(marker) {
        return;
    }
    drawn.pieces.push(Piece { range: marker.clone(), shown: None });
    drawn.dots.push(left + px(4.));
}

/// Draws the marker of a footnote definition: its label as a number, `1.`.
pub fn footnote(drawn: &mut Drawn, marker: &Range<usize>, text: &str, line: &Line, caret: &Caret<'_>, live: bool) {
    drawn.faces.push((marker.clone(), Face::tone(Tone::Faint)));
    if !live || caret.touches(&line.range) {
        return;
    }
    let Some(label) = label(marker, text, line.range.start) else {
        return;
    };
    let shown = format!("{label}. ");
    drawn.pieces.push(Piece { range: marker.clone(), shown: Some(shown) });
}

/// The label of a `[^label]: ` marker, without its brackets and colon.
fn label<'a>(marker: &Range<usize>, text: &'a str, base: usize) -> Option<&'a str> {
    let start = marker.start.checked_sub(base)?;
    let end = marker.end.checked_sub(base)?;
    let marker = text.get(start..end)?.strip_prefix("[^")?;
    let (label, _) = marker.split_once("]:")?;
    Some(label)
}

// The ten places a later task plugs in: see the comment at the top of this
// module. Today a list item or a footnote takes nothing and answers the default everywhere.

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

    fn first(text: &str) -> Line {
        let syntax = syntax(text);
        syntax.lines.first().cloned().expect("a line")
    }

    fn item_at(text: &str, cursor: usize, live: bool) -> Drawn {
        let line = first(text);
        let mut drawn = Drawn::default();
        for prefix in &line.prefix {
            if let olivin_markdown::syntax::Prefix::Item { marker, number, task } = prefix {
                item(&mut drawn, marker, *number, task.as_ref(), px(0.), &Caret { cursor, selection: None }, live);
            }
        }
        drawn
    }

    #[test]
    fn a_bullet_is_a_dot_in_place_of_the_marker() {
        let drawn = item_at("- item", 3, true);
        assert_eq!(drawn.dots, vec![px(4.)]);
        assert_eq!(drawn.pieces.len(), 1, "the `- ` is not drawn");
    }

    #[test]
    fn a_number_is_drawn_as_typed() {
        let drawn = item_at("10. item", 6, true);
        assert!(drawn.dots.is_empty());
        assert!(drawn.pieces.is_empty());
        assert!(drawn.faces.iter().any(|(_, face)| face.tone == Tone::Faint));
    }

    #[test]
    fn a_task_box_is_drawn_as_its_characters() {
        let drawn = item_at("- [ ] open", 6, true);
        assert!(drawn.dots.is_empty());
        assert!(drawn.pieces.is_empty());
    }

    #[test]
    fn the_caret_in_the_marker_shows_the_source() {
        let drawn = item_at("- item", 1, true);
        assert!(drawn.pieces.is_empty());
        assert!(drawn.dots.is_empty(), "no dot beside the source either");
    }

    #[test]
    fn a_continuation_line_draws_no_marker() {
        let mut drawn = Drawn::default();
        // The marker of a continuation line is empty: nothing is drawn for it.
        item(&mut drawn, &(6..6), None, None, px(0.), &Caret { cursor: 7, selection: None }, true);
        assert!(drawn.pieces.is_empty());
        assert!(drawn.dots.is_empty());
        assert!(drawn.faces.is_empty());
    }

    #[test]
    fn a_footnote_marker_becomes_its_number() {
        let line = first("[^note]: the text");
        let mut drawn = Drawn::default();
        for prefix in &line.prefix {
            if let olivin_markdown::syntax::Prefix::Footnote { marker } = prefix {
                footnote(&mut drawn, marker, "[^note]: the text", &line, &Caret { cursor: 20, selection: None }, true);
            }
        }
        let piece = drawn.pieces.first().expect("a piece");
        assert_eq!(piece.shown.as_deref(), Some("note. "));
    }

    #[test]
    fn the_caret_on_the_definition_line_shows_its_source() {
        let line = first("[^note]: the text");
        let mut drawn = Drawn::default();
        for prefix in &line.prefix {
            if let olivin_markdown::syntax::Prefix::Footnote { marker } = prefix {
                footnote(&mut drawn, marker, "[^note]: the text", &line, &Caret { cursor: 2, selection: None }, true);
            }
        }
        assert!(drawn.pieces.is_empty());
    }
}
