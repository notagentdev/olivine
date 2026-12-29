//! A conservative grouped `\overwithdelims` lowering.

const MAX_DEPTH: usize = 64;

pub(super) fn expand(source: &str, budget: usize, limit: usize) -> Result<String, String> {
    let mut scanner = Scanner { text: source, at: 0, budget, limit };
    scanner.group(false, 0)
}

struct Scanner<'a> {
    text: &'a str,
    at: usize,
    budget: usize,
    limit: usize,
}

impl Scanner<'_> {
    fn push(&self, out: &mut String, text: &str) -> Result<(), String> {
        if out.len().saturating_add(text.len()) > self.limit {
            return Err("MathJax internal buffer size exceeded".into());
        }
        out.push_str(text);
        Ok(())
    }

    fn group(&mut self, nested: bool, depth: usize) -> Result<String, String> {
        if depth > MAX_DEPTH {
            return Err("Infix fraction nesting limit exceeded".into());
        }
        let mut out = String::new();
        let mut infix: Option<(usize, String, String, bool)> = None;
        let mut other_infix = false;
        let mut closed = false;
        while let Some(rest) = self.text.get(self.at..) {
            let Some(ch) = rest.chars().next() else { break };
            match ch {
                '%' => {
                    let len = rest.find('\n').map_or(rest.len(), |i| i + 1);
                    self.push(&mut out, rest.get(..len).unwrap_or_default())?;
                    self.at += len;
                }
                '{' => {
                    self.at += 1;
                    let child = self.group(true, depth + 1)?;
                    self.push(&mut out, "{")?;
                    self.push(&mut out, &child)?;
                    self.push(&mut out, "}")?;
                }
                '}' => {
                    if !nested {
                        return Err("Unmatched closing brace in infix fraction".into());
                    }
                    self.at += 1;
                    closed = true;
                    break;
                }
                '\\' => {
                    let Some((name, len)) = super::control(rest) else {
                        return Err("Incomplete command in infix fraction".into());
                    };
                    self.at += len;
                    match name {
                        "begin" | "end" | "left" | "right" => {
                            return Err(
                                "Environments and nested left/right are not supported with \\overwithdelims".into()
                            );
                        }
                        "overwithdelims" => {
                            if !nested || infix.is_some() || other_infix {
                                return Err("Invalid or duplicate infix fraction".into());
                            }
                            self.budget = self
                                .budget
                                .checked_sub(1)
                                .ok_or("MathJax maximum macro substitution count exceeded")?;
                            let left = self.delimiter()?;
                            let right = self.delimiter()?;
                            infix = Some((out.len(), left, right, false));
                        }
                        "atop" | "atopwithdelims" => {
                            if infix.is_some() || other_infix {
                                return Err("Invalid or duplicate infix fraction".into());
                            }
                            self.budget = self
                                .budget
                                .checked_sub(1)
                                .ok_or("MathJax maximum macro substitution count exceeded")?;
                            let (left, right) = if name == "atopwithdelims" {
                                (self.delimiter()?, self.delimiter()?)
                            } else {
                                (".".into(), ".".into())
                            };
                            infix = Some((out.len(), left, right, true));
                        }
                        "over" | "choose" | "above" | "abovewithdelims" => {
                            if infix.is_some() {
                                return Err("Duplicate infix fraction".into());
                            }
                            other_infix = true;
                            self.push(&mut out, rest.get(..len).unwrap_or_default())?;
                        }
                        _ => self.push(&mut out, rest.get(..len).unwrap_or_default())?,
                    }
                }
                _ => {
                    self.push(&mut out, rest.get(..ch.len_utf8()).unwrap_or_default())?;
                    self.at += ch.len_utf8();
                }
            }
        }
        if nested && !closed {
            return Err("Unclosed group in infix fraction".into());
        }
        if let Some((split, left, right, no_rule)) = infix {
            let numerator = out.get(..split).unwrap_or_default();
            let denominator = out.get(split..).unwrap_or_default().trim_start();
            let fraction = format!("\\frac{{{numerator}}}{{{denominator}}}");
            let fraction = if no_rule {
                crate::math::boxes::op(crate::math::boxes::NO_FRACTION_RULE, &fraction)
            } else {
                fraction
            };
            let mut result = String::new();
            for piece in ["\\left", &left, &fraction, "\\right", &right] {
                self.push(&mut result, piece)?;
            }
            Ok(result)
        } else {
            Ok(out)
        }
    }

    fn delimiter(&mut self) -> Result<String, String> {
        let rest = self.text.get(self.at..).unwrap_or_default();
        let spaces = rest.chars().take_while(|c| c.is_whitespace()).map(char::len_utf8).sum::<usize>();
        self.at += spaces;
        let rest = self.text.get(self.at..).unwrap_or_default();
        if rest.starts_with('\\') {
            let (name, len) = super::control(rest).ok_or("Missing infix delimiter")?;
            if !matches!(
                name,
                "{" | "}" | "|" | "langle" | "rangle" | "lfloor" | "rfloor" | "lceil" | "rceil" | "vert" | "Vert"
            ) {
                return Err("Unsupported infix delimiter".into());
            }
            self.at += len;
            return Ok(format!("\\{name} "));
        }
        let ch = rest.chars().next().ok_or("Missing infix delimiter")?;
        if !matches!(ch, '(' | ')' | '[' | ']' | '|' | '.' | '/' | '<' | '>') {
            return Err("Unsupported infix delimiter".into());
        }
        self.at += ch.len_utf8();
        Ok(ch.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::{super::Macros, expand};
    use crate::math::{Recipe, typeset};
    use std::sync::Arc;

    #[test]
    fn atop_typesets_without_its_rule_and_preserves_nested_rules() {
        for (input, rules) in [
            (r"{a\atop b}", 0),
            (r"x^{a\atop b}", 0),
            (r"{\frac{a}{b}\atop\frac{c}{d}}", 2),
            (r"{a\atopwithdelims() b}", 0),
        ] {
            let source = Macros::default().expand(input).unwrap();
            let formula = typeset(&Recipe { source: source.into(), display: true }).unwrap();
            assert_eq!(formula.svg.matches("<rect ").count(), rules, "{input}");
        }
        assert!(Macros::default().expand(r"{a\atop b\atop c}").is_err());
        assert!(Macros::default().expand(r"{a\atopwithdelims( b}").is_err());
    }

    #[test]
    fn grouped_fractions_typeset_as_native_equivalents() {
        for (input, expected) in [
            (r"{a\overwithdelims()b}", r"{\left(\frac{a}{b}\right)}"),
            (r"{{x+1}\overwithdelims[] {y^2}}", r"{\left[\frac{{x+1}}{{y^2}}\right]}"),
            (r"{a\overwithdelims\{\}b}", r"{\left\{ \frac{a}{b}\right\} }"),
        ] {
            let actual = Macros::default().expand(input).unwrap();
            assert_eq!(actual, expected);
            let a = typeset(&Recipe { source: Arc::from(actual), display: false }).unwrap();
            let b = typeset(&Recipe { source: Arc::from(expected), display: false }).unwrap();
            assert_eq!(a.svg, b.svg);
        }
    }

    #[test]
    fn refuses_ambiguous_malformed_and_unbounded_input() {
        for text in [
            r"a\overwithdelims()b",
            r"{a\overwithdelims()b\over c}",
            r"{a\overwithdelims?}b",
            r"{a\overwithdelims()b",
            r"{\begin{matrix}a\overwithdelims()b\end{matrix}}",
        ] {
            assert!(expand(text, 10, 1000).is_err(), "{text}");
        }
        assert!(expand(r"{a\overwithdelims()b}", 0, 1000).is_err());
        assert!(expand(r"{a\overwithdelims()b}", 10, 3).is_err());
    }

    #[test]
    fn preserves_overrides_comments_and_other_infix() {
        assert_eq!(Macros::default().expand(r"\newcommand{\overwithdelims}{x}\overwithdelims").unwrap(), "x");
        assert_eq!(
            expand("{a% } ignored\n\\overwithdelims()b}+{x\\over y}", 10, 1000).unwrap(),
            "{\\left(\\frac{a% } ignored\n}{b}\\right)}+{x\\over y}"
        );
    }
}
