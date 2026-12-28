//! The lengths of CSS: `px`, `em`, `rem`, `%`, `pt` and the like, their sum
//! with `calc()`, and the four sides of a box. A snippet writes lengths for the
//! spacing, the borders and the radius of what a note is made of.

use gpui::Hsla;

use super::colour::colour;

/// A length as written: `px`, `em`, `rem`, `%`, `pt`, or a bare number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    Px(f32),
    Em(f32),
    Rem(f32),
    Percent(f32),
    Auto,
}

impl Length {
    /// The length in pixels: `em` of `font`, `rem` of `root`, `%` of `whole`.
    pub fn px(self, font: f32, root: f32, whole: f32) -> Option<f32> {
        match self {
            Self::Px(value) => Some(value),
            Self::Em(value) => Some(value * font),
            Self::Rem(value) => Some(value * root),
            Self::Percent(value) => Some(value / 100. * whole),
            Self::Auto => None,
        }
    }
}

/// A length of CSS, or of an old attribute, where a bare number is pixels.
pub fn length(value: &str) -> Option<Length> {
    let value = value.trim().to_ascii_lowercase();
    if value == "auto" {
        return Some(Length::Auto);
    }
    let split = value.find(|ch: char| !(ch.is_ascii_digit() || matches!(ch, '.' | '-' | '+'))).unwrap_or(value.len());
    // Beyond this no length is of use, and sums of them stay numbers.
    let number = value.get(..split)?.parse::<f32>().ok().filter(|number| number.is_finite())?.clamp(-1e6, 1e6);
    Some(match value.get(split..)?.trim() {
        "" | "px" => Length::Px(number),
        "em" => Length::Em(number),
        "rem" => Length::Rem(number),
        "%" => Length::Percent(number),
        "pt" => Length::Px(number * 96. / 72.),
        "pc" => Length::Px(number * 16.),
        "in" => Length::Px(number * 96.),
        "cm" => Length::Px(number * 96. / 2.54),
        "mm" => Length::Px(number * 96. / 25.4),
        "ex" | "ch" => Length::Em(number / 2.),
        _ => return None,
    })
}

/// The one to four lengths of `margin` and `padding`: top, right, bottom, left.
pub fn sides(value: &str) -> Option<[Length; 4]> {
    let parts = value.split_whitespace().map(length).collect::<Option<Vec<_>>>()?;
    Some(match parts.as_slice() {
        [all] => [*all; 4],
        [block, inline] => [*block, *inline, *block, *inline],
        [top, inline, bottom] => [*top, *inline, *bottom, *inline],
        [top, right, bottom, left] => [*top, *right, *bottom, *left],
        _ => return None,
    })
}

/// The parts of a `border`: its width, its style and its colour, in any order.
pub fn border(value: &str) -> Option<(Option<Length>, Option<bool>, Option<Hsla>)> {
    let mut width = None;
    let mut drawn = None;
    let mut colour_of = None;
    for part in split_outside_parens(value) {
        let lower = part.to_ascii_lowercase();
        match lower.as_str() {
            "none" | "hidden" => drawn = Some(false),
            "solid" | "dashed" | "dotted" | "double" | "groove" | "ridge" | "inset" | "outset" => drawn = Some(true),
            "thin" => width = Some(Length::Px(1.)),
            "medium" => width = Some(Length::Px(3.)),
            "thick" => width = Some(Length::Px(5.)),
            _ => {
                if let Some(found) = length(part) {
                    width = Some(found);
                } else if let Some(found) = colour(part) {
                    colour_of = Some(found);
                } else {
                    return None;
                }
            }
        }
    }
    Some((width, drawn, colour_of))
}

/// The words of a value, with a function such as `rgb(1 2 3)` as one word.
pub fn split_outside_parens(value: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = None;
    for (at, ch) in value.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if ch.is_whitespace() && depth == 0 {
            if let Some(from) = start.take() {
                parts.extend(value.get(from..at));
            }
        } else if start.is_none() {
            start = Some(at);
        }
    }
    if let Some(from) = start {
        parts.extend(value.get(from..));
    }
    parts
}

/// The sum CSS writes as `calc(1em - 2px)`: the terms of a sum, a difference,
/// a product or a quotient, each in pixels, since a snippet asks for pixels.
/// A percentage is of `whole`, and a length that cannot be known in pixels,
/// such as `auto`, makes the whole sum unknown.
pub fn calc(value: &str, font: f32, root: f32, whole: f32) -> Option<Length> {
    let value = value.trim();
    if !value.get(..5)?.eq_ignore_ascii_case("calc(") {
        return None;
    }
    let body = value.get(5..)?.strip_suffix(')')?.trim();
    let terms = terms_of(body)?;
    sum(&terms, font, root, whole)
}

