//! The pass over the formulas of a note in the order of the text: it gives each formula its macros, its tags and its
//! references, and turns `\ce` and `\pu` into TeX. What it gives a formula is what the cache typesets. Rules of the
//! numbers: <https://docs.mathjax.org/en/latest/input/tex/eqnumbers.html> (with `tags: 'none'`: only `\tag` numbers).

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use olivin_markdown::syntax::{LineKind, SpanKind, Syntax};

use super::{chem, envs, macros::Macros};

/// A source that starts with this character is an error to show, not TeX.
pub(crate) const ERROR: char = '\u{1}';
/// Stands at the end of each line that has a tag: the typesetter reports where it lies.
pub(crate) const MARKER: &str = r"\textcolor[RGB]{1,2,3}{\hspace{0em}}";

/// One formula after the pass.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Resolved {
    /// Where its source starts: the `$` of an inline formula, the first body line of a block.
    pub key: usize,
    /// All of its text, with the delimiters or the `$$` lines.
    pub range: Range<usize>,
    pub display: bool,
    /// What the typesetter reads, or [`ERROR`] and a message.
    pub source: Arc<str>,
    /// The TeX of each tag, in the order of the [`MARKER`]s.
    pub tags: Vec<Arc<str>>,
    /// The size and colour it was last drawn with.
    pub look: Option<super::RenderKey>,
}

struct Found {
    key: usize,
    range: Range<usize>,
    display: bool,
    raw: String,
}

/// Every formula of the note, in the order of the text.
fn formulas(syntax: &Syntax, text: &str) -> Vec<Found> {
    let mut found = Vec::new();
    let mut open: Option<usize> = None;
    for (index, line) in syntax.lines.iter().enumerate() {
        match line.kind {
            LineKind::MathEdge => match open.take() {
                Some(first) => {
                    let start = syntax.lines.get(first + 1).map_or(line.range.start, |body| body.range.start);
                    let start = start.min(line.range.start);
                    let Some(edge) = syntax.lines.get(first) else { continue };
                    found.push(Found {
                        key: start,
                        range: edge.range.start..line.range.end,
                        display: true,
                        raw: text.get(start..line.range.start).unwrap_or_default().to_owned(),
                    });
                }
                None => open = Some(index),
            },
            LineKind::Math => {}
            _ => {
                open = None;
                if let Some(range) = crate::blocks::math::lone(syntax, line, text) {
                    let body = text.get(range.start + 2..range.end.saturating_sub(2)).unwrap_or_default();
                    found.push(Found { key: range.start, range, display: true, raw: body.to_owned() });
                    continue;
                }
                let spans = syntax.spans.get(line.spans.clone()).unwrap_or_default();
                for span in spans.iter().filter(|span| span.kind == SpanKind::Math) {
                    let Some(source) = text.get(span.range.clone()) else { continue };
                    let body = source
                        .strip_prefix("$$")
                        .and_then(|body| body.strip_suffix("$$"))
                        .or_else(|| source.strip_prefix('$').and_then(|body| body.strip_suffix('$')));
                    let Some(body) = body else { continue };
                    found.push(Found {
                        key: span.range.start,
                        range: span.range.clone(),
                        display: false,
                        raw: body.to_owned(),
                    });
                }
            }
        }
    }
    found
}

/// A tag: its text, and whether it stands without parentheses (`\tag*`).
#[derive(Clone, Debug, PartialEq)]
struct Tag {
    text: String,
    star: bool,
}

/// One formula after macros, chemistry and tags, before its references are filled in.
struct Shaped {
    source: Result<String, String>,
    tags: Vec<Tag>,
}

