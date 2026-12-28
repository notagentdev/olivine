//! Named AMS spacing commands expressed in primitives supported by the typesetter.

const SPACES: &[(&str, &str)] = &[
    ("medspace", r"\:"),
    ("negmedspace", r"\hspace{-4mu}"),
    ("negthickspace", r"\hspace{-5mu}"),
    ("negthinspace", r"\!"),
    ("nobreakspace", r"\ "),
    ("thickspace", r"\;"),
    ("thinspace", r"\,"),
];

/// The TeX that an AMS spacing name stands for, or `None` for every other name.
pub(super) fn replacement(name: &str) -> Option<&'static str> {
    SPACES.iter().find(|(command, _)| *command == name).map(|(_, tex)| *tex)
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
    fn only_the_ams_spacing_names_are_replaced() {
        for &(name, _) in SPACES {
            assert!(replacement(name).is_some(), "{name} is missing");
        }
        for other in
            ["space", "quad", "qquad", "enspace", "hspace", "negthin", "Thinspace", "thinspacee", "thinspace x"]
        {
            assert_eq!(replacement(other), None, "{other}");
        }
        // The widths are the ones TeX gives the names, not a space of any convenient size.
        assert_eq!(replacement("thinspace"), Some(r"\,"));
        assert_eq!(replacement("medspace"), Some(r"\:"));
        assert_eq!(replacement("thickspace"), Some(r"\;"));
        assert_eq!(replacement("negthinspace"), Some(r"\!"));
        assert_eq!(replacement("negmedspace"), Some(r"\hspace{-4mu}"));
        assert_eq!(replacement("negthickspace"), Some(r"\hspace{-5mu}"));
        assert_eq!(replacement("nobreakspace"), Some(r"\ "));
    }

    #[test]
    fn the_spaces_reach_the_renderer_from_a_note() {
        let mut errors = Vec::new();
        for &(name, tex) in SPACES {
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
                Ok(_) => errors.push(format!("{name} has no visible width")),
                Err(reason) => errors.push(format!("{name} failed with {reason}")),
            }
        }
        assert!(errors.is_empty(), "{}", errors.join("\n"));
    }

    #[test]
    fn each_space_is_exactly_as_wide_as_the_tex_it_stands_for() {
        let plain = width("ab");
        let mu = 1. / 18.;
        for (name, expected) in [
            (r"\thinspace", 3. * mu),
            (r"\medspace", 4. * mu),
            (r"\thickspace", 5. * mu),
            (r"\negthinspace", -3. * mu),
            (r"\negmedspace", -4. * mu),
            (r"\negthickspace", -5. * mu),
            (r"\nobreakspace", 1. / 3.),
        ] {
            let found = width(&format!("a{name} b")) - plain;
            assert!((found - expected).abs() < 1e-3, "{name} is {found} em, not {expected}");
        }
        // The same widths as the TeX each name stands for, read through the typesetter itself.
        assert!((width(r"a\thinspace b") - width(r"a\,b")).abs() < 1e-4);
        assert!((width(r"a\medspace b") - width(r"a\:b")).abs() < 1e-4);
        assert!((width(r"a\thickspace b") - width(r"a\;b")).abs() < 1e-4);
        assert!((width(r"a\negthinspace b") - width(r"a\!b")).abs() < 1e-4);
        assert!((width(r"a\negmedspace b") - width(r"a\hspace{-4mu}b")).abs() < 1e-4);
        assert!((width(r"a\negthickspace b") - width(r"a\hspace{-5mu}b")).abs() < 1e-4);
        assert!((width(r"a\nobreakspace b") - width(r"a\ b")).abs() < 1e-4);
    }

    #[test]
    fn the_substitution_keeps_its_place_and_lets_a_users_definition_win() {
        let mut macros = Macros::default();
        // The spaces after a control word are TeX's own, so the space follows `a` directly.
        assert_eq!(macros.expand(r"a\thinspace b").as_deref(), Ok(r"a\,b"));
        assert_eq!(macros.expand(r"a\negmedspace b").as_deref(), Ok(r"a\hspace{-4mu}b"));
        assert_eq!(macros.expand(r"\nobreakspace x").as_deref(), Ok(r"\ x"));
        // A longer name is another name, and its letter is not eaten.
        assert_eq!(macros.expand(r"a\thickspaceX").as_deref(), Ok(r"a\thickspaceX"));
        // A definition of the note comes before the built-in name, and stays.
        assert_eq!(macros.expand(r"\renewcommand{\thinspace}{\;}\thinspace").as_deref(), Ok(r"\;"));
        assert_eq!(macros.expand(r"\thinspace").as_deref(), Ok(r"\;"));
    }
}
