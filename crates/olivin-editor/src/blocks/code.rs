//! A code block, front matter and a math block: monospace on the surface colour
//! of the block, its edges drawn as empty strips (rule 3).

use std::ops::Range;

use gpui::{AnyElement, Bounds, Context, Pixels, Point, WindowTextSystem, fill, point, px, size};
use olivin_markdown::syntax::{Line, LineKind, Prefix, SpanKind, Syntax};

use super::{Answer, Click, Drawn, Edit, Keys, Own, Painted, Space, Stage, container_inset, room};
use crate::Editor;
use crate::inline::{Face, MarkdownRole, Tone};

/// Space kept free inside the block, at its left.
pub const INSET: Pixels = px(12.);

pub(crate) fn has_container_band(line: &Line) -> bool {
    !line.prefix.is_empty() && matches!(line.kind, LineKind::Fence | LineKind::Code)
}

pub(crate) fn paint_container_band(line: &Line, painted: &mut Painted<'_>) {
    if has_container_band(line) {
        let origin = point(painted.bounds.left() + container_inset(line), painted.bounds.top());
        let bounds = Bounds::new(origin, size(room(line, painted.bounds.size.width), painted.bounds.size.height));
        painted.window.paint_quad(fill(bounds, painted.style.surface));
    }
}

// Quoted Mermaid fences were shown as code before their language was available.
pub(crate) fn offers_diagram(line: &Line) -> bool {
    !line.prefix.iter().any(|prefix| matches!(prefix, Prefix::Quote { .. }))
}

/// Draws one line of a block: monospace, in the colour of its kind, and the
/// language of a fence as its label.
pub fn draw(drawn: &mut Drawn, syntax: &Syntax, line: &Line, text: &str) {
    draw_with_colours(drawn, syntax, line, text, None);
}

pub(crate) fn draw_with_colours(drawn: &mut Drawn, syntax: &Syntax, line: &Line, text: &str, state: Option<&State>) {
    // The colours of the tokens of a block, and none while its language is not
    // known: the text of a block without a language is the code-block colour of
    // the theme, and the one of a block with a language the theme's text.
    let tones =
        if line.kind == LineKind::Code { state.map(|state| state.tones(line)).unwrap_or_default() } else { Vec::new() };
    let tone = match line.kind {
        LineKind::Fence => Tone::Faint,
        LineKind::FrontMatter | LineKind::FrontMatterEdge | LineKind::Math | LineKind::MathEdge => Tone::Muted,
        LineKind::Code if tones.is_empty() => Tone::Markdown(MarkdownRole::CodeBlock),
        _ => Tone::Body,
    };
    drawn.faces.push((line.range.clone(), Face::mono(tone)));
    let start = line.range.start;
    drawn.faces.extend(tones.iter().map(|(range, tone)| (start + range.start..start + range.end, Face::mono(*tone))));
    drawn.label = language(syntax, line, text).map(str::to_owned);
}

/// The language a fence names, as the `Info` span of its line: text before it
/// is the fence itself.
pub(crate) fn language<'a>(syntax: &Syntax, line: &Line, text: &'a str) -> Option<&'a str> {
    let spans = syntax.spans.get(line.spans.clone())?;
    for span in spans {
        if !matches!(span.kind, SpanKind::Info) {
            continue;
        }
        let start = span.range.start.checked_sub(line.range.start)?;
        let end = span.range.end.checked_sub(line.range.start)?;
        return text.get(start..end);
    }
    None
}

pub use crate::code_colours::Cache as State;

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
