//! Macros as MathJax keeps them: `\newcommand`, `\renewcommand`, `\providecommand`, `\def`, `\let` and
//! `\DeclareMathOperator` hold from where they stand to the end of the note. Rules:
//! <https://docs.mathjax.org/en/latest/input/tex/macros.html>.
//!
//! Two built-in families are lowered here rather than substituted as a name: the AMS `\genfrac`, whose
//! six arguments hold a rule thickness, a style and a pair of delimiters the typesetter cannot draw as
//! they stand, and the negated relations (`\nleqq`, `\npreceq`, `\nsubseteqq`, `\nuparrow` and their
//! mirrors) that no character writes as one glyph. Both are replaced by plain TeX the typesetter
//! already reads.

mod ams_operators;
mod base_delimiters;
mod blackboard;
mod chemistry;
mod colon_relations;
mod general_fraction;
mod infix;
mod mathtools;
mod modulo;
mod overlap;
mod paired_operators;
mod physics;
mod shifts;
mod spacing;
mod symbols;

use std::collections::HashMap;

/// MathJax's `maxMacros`: substitutions in one formula before it gives up.
const MAX_MACROS: usize = 10_000;
/// How much the text may grow beyond the formula itself: a guard of the memory, not a limit of the length of a
/// formula. A macro that doubles its argument (`\def\a#1{\a{#1#1}}`) would need 2^10000 bytes before the count of
/// calls ends it; this ends it after about 24 calls.
const MAX_GROWTH: usize = 1 << 24;

#[derive(Clone, Debug, PartialEq)]
enum Item {
    Param,
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
struct Macro {
    /// The first argument is optional, with this value when it is left out.
    optional: Option<String>,
    /// What follows the name: parameters and the text that delimits them.
    pattern: Vec<Item>,
    body: String,
}

/// The macros defined so far in the note.
#[derive(Clone, Debug, Default)]
pub(crate) struct Macros {
    table: HashMap<String, Macro>,
}

/// A control sequence at the start of `text` (which starts with `\`): its name and the length of the name with the
/// backslash and, after a word, the spaces TeX skips.
fn control(text: &str) -> Option<(&str, usize)> {
    let after = text.strip_prefix('\\')?;
    let letters = after.chars().take_while(char::is_ascii_alphabetic).count();
    if letters > 0 {
        let name = after.get(..letters)?;
        let spaces =
            after.get(letters..)?.chars().take_while(|ch| ch.is_whitespace()).map(char::len_utf8).sum::<usize>();
        Some((name, 1 + letters + spaces))
    } else {
        let ch = after.chars().next()?;
        Some((after.get(..ch.len_utf8())?, 1 + ch.len_utf8()))
    }
}

/// The text of the group at the start of `text` (which starts with `{`), and the length it takes.
fn group(text: &str) -> Option<(&str, usize)> {
    let mut depth = 0usize;
    let mut escaped = false;
    for (at, ch) in text.char_indices() {
        match ch {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some((text.get(1..at)?, at + 1));
                }
            }
            _ => {}
        }
    }
    None
}

fn skip_spaces(text: &str) -> usize {
    text.chars().take_while(|ch| ch.is_whitespace()).map(char::len_utf8).sum()
}

/// One argument: a group without its braces, a control sequence or a character. Spaces before it are skipped.
fn argument(text: &str) -> Option<(String, usize)> {
    let at = skip_spaces(text);
    let rest = text.get(at..)?;
    if rest.starts_with('{') {
        let (inner, len) = group(rest)?;
        return Some((inner.to_owned(), at + len));
    }
    if rest.starts_with('\\') {
        let (name, _) = control(rest)?;
        let len = 1 + name.len();
        return Some((rest.get(..len)?.to_owned(), at + len));
    }
    let ch = rest.chars().next()?;
    if ch == '}' {
        return None;
    }
    Some((ch.to_string(), at + ch.len_utf8()))
}

/// `[…]` at the start of `text` after spaces, up to the `]` outside braces.
fn brackets(text: &str) -> Option<(String, usize)> {
    let at = skip_spaces(text);
    let rest = text.get(at..)?.strip_prefix('[')?;
    let mut depth = 0usize;
    let mut escaped = false;
    for (index, ch) in rest.char_indices() {
        match ch {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ']' if depth == 0 => return Some((rest.get(..index)?.to_owned(), at + 1 + index + 1)),
            _ => {}
        }
    }
    None
}

