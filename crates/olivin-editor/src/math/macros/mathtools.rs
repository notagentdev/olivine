//! The `mathtools` commands this crate can draw as plain TeX: the arrows of the `\x…` family with a
//! label above them (and one below), `\lparen`/`\rparen`, pairs declared with
//! `\DeclarePairedDelimiter` or `\DeclarePairedDelimiterX`, the stack of `\splitfrac` and
//! `\splitdfrac`, and the scripts `\prescript` writes on the left of its base.
//!
//! Every other `mathtools` command is left exactly as it stands. A pair is declared for the whole
//! formula it is written in, before or after its use, and not beyond that formula.
//!
//! `\splitfrac` and `\splitdfrac` stack their two parts on top of each other without the line of a
//! fraction. A matrix lays out the rows of `\splitfrac` in text style; an aligned environment
//! lays out those of `\splitdfrac` in display style, with its rows centered after layout.
//!
//! `\prescript{sup}{sub}{base}` writes its two scripts on the left of its base, which plain TeX has no
//! command for: an empty group carries the scripts, the base follows it, and the whole of it is one
//! group, so a script or a mark written after the prescript belongs to all of it. A script that is left
//! empty is left out, so it draws nothing.
//!
//! Names and meanings follow the MathJax `mathtools` extension. The output is ordinary TeX and is
//! scanned once more, so an argument may hold another command; the work is bounded by the same
//! limits as the macro expansion.

/// The `\x…` arrows, the `ams` and `extpfeil` aliases of the same shape included, and the TeX arrow
/// each one draws.
const ARROWS: &[(&str, &str)] = &[
    ("xleftarrow", "\\longleftarrow"),
    ("xlongleftarrow", "\\longleftarrow"),
    ("xrightarrow", "\\longrightarrow"),
    ("xlongrightarrow", "\\longrightarrow"),
    ("xLeftarrow", "\\Longleftarrow"),
    ("xLongleftarrow", "\\Longleftarrow"),
    ("xRightarrow", "\\Longrightarrow"),
    ("xLongrightarrow", "\\Longrightarrow"),
    ("xleftrightarrow", "\\longleftrightarrow"),
    ("xLeftrightarrow", "\\Longleftrightarrow"),
    ("xmapsto", "\\longmapsto"),
    ("xlongequal", "="),
    ("xhookleftarrow", "\\hookleftarrow"),
    ("xhookrightarrow", "\\hookrightarrow"),
    ("xleftharpoonup", "\\leftharpoonup"),
    ("xleftharpoondown", "\\leftharpoondown"),
    ("xrightharpoonup", "\\rightharpoonup"),
    ("xrightharpoondown", "\\rightharpoondown"),
    ("xleftrightharpoons", "\\leftrightharpoons"),
    ("xrightleftharpoons", "\\rightleftharpoons"),
];

/// The sizes `\abs[\Big]{x}` may ask for; each one also has the `\Bigl` and `\Bigr` forms.
const SIZES: &[&str] = &["big", "Big", "bigg", "Bigg"];

/// The commands that stack their two arguments without a line between them.
const STACKS: &[&str] = &["splitdfrac", "splitfrac"];

/// The command that writes scripts on the left of its base.
const PRESCRIPT: &str = "prescript";

/// Our own guard: a formula that declares more pairs than this is a mistake, not a formula.
const MAX_PAIRS: usize = 64;

/// One pair of delimiters, with the body of a `\DeclarePairedDelimiterX` if it has one.
struct Pair {
    left: String,
    right: String,
    body: Option<String>,
    arity: usize,
}

/// The pairs one formula declares, as the command that draws them and what it draws.
type Pairs = Vec<(String, Pair)>;

/// A declaration that was read: the command it declares, the pair, and how much of `text` it used.
type Read = Result<Option<(String, Pair, usize)>, String>;

/// One command that was read: what it becomes, how much of the input it used, and whether its output
/// still has to be scanned for commands written inside it.
struct Done {
    tex: String,
    used: usize,
    rescan: bool,
}

