//! A code block, front matter and a math block: monospace on the surface colour
//! of the block, its edges drawn as empty strips (rule 3).

use std::ops::Range;

use gpui::{AnyElement, Bounds, Context, Pixels, Point, WindowTextSystem, px};
use olivin_markdown::syntax::{Line, LineKind, SpanKind, Syntax};

use super::{Answer, Click, Drawn, Edit, Keys, Own, Painted, Space, Stage};
use crate::Editor;
use crate::inline::{Face, Tone};

/// Space kept free inside the block, at its left.
pub const INSET: Pixels = px(12.);

/// Draws one line of a block: monospace, in the colour of its kind, and the
/// language of a fence as its label.
pub fn draw(drawn: &mut Drawn, syntax: &Syntax, line: &Line, text: &str) {
    let tone = match line.kind {
        LineKind::Fence => Tone::Faint,
        LineKind::FrontMatter | LineKind::FrontMatterEdge | LineKind::Math | LineKind::MathEdge => Tone::Muted,
        _ => Tone::Body,
    };
    drawn.faces.push((line.range.clone(), Face::mono(tone)));
    drawn.label = label(syntax, line, text);
}

/// The language a fence names, as the `Info` span of its line: text before it
/// is the fence itself.
fn label(syntax: &Syntax, line: &Line, text: &str) -> Option<String> {
    let spans = syntax.spans.get(line.spans.clone())?;
    for span in spans {
        if !matches!(span.kind, SpanKind::Info) {
            continue;
        }
        let start = span.range.start.checked_sub(line.range.start)?;
        let end = span.range.end.checked_sub(line.range.start)?;
        return text.get(start..end).map(str::to_string);
    }
    None
}

// The ten places a later task plugs in: see the comment at the top of this
// module. Today a code block takes nothing and answers the default everywhere.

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

    fn drawn(text: &str, index: usize) -> Drawn {
        let syntax = syntax(text);
        let line = syntax.lines.get(index).cloned().expect("a line");
        let mut drawn = Drawn::default();
        draw(&mut drawn, &syntax, &line, text.split('\n').nth(index).unwrap_or_default());
        drawn
    }

    #[test]
    fn a_line_of_code_is_monospace_body_text() {
        let drawn = drawn("```\nlet x = 1;\n```", 1);
        assert!(drawn.faces.iter().any(|(_, face)| face.mono && face.tone == Tone::Body));
        assert!(drawn.label.is_none(), "only the fence names a language");
    }

    #[test]
    fn a_fence_is_faint_and_names_its_language() {
        let drawn = drawn("```rust\ncode\n```", 0);
        assert!(drawn.faces.iter().any(|(_, face)| face.mono && face.tone == Tone::Faint));
        assert_eq!(drawn.label.as_deref(), Some("rust"));
    }

    #[test]
    fn front_matter_and_math_are_muted() {
        let front = drawn("---\ntitle: A\n---", 1);
        assert!(front.faces.iter().any(|(_, face)| face.mono && face.tone == Tone::Muted));
        let edge = drawn("---\ntitle: A\n---", 0);
        assert!(edge.faces.iter().any(|(_, face)| face.mono && face.tone == Tone::Muted));

        let math = drawn("$$\nx = 1\n$$", 1);
        assert!(math.faces.iter().any(|(_, face)| face.mono && face.tone == Tone::Muted));
        let maths = drawn("$$\nx = 1\n$$", 0);
        assert!(maths.faces.iter().any(|(_, face)| face.mono && face.tone == Tone::Muted));
    }
}