/// The name of a definition: `{\name}` or `\name`.
fn definition_name(text: &str, command: &str) -> Result<(String, usize), String> {
    let (name, len) = argument(text).ok_or_else(|| format!("Missing argument for \\{command}"))?;
    let name = name.trim();
    match name.strip_prefix('\\') {
        Some(bare) if !bare.is_empty() => Ok((bare.to_owned(), len)),
        _ => Err(format!("First argument to \\{command} must be a control sequence")),
    }
}

impl Macros {
    /// The formula `source` with the definitions taken out and every macro defined so far replaced by its text.
    /// Definitions it makes hold for the formulas after it.
    pub(crate) fn expand(&mut self, source: &str) -> Result<String, String> {
        let mut out = String::with_capacity(source.len());
        let mut work = source.to_owned();
        let mut control_end = None;
        let mut at = 0;
        let mut count = 0;
        while let Some(found) = work.get(at..).and_then(|rest| rest.find('\\')) {
            let start = at + found;
            out.push_str(work.get(at..start).unwrap_or_default());
            let rest = work.get(start..).unwrap_or_default();
            let Some((name, len)) = control(rest) else {
                out.push('\\');
                at = start + 1;
                continue;
            };
            let after = rest.get(len..).unwrap_or_default();
            let used = match name {
                "newcommand" | "renewcommand" | "providecommand" => self.newcommand(name, after)?,
                "def" | "gdef" => self.def(after)?,
                // The note's table already has global lifetime. Only consume
                // the prefix when the next operation really is a definition.
                "global"
                    if matches!(
                        control(after.trim_start()),
                        Some(("def" | "let" | "newcommand" | "DeclareMathOperator", _))
                    ) =>
                {
                    skip_spaces(after)
                }
                "let" => self.let_(after)?,
                "DeclareMathOperator" => self.operator(after)?,
                _ => {
                    if let Some(definition) = self.table.get(name).cloned() {
                        count += 1;
                        if count > MAX_MACROS {
                            return Err(
                                "MathJax maximum macro substitution count exceeded; is here a recursive macro call?"
                                    .into(),
                            );
                        }
                        let (mut text, used) = substitute(name, &definition, after)?;
                        let tail = after.get(used..).unwrap_or_default();
                        // A control word at the end of the text must not run into a letter after it.
                        if tail.starts_with(|ch: char| ch.is_ascii_alphabetic()) && ends_with_word(&text) {
                            text.push(' ');
                        }
                        if text.len() + tail.len() > source.len() + MAX_GROWTH {
                            return Err(
                                "MathJax internal buffer size exceeded; is there a recursive macro call?".into()
                            );
                        }
                        // An expansion may also join the preceding command, as
                        // in a group terminator followed by a letter macro.
                        if control_end == Some(out.len()) && text.starts_with(|ch: char| ch.is_ascii_alphabetic()) {
                            out.push(' ');
                        }
                        text.push_str(tail);
                        work = text;
                        at = 0;
                        continue;
                    }
                    // Explicit definitions take precedence over the built-in symbol names.
                    match symbols::replacement(name)
                        .or_else(|| base_delimiters::replacement(name))
                        .or_else(|| blackboard::replacement(name))
                        .or_else(|| chemistry::replacement(name))
                        .or_else(|| colon_relations::replacement(name))
                        .or_else(|| ams_operators::replacement(name))
                        .or_else(|| spacing::replacement(name))
                        .or_else(|| paired_operators::replacement(name))
                    {
                        Some(symbol) => out.push_str(symbol),
                        None => {
                            out.push_str(rest.get(..len).unwrap_or_default());
                            if name.starts_with(|ch: char| ch.is_ascii_alphabetic()) {
                                control_end = Some(out.len());
                            }
                        }
                    }
                    at = start + len;
                    continue;
                }
            };
            at = start + len + used;
        }
        out.push_str(work.get(at..).unwrap_or_default());
        let out = if out.contains(r"\raise") || out.contains(r"\lower") {
            shifts::expand(&out, MAX_MACROS.saturating_sub(count), source.len().saturating_add(MAX_GROWTH))?
        } else {
            out
        };
        let out = if out.contains(r"\mathllap") || out.contains(r"\mathrlap") || out.contains(r"\mathclap") {
            overlap::expand(&out, MAX_MACROS.saturating_sub(count), source.len().saturating_add(MAX_GROWTH))?
        } else {
            out
        };
        let out = if out.contains(r"\overwithdelims") || out.contains(r"\atop") {
            infix::expand(&out, MAX_MACROS.saturating_sub(count), source.len().saturating_add(MAX_GROWTH))?
        } else {
            out
        };
        // A declared pair can override a physics command such as \abs.
        let out = if out.contains(r"\DeclarePaired")
            || out.contains(r"\x")
            || out.contains(r"\lparen")
            || out.contains(r"\rparen")
            || out.contains(r"\splitfrac")
            || out.contains(r"\splitdfrac")
            || out.contains(r"\prescript")
        {
            mathtools::expand(&out)?
        } else {
            out
        };
        // `\genfrac` reads six arguments the typesetter cannot draw as they stand, so it is lowered
        // into the fractions, stacks and delimited groups that it can. Only a formula that writes the
        // name needs the pass, which is the fast path here: a built-in name of another family never
        // reaches it, and the lowered text is ordinary TeX the typesetter already knows.
        let out = if out.contains(r"\genfrac") { general_fraction::expand(&out)? } else { out };
        let out = if out.contains(r"\bmod") || out.contains(r"\pmod") || out.contains(r"\pod") {
            modulo::expand(&out)?
        } else {
            out
        };
        physics::expand(&out)
    }

