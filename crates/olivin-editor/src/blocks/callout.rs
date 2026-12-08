//! A callout, drawn as a quote with its type hidden until a task of its own
//! gives it a title and a colour.

use olivin_markdown::syntax::{Line, Prefix, Span};

use super::{Edit, Keys, Own};

/// Whether `span` is the `[!type]- ` of the callout a line starts.
pub fn marker(line: &Line, span: &Span) -> bool {
    line.prefix.iter().any(|prefix| match prefix {
        Prefix::Quote { marker, callout } => {
            callout.as_ref().is_some_and(|callout| callout.title) && marker.end == span.range.start
        }
        _ => false,
    })
}

// The three points a later task plugs in (see the comment at the top of this
// module): today a callout takes no key, no right click and no space of its own.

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
