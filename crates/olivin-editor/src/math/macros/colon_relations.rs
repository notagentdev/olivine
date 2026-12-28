//! Colon relations from mathtools use STIX Two Math glyphs. Multi-symbol forms
//! use literal characters so a following variable cannot extend a control word.

const RELATIONS: &[(&str, &str)] = &[
    ("approxcolon", "≈:"),
    ("Approxcolon", "≈::"),
    ("colonapprox", ":≈"),
    ("Colonapprox", "::≈"),
    ("colondash", "∹"),
    ("Colondash", "::-"),
    ("coloneq", "∹"),
    ("Coloneq", "::-"),
    ("coloneqq", "≔"),
    ("Coloneqq", "⩴"),
    ("colonsim", ":∼"),
    ("Colonsim", "::∼"),
    ("dashcolon", "-:"),
    ("Dashcolon", "-::"),
    ("dblcolon", "∷"),
    ("eqcolon", "-:"),
    ("Eqcolon", "-::"),
    ("eqqcolon", "≕"),
    ("Eqqcolon", "=::"),
    ("simcolon", "∼:"),
    ("Simcolon", "∼::"),
    ("ordinarycolon", ":"),
    ("vcentercolon", "∶"),
];

/// The TeX that a `mathtools` colon relation stands for, or `None` for every other name.
pub(super) fn replacement(name: &str) -> Option<&'static str> {
    RELATIONS.iter().find(|(command, _)| *command == name).map(|(_, tex)| *tex)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{Recipe, macros::Macros, pass, typeset};

    #[test]
    fn only_the_colon_relations_are_replaced() {
        for &(name, _) in RELATIONS {
            assert!(replacement(name).is_some(), "{name} is missing");
        }
        for other in
            ["colon", "Colon", "sim", "approx", "coloneqql", "Eqqcolonx", "dblrando", "MTThinColon", "vcentcolon"]
        {
            assert_eq!(replacement(other), None, "{other}");
        }
    }

    #[test]
    fn colon_relations_reach_the_renderer_from_a_note() {
        let mut errors = Vec::new();
        for &(name, tex) in RELATIONS {
            let note = format!("$$\na \\{name} b\n$$");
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
    fn the_substitution_keeps_its_place_and_lets_a_users_definition_win() {
        let mut macros = Macros::default();
        // The spaces after a control word are TeX's own, so the relation follows `a` directly.
        assert_eq!(macros.expand(r"a\coloneqq b").as_deref(), Ok("a≔b"));
        assert_eq!(macros.expand(r"\colonsim b").as_deref(), Ok(":∼b"));
        assert_eq!(macros.expand(r"a\ordinarycolon b").as_deref(), Ok("a:b"));
        assert_eq!(macros.expand(r"a\vcentercolon b").as_deref(), Ok("a∶b"));
        assert_eq!(macros.expand(r"\vcentercolonx").as_deref(), Ok(r"\vcentercolonx"));
        assert_eq!(macros.expand(r"\renewcommand{\vcentercolon}{y}\vcentercolon").as_deref(), Ok("y"));
        assert_eq!(macros.expand(r"\ordinarycolonx").as_deref(), Ok(r"\ordinarycolonx"));
        assert_eq!(macros.expand(r"\renewcommand{\ordinarycolon}{x}\ordinarycolon").as_deref(), Ok("x"));
        assert_eq!(macros.expand(r"\renewcommand{\coloneqq}{\mathrel{:=}}\coloneqq").as_deref(), Ok(r"\mathrel{:=}"));
    }
}