/// The pass over the whole note.
pub(crate) fn run(syntax: &Syntax, text: &str) -> Vec<Resolved> {
    let found = formulas(syntax, text);
    let mut macros = Macros::default();
    let mut labels: HashMap<String, Tag> = HashMap::new();
    let mut shaped = Vec::with_capacity(found.len());
    for formula in &found {
        let mut own = Vec::new();
        let result = macros
            .expand(&without_comments(&formula.raw))
            .and_then(|source| chem::expand(&source))
            .and_then(|source| {
                envs::validate_columns(&source)?;
                structure(&source, formula.display, &mut own)
            })
            .map(|(source, tags)| (envs::rewrite(&source), tags));
        let source = result.and_then(|(source, tags)| {
            for (label, tag) in &own {
                if labels.contains_key(label) {
                    return Err(format!("Label '{label}' multiply defined"));
                }
                if let Some(tag) = tag {
                    labels.insert(label.clone(), tag.clone());
                }
            }
            Ok((source, tags))
        });
        shaped.push(match source {
            Ok((source, tags)) => Shaped { source: Ok(source), tags },
            Err(error) => Shaped { source: Err(error), tags: Vec::new() },
        });
    }
    found
        .into_iter()
        .zip(shaped)
        .map(|(formula, shaped)| {
            let source = match shaped.source {
                Ok(source) => references(&source, &labels),
                Err(error) => format!("{ERROR}{error}"),
            };
            Resolved {
                key: formula.key,
                range: formula.range,
                display: formula.display,
                look: None,
                source: Arc::from(source),
                tags: shaped.tags.iter().map(|tag| Arc::from(tag_tex(tag))).collect(),
            }
        })
        .collect()
}

/// Text mode with `$…$` for math, as the typesetter reads it.
pub(super) fn text_tex(text: &str) -> String {
    text.split('$')
        .enumerate()
        .filter(|(_, part)| !part.is_empty())
        .map(|(index, part)| if index % 2 == 0 { format!("\\text{{{part}}}") } else { format!("{{{part}}}") })
        .collect()
}

fn tag_tex(tag: &Tag) -> String {
    if tag.star { text_tex(&tag.text) } else { text_tex(&format!("({})", tag.text)) }
}

/// `\ref{a}` and `\eqref{a}` replaced by the text of the tag of `a`; `???` when there is none.
fn references(source: &str, labels: &HashMap<String, Tag>) -> String {
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(at) = rest.find('\\') {
        out.push_str(rest.get(..at).unwrap_or_default());
        let from = rest.get(at..).unwrap_or_default();
        let word = from.get(1..).unwrap_or_default().chars().take_while(char::is_ascii_alphabetic).count();
        let name = from.get(1..1 + word).unwrap_or_default();
        if matches!(name, "ref" | "eqref" | "refeq")
            && let Some((key, len)) = group_after(from.get(1 + word..).unwrap_or_default())
        {
            let text = labels.get(key.trim()).map_or("???", |tag| tag.text.as_str());
            out.push_str(&text_tex(&if name == "eqref" { format!("({text})") } else { text.to_owned() }));
            rest = from.get(1 + word + len..).unwrap_or_default();
            continue;
        }
        let len = if word == 0 {
            1 + from.get(1..).and_then(|tail| tail.chars().next()).map_or(0, char::len_utf8)
        } else {
            1 + word
        };
        out.push_str(from.get(..len).unwrap_or_default());
        rest = from.get(len..).unwrap_or_default();
    }
    out.push_str(rest);
    out
}

/// The group after spaces at the start of `text`: its inner text and the length taken.
pub(super) fn group_after(text: &str) -> Option<(&str, usize)> {
    let space = text.chars().take_while(|ch| ch.is_whitespace()).map(char::len_utf8).sum::<usize>();
    let rest = text.get(space..)?;
    if !rest.starts_with('{') {
        return None;
    }
    let mut depth = 0usize;
    let mut escaped = false;
    for (at, ch) in rest.char_indices() {
        match ch {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some((rest.get(1..at)?, space + at + 1));
                }
            }
            _ => {}
        }
    }
    None
}

/// What `\tag`, `\label`, `\notag` leave of a piece of a formula.
#[derive(Default)]
struct Stripped {
    text: String,
    tag: Option<Tag>,
    labels: Vec<String>,
}

