//! The AMS `\genfrac` command, the fraction every other `amsmath` fraction is written with, lowered
//! into the fractions this typesetter draws.
//!
//! `\genfrac{left}{right}{thickness}{style}{numerator}{denominator}` reads six arguments, and the
//! typesetter reads them too but draws only two of them: it always sets the parts of a fraction on
//! either side of a rule and it never changes the size it sets them in. So a thickness of zero and
//! the style are lost, and a delimiter other than a parenthesis cannot be asked for. This module
//! lowers the command into plain TeX before the typesetter sees it:
//!
//! - a fraction with the default rule becomes `\frac`; with a thickness of zero it becomes the two
//!   centered rows of a one-column matrix, which is the same stack without the rule that
//!   `\splitfrac` writes;
//! - a delimiter comes from `\left` and `\right`, with `.` on the side that is left empty. The
//!   delimiters are the ones the typesetter draws: brackets, bars, floor, ceiling, angle brackets,
//!   braces and arrows. Anything else, such as `\lgroup`, is refused rather than drawn wrong;
//! - the styles it can draw are the empty one and `0`, the display size a formula between `$$` is
//!   already laid in. The styles `1` to `3` shrink the fraction, which the typesetter has no switch
//!   for, so they are refused;
//! - a thickness other than zero is refused too: it would change the weight of the rule, and the
//!   typesetter draws one weight only.
//!
//! Names and meanings follow the MathJax `ams` extension. The output is ordinary TeX and is scanned
//! once more, so an argument may hold another command; the work is bounded by the same limits as the
//! macro expansion.

/// The command this module lowers.
const COMMAND: &str = "genfrac";

/// The single characters `\genfrac` may name as a delimiter.
const CHARS: &[char] = &['(', ')', '[', ']', '|', '/', '<', '>'];

/// The commands `\genfrac` may name as a delimiter, written as an argument of `\left` and
/// `\right`, with a space between them. The typesetter reads `\lgroup`, `\rgroup`, `\lmoustache`
/// and `\rmoustache` but has no glyph for them, so they are not here.
const NAMED: &str = concat!(
    r"\{ \} \| \langle \rangle \lfloor \rfloor \lceil \rceil \lvert \rvert ",
    r"\lVert \rVert \vert \Vert \uparrow \downarrow \Uparrow \Downarrow \updownarrow ",
    r"\Updownarrow \backslash",
);

/// The units a TeX dimension may be written in, the empty one for a bare number.
const UNITS: &[&str] = &["", "pt", "em", "ex", "mu", "cm", "mm", "in", "bp", "pc", "dd", "cc", "sp"];

/// Lowers every `\genfrac` in `source` and leaves the rest of the TeX untouched.
pub(super) fn expand(source: &str) -> Result<String, String> {
    // What the formula may grow to: its own length plus the room the macro expansion has.
    let limit = source.len().saturating_add(super::MAX_GROWTH);
    let mut out = String::with_capacity(source.len());
    let mut pending = vec![(source.to_owned(), 0usize)];
    let mut count = 0usize;
    while let Some((text, mut at)) = pending.pop() {
        while let Some(rest) = text.get(at..) {
            let Some(slash) = rest.find('\\') else {
                push(&mut out, rest, limit)?;
                break;
            };
            let (before, from) = rest.split_at(slash);
            push(&mut out, before, limit)?;
            let Some((name, len)) = super::control(from) else {
                push(&mut out, from, limit)?;
                break;
            };
            at += slash + len;
            if name != COMMAND {
                push(&mut out, from.get(..len).unwrap_or_default(), limit)?;
                continue;
            }
            let after = text.get(at..).unwrap_or_default();
            let (tex, used) = genfrac(after, limit)?;
            count += 1;
            if count > super::MAX_MACROS {
                return Err(
                    "MathJax maximum macro substitution count exceeded; is there a recursive macro call?".to_owned()
                );
            }
            at += used;
            if out.len().saturating_add(tex.len()) > limit {
                return Err("MathJax internal buffer size exceeded; is there a recursive macro call?".to_owned());
            }
            // The generated TeX is scanned in place of the command, so a generator written inside
            // one of its arguments is lowered too; the count above bounds how often that can happen.
            if at < text.len() {
                pending.push((text, at));
            }
            pending.push((tex, 0));
            break;
        }
    }
    Ok(out)
}

