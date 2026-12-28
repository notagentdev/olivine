//! Base comparison and delimiter names lowered to the backend's native tokens.

pub(super) fn replacement(name: &str) -> Option<&'static str> {
    Some(match name {
        "lt" => "<",
        "gt" => ">",
        "lbrace" => r"\{",
        "rbrace" => r"\}",
        "lbrack" => "[",
        "rbrack" => "]",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::Macros;
    use crate::math::{Recipe, typeset};

    fn equivalent(input: &str, native: &str) {
        let expanded = Macros::default().expand(input).unwrap();
        assert_eq!(expanded, native);
        let actual = typeset(&Recipe { source: Arc::from(expanded), display: false }).unwrap();
        let expected = typeset(&Recipe { source: Arc::from(native), display: false }).unwrap();
        assert_eq!(actual.width, expected.width, "{input}");
        assert_eq!(actual.svg, expected.svg, "{input}");
    }

    #[test]
    fn comparison_names_typeset_as_native_relations() {
        equivalent(r"a\lt b+c\gt d", "a<b+c>d");
        equivalent(r"{x\lt y}_{a\gt b}", "{x<y}_{a>b}");
    }

    #[test]
    fn delimiter_names_typeset_as_native_delimiters() {
        equivalent(r"\lbrace x\rbrace + \lbrack y\rbrack", r"\{x\}+ [y]");
        equivalent(
            r"\left\lbrace \left\lbrack x^2\right\rbrack _i\right\rbrace ^2",
            r"\left\{\left[x^2\right]_i\right\}^2",
        );
    }

    #[test]
    fn names_respect_control_word_boundaries_groups_and_overrides() {
        let mut macros = Macros::default();
        assert_eq!(macros.expand(r"\ltx+\lbracelet+\rbrackets").unwrap(), r"\ltx+\lbracelet+\rbrackets");
        assert_eq!(macros.expand(r"{\lt}{\gt}{\lbrace}{\rbrace}{\lbrack}{\rbrack}").unwrap(), r"{<}{>}{\{}{\}}{[}{]}");
        assert_eq!(macros.expand(r"\newcommand{\lt}{z}\lt").unwrap(), "z");
        assert_eq!(macros.expand(r"\newcommand{\lbrace}{q}\lbrace").unwrap(), "q");
    }
}