/// Expands every `mathtools` command in `source` and leaves the rest of the TeX untouched.
pub(super) fn expand(source: &str) -> Result<String, String> {
    let pairs = declarations(source)?;
    // What the formula may grow to: its own length plus the room the macro expansion has.
    let limit = source.len().saturating_add(super::MAX_GROWTH);
    let mut out = String::with_capacity(source.len());
    let mut pending = vec![(source.to_owned(), 0usize)];
    // Limit the total bytes rescanned too. A self-referential pair can grow
    // the stack of pending arguments without adding anything to the output.
    let mut remaining = limit;
    let mut count = 0usize;
    while let Some((text, mut at)) = pending.pop() {
        while let Some(rest) = text.get(at..) {
            let Some(slash) = rest.find('\\') else {
                push(&mut out, rest, limit)?;
                break;
            };
            let (before, from) = rest.split_at(slash);
            push(&mut out, before, limit)?;
            let Some((name, len)) = super::control(from) else {
                push(&mut out, from, limit)?;
                break;
            };
            at += slash + len;
            let after = text.get(at..).unwrap_or_default();
            let Some(done) = convert(name, after, &pairs, limit)? else {
                push(&mut out, from.get(..len).unwrap_or_default(), limit)?;
                continue;
            };
            count += 1;
            if count > super::MAX_MACROS {
                return Err(
                    "MathJax maximum macro substitution count exceeded; is there a recursive macro call?".to_owned()
                );
            }
            at += done.used;
            if out.len().saturating_add(done.tex.len()) > limit {
                return Err("MathJax internal buffer size exceeded; is there a recursive macro call?".to_owned());
            }
            if done.rescan {
                // The generated TeX is scanned in place of the command, and its commands are
                // expanded there; the count above bounds how often that can happen.
                remaining = remaining
                    .checked_sub(done.tex.len())
                    .ok_or_else(|| "Paired delimiter expansion exceeds the formula size limit".to_owned())?;
                if at < text.len() {
                    pending.push((text, at));
                }
                pending.push((done.tex, 0));
                break;
            }
            push(&mut out, &done.tex, limit)?;
        }
    }
    Ok(out)
}

/// Writes `piece` into `out`, with a space where a control word would otherwise run into a letter,
/// and refuses to grow past `limit`.
fn push(out: &mut String, piece: &str, limit: usize) -> Result<(), String> {
    let space = piece.starts_with(|ch: char| ch.is_ascii_alphabetic()) && super::ends_with_word(out);
    let added = piece.len() + if space { 1 } else { 0 };
    if out.len().saturating_add(added) > limit {
        return Err("MathJax internal buffer size exceeded; is there a recursive macro call?".to_owned());
    }
    if space {
        out.push(' ');
    }
    out.push_str(piece);
    Ok(())
}

/// What one command of the formula becomes; `None` means it is not one of ours.
fn convert(name: &str, after: &str, pairs: &Pairs, limit: usize) -> Result<Option<Done>, String> {
    if let Some((_, _, used)) = read_declaration(name, after)? {
        return Ok(Some(Done { tex: String::new(), used, rescan: false }));
    }
    if let Some(arrow) = arrow(name) {
        return labelled(name, arrow, after, limit).map(Some);
    }
    if let Some(paren) = paren(name) {
        return Ok(Some(Done { tex: paren.to_owned(), used: 0, rescan: false }));
    }
    if STACKS.contains(&name) {
        return stack(name, after, limit).map(Some);
    }
    if name == PRESCRIPT {
        return prescript(name, after, limit).map(Some);
    }
    if let Some((_, pair)) = pairs.iter().find(|(declared, _)| declared.as_str() == name) {
        return delimiter(name, pair, after, limit).map(Some);
    }
    Ok(None)
}

