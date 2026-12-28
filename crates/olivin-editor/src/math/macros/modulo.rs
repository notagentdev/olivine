//! The plain-TeX modulo commands, lowered into text the typesetter can draw.
//!
//! Plain TeX defines `\bmod` as the binary operator `mod`, `\pmod{value}` as `mod value` in
//! parentheses, and `\pod{value}` as the parenthesized value alone. The typesetter does not read
//! these names, so they are lowered to `\operatorname{mod}` and ordinary parenthesized groups.

/// The deepest argument this lowering will read. It keeps malformed input from making the pass
/// recurse without bound.
const MAX_DEPTH: usize = 64;

/// Lower modulo commands with the same argument rules and expansion budget as other macros.
pub(super) fn expand(source: &str) -> Result<String, String> {
    let mut budget = super::MAX_MACROS;
    lower(source, 0, &mut budget)
}

fn lower(source: &str, depth: usize, budget: &mut usize) -> Result<String, String> {
    if depth > MAX_DEPTH {
        return Err("Modulo commands are nested too deeply".into());
    }
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(at) = rest.find('\\') {
        out.push_str(rest.get(..at).unwrap_or_default());
        let from = rest.get(at..).unwrap_or_default();
        let Some((name, consumed)) = super::control(from) else {
            rest = from;
            break;
        };
        if !matches!(name, "bmod" | "pmod" | "pod") {
            out.push_str(from.get(..consumed).unwrap_or_default());
            rest = from.get(consumed..).unwrap_or_default();
            continue;
        }
        *budget = budget.checked_sub(1).ok_or("Too many modulo commands")?;
        if name == "bmod" {
            out.push_str(r"\operatorname{mod}");
            rest = from.get(1 + name.len()..).unwrap_or_default();
            continue;
        }
        let tail = from.get(consumed..).unwrap_or_default();
        let (arg, len) = super::argument(tail).ok_or_else(|| format!("Missing argument for \\{name}"))?;
        out.push('(');
        if name == "pmod" {
            out.push_str(r"\operatorname{mod}\, ");
        }
        out.push_str(&lower(&arg, depth + 1, budget)?);
        out.push(')');
        rest = tail.get(len..).unwrap_or_default();
    }
    out.push_str(rest);
    Ok(out)
}

#[cfg(test)]
mod tests {

    use std::sync::Arc;

    use crate::math::{Recipe, macros::Macros, typeset};

    fn lowered(source: &str) -> Result<String, String> {
        Macros::default().expand(source)
    }

    fn renders(source: &str) -> Result<(), String> {
        let source = lowered(source)?;
        typeset(&Recipe { source: Arc::from(source), display: true }).map(|_| ())
    }

    #[test]
    fn a_nested_modulo_argument_is_read_as_one_argument() {
        assert_eq!(lowered(r"\pmod{a_{b}}").as_deref(), Ok(r"(\operatorname{mod}\, a_{b})"));
        assert_eq!(lowered(r"\pod{a{b}}").as_deref(), Ok(r"(a{b})"));
        assert!(renders(r"\pmod{a_{b}}").is_ok());
    }

    #[test]
    fn malformed_modulo_input_is_refused() {
        assert_eq!(lowered(r"\pod x+{y}").as_deref(), Ok("(x)+{y}"));
        let deep = format!("{}n{}", r"\pmod{".repeat(66), "}".repeat(66));
        assert!(super::expand(&deep).is_err());
        assert!(lowered(r"\pmod").is_err());
        assert!(lowered(r"\pmod{n").is_err());
        assert!(lowered(r"\pod{unclosed").is_err());
    }

    #[test]
    fn a_user_modulo_override_wins() {
        assert_eq!(lowered(r"\renewcommand{\bmod}{Q}\bmod").as_deref(), Ok("Q"));
        assert_eq!(lowered(r"\renewcommand{\pmod}[1]{#1^2}\pmod{n}").as_deref(), Ok("n^2"));
        assert!(renders(r"\renewcommand{\bmod}{Q}\bmod").is_ok());
    }

    #[test]
    fn an_ordinary_modulo_renders() {
        assert_eq!(lowered(r"a\bmod b").as_deref(), Ok(r"a\operatorname{mod} b"));
        assert!(renders(r"a\bmod b").is_ok());
        assert!(renders(r"x\pmod{n}").is_ok());
        assert!(renders(r"x\pod{n}").is_ok());
    }

    #[test]
    fn a_command_that_only_looks_like_modulo_is_refused_by_the_typesetter() {
        assert_eq!(lowered(r"\bmodwise").as_deref(), Ok(r"\bmodwise"));
        assert!(renders(r"\bmodwise").is_err());
    }
}