/// Writes `piece` into `out`, with a space where a control word would otherwise run into a letter,
/// and refuses to grow past `limit`.
fn push(out: &mut String, piece: &str, limit: usize) -> Result<(), String> {
    let space = piece.starts_with(|ch: char| ch.is_ascii_alphabetic()) && super::ends_with_word(out);
    let added = piece.len() + if space { 1 } else { 0 };
    if out.len().saturating_add(added) > limit {
        return Err("MathJax internal buffer size exceeded; is there a recursive macro call?".to_owned());
    }
    if space {
        out.push(' ');
    }
    out.push_str(piece);
    Ok(())
}

/// The TeX one `\genfrac` becomes, and how much of the text after its name it used.
fn genfrac(after: &str, limit: usize) -> Result<(String, usize), String> {
    let mut at = 0usize;
    let left = argument(after, &mut at)?;
    let right = argument(after, &mut at)?;
    let thickness = argument(after, &mut at)?;
    let style = argument(after, &mut at)?;
    let numerator = argument(after, &mut at)?;
    let denominator = argument(after, &mut at)?;
    let ruled = rule(thickness.trim())?;
    if !matches!(style.trim(), "" | "0") {
        return Err(format!(
            "The style {} of \\genfrac is not one this typesetter draws; it draws the empty one and 0",
            style.trim()
        ));
    }
    let open = delimiter(left.trim())?;
    let close = delimiter(right.trim())?;
    let mut body = String::new();
    if ruled {
        push(&mut body, "\\frac{", limit)?;
        push(&mut body, numerator.trim(), limit)?;
        push(&mut body, "}{", limit)?;
        push(&mut body, denominator.trim(), limit)?;
        push(&mut body, "}", limit)?;
    } else {
        push(&mut body, "\\begin{matrix}", limit)?;
        push(&mut body, numerator.trim(), limit)?;
        push(&mut body, "\\\\", limit)?;
        push(&mut body, denominator.trim(), limit)?;
        push(&mut body, "\\end{matrix}", limit)?;
    }
    let tex = if open.is_some() || close.is_some() {
        let mut tex = String::new();
        push(&mut tex, "\\left", limit)?;
        push(&mut tex, open.unwrap_or("."), limit)?;
        push(&mut tex, &body, limit)?;
        push(&mut tex, "\\right", limit)?;
        push(&mut tex, close.unwrap_or("."), limit)?;
        tex
    } else {
        body
    };
    Ok((tex, at))
}

/// One argument of the command at `after.get(*at..)`, its length added to `at`.
fn argument(after: &str, at: &mut usize) -> Result<String, String> {
    let (text, used) = super::argument(after.get(*at..).unwrap_or_default())
        .ok_or_else(|| "Missing argument for \\genfrac".to_owned())?;
    *at += used;
    Ok(text)
}

/// Whether the fraction has the rule: `true` for the default one, `false` for a thickness of zero.
/// A rule of another thickness is refused, because it would change the weight of the line.
fn rule(thickness: &str) -> Result<bool, String> {
    if thickness.is_empty() {
        return Ok(true);
    }
    if zero(thickness) {
        return Ok(false);
    }
    Err(format!(
        "The rule thickness {thickness} of \\genfrac is not one this typesetter draws; it draws the default one and 0"
    ))
}

