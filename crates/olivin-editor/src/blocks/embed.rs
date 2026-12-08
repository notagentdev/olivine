//! An image or an embed, drawn as a link to its target until a task of its own
//! draws the picture.

use olivin_markdown::syntax::{Line, Span, SpanKind};

use super::{Edit, Keys, Own};

use crate::display::Piece;

/// The piece that draws an image as the text of its target, if the span is one.
pub fn piece(span: &Span) -> Option<Piece> {
    match &span.kind {
        SpanKind::Image { target, .. } => Some(Piece { range: span.range.clone(), shown: Some(target.clone()) }),
        _ => None,
    }
}

// The three points a later task plugs in (see the comment at the top of this
// module): today an image or an embedded note takes no key, no right click and no space of its own.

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