/// `\xrightarrow[below]{above}` is `\overset{above}{\underset{below}{arrow}}`; a label left empty
/// is left out.
fn labelled(name: &str, arrow: &str, after: &str, limit: usize) -> Result<Done, String> {
    let (below, mut at) = match super::brackets(after) {
        Some((below, used)) => (below, used),
        None => (String::new(), 0),
    };
    let (above, used) = super::argument(after.get(at..).unwrap_or_default()).ok_or_else(|| missing(name))?;
    at += used;
    let above = above.trim();
    let below = below.trim();
    let mut tex = String::new();
    if above.is_empty() && below.is_empty() {
        push(&mut tex, arrow, limit)?;
    } else if below.is_empty() {
        push(&mut tex, "\\overset{", limit)?;
        push(&mut tex, above, limit)?;
        push(&mut tex, "}{", limit)?;
        push(&mut tex, arrow, limit)?;
        push(&mut tex, "}", limit)?;
    } else if above.is_empty() {
        push(&mut tex, "\\underset{", limit)?;
        push(&mut tex, below, limit)?;
        push(&mut tex, "}{", limit)?;
        push(&mut tex, arrow, limit)?;
        push(&mut tex, "}", limit)?;
    } else {
        push(&mut tex, "\\overset{", limit)?;
        push(&mut tex, above, limit)?;
        push(&mut tex, "}{\\underset{", limit)?;
        push(&mut tex, below, limit)?;
        push(&mut tex, "}{", limit)?;
        push(&mut tex, arrow, limit)?;
        push(&mut tex, "}}", limit)?;
    }
    Ok(Done { tex, used: at, rescan: true })
}

/// `\splitfrac{above}{below}` and `\splitdfrac{above}{below}`: two centered rows of a one-column
/// matrix, which carries no rule and keeps TeX's line spacing between them.
fn stack(name: &str, after: &str, limit: usize) -> Result<Done, String> {
    let (above, used) = super::argument(after).ok_or_else(|| missing(name))?;
    let (below, rest) = super::argument(after.get(used..).unwrap_or_default()).ok_or_else(|| missing(name))?;
    let mut tex = String::new();
    let environment = if name == "splitdfrac" { "aligned" } else { "matrix" };
    push(&mut tex, &format!("\\begin{{{environment}}}"), limit)?;
    push(&mut tex, above.trim(), limit)?;
    push(&mut tex, "\\\\", limit)?;
    push(&mut tex, below.trim(), limit)?;
    push(&mut tex, &format!("\\end{{{environment}}}"), limit)?;
    if name == "splitdfrac" {
        tex = crate::math::boxes::op(crate::math::boxes::DISPLAY_STACK, &tex);
        if tex.len() > limit {
            return Err("MathJax internal buffer size exceeded".into());
        }
    }
    Ok(Done { tex, used: used + rest, rescan: true })
}

/// `\prescript{sup}{sub}{base}`: the scripts on a group that holds nothing, then the base, all in one
/// group. `^{}` and `_{}` are the scripts of that empty group, which the typesetter draws to the left of
/// the base because it is nothing wide.
fn prescript(name: &str, after: &str, limit: usize) -> Result<Done, String> {
    if after.trim_start().starts_with('*') {
        return Err(format!("\\{name} takes no star"));
    }
    let (sup, used) = super::argument(after).ok_or_else(|| missing(name))?;
    let (sub, rest) = super::argument(after.get(used..).unwrap_or_default()).ok_or_else(|| missing(name))?;
    let (base, tail) = super::argument(after.get(used + rest..).unwrap_or_default()).ok_or_else(|| missing(name))?;
    let (sup, sub) = (sup.trim(), sub.trim());
    let mut tex = String::new();
    push(&mut tex, "{", limit)?;
    if !sup.is_empty() || !sub.is_empty() {
        push(&mut tex, "{}", limit)?;
        if !sup.is_empty() {
            push(&mut tex, "^{", limit)?;
            push(&mut tex, sup, limit)?;
            push(&mut tex, "}", limit)?;
        }
        if !sub.is_empty() {
            push(&mut tex, "_{", limit)?;
            push(&mut tex, sub, limit)?;
            push(&mut tex, "}", limit)?;
        }
    }
    push(&mut tex, &base, limit)?;
    push(&mut tex, "}", limit)?;
    Ok(Done { tex, used: used + rest + tail, rescan: true })
}

