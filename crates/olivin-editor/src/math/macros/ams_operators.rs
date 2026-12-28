//! Argument-free AMS operators. The variable limit operators put an arrow
//! below the limit, following the MathJax AMS definitions.
//! <https://github.com/mathjax/MathJax-src/blob/master/ts/input/tex/ams/AmsMappings.ts>

// A space after a final control word keeps the next variable separate.
const OPERATORS: &[(&str, &str)] = &[
    ("idotsint", r"\int\cdots\int "),
    ("injlim", r"\operatorname{inj lim}\limits "),
    ("projlim", r"\operatorname{proj lim}\limits "),
    ("varinjlim", r"\underrightarrow{\lim}"),
    ("varprojlim", r"\underleftarrow{\lim}"),
    ("varliminf", r"\underline{\lim}"),
    ("varlimsup", r"\overline{\lim}"),
];

/// The TeX that an `amsmath` operator stands for, or `None` for every other name.
pub(super) fn replacement(name: &str) -> Option<&'static str> {
    OPERATORS.iter().find(|(command, _)| *command == name).map(|(_, tex)| *tex)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{Recipe, macros::Macros, pass, typeset};

    #[test]
    fn only_the_argument_free_ams_operators_are_replaced() {
        for &(name, _) in OPERATORS {
            assert!(replacement(name).is_some(), "{name} is missing");
        }
        for other in ["injli", "injlims", "projlims", "varinj", "varlim", "idotsintx", "lim", "limsup", "int"] {
            assert_eq!(replacement(other), None, "{other}");
        }
    }

    #[test]
    fn the_operators_typeset_from_a_note_with_their_scripts() {
        let mut errors = Vec::new();
        for &(name, tex) in OPERATORS {
            let note = format!("$$\nx = \\{name}_{{i\\in I}} a_i\n$$");
            let resolved = pass::run(&olivin_markdown::syntax(&note), &note);
            let Some(formula) = resolved.first() else {
                errors.push(format!("{name} was not read as a display formula"));
                continue;
            };
            if !formula.source.contains(tex) {
                errors.push(format!("{name} gave {:?}, which does not hold {tex:?}", formula.source));
                continue;
            }
            match typeset(&Recipe { source: formula.source.clone(), display: true }) {
                Ok(rendered) if rendered.width > 0. && rendered.svg.contains("path") => {}
                Ok(_) => errors.push(format!("{name} has no visible glyph")),
                Err(reason) => errors.push(format!("{name} failed with {reason}")),
            }
        }
        assert!(errors.is_empty(), "{}", errors.join("\n"));
    }

    #[test]
    fn a_letter_after_an_operator_never_joins_its_name() {
        let mut macros = Macros::default();
        let mut errors = Vec::new();
        for &(name, _) in OPERATORS {
            match macros.expand(&format!("\\{name} x")) {
                Err(reason) => errors.push(format!("{name} failed with {reason}")),
                // The spaces after a control word are TeX's own, so only the letter is left after it.
                Ok(expanded) if expanded.ends_with("}x") || expanded.ends_with(" x") => {}
                Ok(expanded) => errors.push(format!("{name} gave {expanded:?}, whose last word swallows the x")),
            }
        }
        assert!(errors.is_empty(), "{}", errors.join("\n"));
    }

    #[test]
    fn the_substitution_keeps_its_place_and_lets_a_users_definition_win() {
        let mut macros = Macros::default();
        assert_eq!(macros.expand(r"\injlim x").as_deref(), Ok(r"\operatorname{inj lim}\limits x"));
        assert_eq!(macros.expand(r"\varinjlim x").as_deref(), Ok(r"\underrightarrow{\lim}x"));
        assert_eq!(macros.expand(r"\varprojlim x").as_deref(), Ok(r"\underleftarrow{\lim}x"));
        assert_eq!(macros.expand(r"\varlimsup_{n} y").as_deref(), Ok(r"\overline{\lim}_{n} y"));
        assert_eq!(macros.expand(r"\renewcommand{\injlim}{Q}\injlim").as_deref(), Ok("Q"));
    }
}
