//! The negated relations that no character of the font writes as one glyph.
//!
//! Each name here is one half of a pair: a relation that has its own name (`\leqslant`, `\leqq`,
//! `\preceq`, `\subseteqq` and their mirrors) and the same relation struck through (`\nleqslant`,
//! `\nleqq`, `\npreceq`, `\nsubseteqq` and their mirrors). Unicode writes the struck form as the
//! relation followed by the combining long solidus overlay U+0338, and the bundled STIX Two Math has
//! that stroke, but the typesetter reads a combining mark as a character of its own and does not set
//! it over the relation before it: `≦̸` would draw the stroke beside the relation, at the wrong
//! height. So the two are written as the one plain TeX command that does set a stroke over the atom
//! after it, `\not`.
//!
//! `\not` centers U+0338 over the atom after it and takes that atom's class, so `\not\leqq` is a
//! relation drawn as the single character of `\nleqq` would be, space around it included: it is as
//! wide as `\leqq` and no wider, and a formula reads the same around both.
//!
//! The vertical arrows `\nuparrow` and `\ndownarrow` come from the `mathtools` extension. The
//! renderer has both arrows as relations and draws the same stroke over an atom with `\not`, so they
//! are lowered in the same way and keep their relation class and spacing.
//!
//! The four names that strike their relation with a vertical line rather than a slanted one —
//! `\lvertneqq`, `\gvertneqq`, `\varsubsetneqq`, `\varsupsetneqq` — are not here: `\not` draws the
//! slanted stroke, so writing them this way would draw a different glyph than the name asks for.
//! They stay as they are written, as does every command this file does not know.
//!
//! Names and meanings follow the MathJax `ams` and `mathtools` extensions. What is known is a name
//! and the TeX that
//! draws it, so a name takes no argument and there is nothing to scan; a formula that defines one of
//! these names itself comes first, and its definition wins.

/// Each name and the plain TeX that draws it. The space at the end stands where the name it replaces
/// stood alone: it ends the control word after it, so a letter that follows the name cannot join it,
/// and math mode sets no space there.
const NEGATED: &[(&str, &str)] = &[
    ("nleqq", "\\not\\leqq "),
    ("ngeqq", "\\not\\geqq "),
    ("nleqslant", "\\not\\leqslant "),
    ("ngeqslant", "\\not\\geqslant "),
    ("npreceq", "\\not\\preceq "),
    ("nsucceq", "\\not\\succeq "),
    ("nsubseteqq", "\\not\\subseteqq "),
    ("nsupseteqq", "\\not\\supseteqq "),
    ("nuparrow", "\\not\\uparrow "),
    ("ndownarrow", "\\not\\downarrow "),
];