/// `\abs{x}`, `\abs*{x}` and `\abs[\Big]{x}` for a pair the formula declared.
fn delimiter(name: &str, pair: &Pair, after: &str, limit: usize) -> Result<Done, String> {
    let mut at = 0usize;
    let star = after.starts_with('*');
    if star {
        at = 1;
    }
    let mut size = None;
    if let Some((bracket, used)) = super::brackets(after.get(at..).unwrap_or_default()) {
        if star {
            return Err(format!("Choose either a star or a size for \\{name}"));
        }
        let bracket = bracket.trim().trim_start_matches('\\').to_owned();
        if !SIZES.iter().any(|known| *known == bracket) {
            return Err(format!("The size [{bracket}] of \\{name} is not one this typesetter knows"));
        }
        size = Some(bracket);
        at += used;
    }
    let mut arguments = Vec::with_capacity(pair.arity);
    for _ in 0..pair.arity {
        let (argument, used) = super::argument(after.get(at..).unwrap_or_default()).ok_or_else(|| missing(name))?;
        arguments.push(argument);
        at += used;
    }
    let body = match pair.body.as_deref() {
        Some(body) => body_text(name, body, &arguments, limit)?,
        None => arguments.first().cloned().unwrap_or_default(),
    };
    let decorated = star || size.is_some();
    let open = if decorated { null(&pair.left) } else { pair.left.as_str() };
    let close = if decorated { null(&pair.right) } else { pair.right.as_str() };
    let mut tex = String::new();
    if let Some(size) = size.as_deref() {
        push(&mut tex, &format!("\\{size}l"), limit)?;
        push(&mut tex, open, limit)?;
        push(&mut tex, &body, limit)?;
        push(&mut tex, &format!("\\{size}r"), limit)?;
        push(&mut tex, close, limit)?;
    } else if star {
        push(&mut tex, "\\left", limit)?;
        push(&mut tex, open, limit)?;
        push(&mut tex, &body, limit)?;
        push(&mut tex, "\\right", limit)?;
        push(&mut tex, close, limit)?;
    } else {
        push(&mut tex, open, limit)?;
        push(&mut tex, &body, limit)?;
        push(&mut tex, close, limit)?;
    }
    Ok(Done { tex, used: at, rescan: true })
}

/// A delimiter the declaration wrote as `{}` draws nothing; where a size or a `\left` needs
/// something to draw, TeX writes a dot instead.
fn null(delimiter: &str) -> &str {
    if delimiter.is_empty() { "." } else { delimiter }
}

/// Replaces `#1`…`#9` in the body of a `\DeclarePairedDelimiterX` by its arguments; `##` is a hash.
fn body_text(name: &str, body: &str, arguments: &[String], limit: usize) -> Result<String, String> {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(hash) = rest.find('#') {
        let (before, from) = rest.split_at(hash);
        push(&mut out, before, limit)?;
        let after = from.get(1..).unwrap_or_default();
        match after.chars().next() {
            Some('#') => {
                push(&mut out, "#", limit)?;
                rest = after.get(1..).unwrap_or_default();
            }
            Some(digit) if digit.is_ascii_digit() => {
                let slot = digit.to_digit(10).unwrap_or_default() as usize;
                let argument = slot.checked_sub(1).and_then(|index| arguments.get(index));
                let Some(argument) = argument else {
                    return Err(format!("Illegal parameter reference in the body of \\{name}"));
                };
                push(&mut out, argument, limit)?;
                rest = after.get(digit.len_utf8()..).unwrap_or_default();
            }
            _ => return Err(format!("Illegal parameter reference in the body of \\{name}")),
        }
    }
    push(&mut out, rest, limit)?;
    Ok(out)
}

/// The pairs the formula declares; a later declaration of the same command wins.
fn declarations(source: &str) -> Result<Pairs, String> {
    let mut pairs = Pairs::new();
    let mut text = source;
    while let Some(slash) = text.find('\\') {
        let from = text.get(slash..).unwrap_or_default();
        let Some((name, len)) = super::control(from) else {
            break;
        };
        let after = from.get(len..).unwrap_or_default();
        match read_declaration(name, after)? {
            Some((declared, pair, used)) => {
                if let Some(slot) = pairs.iter_mut().find(|(known, _)| known.as_str() == declared) {
                    slot.1 = pair;
                } else {
                    if pairs.len() >= MAX_PAIRS {
                        return Err(format!("A formula may declare at most {MAX_PAIRS} paired delimiters"));
                    }
                    pairs.push((declared, pair));
                }
                text = after.get(used..).unwrap_or_default();
            }
            None => text = after,
        }
    }
    Ok(pairs)
}