/// Takes `\tag{…}`, `\tag*{…}`, `\label{…}`, `\notag` and `\nonumber` out of `text`.
fn strip(text: &str) -> Result<Stripped, String> {
    let mut out = Stripped::default();
    let mut rest = text;
    while let Some(at) = rest.find('\\') {
        out.text.push_str(rest.get(..at).unwrap_or_default());
        let from = rest.get(at..).unwrap_or_default();
        let word = from.get(1..).unwrap_or_default().chars().take_while(char::is_ascii_alphabetic).count();
        let name = from.get(1..1 + word).unwrap_or_default();
        let after = from.get(1 + word..).unwrap_or_default();
        match name {
            "tag" => {
                let star = after.trim_start().starts_with('*');
                let after_star = if star { after.trim_start().get(1..).unwrap_or_default() } else { after };
                let (body, len) = group_after(after_star).ok_or("Missing argument for \\tag")?;
                if out.tag.is_some() {
                    return Err("Multiple \\tag".into());
                }
                out.tag = Some(Tag { text: body.to_owned(), star });
                rest = after_star.get(len..).unwrap_or_default();
            }
            "label" => {
                let (body, len) = group_after(after).ok_or("Missing argument for \\label")?;
                out.labels.push(body.trim().to_owned());
                rest = after.get(len..).unwrap_or_default();
            }
            "notag" | "nonumber" => rest = after,
            _ => {
                let len = if word == 0 { 1 + after.chars().next().map_or(0, char::len_utf8) } else { 1 + word };
                out.text.push_str(from.get(..len).unwrap_or_default());
                rest = from.get(len..).unwrap_or_default();
            }
        }
    }
    out.text.push_str(rest);
    Ok(out)
}

/// The environments with a number on each line (MathJax's list, and `numcases` of the cases package).
const EACH_LINE: [&str; 10] =
    ["align", "flalign", "alignat", "xalignat", "xxalignat", "eqnarray", "gather", "numcases", "subnumcases", "empheq"];
/// The environments with one number for all their lines.
const ONE: [&str; 3] = ["equation", "multline", "displaymath"];

fn numbered(name: &str) -> bool {
    let bare = name.trim_end_matches('*');
    EACH_LINE.contains(&bare) || ONE.contains(&bare)
}

/// Remove TeX comments before macros, tags and environment scanning, retaining escaped percent signs.
fn without_comments(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut at = 0;
    while let Some(rest) = source.get(at..) {
        let Some(ch) = rest.chars().next() else { break };
        let len = match ch {
            '%' => rest.find('\n').map_or(rest.len(), |index| index + 1),
            '\\' => {
                let size = rest.get(1..).and_then(|tail| tail.chars().next()).map_or(0, char::len_utf8);
                1 + size
            }
            _ => ch.len_utf8(),
        };
        if ch != '%' {
            out.push_str(rest.get(..len).unwrap_or_default());
        }
        at += len;
    }
    out
}

/// Parse only at this position. Row and cell splitting call this once per control sequence.
pub(super) fn environment_at(source: &str) -> Option<(usize, bool, &str)> {
    let (begin, rest) = match source.strip_prefix(r"\begin") {
        Some(rest) => (true, rest),
        None => (false, source.strip_prefix(r"\end")?),
    };
    let (name, len) = group_after(rest)?;
    Some((source.len() - rest.len() + len, begin, name.trim()))
}

/// Find the next genuine environment token, skipping comments and escaped control symbols.
pub(super) fn environment_token(source: &str, mut at: usize) -> Option<(usize, usize, bool, &str)> {
    while let Some(rest) = source.get(at..) {
        let ch = rest.chars().next()?;
        if ch == '%' {
            at += rest.find('\n').map_or(rest.len(), |index| index + 1);
        } else if ch == '\\' {
            let command = rest.get(1..)?;
            let letters = command.chars().take_while(char::is_ascii_alphabetic).count();
            if letters == 0 {
                at += 1 + command.chars().next().map_or(0, char::len_utf8);
                continue;
            }
            if let Some((len, begin, name)) = environment_at(rest) {
                return Some((at, at + len, begin, name));
            }
            at += 1 + letters;
        } else {
            at += ch.len_utf8();
        }
    }
    None
}

/// Locate a matching end with a bounded stack of environment names.
pub(super) fn environment_end(source: &str, name: &str) -> Option<(usize, usize)> {
    let mut stack = vec![name];
    let mut at = 0;
    while let Some((start, end, begin, found)) = environment_token(source, at) {
        if begin {
            if stack.len() >= 128 {
                return None;
            }
            stack.push(found);
        } else if stack.pop()? != found {
            return None;
        } else if stack.is_empty() {
            return Some((start, end));
        }
        at = end;
    }
    None
}

