//! Blackboard-bold Greek symbols with dedicated glyphs in STIX Two Math.
//!
//! Other bboldx Greek letters and the bold-blackboard alphabet have no corresponding
//! double-struck Unicode character here; leaving their names intact avoids a plain glyph.

/// The exact bboldx command name and the corresponding double-struck character.
pub(super) fn replacement(name: &str) -> Option<&'static str> {
    match name {
        "bbgamma" => Some("ℽ"),
        "bbGamma" => Some("ℾ"),
        "bbpi" => Some("ℼ"),
        "bbPi" => Some("ℿ"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::replacement;
    use crate::math::{Recipe, macros::Macros, pass, typeset};

    #[test]
    fn blackboard_greek_glyphs_are_present_and_render() {
        let font = latex_rust::MathFont::stix_two_math().expect("the bundled math font");
        for (name, glyph) in [("bbgamma", 'ℽ'), ("bbGamma", 'ℾ'), ("bbpi", 'ℼ'), ("bbPi", 'ℿ')] {
            assert_eq!(replacement(name), Some(glyph.to_string().as_str()));
            assert!(font.glyph(glyph).is_ok(), "{name}: missing {glyph}");
            let rendered = typeset(&Recipe { source: glyph.to_string().into(), display: true })
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            assert!(rendered.width > 0. && rendered.svg.contains("path"), "{name}");
        }
    }

    #[test]
    fn substitutions_reach_notes_and_respect_boundaries_and_overrides() {
        let note = "$$\na \\bbGamma b + \\bbpi\n$$";
        let formulas = pass::run(&olivin_markdown::syntax(note), note);
        let formula = formulas.first().expect("display formula");
        assert!(formula.source.contains('ℾ') && formula.source.contains('ℼ'));
        let rendered = typeset(&Recipe { source: formula.source.clone(), display: true }).expect("rendering");
        assert!(rendered.width > 0. && rendered.svg.contains("path"));
        let mut macros = Macros::default();
        assert_eq!(macros.expand(r"\bbGammaX\bbPi x").as_deref(), Ok(r"\bbGammaXℿx"));
        assert_eq!(macros.expand(r"\renewcommand{\bbPi}{Q}\bbPi").as_deref(), Ok("Q"));
    }

    #[test]
    fn unsupported_and_partial_names_are_not_substituted() {
        for name in ["bb", "bbgammax", "bbGAMMA", "bbPiX", "bbSigma", "bbalpha", "bfbbgamma", "txtbbgamma"] {
            assert_eq!(replacement(name), None, "{name}");
        }
    }
}
