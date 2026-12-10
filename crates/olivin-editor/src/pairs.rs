//! The editing rules for automatically paired punctuation.

use std::ops::Range;

use olivin_markdown::syntax::{LineKind, SpanKind, Syntax};

use crate::EditorOptions;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Edit {
    /// None when overtyping: move the caret without editing the note.
    pub(crate) insert: Option<String>,
    pub(crate) select: Range<usize>,
}

fn partner(ch: char, options: EditorOptions) -> Option<char> {
    match ch {
        '(' if options.pair_brackets => Some(')'),
        '[' if options.pair_brackets => Some(']'),
        '{' if options.pair_brackets => Some('}'),
        '"' | '\'' if options.pair_brackets => Some(ch),
        '*' | '_' | '`' | '~' | '=' | '$' | '%' if options.pair_markdown => Some(ch),
        _ => None,
    }
}

fn closing_bracket(ch: char) -> bool {
    matches!(ch, ')' | ']' | '}')
}

fn empty_pair(ch: char) -> bool {
    matches!(ch, '(' | '[' | '{' | '"' | '\'' | '`')
}

pub(crate) fn in_code(syntax: &Syntax, selection: &Range<usize>) -> bool {
    let index = syntax.lines.partition_point(|line| line.range.end < selection.start);
    for line in syntax.lines.iter().skip(index).take_while(|line| line.range.start <= selection.end) {
        if matches!(line.kind, LineKind::Fence | LineKind::Code) {
            return true;
        }
        if let Some(spans) = syntax.spans.get(line.spans.clone())
            && spans.iter().any(|span| {
                span.kind == SpanKind::Code && span.range.start < selection.end && selection.start < span.range.end
            })
        {
            return true;
        }
    }
    false
}

pub(crate) fn typed(
    text: &str,
    syntax: &Syntax,
    selection: Range<usize>,
    ch: char,
    options: EditorOptions,
) -> Option<Edit> {
    let partner = partner(ch, options);
    let can_overtype = options.pair_brackets && closing_bracket(ch) || empty_pair(ch) && partner == Some(ch);
    if partner.is_none() && !can_overtype || in_code(syntax, &selection) {
        return None;
    }
    if selection.is_empty() {
        let next = text.get(selection.end..)?.chars().next();
        if can_overtype && next == Some(ch) {
            let end = selection.end + ch.len_utf8();
            return Some(Edit { insert: None, select: end..end });
        }
        if !empty_pair(ch) || next.is_some_and(|c| !c.is_whitespace() && !closing_bracket(c)) {
            return None;
        }
        if matches!(ch, '"' | '\'')
            && text.get(..selection.start)?.chars().next_back().is_some_and(char::is_alphanumeric)
        {
            return None;
        }
    }
    let chosen = text.get(selection.clone())?;
    let right = partner?;
    let start = selection.start + ch.len_utf8();
    Some(Edit { insert: Some(format!("{ch}{chosen}{right}")), select: start..start + chosen.len() })
}

pub(crate) fn backspace(text: &str, caret: usize, options: EditorOptions) -> Option<Range<usize>> {
    let before = text.get(..caret)?;
    let after = text.get(caret..)?;
    // An empty wiki link has always been deleted as a unit.
    if options.pair_brackets && before.ends_with("[[") && after.starts_with("]]") {
        return Some(caret - 2..caret + 2);
    }
    let left = before.chars().next_back()?;
    let right = partner(left, options)?;
    if !empty_pair(left) || !after.starts_with(right) {
        return None;
    }
    Some(caret - left.len_utf8()..caret + right.len_utf8())
}

pub(crate) fn backspace_allowed(syntax: &Syntax, caret: usize) -> bool {
    !in_code(syntax, &(caret..caret))
}