/// The first numbered environment of `source`: its name as written, and the ranges of the body and of all of it.
fn environment(source: &str) -> Option<(String, Range<usize>, Range<usize>)> {
    let mut search = 0;
    while let Some((start, body_start, begin, name)) = environment_token(source, search) {
        if begin && numbered(name) {
            let (body_end, end) = environment_end(source.get(body_start..)?, name)?;
            return Some((name.to_owned(), body_start..body_start + body_end, start..body_start + end));
        }
        search = body_start;
    }
    None
}

/// The lines of an environment body: split at `\\` outside braces and inner environments.
pub(super) fn rows(body: &str) -> Vec<&str> {
    let mut rows = Vec::new();
    let mut depth = 0usize;
    let mut envs = 0usize;
    let mut start = 0;
    let mut at = 0;
    while let Some(ch) = body.get(at..).and_then(|rest| rest.chars().next()) {
        let rest = body.get(at..).unwrap_or_default();
        if rest.starts_with("\\\\") {
            if depth == 0 && envs == 0 {
                rows.push(body.get(start..at).unwrap_or_default());
                start = at + 2;
            }
            at += 2;
            continue;
        }
        if ch == '\\'
            && let Some((end, begin, _)) = environment_at(rest)
        {
            if begin {
                envs += 1;
            } else {
                envs = envs.saturating_sub(1);
            }
            at += end;
            continue;
        }
        match ch {
            '\\' => {
                at += 1 + rest.get(1..).and_then(|tail| tail.chars().next()).map_or(0, char::len_utf8);
                continue;
            }
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        at += ch.len_utf8();
    }
    rows.push(body.get(start..).unwrap_or_default());
    rows
}

/// Takes the tags and labels out of one formula. Every line of a numbered environment gets `\notag` (only `\tag`
/// numbers), and each tag a [`MARKER`] at the end of its line. `labels` gets each label with the tag it belongs to.
fn structure(
    source: &str,
    display: bool,
    labels: &mut Vec<(String, Option<Tag>)>,
) -> Result<(String, Vec<Tag>), String> {
    let mut tags = Vec::new();
    let Some((name, body, whole)) = environment(source) else {
        let stripped = strip(source)?;
        let mut text = stripped.text;
        labels.extend(stripped.labels.into_iter().map(|label| (label, stripped.tag.clone())));
        if let Some(tag) = stripped.tag {
            if display {
                text.push_str(MARKER);
                tags.push(tag);
            } else {
                // An inline formula has no right edge of its own: the tag follows it.
                text.push_str(&format!("\\quad {}", tag_tex(&tag)));
            }
        }
        return Ok((text, tags));
    };
    let bare = name.trim_end_matches('*').to_owned();
    let lines = rows(source.get(body.clone()).unwrap_or_default());
    let mut new_rows = Vec::with_capacity(lines.len());
    if EACH_LINE.contains(&bare.as_str()) {
        for line in lines {
            let stripped = strip(line)?;
            let mut text = format!("{} \\notag", stripped.text);
            labels.extend(stripped.labels.into_iter().map(|label| (label, stripped.tag.clone())));
            if let Some(tag) = stripped.tag {
                text.push_str(MARKER);
                tags.push(tag);
            }
            new_rows.push(text);
        }
    } else {
        let mut tag = None;
        let mut own = Vec::new();
        let count = lines.len();
        for (index, line) in lines.into_iter().enumerate() {
            let stripped = strip(line)?;
            if stripped.tag.is_some() && tag.is_some() {
                return Err("Multiple \\tag".into());
            }
            tag = tag.or(stripped.tag);
            own.extend(stripped.labels);
            new_rows.push(format!("{} \\notag{}", stripped.text, if index + 1 == count { "\u{2}" } else { "" }));
        }
        labels.extend(own.into_iter().map(|label| (label, tag.clone())));
        let marker = if tag.is_some() { MARKER } else { "" };
        for row in &mut new_rows {
            *row = row.replace('\u{2}', marker);
        }
        tags.extend(tag);
    }
    let before = strip(source.get(..whole.start).unwrap_or_default())?;
    if before.tag.is_some() {
        return Err("Multiple \\tag".into());
    }
    labels.extend(before.labels.into_iter().map(|label| (label, None)));
    let text = format!("{}\\begin{{{bare}}}{}\\end{{{bare}}}", before.text, new_rows.join("\\\\"));
    let rest = source.get(whole.end..).unwrap_or_default();
    // Every further numbered environment has tags of its own.
    if environment(rest).is_some() {
        let (after, more) = structure(rest, display, labels)?;
        // Two numbers cannot stand on one line: the environments go under each other, as in LaTeX.
        let text = if tags.is_empty() || more.is_empty() {
            format!("{text}{after}")
        } else {
            format!("\\begin{{gathered}}{text}\\\\{after}\\end{{gathered}}")
        };
        tags.extend(more);
        return Ok((text, tags));
    }
    let after = strip(rest)?;
    if after.tag.is_some() {
        return Err("Multiple \\tag".into());
    }
    labels.extend(after.labels.into_iter().map(|label| (label, None)));
    Ok((format!("{text}{}", after.text), tags))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pass(text: &str) -> Vec<Resolved> {
        run(&olivin_markdown::syntax(text), text)
    }

    /// The words of a source, without the spaces between them.
    fn words(text: &str) -> String {
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_tag_leaves_the_formula_and_marks_its_line() {
        let out = pass("a\n$$\nx = 1 \\tag{1.2}\\label{one}\n$$\nsee $\\ref{one}$ and $\\eqref{one}$, $\\ref{none}$");
        assert_eq!(out.len(), 4);
        assert_eq!(words(&out[0].source), format!("x = 1 {MARKER}"));
        assert_eq!(out[0].tags, vec![Arc::from(r"\text{(1.2)}")]);
        assert_eq!(&*out[1].source, r"\text{1.2}");
        assert_eq!(&*out[2].source, r"\text{(1.2)}");
        assert_eq!(&*out[3].source, r"\text{???}");
    }

    #[test]
    fn a_reference_above_its_label_and_a_star_tag() {
        let out = pass("$\\eqref{b}$\n\n$$\ny \\tag*{$\\ast$ b}\\label{b}\n$$");
        assert_eq!(&*out[0].source, r"\text{(}{\ast}\text{ b)}");
        assert_eq!(out[1].tags, vec![Arc::from(r"{\ast}\text{ b}")]);
    }

    #[test]
    fn each_line_of_align_and_gather_has_its_own_tag() {
        for env in ["align", "align*", "gather", "gather*"] {
            let bare = env.trim_end_matches('*');
            let text = format!(
                "$$\n\\begin{{{env}}} a &= b \\tag{{1}}\\label{{l1}} \\\\ c &= d \\\\ e &= f \\tag{{3}}\\label{{l3}} \\end{{{env}}}\n$$\n$\\ref{{l1}}\\ref{{l3}}$"
            );
            let out = pass(&text);
            let ord = if bare == "align" { r"{\phantom{}}" } else { "" };
            assert_eq!(
                words(&out[0].source),
                super::super::boxes::op(
                    super::super::boxes::JOT,
                    &format!(
                        "\\begin{{{bare}}} a &{ord}= b \\notag{MARKER}\\\\ c &{ord}= d \\notag\\\\ e &{ord}= f \\notag{MARKER}\\end{{{bare}}}"
                    )
                ),
                "{env}"
            );
            assert_eq!(out[0].tags, vec![Arc::from(r"\text{(1)}"), Arc::from(r"\text{(3)}")]);
            assert_eq!(&*out[1].source, r"\text{1}\text{3}");
        }
    }

    #[test]
    fn alignat_validates_declared_columns_before_tag_processing() {
        for count in ["", "0", "-1", "abc", "999999999999999999999999999999999"] {
            let note = format!("$$\n\\begin{{alignat}}{{{count}}}a&=b\\end{{alignat}}\n$$");
            let out = pass(&note);
            assert!(out[0].source.starts_with(ERROR), "{count}: {}", out[0].source);
        }
        let too_many = pass("$$\n\\begin{alignat}{1}a&b&c\\end{alignat}\n$$");
        assert!(too_many[0].source.contains("Too many columns"));
        let eqnarray = pass("$$\n\\begin{eqnarray}a&b&c&d\\end{eqnarray}\n$$");
        assert!(eqnarray[0].source.contains("Too many columns"));
        let note = "$$\n\\begin{alignat}{1}a&=\\begin{aligned}b&=c\\\\d&=e\\end{aligned}\\tag{1}\\\\f&=g\\tag{2}\\end{alignat}\n$$";
        let out = pass(note);
        assert!(!out[0].source.starts_with(ERROR), "{}", out[0].source);
        assert_eq!(out[0].tags.len(), 2);
    }

    #[test]
    fn equation_and_multline_have_one_tag_on_their_last_line() {
        let out = pass("$$\n\\begin{multline} a \\tag{m}\\label{m} \\\\ b \\end{multline}\n$$\n$\\ref{m}$");
        assert_eq!(
            words(&out[0].source),
            super::super::boxes::op(
                super::super::boxes::JOT,
                &format!("\\begin{{multline}} a \\notag\\\\ b \\notag{MARKER}\\end{{multline}}")
            )
        );
        assert_eq!(out[0].tags.len(), 1);
        assert_eq!(&*out[1].source, r"\text{m}");
        let out = pass("$$\n\\begin{equation*} x \\end{equation*}\n$$");
        // `equation` is turned into a group, which the typesetter reads (envs.rs).
        assert_eq!(words(&out[0].source), "{ x \\notag}");
        assert!(out[0].tags.is_empty());
    }

    #[test]
    fn d1fix_two_environments_of_one_formula_have_a_tag_each() {
        let out = pass(
            "$$\n\\begin{align} a \\tag{1} \\end{align}\n\\begin{align} b \\tag{2}\\label{two} \\end{align}\n$$\n$\\ref{two}$",
        );
        assert!(!out[0].source.starts_with(ERROR), "{}", out[0].source);
        assert_eq!(out[0].tags, vec![Arc::from(r"\text{(1)}"), Arc::from(r"\text{(2)}")]);
        assert_eq!(&*out[1].source, r"\text{2}");
    }

    #[test]
    fn errors_of_tags_and_labels() {
        let out = pass("$$\nx \\tag{1} \\tag{2}\n$$\n$$\ny \\tag{3}\\label{a}\n$$\n$$\nz \\tag{4}\\label{a}\n$$");
        assert!(out[0].source.starts_with(ERROR));
        assert!(!out[1].source.starts_with(ERROR));
        assert!(out[2].source.contains("multiply defined"));
    }

    #[test]
    fn macros_flow_down_the_note_and_chemistry_turns_into_tex() {
        let out = pass("$\\R$\n$\\newcommand{\\R}{\\mathbb{R}}$\n$\\R$ and $\\ce{H2O}$\n$\\def\\a{\\a}\\a$");
        assert_eq!(&*out[0].source, r"\R");
        assert_eq!(&*out[1].source, "");
        assert_eq!(&*out[2].source, r"\mathbb{R}");
        assert_eq!(&*out[3].source, r"{\mathrm{H}{\vphantom{A}}_{2}\mathrm{O}}");
        assert!(out[4].source.starts_with(ERROR));
    }

    #[test]
    fn environment_boundaries_skip_comments_and_nested_names() {
        let source = "\\begin{align}a % \\end{align}\n + \\begin {aligned}b\\\\c\\end {aligned}\\\\d\\end{align}";
        let clean = without_comments(source);
        let (_, body, whole) = environment(&clean).expect("outer environment");
        assert_eq!(whole, 0..clean.len());
        assert_eq!(rows(clean.get(body).expect("body")).len(), 2);
        assert_eq!(without_comments("x\\%y%ignored\nz"), "x\\%yz");
        assert!(environment(r"\\begin{align}x\\begin{matrix}y\\end{align}").is_none());
    }

    #[test]
    fn an_inline_tag_follows_its_formula() {
        let out = pass("$x \\tag{5}$");
        assert_eq!(&*out[0].source, r"x \quad \text{(5)}");
        assert!(out[0].tags.is_empty());
    }
}