    fn newcommand(&mut self, command: &str, text: &str) -> Result<usize, String> {
        let mut at = usize::from(text.starts_with('*'));
        let (name, len) = definition_name(text.get(at..).unwrap_or_default(), command)?;
        at += len;
        let mut params = 0;
        if let Some((count, len)) = brackets(text.get(at..).unwrap_or_default()) {
            params = count
                .trim()
                .parse::<usize>()
                .ok()
                .filter(|count| *count <= 9)
                .ok_or_else(|| format!("Illegal number of parameters specified in \\{command}"))?;
            at += len;
        }
        let mut optional = None;
        if params > 0
            && let Some((value, len)) = brackets(text.get(at..).unwrap_or_default())
        {
            optional = Some(value);
            at += len;
        }
        let rest = text.get(at..).unwrap_or_default();
        let space = skip_spaces(rest);
        let body = rest
            .get(space..)
            .filter(|body| body.starts_with('{'))
            .and_then(group)
            .ok_or_else(|| format!("Missing argument for \\{command}"))?;
        at += space + body.1;
        if command != "providecommand" || !self.table.contains_key(&name) {
            let definition = Macro { optional, pattern: vec![Item::Param; params], body: body.0.to_owned() };
            self.table.insert(name, definition);
        }
        Ok(at)
    }

    fn def(&mut self, text: &str) -> Result<usize, String> {
        let at = skip_spaces(text);
        let rest = text.get(at..).unwrap_or_default();
        let (name, _) = control(rest).ok_or("\\def must be followed by a control sequence")?;
        let name = name.to_owned();
        let after = rest.get(1 + name.len()..).unwrap_or_default();
        let open = after.find('{').ok_or("Missing replacement string for definition of \\def")?;
        let params = after.get(..open).unwrap_or_default();
        let mut pattern = Vec::new();
        let mut chars = params.char_indices().peekable();
        while let Some((index, ch)) = chars.next() {
            if ch == '#' {
                let Some((_, digit)) = chars.next() else {
                    return Err("Illegal parameter number in definition".into());
                };
                if digit.to_digit(10) != Some(pattern.iter().filter(|item| **item == Item::Param).count() as u32 + 1) {
                    return Err("Parameters must be numbered sequentially".into());
                }
                pattern.push(Item::Param);
            } else if ch == '\\' {
                let token = control(params.get(index..).unwrap_or_default()).map_or(1, |(name, _)| 1 + name.len());
                let text = params.get(index..index + token).unwrap_or_default().to_owned();
                for _ in 1..text.chars().count() {
                    chars.next();
                }
                push_text(&mut pattern, &text);
            } else if !ch.is_whitespace() || matches!(pattern.last(), Some(Item::Param)) {
                push_text(&mut pattern, &ch.to_string());
            }
        }
        let (body, body_len) = after.get(open..).and_then(group).ok_or("Missing replacement string for \\def")?;
        self.table.insert(name.clone(), Macro { optional: None, pattern, body: body.to_owned() });
        Ok(at + 1 + name.len() + open + body_len)
    }

