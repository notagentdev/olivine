//! The AMS `\genfrac` command, the fraction every other `amsmath` fraction is written with, lowered
//! into the fractions this typesetter draws.
//!
//! `\genfrac{left}{right}{thickness}{style}{numerator}{denominator}` reads six arguments, and the
//! typesetter reads them too but draws only two of them: it always sets the parts of a fraction on
//! either side of a rule and it never changes the size it sets them in. So a thickness of zero and
//! the style are lost, and a delimiter other than a parenthesis cannot be asked for. This module
//! lowers the command into plain TeX before the typesetter sees it:
//!
//! - both cases use `\frac`; a zero thickness marks its rule for removal after layout.
//!   The backend's ruled-fraction vertical metrics remain in use;
//! - a delimiter comes from `\left` and `\right`, with `.` on the side that is left empty. The
//!   delimiters are the ones the typesetter draws: brackets, bars, floor, ceiling, angle brackets,
//!   braces and arrows. Anything else, such as `\lgroup`, is refused rather than drawn wrong;
//! - style `1` uses a matrix cell to select text style; styles `2` and `3` use script cells;
//! - positive point thicknesses in hundredths of a point are applied to the fraction after layout;
//!   unsupported units and values outside the marker's range are refused.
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
    let thickness = rule(thickness.trim())?;
    if !matches!(style.trim(), "" | "0" | "1" | "2" | "3") {
        return Err(format!(
            "The style {} of \\genfrac is not one this typesetter draws; it draws the empty one and 0 through 3",
            style.trim()
        ));
    }
    let open = delimiter(left.trim())?;
    let close = delimiter(right.trim())?;
    let mut body = String::new();
    push(&mut body, "\\frac{", limit)?;
    push(&mut body, numerator.trim(), limit)?;
    push(&mut body, "}{", limit)?;
    push(&mut body, denominator.trim(), limit)?;
    push(&mut body, "}", limit)?;
    body = match thickness {
        Rule::Default => body,
        Rule::None => crate::math::boxes::op(crate::math::boxes::NO_FRACTION_RULE, &body),
        Rule::Points(value) => crate::math::boxes::fraction_rule(value, &body),
    };
    if body.len() > limit {
        return Err("MathJax internal buffer size exceeded".into());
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
    let tex = match style.trim() {
        "1" => {
            crate::math::boxes::op(crate::math::boxes::TEXT_STYLE, &format!("\\begin{{matrix}}{tex}\\end{{matrix}}"))
        }
        "2" => crate::math::boxes::script_style(&tex, false),
        "3" => crate::math::boxes::script_style(&tex, true),
        _ => tex,
    };
    if tex.len() > limit {
        return Err("MathJax internal buffer size exceeded".into());
    }
    Ok((tex, at))
}

/// One argument of the command at `after.get(*at..)`, its length added to `at`.
fn argument(after: &str, at: &mut usize) -> Result<String, String> {
    let (text, used) = super::argument(after.get(*at..).unwrap_or_default())
        .ok_or_else(|| "Missing argument for \\genfrac".to_owned())?;
    *at += used;
    Ok(text)
}

enum Rule {
    Default,
    None,
    Points(u8),
}