/// Reads one `\DeclarePairedDelimiter` or `\DeclarePairedDelimiterX` declaration at `text`:
/// the command it declares, the pair, and how much of `text` it used.
fn read_declaration(name: &str, text: &str) -> Read {
    let with_body = match name {
        "DeclarePairedDelimiter" => false,
        "DeclarePairedDelimiterX" => true,
        _ => return Ok(None),
    };
    let mut at = 0usize;
    let (command, used) = super::argument(text).ok_or_else(|| missing(name))?;
    at += used;
    let command = command.trim();
    let Some(declared) = command.strip_prefix('\\') else {
        return Err(format!("The \\{name} command takes a command to declare, not {command}"));
    };
    if declared.is_empty() || !declared.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err(format!("The \\{name} command takes a command to declare, not {command}"));
    }
    let arity = if with_body {
        let (count, used) = match super::brackets(text.get(at..).unwrap_or_default()) {
            Some((count, used)) => (count, used),
            None => ("1".to_owned(), 0),
        };
        at += used;
        let count = count.trim();
        let arity = count
            .parse::<usize>()
            .map_err(|_| format!("The number of arguments of \\{name} is {count}, not a number"))?;
        if arity == 0 || arity > 9 {
            return Err(format!("The \\{name} command takes between 1 and 9 arguments, not {arity}"));
        }
        arity
    } else {
        1
    };
    let (left, used) = super::argument(text.get(at..).unwrap_or_default()).ok_or_else(|| missing(name))?;
    at += used;
    let (right, used) = super::argument(text.get(at..).unwrap_or_default()).ok_or_else(|| missing(name))?;
    at += used;
    let body = if with_body {
        let (body, used) = super::argument(text.get(at..).unwrap_or_default()).ok_or_else(|| missing(name))?;
        at += used;
        Some(body)
    } else {
        None
    };
    Ok(Some((declared.to_owned(), Pair { left, right, body, arity }, at)))
}

/// The arrow a command of the `\x…` family draws.
fn arrow(name: &str) -> Option<&'static str> {
    ARROWS.iter().find(|(known, _)| *known == name).map(|(_, arrow)| *arrow)
}

/// The character `\lparen` and `\rparen` stand for.
fn paren(name: &str) -> Option<&'static str> {
    match name {
        "lparen" => Some("("),
        "rparen" => Some(")"),
        _ => None,
    }
}

