//! The fixed-width mhchem arrows whose ordinary TeX equivalents the typesetter supports.
//!
//! The extensible and paired arrows are not replaced here: their labels and geometry need more
//! than a fixed arrow glyph.

pub(super) fn replacement(name: &str) -> Option<&'static str> {
    Some(match name {
        "mhchemleftarrow" => "\\leftarrow ",
        "mhchemrightarrow" => "\\rightarrow ",
        "mhchemleftrightarrow" => "\\leftrightarrow ",
        "mhchemlongleftarrow" => "\\longleftarrow ",
        "mhchemlongrightarrow" => "\\longrightarrow ",
        "mhchemlongleftrightarrow" => "\\longleftrightarrow ",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::Macros;
    use crate::math::{Recipe, typeset};

    #[test]
    fn fixed_arrows_expand_and_typeset() {
        for (name, arrow) in [
            ("mhchemleftarrow", "leftarrow"),
            ("mhchemrightarrow", "rightarrow"),
            ("mhchemleftrightarrow", "leftrightarrow"),
            ("mhchemlongleftarrow", "longleftarrow"),
            ("mhchemlongrightarrow", "longrightarrow"),
            ("mhchemlongleftrightarrow", "longleftrightarrow"),
        ] {
            let input = format!("a\\{name} b");
            let expanded = Macros::default().expand(&input).unwrap();
            assert_eq!(expanded, format!("a\\{arrow} b"));
            assert!(typeset(&Recipe { source: Arc::from(expanded), display: false }).is_ok(), "{name}");
        }
    }

    #[test]
    fn names_keep_boundaries_and_can_be_overridden() {
        let mut macros = Macros::default();
        assert_eq!(macros.expand(r"\mhchemleftarrowtail").unwrap(), r"\mhchemleftarrowtail");
        assert_eq!(macros.expand(r"\newcommand{\mhchemleftarrow}{x}\mhchemleftarrow").unwrap(), "x");
        assert_eq!(macros.expand(r"{\mhchemrightarrow}^2").unwrap(), r"{\rightarrow }^2");
    }
}