fn rule(thickness: &str) -> Result<Rule, String> {
    if thickness.is_empty() {
        return Ok(Rule::Default);
    }
    if zero(thickness) {
        return Ok(Rule::None);
    }
    if let Some(number) = thickness.strip_suffix("pt").map(|n| n.strip_prefix('+').unwrap_or(n))
        && number.chars().all(|ch| ch.is_ascii_digit() || ch == '.')
        && let Ok(value) = number.parse::<f64>()
    {
        let scaled = value * 100.;
        if (1. ..=255.).contains(&scaled) && (scaled - scaled.round()).abs() < 1e-9 {
            return Ok(Rule::Points(scaled.round() as u8));
        }
    }
    Err(format!("The rule thickness {thickness} of \\genfrac is not supported"))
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

    #[test]
    fn script_fraction_styles_have_different_metrics_from_display() {
        use latex_rust::{MathFont, MathStyle, layout, parse};

        let font = MathFont::stix_two_math().expect("math font");
        let plain = parse(r"\frac{a}{b}").expect("fraction");
        let delimited = parse(r"\left(\frac{a}{b}\right)").expect("delimited fraction");
        let display = layout(&plain, &font, MathStyle::Display).expect("display layout");
        let em = crate::math::boxes::em;
        // Numerators and denominators reach the same minimum size in both script styles.
        for style in [MathStyle::Script, MathStyle::ScriptScript] {
            let small = layout(&plain, &font, style).expect("script layout");
            let enclosed = layout(&delimited, &font, style).expect("delimited script layout");
            assert!(em(&display.width) > em(&small.width));
            assert!(em(&display.height) + em(&display.depth) > em(&small.height) + em(&small.depth));
            assert!(em(&enclosed.width) > em(&small.width));
        }
    }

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
        for thickness in ["0pt", "0", "0.0em", "-0mu"] {
            assert_eq!(
                done(&format!(r"\genfrac{{}}{{}}{{{thickness}}}{{}}{{a}}{{b}}")),
                r"\textcolor[RGB]{1,2,16}{\frac{a}{b}}"
            );
        }
    }

    #[test]
    fn a_delimiter_comes_from_left_and_right() {
        assert_eq!(done(r"\genfrac{(}{)}{}{}{a}{b}"), r"\left(\frac{a}{b}\right)");
        assert_eq!(done(r"\genfrac{[}{]}{0pt}{}{a}{b}"), r"\left[\textcolor[RGB]{1,2,16}{\frac{a}{b}}\right]");
        assert_eq!(done(r"\genfrac{\langle}{}{}{}{a}{b}"), r"\left\langle\frac{a}{b}\right.");
        assert_eq!(done(r"\genfrac{.}{.}{}{}{a}{b}"), r"\frac{a}{b}");
        assert_eq!(done(r"\genfrac{ \{ }{ \} }{0pt}{}{a}{b}"), r"\left\{\textcolor[RGB]{1,2,16}{\frac{a}{b}}\right\}");
    }

    #[test]
    fn genfrac_accepts_numbered_styles_and_rejects_invalid_styles() {
        assert_eq!(done(r"\genfrac{}{}{}{0}{a}{b}"), r"\frac{a}{b}");
        assert_eq!(done(r"\genfrac{}{}{}{ }{a}{b}"), r"\frac{a}{b}");
        assert_eq!(done(r"\genfrac{}{}{}{1}{a}{b}"), r"\textcolor[RGB]{1,2,9}{\begin{matrix}\frac{a}{b}\end{matrix}}");
        for style in ["4", r"\textstyle"] {
            assert!(error(&format!(r"\genfrac{{}}{{}}{{}}{{{style}}}{{a}}{{b}}")).contains("style"));
        }
        for style in ["2", "3"] {
            assert!(done(&format!(r"\genfrac{{(}}{{)}}{{0pt}}{{{style}}}{{n}}{{k}}")).contains(r"\substack"));
        }
    }

    #[test]
    fn forced_script_styles_match_direct_backend_layout() {
        use crate::math::{Recipe, macros::Macros};
        use latex_rust::{MathFont, MathStyle, layout, parse};

        let font = MathFont::stix_two_math().unwrap();
        let parsed = parse(r"\frac{a}{b}").unwrap();
        for (number, style) in [("2", MathStyle::Script), ("3", MathStyle::ScriptScript)] {
            let input = format!(r"\genfrac{{}}{{}}{{}}{{{number}}}{{a}}{{b}}");
            let source = Macros::default().expand(&input).unwrap();
            let actual = crate::math::layout(&Recipe { source: source.into(), display: true }).unwrap();
            let expected = layout(&parsed, &font, style).unwrap();
            let em = crate::math::boxes::em;
            for (a, b) in
                [(&actual.width, &expected.width), (&actual.height, &expected.height), (&actual.depth, &expected.depth)]
            {
                assert!((em(a) - em(b)).abs() < 0.001, "style {number}: {} != {}", em(a), em(b));
            }
        }
    }

    #[test]
    fn text_style_fraction_renders_with_delimiters_and_rule_variants() {
        use crate::math::{Recipe, macros::Macros, typeset};

        for thickness in ["", "0pt", "0.5pt"] {
            let input = format!(r"\genfrac{{(}}{{)}}{{{thickness}}}{{1}}{{a}}{{b}}");
            let source = Macros::default().expand(&input).unwrap();
            let formula = typeset(&Recipe { source: source.into(), display: true }).unwrap();
            assert!(formula.width > 0. && formula.svg.contains("path"), "{input}");
        }
    }

    #[test]
    fn a_rule_of_another_thickness_is_refused_and_not_dropped() {
        assert_eq!(done(r"\genfrac{}{}{+1pt}{}{a}{b}"), r"\textcolor[RGB]{1,4,100}{\frac{a}{b}}");
        for thickness in ["-1pt", "0.5em", r"\thinlineskip", "0.0001pt", "2.56pt", "NaNpt"] {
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
        assert_eq!(done(r"a\genfrac{}{}{0pt}{}{1}{2}b"), r"a\textcolor[RGB]{1,2,16}{\frac{1}{2}}b");
        assert!(error(r"\genfrac{}{}{}{}{a}").contains("Missing argument for \\genfrac"));
        assert!(error(r"\genfrac").contains("Missing argument for \\genfrac"));
        assert!(error(r"\genfrac{}{}{0pt}{}{a}").contains("Missing argument for \\genfrac"));
    }

    #[test]
    fn a_nested_generator_is_lowered_inside_its_argument() {
        assert_eq!(
            done(r"\genfrac{}{}{}{}{\genfrac{}{}{0pt}{}{a}{b}}{c}"),
            r"\frac{\textcolor[RGB]{1,2,16}{\frac{a}{b}}}{c}"
        );
        assert_eq!(done(r"\genfrac{(}{)}{}{}{\genfrac{}{}{}{}{a}{b}}{c}"), r"\left(\frac{\frac{a}{b}}{c}\right)");
        assert_eq!(done(r"\sqrt{\genfrac{}{}{0pt}{}{a}{b}}"), r"\sqrt{\textcolor[RGB]{1,2,16}{\frac{a}{b}}}");
    }
}