fn missing(name: &str) -> String {
    format!("Missing argument for \\{name}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The expansion of one formula that is known to work.
    fn done(formula: &str) -> String {
        match expand(formula) {
            Ok(out) => out,
            Err(error) => panic!("{formula}: {error}"),
        }
    }

    /// The message of a formula that is known not to work.
    fn error(formula: &str) -> String {
        match expand(formula) {
            Ok(out) => panic!("{formula} gave {out}"),
            Err(error) => error,
        }
    }

    #[test]
    fn arrows_take_a_label_above_and_one_below() {
        assert_eq!(done(r"\xrightarrow[below]{above}"), r"\overset{above}{\underset{below}{\longrightarrow}}");
        assert_eq!(done(r"\xleftarrow{a}"), r"\overset{a}{\longleftarrow}");
        assert_eq!(done(r"\xLeftrightarrow{\text{def}}"), r"\overset{\text{def}}{\Longleftrightarrow}");
        assert_eq!(done(r"\xlongequal{=}"), r"\overset{=}{=}");
    }

    #[test]
    fn an_arrow_without_labels_is_the_arrow_alone() {
        assert_eq!(done(r"\xrightarrow{}"), r"\longrightarrow");
        assert_eq!(done(r"\xleftarrow[below]{ }"), r"\underset{below}{\longleftarrow}");
        assert_eq!(done(r"\xmapsto[\quad]{}"), r"\underset{\quad}{\longmapsto}");
    }

    #[test]
    fn a_label_is_expanded_too() {
        assert_eq!(
            done(r"\frac{\xrightarrow{\xrightarrow{x}}}{2}"),
            r"\frac{\overset{\overset{x}{\longrightarrow}}{\longrightarrow}}{2}"
        );
        assert_eq!(done(r"\DeclarePairedDelimiter{\abs}{\lvert}{\rvert}\abs{\abs{x}}"), r"\lvert\lvert x\rvert\rvert");
    }

    #[test]
    fn a_paired_delimiter_is_written_out_three_ways() {
        assert_eq!(
            done(r"\DeclarePairedDelimiter{\abs}{\lvert}{\rvert}\abs{x}\abs*{x}\abs[\Big]{x}"),
            r"\lvert x\rvert\left\lvert x\right\rvert\Bigl\lvert x\Bigr\rvert"
        );
        assert_eq!(
            done(r"\DeclarePairedDelimiter{\norm}{\lVert}{\rVert}\norm*{\frac{a}{b}}"),
            r"\left\lVert\frac{a}{b}\right\rVert"
        );
    }

    #[test]
    fn a_paired_delimiter_with_a_body_takes_its_arguments() {
        assert_eq!(done(r"\DeclarePairedDelimiterX{\set}[2]{\{}{\}}{#1 \mid #2}\set{a}{b}"), r"\{a \mid b\}");
        assert_eq!(done(r"\DeclarePairedDelimiterX{\id}[1]{(}{)}{##1}\id{x}"), r"(#1)");
    }

    #[test]
    fn a_declaration_draws_nothing_and_holds_for_the_whole_formula() {
        assert_eq!(done(r"\abs{x}\DeclarePairedDelimiter{\abs}{|}{|}"), "|x|");
        assert_eq!(done(r"\DeclarePairedDelimiter{\abs}{(}{)}\DeclarePairedDelimiter{\abs}{[}{]}\abs{x}"), "[x]");
    }

    #[test]
    fn an_empty_delimiter_is_a_null_one_only_where_one_is_written() {
        assert_eq!(done(r"\DeclarePairedDelimiter{\norm}{}{}\norm{x}\norm*{x}"), r"x\left.x\right.");
    }

    #[test]
    fn lparen_and_rparen_are_the_characters_they_mean() {
        assert_eq!(done(r"\lparen x\rparen"), "(x)");
        assert_eq!(done(r"f\lparen x\rparen"), "f(x)");
    }

    #[test]
    fn a_split_fraction_is_two_rows_of_a_matrix() {
        assert_eq!(done(r"\splitfrac{a+b}{c+d}"), r"\begin{matrix}a+b\\c+d\end{matrix}");
        assert_eq!(done(r"\splitdfrac{ x }{ y }"), r"\textcolor[RGB]{1,2,20}{\begin{aligned}x\\y\end{aligned}}");
        assert_eq!(done(r"a\splitfrac{b}{c}d"), r"a\begin{matrix}b\\c\end{matrix}d");
    }

    #[test]
    fn what_a_split_fraction_stacks_is_expanded_too() {
        assert_eq!(
            done(r"\splitfrac{\xrightarrow{x}}{y}"),
            r"\begin{matrix}\overset{x}{\longrightarrow}\\y\end{matrix}"
        );
        assert_eq!(
            done(r"\splitfrac{\frac{a}{b}}{\splitfrac{c}{d}}"),
            r"\begin{matrix}\frac{a}{b}\\\begin{matrix}c\\d\end{matrix}\end{matrix}"
        );
    }

    #[test]
    fn a_split_fraction_takes_both_of_its_arguments_or_gives_an_error() {
        assert_eq!(done(r"\splitfracs{a}{b}"), r"\splitfracs{a}{b}");
        assert_eq!(done(r"\splitdfracs{a}{b}"), r"\splitdfracs{a}{b}");
        assert!(error(r"\splitfrac").contains("Missing argument"));
        assert!(error(r"\splitfrac{a}").contains("Missing argument"));
        assert!(error(r"\splitdfrac{a}").contains("Missing argument"));
    }

    #[test]
    fn a_prescript_writes_its_scripts_before_its_base() {
        assert_eq!(done(r"\prescript{a}{b}{c}"), r"{{}^{a}_{b}c}");
        assert_eq!(done(r"\prescript{14}{6}{\mathrm{C}}"), r"{{}^{14}_{6}\mathrm{C}}");
        assert_eq!(done(r"x\prescript{a}{b}{c}y"), r"x{{}^{a}_{b}c}y");
        // The whole prescript is one group, so what follows it belongs to all of it.
        assert_eq!(done(r"\prescript{a}{b}{c}^2"), r"{{}^{a}_{b}c}^2");
        assert_eq!(done(r"\prescript{a}{b}{c}_{d}"), r"{{}^{a}_{b}c}_{d}");
    }

    #[test]
    fn a_script_a_prescript_leaves_empty_draws_nothing() {
        assert_eq!(done(r"\prescript{a}{}{c}"), r"{{}^{a}c}");
        assert_eq!(done(r"\prescript{}{b}{c}"), r"{{}_{b}c}");
        assert_eq!(done(r"\prescript{ }{ }{c}"), r"{c}");
        assert_eq!(done(r"\prescript{}{}{c}"), r"{c}");
    }

    #[test]
    fn what_a_prescript_writes_is_expanded_too() {
        assert_eq!(
            done(r"\prescript{\xrightarrow{x}}{}{\frac{a}{b}}"),
            r"{{}^{\overset{x}{\longrightarrow}}\frac{a}{b}}"
        );
        assert_eq!(done(r"\prescript{a}{b}{\prescript{c}{d}{x}}"), r"{{}^{a}_{b}{{}^{c}_{d}x}}");
        assert_eq!(done(r"\prescript{\splitfrac{a}{b}}{c}{d}"), r"{{}^{\begin{matrix}a\\b\end{matrix}}_{c}d}");
    }

    #[test]
    fn a_prescript_takes_three_arguments_or_gives_an_error() {
        assert_eq!(done(r"\prescripts{a}{b}{c}"), r"\prescripts{a}{b}{c}");
        assert!(error(r"\prescript").contains("Missing argument"));
        assert!(error(r"\prescript{a}").contains("Missing argument"));
        assert!(error(r"\prescript{a}{b}").contains("Missing argument"));
        assert!(error(r"\prescript*{a}{b}{c}").contains("takes no star"));
    }

    #[test]
    fn what_is_not_known_is_left_as_it_stands() {
        // A pair that is not declared here is handled by the following physics pass.
        assert_eq!(done(r"a\coloneqq b"), r"a\coloneqq b");
        assert_eq!(done(r"\mathclap{x}"), r"\mathclap{x}");
        assert_eq!(done(r"\abs{x}\norm{y}"), r"\abs{x}\norm{y}");
    }

    #[test]
    fn missing_and_illegal_arguments_give_an_error() {
        assert!(error(r"\xrightarrow").contains("Missing argument"));
        assert!(error(r"\DeclarePairedDelimiter{\abs}{\lvert}{\rvert}\abs").contains("Missing argument"));
        assert!(error(r"\DeclarePairedDelimiter{abs}{|}{|}").contains("takes a command to declare"));
        assert!(error(r"\DeclarePairedDelimiterX{\set}[2]{(}{)}{#1,#3}\set{a}{b}").contains("Illegal parameter"));
        assert!(error(r"\DeclarePairedDelimiterX{\set}[1]{(}{)}{#x}\set{a}").contains("Illegal parameter"));
    }

    #[test]
    fn a_size_or_declaration_this_typesetter_does_not_know_gives_an_error() {
        assert!(
            error(r"\DeclarePairedDelimiter{\abs}{|}{|}\abs[\Huge]{x}").contains("is not one this typesetter knows")
        );
        assert!(error(r"\DeclarePairedDelimiterX{\set}[10]{(}{)}{#1}").contains("between 1 and 9"));
        assert!(error(r"\DeclarePairedDelimiterX{\set}[\two]{(}{)}{#1}").contains("not a number"));
    }

    #[test]
    fn a_formula_that_asks_for_too_much_gives_an_error() {
        let mut declarations = String::new();
        for number in 0..=MAX_PAIRS {
            let first = char::from(b'a' + (number / 26) as u8);
            let second = char::from(b'a' + (number % 26) as u8);
            declarations.push_str(&format!(r"\DeclarePairedDelimiter{{\pair{first}{second}}}{{}}{{}}"));
        }
        assert!(error(&declarations).contains("at most 64"));
        assert!(error(&r"\lparen".repeat(super::super::MAX_MACROS + 1)).contains("MathJax"));
    }
}

#[cfg(test)]
mod rendering {
    use crate::math::{Recipe, macros::Macros, pass, typeset};

    #[test]
    fn split_fractions_are_stacked_in_a_note() {
        for command in [r"\splitfrac{a+b}{c+d}", r"\splitdfrac{1}{2}", r"x\splitfrac{a}{b}y"] {
            let note = format!("$$\n{command}\n$$");
            let formulas = pass::run(&olivin_markdown::syntax(&note), &note);
            let Some(formula) = formulas.first() else { panic!("{command} was not read as a formula") };
            let environment = if command.contains("splitdfrac") { r"\begin{aligned}" } else { r"\begin{matrix}" };
            assert!(formula.source.contains(environment), "{command} gave {:?}", formula.source);
            let drawn = typeset(&Recipe { source: formula.source.clone(), display: true })
                .unwrap_or_else(|error| panic!("{command} failed: {error}"));
            assert!(drawn.width > 0. && drawn.svg.contains("path"), "{command}");
            // Two rows of text: taller than one line, and still what TeX gives a matrix.
            let height = drawn.above + drawn.below;
            let plain = typeset(&Recipe { source: "a+b".into(), display: true }).unwrap();
            assert!(height > plain.above + plain.below, "{command} is {height} tall");
        }
    }

    #[test]
    fn splitdfrac_uses_display_style_for_nested_sums() {
        let render = |name| {
            let source = Macros::default().expand(&format!(r"\{name}{{\sum_{{i=1}}^n i}}{{x}}")).unwrap();
            typeset(&Recipe { source: source.into(), display: true }).unwrap()
        };
        let text = render("splitfrac");
        let display = render("splitdfrac");
        assert!(display.above + display.below > text.above + text.below);
        assert!(display.svg.contains("path"));
    }

    #[test]
    fn a_definition_of_splitfrac_that_the_note_makes_wins() {
        let mut macros = Macros::default();
        assert_eq!(macros.expand(r"\renewcommand{\splitfrac}[2]{#1/#2}\splitfrac{a}{b}").unwrap(), "a/b");
    }

    #[test]
    fn a_prescript_is_drawn_before_its_base_in_a_note() {
        for (command, scripts) in [
            (r"\prescript{14}{6}{\mathrm{C}}", r"{{}^{14}_{6}"),
            (r"\prescript{a}{}{x}", r"{{}^{a}x}"),
            (r"\prescript{}{b}{x}", r"{{}_{b}x}"),
        ] {
            let note = format!("$$\n{command}\n$$");
            let formulas = pass::run(&olivin_markdown::syntax(&note), &note);
            let Some(formula) = formulas.first() else { panic!("{command} was not read as a formula") };
            assert!(formula.source.contains(scripts), "{command} gave {:?}", formula.source);
            let drawn = typeset(&Recipe { source: formula.source.clone(), display: true })
                .unwrap_or_else(|error| panic!("{command} failed: {error}"));
            assert!(drawn.width > 0. && drawn.svg.contains("path"), "{command}");
            // A base with scripts on its left: taller than the base alone, and no more than two lines.
            let height = drawn.above + drawn.below;
            assert!((0.3..2.5).contains(&height), "{command} is {height} tall");
        }
    }

    #[test]
    fn a_definition_of_prescript_that_the_note_makes_wins() {
        let mut macros = Macros::default();
        assert_eq!(macros.expand(r"\renewcommand{\prescript}[3]{{#2}{#3}}\prescript{a}{b}{c}").unwrap(), "{b}{c}");
    }
}