/// Whether `text` is a TeX dimension of zero, in any unit: `0`, `0pt`, `-0mu`, `0.0em`.
fn zero(text: &str) -> bool {
    let number = text.trim_start_matches(['+', '-']);
    let digits = number.trim_end_matches(|ch: char| ch.is_ascii_alphabetic());
    let unit = number.get(digits.len()..).unwrap_or_default();
    !digits.is_empty() && digits.chars().all(|ch| ch == '0' || ch == '.') && UNITS.iter().any(|known| *known == unit)
}

/// The delimiter `text` names, `None` when it names none, and an error when the typesetter has no
/// glyph for it.
fn delimiter(text: &str) -> Result<Option<&str>, String> {
    if text.is_empty() || text == "." {
        return Ok(None);
    }
    let mut chars = text.chars();
    let single = match (chars.next(), chars.next()) {
        (Some(ch), None) => CHARS.contains(&ch),
        _ => false,
    };
    if single || NAMED.split(' ').any(|known| known == text) {
        return Ok(Some(text));
    }
    Err(format!("The delimiter {text} of \\genfrac is not one this typesetter draws"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lowering of one formula that is known to work.
    fn done(formula: &str) -> String {
        match expand(formula) {
            Ok(out) => out,
            Err(error) => panic!("{formula}: {error}"),
        }
    }

    /// The message of one formula that is known not to work.
    fn error(formula: &str) -> String {
        match expand(formula) {
            Ok(out) => panic!("{formula} worked as {out}"),
            Err(error) => error,
        }
    }

    #[test]
    fn the_default_rule_is_a_fraction_and_no_rule_is_a_stack() {
        assert_eq!(done(r"\genfrac{}{}{}{}{a}{b}"), r"\frac{a}{b}");
        assert_eq!(done(r"\genfrac{}{}{0pt}{}{a}{b}"), r"\begin{matrix}a\\b\end{matrix}");
        assert_eq!(done(r"\genfrac{}{}{0}{}{a}{b}"), r"\begin{matrix}a\\b\end{matrix}");
        assert_eq!(done(r"\genfrac{}{}{0.0em}{}{a}{b}"), r"\begin{matrix}a\\b\end{matrix}");
        assert_eq!(done(r"\genfrac{}{}{-0mu}{}{a}{b}"), r"\begin{matrix}a\\b\end{matrix}");
    }

    #[test]
    fn a_delimiter_comes_from_left_and_right() {
        assert_eq!(done(r"\genfrac{(}{)}{}{}{a}{b}"), r"\left(\frac{a}{b}\right)");
        assert_eq!(done(r"\genfrac{[}{]}{0pt}{}{a}{b}"), r"\left[\begin{matrix}a\\b\end{matrix}\right]");
        assert_eq!(done(r"\genfrac{\langle}{}{}{}{a}{b}"), r"\left\langle\frac{a}{b}\right.");
        assert_eq!(done(r"\genfrac{.}{.}{}{}{a}{b}"), r"\frac{a}{b}");
        assert_eq!(done(r"\genfrac{ \{ }{ \} }{0pt}{}{a}{b}"), r"\left\{\begin{matrix}a\\b\end{matrix}\right\}");
    }

    #[test]
    fn a_style_of_the_largest_size_is_drawn_and_one_of_the_smaller_ones_is_refused() {
        assert_eq!(done(r"\genfrac{}{}{}{0}{a}{b}"), r"\frac{a}{b}");
        assert_eq!(done(r"\genfrac{}{}{}{ }{a}{b}"), r"\frac{a}{b}");
        for style in ["1", "2", "3", r"\textstyle"] {
            assert!(error(&format!(r"\genfrac{{}}{{}}{{}}{{{style}}}{{a}}{{b}}")).contains("style"));
        }
        assert!(
            error(r"\genfrac{(}{)}{0pt}{2}{n}{k}")
                .contains("The style 2 of \\genfrac is not one this typesetter draws")
        );
    }

    #[test]
    fn a_rule_of_another_thickness_is_refused_and_not_dropped() {
        for thickness in ["0.4pt", "1pt", "0.5em", r"\thinlineskip", "0.0001pt"] {
            let message = error(&format!(r"\genfrac{{}}{{}}{{{thickness}}}{{}}{{a}}{{b}}"));
            assert!(message.contains("The rule thickness"), "{thickness}: {message}");
        }
    }

    #[test]
    fn a_delimiter_this_typesetter_does_not_draw_is_refused() {
        for text in [r"\lgroup", r"\rgroup", r"\lmoustache", r"\foo", "ab", r"\lbrack"] {
            let message = error(&format!(r"\genfrac{{{text}}}{{}}{{}}{{}}{{a}}{{b}}"));
            assert!(message.contains("The delimiter"), "{text}: {message}");
        }
    }

    #[test]
    fn nothing_else_is_touched_and_missing_arguments_give_an_error() {
        assert_eq!(done(r"\frac{a}{b}"), r"\frac{a}{b}");
        assert_eq!(done(r"\genfracx{a}{b}"), r"\genfracx{a}{b}");
        assert_eq!(done(r"\genfrac{}{}{}{}{a}{b}c"), r"\frac{a}{b}c");
        assert_eq!(done(r"a\genfrac{}{}{0pt}{}{1}{2}b"), r"a\begin{matrix}1\\2\end{matrix}b");
        assert!(error(r"\genfrac{}{}{}{}{a}").contains("Missing argument for \\genfrac"));
        assert!(error(r"\genfrac").contains("Missing argument for \\genfrac"));
        assert!(error(r"\genfrac{}{}{0pt}{}{a}").contains("Missing argument for \\genfrac"));
    }

    #[test]
    fn a_nested_generator_is_lowered_inside_its_argument() {
        assert_eq!(
            done(r"\genfrac{}{}{}{}{\genfrac{}{}{0pt}{}{a}{b}}{c}"),
            r"\frac{\begin{matrix}a\\b\end{matrix}}{c}"
        );
        assert_eq!(done(r"\genfrac{(}{)}{}{}{\genfrac{}{}{}{}{a}{b}}{c}"), r"\left(\frac{\frac{a}{b}}{c}\right)");
        assert_eq!(done(r"\sqrt{\genfrac{}{}{0pt}{}{a}{b}}"), r"\sqrt{\begin{matrix}a\\b\end{matrix}}");
    }
}

#[cfg(test)]
mod rendering {
    use crate::math::{Recipe, macros::Macros, pass, typeset};
    #[test]
    fn the_generator_reaches_the_renderer_from_a_note() {
        let mut macros = Macros::default();
        assert_eq!(macros.expand(r"\genfrac{}{}{0pt}{}{a}{b}").unwrap(), r"\begin{matrix}a\\b\end{matrix}");
        for command in [
            r"\genfrac{}{}{}{}{a}{b}",
            r"\genfrac{}{}{0pt}{}{a}{b}",
            r"\genfrac{(}{)}{0pt}{}{n}{k}",
            r"\genfrac{\{}{\}}{0pt}{}{n}{k}",
        ] {
            let note = format!("$$\n{command}\n$$");
            let resolved = pass::run(&olivin_markdown::syntax(&note), &note);
            let formula = typeset(&Recipe { source: resolved[0].source.clone(), display: true })
                .unwrap_or_else(|error| panic!("{command} failed: {error}"));
            assert!(formula.width > 0. && formula.svg.contains("path"), "{command}");
        }
        let lowered = |command: &str| {
            let note = format!("$$\n{command}\n$$");
            pass::run(&olivin_markdown::syntax(&note), &note)[0].source.to_string()
        };
        assert!(lowered(r"\genfrac{(}{)}{0pt}{}{n}{k}").contains(r"\left(\begin{matrix}"));
        // The weight of the rule is refused, not drawn as the default one.
        let note = "$$\n\\genfrac{}{}{2.5pt}{}{a}{b}\n$$";
        let resolved = pass::run(&olivin_markdown::syntax(note), note);
        assert!(resolved[0].source.starts_with(pass::ERROR), "{}", resolved[0].source);
    }
}