    fn let_(&mut self, text: &str) -> Result<usize, String> {
        let at = skip_spaces(text);
        let rest = text.get(at..).unwrap_or_default();
        let (name, _) = control(rest).ok_or("\\let must be followed by a control sequence")?;
        let name = name.to_owned();
        let mut used = at + 1 + name.len();
        let mut after = text.get(used..).unwrap_or_default();
        let space = skip_spaces(after);
        if after.get(space..).is_some_and(|rest| rest.starts_with('=')) {
            used += space + 1;
            after = text.get(used..).unwrap_or_default();
            // One optional space after `=`.
            if after.starts_with(' ') {
                used += 1;
                after = text.get(used..).unwrap_or_default();
            }
        }
        let space = skip_spaces(after);
        let target = after.get(space..).unwrap_or_default();
        let (meaning, len) = if target.starts_with('\\') {
            let (other, token_len) = control(target).ok_or("Missing argument for \\let")?;
            let token = target.get(..1 + other.len()).unwrap_or_default();
            let meaning = self.table.get(other).cloned().unwrap_or_else(|| Macro {
                optional: None,
                pattern: Vec::new(),
                body: token.to_owned(),
            });
            (meaning, space + token_len)
        } else {
            let ch = target.chars().next().ok_or("Missing argument for \\let")?;
            (Macro { optional: None, pattern: Vec::new(), body: ch.to_string() }, space + ch.len_utf8())
        };
        self.table.insert(name, meaning);
        Ok(used + len)
    }

    fn operator(&mut self, text: &str) -> Result<usize, String> {
        let star = text.starts_with('*');
        let mut at = usize::from(star);
        let (name, len) = definition_name(text.get(at..).unwrap_or_default(), "DeclareMathOperator")?;
        at += len;
        let (body, len) =
            argument(text.get(at..).unwrap_or_default()).ok_or("Missing argument for \\DeclareMathOperator")?;
        at += len;
        let limits = if star { "\\limits" } else { "" };
        let definition =
            Macro { optional: None, pattern: Vec::new(), body: format!("\\operatorname{{{body}}}{limits}") };
        self.table.insert(name, definition);
        Ok(at)
    }
}

fn push_text(pattern: &mut Vec<Item>, text: &str) {
    if let Some(Item::Text(last)) = pattern.last_mut() {
        last.push_str(text);
    } else {
        pattern.push(Item::Text(text.to_owned()));
    }
}

fn ends_with_word(text: &str) -> bool {
    let letters = text.chars().rev().take_while(char::is_ascii_alphabetic).count();
    if letters == 0 {
        return false;
    }
    let before = text.get(..text.len() - letters).unwrap_or_default();
    let backslashes = before.chars().rev().take_while(|ch| *ch == '\\').count();
    backslashes % 2 == 1
}