/// The terms of a `calc()`, each with the operator before it, functions such
/// as `calc()` inside `calc()` kept whole.
fn terms_of(body: &str) -> Option<Vec<(char, &str)>> {
    let mut terms = Vec::new();
    let mut depth = 0usize;
    let mut operator = '+';
    let mut start: Option<usize> = None;
    for (at, ch) in body.char_indices() {
        if depth == 0 {
            let inside = match ch {
                '(' | ')' => true,
                _ => false,
            };
            if !inside {
                if ch.is_whitespace() {
                    if let Some(from) = start.take() {
                        push(&mut terms, operator, body.get(from..at)?)?;
                    }
                    continue;
                }
                if matches!(ch, '+' | '-' | '*' | '/') {
                    if let Some(from) = start.take() {
                        push(&mut terms, operator, body.get(from..at)?)?;
                        operator = ch;
                        continue;
                    }
                    // The space before the operator already ended the term.
                    if !terms.is_empty() {
                        operator = ch;
                        continue;
                    }
                }
            }
        }
        match ch {
            '(' => depth = depth.saturating_add(1),
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if start.is_none() {
            start = Some(at);
        }
    }
    if let Some(from) = start {
        push(&mut terms, operator, body.get(from..)?)?;
    }
    (!terms.is_empty()).then_some(terms)
}

fn push<'a>(terms: &mut Vec<(char, &'a str)>, operator: char, term: &'a str) -> Option<()> {
    let term = term.trim();
    if !term.is_empty() {
        terms.push((operator, term));
    }
    Some(())
}

/// The value of the terms, products and quotients first.
fn sum(terms: &[(char, &str)], font: f32, root: f32, whole: f32) -> Option<Length> {
    let value = |term: &str| -> Option<f32> {
        if term.get(..5).is_some_and(|head| head.eq_ignore_ascii_case("calc(")) {
            return calc(term, font, root, whole)?.px(font, root, whole);
        }
        length(term)?.px(font, root, whole)
    };
    let mut total = 0.;
    let mut sign = 1.;
    let mut pending: Option<f32> = None;
    for (operator, term) in terms {
        let number = value(term)?;
        match operator {
            '*' => pending = Some(pending? * number),
            '/' => {
                if number == 0. {
                    return None;
                }
                pending = Some(pending? / number);
            }
            _ => {
                if let Some(before) = pending.take() {
                    total += sign * before;
                }
                sign = if *operator == '-' { -1. } else { 1. };
                pending = Some(number);
            }
        }
    }
    total += sign * pending?;
    Some(Length::Px(total.clamp(-1e6, 1e6)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_length_keeps_its_unit() {
        assert_eq!(length("12px"), Some(Length::Px(12.)));
        assert_eq!(length(" 1.5em "), Some(Length::Em(1.5)));
        assert_eq!(length("50%"), Some(Length::Percent(50.)));
        assert_eq!(length("auto"), Some(Length::Auto));
        assert_eq!(length("12"), Some(Length::Px(12.)));
        assert_eq!(length("12 sn"), None);
        assert_eq!(Length::Em(2.).px(10., 16., 100.), Some(20.));
        assert_eq!(Length::Rem(2.).px(10., 16., 100.), Some(32.));
        assert_eq!(Length::Percent(50.).px(10., 16., 100.), Some(50.));
        assert_eq!(Length::Auto.px(10., 16., 100.), None);
    }

    #[test]
    fn sides_grow_from_one_to_four() {
        assert_eq!(sides("2px").map(|s| s[0]), Some(Length::Px(2.)));
        let four = sides("1px 2px 3px 4px").expect("four sides");
        assert_eq!(four.map(|side| side.px(1., 1., 1.)), [Some(1.), Some(2.), Some(3.), Some(4.)]);
        assert_eq!(
            sides("1px 2px").map(|s| s.map(|s| s.px(1., 1., 1.))),
            Some([Some(1.), Some(2.), Some(1.), Some(2.)])
        );
        assert_eq!(sides("not"), None);
    }

    #[test]
    fn a_border_is_its_width_its_style_and_its_colour() {
        let (width, drawn, colour_of) = border("1px solid red").expect("a border");
        assert_eq!(width, Some(Length::Px(1.)));
        assert_eq!(drawn, Some(true));
        assert!(colour_of.is_some(), "red");
        assert_eq!(border("none").map(|b| b.1), Some(Some(false)));
    }

    #[test]
    fn a_calc_is_the_sum_of_its_terms_in_pixels() {
        assert_eq!(calc("calc(1em - 2px)", 20., 16., 0.).and_then(|l| l.px(20., 16., 0.)), Some(18.));
        assert_eq!(calc("calc(100% - 2px)", 16., 16., 300.).and_then(|l| l.px(16., 16., 300.)), Some(298.));
        assert_eq!(calc("calc(2 * 3px)", 16., 16., 0.).and_then(|l| l.px(16., 16., 0.)), Some(6.));
        assert_eq!(calc("calc(8px / 2)", 16., 16., 0.).and_then(|l| l.px(16., 16., 0.)), Some(4.));
        assert_eq!(calc("calc(4px / 0)", 16., 16., 0.), None);
        assert_eq!(calc("calc(auto + 1px)", 16., 16., 0.), None);
        assert_eq!(calc("1em", 16., 16., 0.), None);
    }

    #[test]
    fn words_are_split_outside_the_functions_that_hold_spaces() {
        assert_eq!(split_outside_parens("1px solid rgb(1 2 3)"), ["1px", "solid", "rgb(1 2 3)"]);
        assert_eq!(split_outside_parens("  ").len(), 0);
    }
}