#[cfg(test)]
mod rendering {
    use crate::math::{Recipe, macros::Macros, pass, typeset};
    #[test]
    fn custom_rule_geometry_and_svg_preserve_nested_fractions() {
        use crate::math::{boxes::em, layout};
        use latex_rust::{BoxContent, MathBox};

        fn fractions(node: &MathBox, out: &mut Vec<(f32, f32, f32)>) {
            match &node.content {
                BoxContent::Overlap(kids) if kids.len() == 3 && matches!(kids[1].content, BoxContent::Rule) => {
                    out.push((em(&kids[1].height), em(&kids[0].shift), em(&kids[2].shift)));
                    for kid in kids {
                        fractions(kid, out);
                    }
                }
                BoxContent::HList(kids) | BoxContent::VList(kids) | BoxContent::Overlap(kids) => {
                    for kid in kids {
                        fractions(kid, out);
                    }
                }
                BoxContent::Color(_, inner) | BoxContent::BackColor(_, inner) => fractions(inner, out),
                BoxContent::Frame { inner, .. } => fractions(inner, out),
                _ => {}
            }
        }
        let render = |input: &str| {
            let source = Macros::default().expand(input).unwrap();
            let recipe = Recipe { source: source.into(), display: true };
            let root = layout(&recipe).unwrap();
            let mut found = Vec::new();
            fractions(&root, &mut found);
            (found, typeset(&recipe).unwrap().svg)
        };
        let (normal, normal_svg) = render(r"\frac{\frac{a}{b}}{c}");
        let (thin, thin_svg) = render(r"\genfrac{}{}{0.01pt}{}{\frac{a}{b}}{c}");
        let (thick, thick_svg) = render(r"\genfrac{}{}{2.5pt}{}{\frac{a}{b}}{c}");
        assert_eq!(normal.len(), 2);
        assert_eq!(thin.len(), 2);
        assert_eq!(thick.len(), 2);
        assert!((thin[0].0 - 0.001).abs() < 0.00001);
        assert!((thick[0].0 - 0.25).abs() < 0.00001);
        assert!(thick[0].1 > normal[0].1 && thick[0].2 < normal[0].2);
        assert_eq!(thin[1], normal[1]);
        assert_eq!(thick[1], normal[1]);
        assert_eq!(thin[0].1, normal[0].1);
        assert_eq!(thin[0].2, normal[0].2);
        assert_eq!(thin_svg.matches("<rect ").count(), 2);
        assert_eq!(thick_svg.matches("<rect ").count(), 2);
        assert_ne!(thin_svg, thick_svg);
        assert_ne!(normal_svg, thick_svg);
        let (script, svg) = render(r"x^{\genfrac{}{}{2.5pt}{}{a}{b}}");
        assert_eq!(script.len(), 1);
        assert!((script[0].0 - 0.25).abs() < 0.00001);
        assert_eq!(svg.matches("<rect ").count(), 1);
    }

    #[test]
    fn zero_rule_fractions_keep_nested_rules_in_scripts() {
        for (input, rules) in [
            (r"\genfrac{}{}{0pt}{}{a}{b}", 0),
            (r"x^{\genfrac{}{}{0pt}{}{a}{b}}", 0),
            (r"\genfrac{}{}{0pt}{}{\frac{a}{b}}{\frac{c}{d}}", 2),
            // Preserve the nested backend binomial exactly, including its current rule.
            (r"\genfrac{}{}{0pt}{}{\binom{a}{b}}{c}", 1),
            (r"\frac{\genfrac{}{}{0pt}{}{a}{b}}{c}", 1),
            (r"\genfrac{(}{)}{0pt}{}{a}{b}", 0),
        ] {
            let source = Macros::default().expand(input).unwrap();
            let formula = typeset(&Recipe { source: source.into(), display: true }).unwrap();
            assert_eq!(formula.svg.matches("<rect ").count(), rules, "{input}");
        }
    }

    #[test]
    fn the_generator_reaches_the_renderer_from_a_note() {
        let mut macros = Macros::default();
        assert_eq!(macros.expand(r"\genfrac{}{}{0pt}{}{a}{b}").unwrap(), r"\textcolor[RGB]{1,2,16}{\frac{a}{b}}");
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
        assert!(lowered(r"\genfrac{(}{)}{0pt}{}{n}{k}").contains(r"\left(\textcolor[RGB]{1,2,16}{\frac"));
        // Unsupported units are refused, not drawn as the default rule.
        let note = "$$\n\\genfrac{}{}{2em}{}{a}{b}\n$$";
        let resolved = pass::run(&olivin_markdown::syntax(note), note);
        assert!(resolved[0].source.starts_with(pass::ERROR), "{}", resolved[0].source);
    }
}
