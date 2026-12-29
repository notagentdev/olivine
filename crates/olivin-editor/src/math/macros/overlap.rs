//! Mathtools zero-width boxes, marked for the post-layout box pass.

use crate::math::boxes;

pub(super) fn expand(source: &str, mut budget: usize, limit: usize) -> Result<String, String> {
    scan(source, &mut budget, limit, 0)
}

fn scan(source: &str, budget: &mut usize, limit: usize, depth: usize) -> Result<String, String> {
    if depth > 64 {
        return Err("Math overlap nesting limit exceeded".into());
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
        let code = match name {
            "mathllap" => boxes::LLAP,
            "mathrlap" => boxes::RLAP,
            "mathclap" => boxes::CLAP,
            _ => {
                push(&mut out, command.get(..len).unwrap_or_default(), limit)?;
                continue;
            }
        };
        *budget = budget.checked_sub(1).ok_or("MathJax maximum macro substitution count exceeded")?;
        let after = source.get(at..).unwrap_or_default();
        if after.trim_start().starts_with('[') {
            return Err(format!("Optional style for \\{name} is not supported"));
        }
        let (body, used) =
            super::argument(after).ok_or_else(|| format!("Missing or unclosed argument for \\{name}"))?;
        at += used;
        let body = scan(&body, budget, limit, depth + 1)?;
        let marked = boxes::op(code, &body);
        push(&mut out, &marked, limit)?;
    }
    Ok(out)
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
    use latex_rust::{BoxContent, MathBox};
    use std::sync::Arc;

    fn advances(node: &MathBox, x: f32, out: &mut Vec<(char, f32, f32)>) {
        match &node.content {
            BoxContent::Glyph { ch, .. } => out.push((*ch, x, x + boxes::em(&node.width))),
            BoxContent::HList(kids) => {
                let mut at = x;
                for kid in kids {
                    advances(kid, at, out);
                    at += boxes::em(&kid.width);
                }
            }
            BoxContent::VList(kids) | BoxContent::Overlap(kids) => kids.iter().for_each(|kid| advances(kid, x, out)),
            BoxContent::Color(_, inner) | BoxContent::BackColor(_, inner) => advances(inner, x, out),
            _ => {}
        }
    }

    #[test]
    fn rendered_laps_have_zero_width_and_correct_positions() {
        for (command, factor) in [("mathllap", -1.0), ("mathrlap", 0.0), ("mathclap", -0.5)] {
            let input = format!("\\{command}{{x}}y");
            let source = Macros::default().expand(&input).unwrap();
            let recipe = Recipe { source: Arc::from(source), display: false };
            let node = layout(&recipe).unwrap();
            let plain = layout(&Recipe { source: Arc::from("y"), display: false }).unwrap();
            assert!((boxes::em(&node.width) - boxes::em(&plain.width)).abs() < 0.001, "{command}");
            let mut glyphs = Vec::new();
            advances(&node, 0., &mut glyphs);
            let x = glyphs.iter().find(|(ch, _, _)| *ch == '𝑥').unwrap();
            let y = glyphs.iter().find(|(ch, _, _)| *ch == '𝑦').unwrap();
            assert!((x.1 - y.1 - factor * (x.2 - x.1)).abs() < 0.001, "{command}: {glyphs:?}");
            let rendered = typeset(&recipe).unwrap();
            assert!(!rendered.svg.contains("rgb(1,2,"));
        }
    }

    #[test]
    fn nested_overrides_and_boundaries() {
        let mut macros = Macros::default();
        let nested = macros.expand(r"\mathclap{a\mathllap{b}}").unwrap();
        assert!(nested.contains(&boxes::op(boxes::LLAP, "b")));
        assert!(nested.contains("1,2,15"));
        assert_eq!(macros.expand(r"\mathclapmore").unwrap(), r"\mathclapmore");
        assert_eq!(macros.expand(r"\newcommand{\mathclap}{z}\mathclap").unwrap(), "z");
    }

    #[test]
    fn rejects_optional_style_missing_arguments_and_limits() {
        for source in [r"\mathclap[\scriptstyle]{x}", r"\mathllap", r"\mathrlap{a"] {
            assert!(Macros::default().expand(source).is_err(), "{source}");
        }
        assert!(expand(r"\mathclap{x}", 0, 1000).is_err());
        assert!(expand(r"\mathclap{x}", 10, 2).is_err());
    }
}