/// The body of `definition` with its arguments, read from `text`, and the length of `text` they took.
fn substitute(name: &str, definition: &Macro, text: &str) -> Result<(String, usize), String> {
    let missing = || format!("Missing argument for \\{name}");
    let mut args: Vec<String> = Vec::new();
    let mut at = 0;
    let mut items = definition.pattern.iter().peekable();
    let mut first = true;
    while let Some(item) = items.next() {
        let rest = text.get(at..).unwrap_or_default();
        match item {
            Item::Text(delimiter) => {
                let space = skip_spaces(rest);
                let rest = rest.get(space..).unwrap_or_default();
                if !rest.starts_with(delimiter.trim_start()) {
                    return Err(format!("Use of \\{name} doesn't match its definition"));
                }
                at += space + delimiter.trim_start().len();
            }
            Item::Param if first && definition.optional.is_some() => match brackets(rest) {
                Some((value, len)) => {
                    args.push(value);
                    at += len;
                }
                None => args.push(definition.optional.clone().unwrap_or_default()),
            },
            Item::Param => match items.peek() {
                Some(Item::Text(delimiter)) => {
                    let end = find_delimiter(rest, delimiter)
                        .ok_or_else(|| format!("Use of \\{name} doesn't match its definition"))?;
                    let value = rest.get(..end).unwrap_or_default().trim();
                    let value = match group(value) {
                        Some((inner, len)) if len == value.len() => inner,
                        _ => value,
                    };
                    args.push(value.to_owned());
                    at += end;
                }
                _ => {
                    let (value, len) = argument(rest).ok_or_else(missing)?;
                    args.push(value);
                    at += len;
                }
            },
        }
        first = false;
    }
    let mut body = String::with_capacity(definition.body.len());
    let mut chars = definition.body.chars().peekable();
    while let Some(ch) = chars.next() {
        match (ch, chars.peek().copied()) {
            ('\\', Some(next)) => {
                body.push('\\');
                body.push(next);
                chars.next();
            }
            ('#', Some('#')) => {
                body.push('#');
                chars.next();
            }
            ('#', Some(digit)) if digit.is_ascii_digit() => {
                chars.next();
                let index = digit.to_digit(10).and_then(|digit| usize::try_from(digit).ok()).unwrap_or(0);
                let value = index
                    .checked_sub(1)
                    .and_then(|index| args.get(index))
                    .ok_or_else(|| format!("Illegal macro parameter reference in \\{name}"))?;
                body.push_str(value);
            }
            _ => body.push(ch),
        }
    }
    Ok((body, at))
}