/// The TeX that draws `name`, or `None` when this file does not know the name.
pub(super) fn replacement(name: &str) -> Option<&'static str> {
    NEGATED.iter().find(|(known, _)| *known == name).map(|(_, tex)| *tex)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{Recipe, macros::Macros, pass, typeset};

    /// The width in em of the display formula `body` after the pass of a note that holds only it.
    fn width(body: &str) -> f32 {
        let note = format!("$$\n{body}\n$$");
        let resolved = pass::run(&olivin_markdown::syntax(&note), &note);
        let formula = resolved.first().expect("display math");
        typeset(&Recipe { source: formula.source.clone(), display: true }).expect("typeset").width
    }

    #[test]
    fn only_the_relations_that_need_the_stroke_are_replaced() {
        for &(name, _) in NEGATED {
            assert!(replacement(name).is_some(), "{name} is missing");
        }
        // Each stroke stands over a relation that has a name of its own, written as the plain letters
        // of the name without the `n` where the relation is one character and with it where it is not;
        // the table holds the eight, and no name twice.
        for (name, tex) in [
            ("nleqq", r"\not\leqq "),
            ("ngeqq", r"\not\geqq "),
            ("nleqslant", r"\not\leqslant "),
            ("ngeqslant", r"\not\geqslant "),
            ("npreceq", r"\not\preceq "),
            ("nsucceq", r"\not\succeq "),
            ("nsubseteqq", r"\not\subseteqq "),
            ("nsupseteqq", r"\not\supseteqq "),
            ("nuparrow", r"\not\uparrow "),
            ("ndownarrow", r"\not\downarrow "),
        ] {
            assert_eq!(replacement(name), Some(tex), "{name}");
        }
        assert_eq!(NEGATED.len(), 10);
        for other in [
            "nleq",
            "ngeq",
            "nprec",
            "nsucc",
            "nsubset",
            "nsupset",
            "leqq",
            "nleqqq",
            "nleqq x",
            "Nleqq",
            "nuparrowx",
            "ndownarrowx",
            "nuparrow x",
            "Nuparrow",
            "lvertneqq",
            "gvertneqq",
            "varsubsetneqq",
            "varsupsetneqq",
        ] {
            assert_eq!(replacement(other), None, "{other}");
        }
    }

    #[test]
    fn a_letter_after_a_name_does_not_join_it_and_the_name_still_stands_alone() {
        let mut macros = Macros::default();
        // A longer name is another name, and is left as it stands.
        assert_eq!(macros.expand(r"a\nleqslantX").as_deref(), Ok(r"a\nleqslantX"));
        assert_eq!(macros.expand(r"\nleqqs").as_deref(), Ok(r"\nleqqs"));
        // A letter that follows the name is not eaten by the control word before it.
        assert_eq!(macros.expand(r"\nleqq x").as_deref(), Ok(r"\not\leqq x"));
        assert_eq!(macros.expand(r"a\nsupseteqq b").as_deref(), Ok(r"a\not\supseteqq b"));
        // A name at the end of the formula keeps the space that ends its control word.
        assert_eq!(macros.expand(r"\npreceq").as_deref(), Ok(r"\not\preceq "));
    }

    #[test]
    fn the_negated_relations_typeset_from_a_note() {
        let mut errors = Vec::new();
        for &(name, tex) in NEGATED {
            let note = format!("$$\na \\{name} b\n$$");
            let resolved = pass::run(&olivin_markdown::syntax(&note), &note);
            let Some(formula) = resolved.first() else {
                errors.push(format!("{name} was not read as a display formula"));
                continue;
            };
            if !formula.source.contains(tex.trim_end()) {
                errors.push(format!("{name} gave {:?}, which does not hold {tex:?}", formula.source));
                continue;
            }
            match typeset(&Recipe { source: formula.source.clone(), display: true }) {
                Ok(rendered) if rendered.width > 0. && rendered.svg.contains("path") => {}
                Ok(_) => errors.push(format!("{name} has no visible width")),
                Err(reason) => errors.push(format!("{name} failed with {reason}")),
            }
        }
        assert!(errors.is_empty(), "{}", errors.join("\n"));
    }

    #[test]
    fn the_stroke_is_centered_over_the_relation_and_no_wider_than_it() {
        // The stroke the replacement writes lies over the relation rather than beside it, so the
        // relation alone is as wide as the relation struck through it, and the letters around it keep
        // their distance: the stroke adds no width and takes the class of what it covers.
        for (name, plain) in [
            (r"\not\leqq", r"\leqq"),
            (r"\not\geqslant", r"\geqslant"),
            (r"\not\preceq", r"\preceq"),
            (r"\not\subseteqq", r"\subseteqq"),
        ] {
            let alone = width(name);
            let bare = width(plain);
            assert!((alone - bare).abs() < 1e-4, "{name} is {alone} em wide, {plain} is {bare}");
            let between = width(&format!("a{name} b"));
            let around = width(&format!("a{plain} b"));
            assert!((between - around).abs() < 1e-4, "{name} between letters is {between} em, {plain} is {around}");
        }
    }

    #[test]
    fn the_stroke_stands_inside_nested_commands() {
        let mut macros = Macros::default();
        assert_eq!(macros.expand(r"\frac{a\npreceq b}{c}").as_deref(), Ok(r"\frac{a\not\preceq b}{c}"));
        assert_eq!(macros.expand(r"x^{\nleqq}").as_deref(), Ok(r"x^{\not\leqq }"));
        assert_eq!(macros.expand(r"\left(\nsucceq\right)").as_deref(), Ok(r"\left(\not\succeq \right)"));
        // Nested in a note, each stroke is one atom of the formula it stands in.
        let note = "$$\n\\frac{1}{\\nleqslant x}\n$$";
        let resolved = pass::run(&olivin_markdown::syntax(note), note);
        let formula = resolved.first().expect("display math");
        assert!(formula.source.contains(r"\not\leqslant"), "{}", formula.source);
        let rendered = typeset(&Recipe { source: formula.source.clone(), display: true }).expect("typeset");
        assert!(rendered.width > 0. && rendered.svg.contains("path"));
    }

    #[test]
    fn the_negated_vertical_arrows_typeset_as_relations() {
        let mut macros = Macros::default();
        assert_eq!(macros.expand(r"a\nuparrow b").as_deref(), Ok(r"a\not\uparrow b"));
        assert_eq!(macros.expand(r"a\ndownarrow b").as_deref(), Ok(r"a\not\downarrow b"));
        assert_eq!(macros.expand(r"x^{\nuparrow}").as_deref(), Ok(r"x^{\not\uparrow }"));
        assert_eq!(macros.expand(r"\frac{a\nuparrow b}{c}").as_deref(), Ok(r"\frac{a\not\uparrow b}{c}"));

        for name in ["nuparrow", "ndownarrow"] {
            let note = format!("$$\na \\{name} b\n$$");
            let resolved = pass::run(&olivin_markdown::syntax(&note), &note);
            let formula = resolved.first().expect("display math");
            let rendered = typeset(&Recipe { source: formula.source.clone(), display: true }).expect("typeset");
            assert!(rendered.width > 0. && rendered.svg.contains("path"), "{name}");
        }
    }

    #[test]
    fn a_users_definition_of_a_negated_vertical_arrow_wins() {
        let mut macros = Macros::default();
        assert_eq!(macros.expand(r"\renewcommand{\nuparrow}{\uparrow}\nuparrow").as_deref(), Ok(r"\uparrow"));
        assert_eq!(macros.expand(r"\nuparrow").as_deref(), Ok(r"\uparrow"));
        let mut other_note = Macros::default();
        assert_eq!(other_note.expand(r"\nuparrow").as_deref(), Ok(r"\not\uparrow "));
    }

    #[test]
    fn the_substitution_keeps_its_place_and_lets_a_users_definition_win() {
        let mut macros = Macros::default();
        assert_eq!(macros.expand(r"a\nleqq b").as_deref(), Ok(r"a\not\leqq b"));
        // A definition of the note comes before this file's names, and stays.
        assert_eq!(macros.expand(r"\renewcommand{\nleqq}{\leqq}\nleqq").as_deref(), Ok(r"\leqq"));
        assert_eq!(macros.expand(r"\nleqq").as_deref(), Ok(r"\leqq"));
    }
}
