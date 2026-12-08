//! A code block, front matter and a math block: monospace on the surface colour
//! of the block, its edges drawn as empty strips (rule 3).

use gpui::{Pixels, px};
use olivin_markdown::syntax::{Line, LineKind, SpanKind, Syntax};

use super::{Drawn, Edit, Keys, Own};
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

// The three points a later task plugs in (see the comment at the top of this
// module): today a fence, a line of code, front matter or a math block takes no key, no right click and no space of its own.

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
