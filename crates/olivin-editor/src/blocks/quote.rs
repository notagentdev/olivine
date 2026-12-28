//! A quote: a bar beside the text, the marker shown only while the caret is on
//! the line (rule 2).

use std::ops::Range;

use gpui::{AnyElement, Bounds, Context, Pixels, Point, WindowTextSystem, fill, point, px, size};
use olivin_markdown::syntax::{Line, LineKind, Prefix};

use super::list;
use super::{Answer, Caret, Click, Drawn, Edit, Keys, Own, Painted, Space, Stage};
use crate::Editor;
use crate::display::Piece;
use crate::inline::{Face, MarkdownRole, Tone};

/// How far the text of a level is pushed in from the bar before it.
pub const INDENT: Pixels = px(16.);
/// The width of a bar.
pub const BAR: f32 = 2.0;

pub(crate) fn paint_bars(line: &Line, painted: &mut Painted<'_>) {
    let mut x = painted.bounds.left();
    for prefix in &line.prefix {
        if matches!(prefix, Prefix::Quote { callout: None, .. }) {
            let bar = Bounds::new(point(x, painted.bounds.top()), size(px(BAR), painted.bounds.size.height));
            painted.window.paint_quad(fill(bar, painted.style.markdown.quote_border));
        }
        x += super::prefix_inset(prefix);
    }
}

/// Draws one level of a quote: a bar, the text pushed in, the marker hidden.
pub fn draw(drawn: &mut Drawn, marker: &Range<usize>, line: &Line, caret: &Caret<'_>, live: bool) {
    if !matches!(line.kind, LineKind::Fence | LineKind::Code) {
        drawn.faces.push((line.range.clone(), Face::tone(Tone::Markdown(MarkdownRole::Quote))));
    }
    drawn.faces.push((marker.clone(), Face::tone(Tone::Faint)));
    if live && !caret.touches(&line.range) {
        drawn.pieces.push(Piece { range: marker.clone(), shown: None });
    }
}

// The ten places a later task plugs in: see the comment at the top of this
// module. Today a quote takes nothing and answers the default everywhere.

/// What a line of this kind keeps between frames: the box of the task on it, as
/// a click left it.
#[derive(Default)]
pub struct State {
    ticked: list::Ticked,
}

/// What `enter`, `shift-enter`, `tab`, `shift-tab`, `backspace` and `delete` do
/// on a line of this kind: `enter` starts the next line of the quote.
pub fn keys(text: &str, line: &Line, _state: &mut State, offset: usize, selection: Option<&Range<usize>>) -> Keys {
    next_line(text, line, offset, selection)
}

/// The next line of a quote, for `enter`: it starts with the same markers, and
/// a line that is nothing but markers gives them up.
pub fn next_line(text: &str, line: &Line, offset: usize, selection: Option<&Range<usize>>) -> Keys {
    let mut content = line.range.start;
    for prefix in &line.prefix {
        if let Prefix::Quote { marker, .. } = prefix {
            content = content.max(marker.end);
        }
    }
    if content <= line.range.start {
        return Keys::default();
    }
    let enter = if text.get(content..line.range.end).is_none_or(|rest| rest.trim().is_empty()) {
        Edit::Replace { range: line.range.clone(), text: String::new(), select: line.range.start..line.range.start }
    } else if selection.is_none() && offset < content {
        list::line_above(line, "", offset)
    } else {
        let marker = text.get(line.range.start..content).unwrap_or_default();
        Edit::Insert(format!("\n{marker}"))
    };
    Keys { enter: Some(enter), ..Keys::default() }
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

/// What a line of this kind paints of its own, before or after its text: the
/// box of a task, which sits over the bar of the quote.
pub fn paint(line: &Line, state: &mut State, stage: Stage, painted: &mut Painted<'_>) {
    state.ticked.settle(line);
    list::paint_task(line, stage, painted);
}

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

/// What a click on a line of this kind does: a click on the box of a task ticks
/// it; everywhere else the editor handles it.
pub fn click(line: &Line, state: &mut State, click: &Click) -> Answer {
    state.ticked.click(line, click).unwrap_or_default()
}

/// The element a line of this kind draws over the editor, a menu: none.
pub fn element(_state: &mut State, _cx: &mut Context<Editor>) -> Option<AnyElement> {
    None
}

#[cfg(test)]
#[path = "quote_tests.rs"]
mod quote_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use olivin_markdown::syntax;

    fn drawn(text: &str, cursor: usize, live: bool) -> (Drawn, Line) {
        let syntax = syntax(text);
        let line = syntax.lines.first().cloned().expect("a line");
        let mut drawn = Drawn::default();
        if let Some(olivin_markdown::syntax::Prefix::Quote { marker, .. }) = line.prefix.first() {
            draw(&mut drawn, marker, &line, &Caret { cursor, selection: None, extra: &[] }, live);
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
