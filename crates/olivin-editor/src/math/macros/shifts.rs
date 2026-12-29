//! Bounded vertical shifts, marked for the post-layout box pass.

use crate::math::boxes;

pub(super) fn expand(source: &str, mut budget: usize, limit: usize) -> Result<String, String> {
    scan(source, &mut budget, limit, 0)
}

fn scan(source: &str, budget: &mut usize, limit: usize, depth: usize) -> Result<String, String> {
    if depth > 64 {
        return Err("Math shift nesting limit exceeded".into());
    }
    let mut out = String::new();
    let mut at = 0;
    while let Some(rest) = source.get(at..) {
        let Some(slash) = rest.find('\\') else {
            push(&mut out, rest, limit)?;
            break;
        };
        push(&mut out, rest.get(..slash).unwrap_or_default(), limit)?;
        let command = rest.get(slash..).unwrap_or_default();
        let Some((name, len)) = super::control(command) else {
            push(&mut out, command, limit)?;
            break;
        };
        at += slash + len;
        if !matches!(name, "raise" | "lower") {
            push(&mut out, command.get(..len).unwrap_or_default(), limit)?;
            continue;
        }
        *budget = budget.checked_sub(1).ok_or("MathJax maximum macro substitution count exceeded")?;
        let after = source.get(at..).unwrap_or_default();
        let (amount, used) = dimension(after).ok_or_else(|| format!("Unsupported dimension for \\{name}"))?;
        at += used;
        let after = source.get(at..).unwrap_or_default();
        let spaces = super::skip_spaces(after);
        let body = after.get(spaces..).unwrap_or_default();
        if !body.starts_with('{') {
            return Err(format!("Missing group for \\{name}"));
        }
        let (body, used) = super::group(body).ok_or_else(|| format!("Unclosed group for \\{name}"))?;
        at += spaces + used;
        let body = scan(body, budget, limit, depth + 1)?;
        let amount = if name == "lower" { -amount } else { amount };
        push(&mut out, &boxes::raise(amount, &body), limit)?;
    }
    Ok(out)
}

fn dimension(source: &str) -> Option<(f32, usize)> {
    let spaces = super::skip_spaces(source);
    let rest = source.get(spaces..)?;
    let (text, used, grouped) = if rest.starts_with('{') {
        let (body, len) = super::group(rest)?;
        (body.trim(), len, true)
    } else {
        (rest, 0, false)
    };
    let number_len = text.chars().take_while(|ch| ch.is_ascii_digit() || matches!(ch, '+' | '-' | '.')).count();
    let value = text.get(..number_len)?.parse::<f32>().ok()?;
    // The layout engine uses ten TeX points per em. Bound the converted
    // distance so it still fits the signed hundredths in the box marker.
    let units = text.get(number_len..)?;
    let number = match units.get(..2)? {
        "em" => value,
        "pt" => value / 10.,
        "mu" => value / 18.,
        _ => return None,
    };
    if !number.is_finite() || number.abs() > 1.27 {
        return None;
    }
    let after = units.get(2..)?;
    if (grouped && !after.trim().is_empty()) || (!grouped && after.starts_with(|ch: char| ch.is_ascii_alphabetic())) {
        return None;
    }
    Some((number, spaces + if grouped { used } else { number_len + 2 }))
}

fn push(out: &mut String, text: &str, limit: usize) -> Result<(), String> {
    if out.len().saturating_add(text.len()) > limit {
        return Err("MathJax internal buffer size exceeded".into());
    }
    out.push_str(text);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{super::Macros, boxes, expand};
    use crate::math::{Recipe, layout, typeset};
    use std::sync::Arc;

    #[test]
    fn shifts_move_baselines_and_refit_boxes() {
        let plain = layout(&Recipe { source: Arc::from("x"), display: false }).unwrap();
        for (command, raised) in [(r"\raise.5em{x}", true), (r"\lower{.5em}{x}", false)] {
            let source = Macros::default().expand(command).unwrap();
            let recipe = Recipe { source: Arc::from(source), display: false };
            let node = layout(&recipe).unwrap();
            assert!((boxes::em(&node.width) - boxes::em(&plain.width)).abs() < 0.001, "{command}");
            if raised {
                assert!(boxes::em(&node.height) > boxes::em(&plain.height));
            } else {
                assert!(boxes::em(&node.depth) > boxes::em(&plain.depth));
            }
            assert!(!typeset(&recipe).unwrap().svg.contains("rgb(1,3,"));
        }
    }

    #[test]
    fn nested_signed_zero_override_and_boundaries() {
        let mut macros = Macros::default();
        let nested = macros.expand(r"\raise{-0.5em}{a\lower0em{{b\{c}}}").unwrap();
        assert!(nested.contains(&boxes::raise(0., r"{b\{c}")));
        assert!(nested.contains("1,3,78"));
        assert_eq!(macros.expand(r"\raisemore").unwrap(), r"\raisemore");
        assert_eq!(macros.expand(r"\newcommand{\raise}{z}\raise").unwrap(), "z");
    }

    #[test]
    fn shifts_convert_points_and_math_units_before_checking_the_bound() {
        let mut macros = Macros::default();
        for unit in ["1pt", "1.8mu", ".1em"] {
            assert_eq!(macros.expand(&format!(r"\raise{unit}{{x}}")).unwrap(), boxes::raise(0.1, "x"));
        }
    }

    #[test]
    fn shifts_reject_unsupported_dimensions_and_missing_groups() {
        for source in [
            r"\raise1.28em{x}",
            r"\raise13pt{x}",
            r"\raise1zz{x}",
            r"\raise{1em extra}{x}",
            r"\raise1em x",
            r"\lower.5em{x",
            r"\raise1emfoo{x}",
        ] {
            assert!(Macros::default().expand(source).is_err(), "{source}");
        }
        assert!(expand(r"\raise1em{x}", 0, 1000).is_err());
        assert!(expand(r"\raise1em{x}", 10, 2).is_err());
    }
}