/// Where `delimiter` first stands in `text` outside braces.
fn find_delimiter(text: &str, delimiter: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut escaped = false;
    for (at, ch) in text.char_indices() {
        if depth == 0 && !escaped && text.get(at..).is_some_and(|rest| rest.starts_with(delimiter)) {
            return Some(at);
        }
        match ch {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' => depth = depth.checked_sub(1)?,
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod coverage_cases;

#[cfg(test)]
mod tests {
    use super::*;

    fn run(formulas: &[&str]) -> Vec<Result<String, String>> {
        let mut macros = Macros::default();
        formulas.iter().map(|formula| macros.expand(formula)).collect()
    }

    #[test]
    fn newcommand_with_arguments_and_a_first_value() {
        let out = run(&[
            r"\newcommand{\R}{\mathbb{R}}\R",
            r"\newcommand\pair[2]{(#1,#2)}\pair ab",
            r"\newcommand{\opt}[2][x]{#1+#2}\opt{y} \opt[z]{y}",
        ]);
        assert_eq!(out[0].as_deref(), Ok(r"\mathbb{R}"));
        assert_eq!(out[1].as_deref(), Ok("(a,b)"));
        assert_eq!(out[2].as_deref(), Ok("x+y z+y"));
    }

    #[test]
    fn definitions_hold_to_the_end_of_the_note_and_not_before() {
        let out = run(&[r"\R", r"\newcommand{\R}{X}", r"\R", r"\renewcommand{\R}{Y}\R", r"\providecommand{\R}{Z}\R"]);
        assert_eq!(out[0].as_deref(), Ok(r"\R"));
        assert_eq!(out[1].as_deref(), Ok(""));
        assert_eq!(out[2].as_deref(), Ok("X"));
        assert_eq!(out[3].as_deref(), Ok("Y"));
        assert_eq!(out[4].as_deref(), Ok("Y"));
    }

    #[test]
    fn nested_macros_def_let_and_operators() {
        let out = run(&[
            r"\newcommand{\a}{\b+\b}\newcommand{\b}{c}\a",
            r"\def\sq#1{#1^2}\sq{x}",
            r"\def\pt(#1,#2){P_{#1#2}}\pt(a,b)",
            r"\let\s=\sq \def\sq#1{q}\s y",
            r"\let\al\alpha\al",
            r"\DeclareMathOperator{\sgn}{sgn}\sgn x",
            r"\DeclareMathOperator*{\argmax}{arg\,max}\argmax",
            r"\newcommand{\g}{\alpha}\g x",
        ]);
        assert_eq!(out[0].as_deref(), Ok("c+c"));
        assert_eq!(out[1].as_deref(), Ok("x^2"));
        assert_eq!(out[2].as_deref(), Ok("P_{ab}"));
        assert_eq!(out[3].as_deref(), Ok("y^2"));
        assert_eq!(out[4].as_deref(), Ok(r"\alpha"));
        assert_eq!(out[5].as_deref(), Ok(r"\operatorname{sgn}x"));
        assert_eq!(out[6].as_deref(), Ok(r"\operatorname{arg\,max}\limits"));
        assert_eq!(out[7].as_deref(), Ok(r"\alpha x"));
    }

    #[test]
    fn a_macro_that_calls_itself_gives_an_error() {
        for formula in [r"\def\a{\a}\a", r"\def\a{\a\a}\a", r"\def\a#1{\a{#1#1}}\a x", r"\newcommand{\b}{x\b}\b"] {
            let out = run(&[formula]);
            assert!(out[0].as_ref().is_err_and(|error| error.contains("MathJax")), "{formula}: {out:?}");
        }
    }

    #[test]
    fn control_symbols_and_double_backslashes_are_kept() {
        let out = run(&[r"\newcommand{\x}{y}a\\ \x \{ \\\x"]);
        assert_eq!(out[0].as_deref(), Ok(r"a\\ y\{ \\y"));
    }

    #[test]
    fn the_fraction_generator_is_lowered_before_the_typesetter_sees_it() {
        let out = run(&[
            r"\genfrac{}{}{}{}{a}{b}",
            r"\genfrac{}{}{0pt}{}{a}{b}",
            r"\genfrac{(}{)}{0pt}{}{n}{k}",
            r"\genfrac{\{}{\}}{}{}{a}{b}",
            r"\def\g{\genfrac{}{}{0pt}{}{a}{b}}\g",
        ]);
        assert_eq!(out[0].as_deref(), Ok(r"\frac{a}{b}"));
        assert_eq!(out[1].as_deref(), Ok(r"\begin{matrix}a\\b\end{matrix}"));
        assert_eq!(out[2].as_deref(), Ok(r"\left(\begin{matrix}n\\k\end{matrix}\right)"));
        assert_eq!(out[3].as_deref(), Ok(r"\left\{\frac{a}{b}\right\}"));
        // A macro that writes the generator is substituted first, and its text is then lowered.
        assert_eq!(out[4].as_deref(), Ok(r"\begin{matrix}a\\b\end{matrix}"));
    }

    #[test]
    fn the_generator_keeps_its_refusals_and_a_user_definition_wins() {
        let out = run(&[
            r"\genfrac{}{}{}{}{a}",
            r"\genfrac{}{}{2.5pt}{}{a}{b}",
            r"\genfrac{}{}{}{2}{a}{b}",
            r"\renewcommand{\genfrac}[6]{#5/#6}\genfrac{}{}{}{}{a}{b}",
            r"\genfrac{}{}{}{}{a}",
        ]);
        assert!(out[0].as_ref().is_err_and(|error| error.contains("Missing argument for \\genfrac")), "{:?}", out[0]);
        assert!(out[1].as_ref().is_err_and(|error| error.contains("rule thickness")), "{:?}", out[1]);
        assert!(out[2].as_ref().is_err_and(|error| error.contains("style")), "{:?}", out[2]);
        assert_eq!(out[3].as_deref(), Ok("a/b"));
        assert!(out[4].is_err(), "{:?}", out[4]);
    }

    #[test]
    fn the_negated_relations_are_expanded_as_built_in_names() {
        let out = run(&[r"\nleqq", r"\nsupseteqq", r"\nleqqX", r"\renewcommand{\nleqq}{Q}\nleqq", r"\nleqq", r"\nleq"]);
        assert_eq!(out[0].as_deref(), Ok(r"\not\leqq "));
        assert_eq!(out[1].as_deref(), Ok(r"\not\supseteqq "));
        assert_eq!(out[2].as_deref(), Ok(r"\nleqqX"));
        assert_eq!(out[3].as_deref(), Ok("Q"));
        assert_eq!(out[4].as_deref(), Ok("Q"));
        assert_eq!(out[5].as_deref(), Ok(r"\nleq"));
    }
}
