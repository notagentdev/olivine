//! The environments of MathJax (<https://docs.mathjax.org/en/latest/input/tex/macros/index.html>), turned into those
//! the typesetter reads: `matrix` and its delimited forms, `cases`, `array`, `aligned`, `align`, `gather`,
//! `multline`, `equation`, `split`, and `\substack` for script size. What it has no command for is done by the
//! operations of [`boxes`].

use super::boxes::{self, ALIGNAT, ALIGNEDAT, Arrow, JOT, LAST_BASELINE, op, raise};
use super::pass::{environment_at, environment_end, environment_token, group_after, rows, text_tex};

/// `source` with every environment written in those of the typesetter. An environment it does not know, or one
/// without its `\end`, stays as it is: the typesetter reports it.
pub(crate) fn rewrite(source: &str) -> String {
    rewrite_inner(source, 0)
}

fn rewrite_inner(source: &str, depth: usize) -> String {
    if depth >= 128 {
        return source.to_owned();
    }
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some((start, end, begin, name)) = environment_token(rest, 0) {
        if !begin {
            out.push_str(rest.get(..end).unwrap_or_default());
            rest = rest.get(end..).unwrap_or_default();
            continue;
        }
        out.push_str(rest.get(..start).unwrap_or_default());
        let after = rest.get(end..).unwrap_or_default();
        match environment_end(after, name) {
            Some((body, end)) => {
                let body = rewrite_inner(after.get(..body).unwrap_or_default(), depth + 1);
                out.push_str(&translate(name, &body));
                rest = after.get(end..).unwrap_or_default();
            }
            None => {
                out.push_str(rest.get(start..).unwrap_or_default());
                return out;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Reject invalid declared widths before lowering can discard the declaration.
pub(crate) fn validate_columns(source: &str) -> Result<(), String> {
    fn visit(source: &str, depth: usize) -> Result<(), String> {
        if depth >= 128 {
            return Err("Math environment nesting limit exceeded".into());
        }
        let mut rest = source;
        while let Some((_, end, begin, name)) = environment_token(rest, 0) {
            let after = rest.get(end..).unwrap_or_default();
            if !begin {
                rest = after;
                continue;
            }
            let Some((body_end, end)) = environment_end(after, name) else { break };
            let body = after.get(..body_end).unwrap_or_default();
            let bare = name.trim_end_matches('*');
            let (limit, content) = match bare {
                "alignat" | "alignedat" | "xalignat" | "xxalignat" => {
                    let input = if bare == "alignedat" { optional(body).1 } else { body };
                    let (count, content) = argument(input);
                    let count = count
                        .and_then(|value| value.trim().parse::<usize>().ok())
                        .filter(|value| *value > 0)
                        .and_then(|value| value.checked_mul(2))
                        .ok_or_else(|| format!("Invalid column count for {name}"))?;
                    (Some(count), content)
                }
                "eqnarray" => (Some(3), body),
                _ => (None, body),
            };
            if let Some(limit) = limit
                && rows(content).iter().any(|row| cells(row).len() > limit)
            {
                return Err(format!("Too many columns in {name}"));
            }
            visit(content, depth + 1)?;
            rest = after.get(end..).unwrap_or_default();
        }
        Ok(())
    }
    visit(source, 0)
}

/// The end of the body of `name` in `text` and the end of its `\end{name}`, past environments of the same name
/// inside it.
fn end_of(text: &str, name: &str) -> Option<(usize, usize)> {
    environment_end(text, name)
}

/// An optional argument `[…]` after spaces at the start of `text`, and the rest.
fn optional(text: &str) -> (Option<&str>, &str) {
    let trimmed = text.trim_start();
    let Some(inside) = trimmed.strip_prefix('[') else { return (None, text) };
    let mut depth = 0usize;
    for (at, ch) in inside.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ']' if depth == 0 => {
                return (inside.get(..at), inside.get(at + 1..).unwrap_or_default());
            }
            _ => {}
        }
    }
    (None, text)
}

/// A braced argument after spaces at the start of `text`, and the rest; or nothing.
fn argument(text: &str) -> (Option<&str>, &str) {
    match group_after(text) {
        Some((inner, len)) => (Some(inner), text.get(len..).unwrap_or_default()),
        None => (None, text),
    }
}

/// The cells of a row: split at `&` outside braces and inner environments.
fn cells(row: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut envs, mut start, mut at) = (0usize, 0usize, 0, 0);
    while let Some(ch) = row.get(at..).and_then(|rest| rest.chars().next()) {
        let rest = row.get(at..).unwrap_or_default();
        if ch == '\\'
            && let Some((end, begin, _)) = environment_at(rest)
        {
            if begin {
                envs += 1;
            } else {
                envs = envs.saturating_sub(1);
            }
            at += end;
            continue;
        }
        match ch {
            '\\' => {
                at += 1 + rest.get(1..).and_then(|tail| tail.chars().next()).map_or(0, char::len_utf8);
                continue;
            }
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            '&' if depth == 0 && envs == 0 => {
                out.push(row.get(start..at).unwrap_or_default());
                start = at + 1;
            }
            _ => {}
        }
        at += ch.len_utf8();
    }
    out.push(row.get(start..).unwrap_or_default());
    out
}

fn columns(body: &str) -> usize {
    rows(body).iter().map(|row| cells(row).len()).max().unwrap_or(1).max(1)
}

/// `body` with an empty atom before the content of every second column, as amsmath sets them: the `=` of `a &= b`
/// then has the room of a relation on both sides.
fn relations(body: &str) -> String {
    let mut out = String::with_capacity(body.len() + 8);
    let (mut depth, mut envs, mut second) = (0usize, 0usize, false);
    let mut chars = body.char_indices();
    while let Some((at, ch)) = chars.next() {
        out.push(ch);
        let outside = depth == 0 && envs == 0;
        match ch {
            '\\' => {
                let rest = body.get(at..).unwrap_or_default();
                if let Some((_, begin, _)) = environment_at(rest) {
                    if begin {
                        envs += 1;
                    } else {
                        envs = envs.saturating_sub(1);
                    }
                }
                let Some((_, next)) = chars.next() else { break };
                out.push(next);
                if next == '\\' && outside {
                    second = false;
                }
            }
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            '&' if outside => {
                second = !second;
                if second {
                    out.push_str("{}");
                }
            }
            _ => {}
        }
    }
    out
}

/// `body` with its spaces (`\\,`, `\\quad`, …) and its empty groups held in a `\\phantom`: the typesetter drops them
/// from a cell as they stand. What follows a command is its argument and stays as it is.
fn kept(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    let mut argument = false;
    while let Some(ch) = rest.chars().next() {
        let mut len = ch.len_utf8();
        let after = rest.get(len..).unwrap_or_default();
        match ch {
            '\\' => {
                let letters = after.find(|ch: char| !ch.is_ascii_alphabetic()).unwrap_or(after.len());
                let end = if letters > 0 { letters } else { after.chars().next().map_or(0, char::len_utf8) };
                let name = after.get(..end).unwrap_or_default();
                len += end;
                let tail = rest.get(len..).unwrap_or_default();
                match name {
                    "hspace" => len += group_after(tail).map_or(0, |(_, group)| group),
                    "begin" => {
                        if let Some((name, group)) = group_after(tail) {
                            let inner = tail.get(group..).unwrap_or_default();
                            len += group + end_of(inner, name.trim()).map_or(0, |(_, end)| end);
                        }
                    }
                    _ => {}
                }
                let whole = rest.get(..len).unwrap_or_default();
                if matches!(name, "," | ":" | ">" | ";" | "!" | " " | "quad" | "qquad" | "hspace") {
                    out.push_str(&format!("\\phantom{{{whole}}}"));
                } else {
                    out.push_str(whole);
                }
                argument = letters > 0 && !matches!(name, "quad" | "qquad" | "hspace" | "begin");
            }
            '{' => match group_after(rest) {
                Some((inner, group)) => {
                    len = group;
                    let script = rest.get(len..).unwrap_or_default().trim_start().starts_with(['^', '_']);
                    if argument || (script && inner.trim().is_empty()) {
                        out.push_str(rest.get(..len).unwrap_or_default());
                    } else if inner.trim().is_empty() {
                        out.push_str("{\\phantom{}}");
                    } else {
                        out.push_str(&format!("{{{}}}", kept(inner)));
                    }
                }
                None => out.push(ch),
            },
            '[' if argument => {
                len = after.find(']').map_or(len, |end| len + end + 1);
                out.push_str(rest.get(..len).unwrap_or_default());
            }
            _ => {
                argument = matches!(ch, '^' | '_') || (argument && ch.is_whitespace());
                out.push(ch);
            }
        }
        rest = rest.get(len..).unwrap_or_default();
    }
    out
}

fn env(name: &str, body: &str) -> String {
    format!("\\begin{{{name}}}{}\\end{{{name}}}", kept(body))
}

fn array(spec: &str, body: &str) -> String {
    format!("\\begin{{array}}{{{spec}}}{}\\end{{array}}", kept(body))
}

/// The column of `align` (`l`, `c`, `r`) as often as `body` has columns.
fn repeated(align: &str, body: &str) -> String {
    align.repeat(columns(body))
}

/// The preamble of an array as the typesetter reads it: `*{n}{…}` written out, `p{…}`, `m{…}`, `b{…}` as `l`,
/// `:` as `|`, `@{…}`, `!{…}`, `>{…}`, `<{…}` dropped.
fn preamble(spec: &str) -> String {
    let mut out = String::new();
    let mut rest = spec;
    while let Some(ch) = rest.chars().next() {
        rest = rest.get(ch.len_utf8()..).unwrap_or_default();
        match ch {
            'l' | 'c' | 'r' | '|' => out.push(ch),
            ':' => out.push('|'),
            '*' => {
                let (count, after) = argument(rest);
                let (columns, after) = argument(after);
                let count = count.and_then(|count| count.trim().parse::<usize>().ok()).unwrap_or(1);
                out.push_str(&preamble(&columns.unwrap_or_default().repeat(count)));
                rest = after;
            }
            'p' | 'm' | 'b' | 'w' | 'W' => {
                if matches!(ch, 'w' | 'W') {
                    let (align, after) = argument(rest);
                    out.push_str(&preamble(align.unwrap_or("l")));
                    rest = argument(after).1;
                } else {
                    out.push('l');
                    rest = argument(rest).1;
                }
            }
            '@' | '!' | '>' | '<' => rest = argument(rest).1,
            _ if ch.is_whitespace() => {}
            _ => out.push('c'),
        }
    }
    if out.chars().any(|ch| ch != '|') { out } else { "c".into() }
}

/// Each row's second cell as text (the starred `cases` of mathtools).
fn text_second(body: &str) -> String {
    rows(body)
        .iter()
        .map(|row| {
            cells(row)
                .iter()
                .enumerate()
                .map(|(index, cell)| if index == 1 { text_tex(cell.trim()) } else { (*cell).to_owned() })
                .collect::<Vec<_>>()
                .join("&")
        })
        .collect::<Vec<_>>()
        .join("\\\\")
}

fn delimited(left: &str, inner: &str, right: &str) -> String {
    format!("\\left{left}{inner}\\right{right}")
}

/// The delimiters of a matrix environment by its name.
fn matrix_delimiters(name: &str) -> (&'static str, &'static str) {
    match name.trim_start_matches(['p', 'b', 'B', 'v', 'V']).len() == name.len() {
        true => (".", "."),
        false => match name.chars().next() {
            Some('p') => ("(", ")"),
            Some('b') => ("[", "]"),
            Some('B') => ("\\{", "\\}"),
            Some('v') => ("|", "|"),
            _ => ("\\Vert", "\\Vert"),
        },
    }
}

fn translate(name: &str, body: &str) -> String {
    let (bare, star) = match name.strip_suffix('*') {
        Some(bare) => (bare, true),
        None => (name, false),
    };
    match bare {
        "align" => op(JOT, &env("align", &relations(body))),
        "flalign" => op(JOT, &op(boxes::FLALIGN, &env("align", &relations(body)))),
        "alignat" => op(JOT, &op(ALIGNAT, &env("align", &relations(argument(body).1)))),
        "xalignat" | "xxalignat" => op(JOT, &env("align", &relations(argument(body).1))),
        "eqnarray" => op(JOT, &array("rcl", body)),
        "aligned" => env("aligned", optional(body).1),
        "alignedat" => op(ALIGNEDAT, &env("aligned", argument(optional(body).1).1)),
        "gather" => op(JOT, &env("gather", body)),
        "gathered" | "lgathered" | "rgathered" => {
            let rest = optional(body).1;
            let align = match bare {
                "lgathered" => "l",
                "rgathered" => "r",
                _ => "c",
            };
            op(JOT, &array(align, rest))
        }
        "multline" => op(JOT, &env("multline", body)),
        "multlined" => op(JOT, &env("multline", optional(optional(body).1).1)),
        "split" => op(JOT, &env("split", &relations(body))),
        "equation" | "displaymath" | "math" => format!("{{{body}}}"),
        "indentalign" => {
            let rest = optional(optional(optional(body).1).1).1;
            format!("{{{rest}}}")
        }
        "spreadlines" => format!("{{{}}}", argument(body).1),
        "array" | "darray" => {
            let (spec, rest) = argument(optional(body).1);
            array(&preamble(spec.unwrap_or("c")), rest)
        }
        "subarray" | "crampedsubarray" => {
            let (spec, rest) = argument(body);
            format!("\\substack{{{}}}", array(&preamble(spec.unwrap_or("c")), rest))
        }
        "matrix" | "pmatrix" | "bmatrix" | "Bmatrix" | "vmatrix" | "Vmatrix" => {
            let (align, rest) = if star { optional(body) } else { (None, body) };
            match align.map(str::trim) {
                None | Some("c") => env(bare, rest),
                Some(align) => {
                    let (left, right) = matrix_delimiters(bare);
                    delimited(left, &array(&repeated(align, rest), rest), right)
                }
            }
        }
        "smallmatrix" | "psmallmatrix" | "bsmallmatrix" | "Bsmallmatrix" | "vsmallmatrix" | "Vsmallmatrix" => {
            let (align, rest) = if star { optional(body) } else { (None, body) };
            let align = align.map_or("c", str::trim);
            let small = format!("\\substack{{{}}}", array(&repeated(align, rest), rest));
            match matrix_delimiters(bare.trim_end_matches("smallmatrix")) {
                (".", ".") if bare == "smallmatrix" => small,
                (left, right) => delimited(left, &small, right),
            }
        }
        "cases" => env("cases", &if star { text_second(body) } else { body.to_owned() }),
        "dcases" | "rcases" | "drcases" => {
            let body = if star { text_second(body) } else { body.to_owned() };
            let inner = array("ll", &body);
            if bare == "dcases" { delimited("\\{", &inner, ".") } else { delimited(".", &inner, "\\}") }
        }
        "numcases" | "subnumcases" => {
            let (left, rest) = argument(body);
            format!("{}{}", left.unwrap_or_default(), env("cases", rest))
        }
        "empheq" => empheq(body),
        "CD" => cd(body),
        // A matrix has neither directional inference rules nor sequent alignment.
        // Leave those proofs intact for the bundled bussproofs extension.
        "prooftree"
            if [r"\dashedLine", r"\alwaysDashedLine", r"\rootAt", r"\alwaysRootAt", r"\fCenter"]
                .iter()
                .any(|name| body.contains(name)) =>
        {
            env("prooftree", body)
        }
        "prooftree" => prooftree(body),
        _ => format!("\\begin{{{name}}}{body}\\end{{{name}}}"),
    }
}

/// `\begin{empheq}[left=…,right=…,box=…]{env}`: the environment as an inner one, between its delimiters.
fn empheq(body: &str) -> String {
    let (options, rest) = optional(body);
    let (inner, rest) = argument(rest);
    let inner = inner.unwrap_or("align").trim();
    let (bare, star) = match inner.strip_suffix('*') {
        Some(bare) => (bare, true),
        None => (inner, false),
    };
    let star = if star { "*" } else { "" };
    let content = match bare {
        "align" | "flalign" | "alignat" | "xalignat" | "xxalignat" => {
            let rest = if bare.ends_with("alignat") { argument(rest).1 } else { rest };
            op(JOT, &env("aligned", rest))
        }
        "gather" => translate(&format!("gathered{star}"), rest),
        "multline" => translate(&format!("multlined{star}"), rest),
        other => translate(&format!("{other}{star}"), rest),
    };
    let mut left = String::new();
    let mut right = String::new();
    let mut framed = false;
    for option in split_options(options.unwrap_or_default()) {
        let (key, value) = option.split_once('=').unwrap_or((option, ""));
        match key.trim() {
            "left" => left = value.trim().to_owned(),
            "right" => right = value.trim().to_owned(),
            "box" => framed = true,
            _ => {}
        }
    }
    let content = if framed { format!("\\boxed{{{content}}}") } else { content };
    let (left_text, left_delimiter) = empheq_delimiter(&left, true);
    let (right_text, right_delimiter) = empheq_delimiter(&right, false);
    if left_delimiter == "." && right_delimiter == "." {
        return format!("{left_text}{content}{right_text}");
    }
    format!("{left_text}{}{right_text}", delimited(left_delimiter, &content, right_delimiter))
}

/// Options split at commas outside braces.
fn split_options(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut start) = (0usize, 0);
    for (at, ch) in text.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                out.push(text.get(start..at).unwrap_or_default());
                start = at + 1;
            }
            _ => {}
        }
    }
    out.push(text.get(start..).unwrap_or_default());
    out
}

/// What stands beside the content of `empheq`, and the delimiter of `\left`/`\right` it names, `.` for none.
fn empheq_delimiter(value: &str, left: bool) -> (String, &'static str) {
    let value = value.trim().trim_start_matches('{').trim_end_matches('}');
    const NAMES: [(&str, &str, &str); 8] = [
        ("brace", "\\{", "\\}"),
        ("brack", "[", "]"),
        ("paren", "(", ")"),
        ("angle", "\\langle", "\\rangle"),
        ("vert", "|", "|"),
        ("Vert", "\\Vert", "\\Vert"),
        ("floor", "\\lfloor", "\\rfloor"),
        ("ceil", "\\lceil", "\\rceil"),
    ];
    for prefix in ["\\empheqbig", "\\empheq"] {
        let side = if left { "l" } else { "r" };
        for (name, open, close) in NAMES {
            let command = format!("{prefix}{side}{name}");
            if let Some(rest) = value.strip_suffix(&command).or_else(|| value.strip_prefix(&command)) {
                return (rest.to_owned(), if left { open } else { close });
            }
        }
    }
    (value.to_owned(), ".")
}

/// amscd: the rows of objects and of vertical arrows as an array; arrows grow with their labels.
fn cd(body: &str) -> String {
    let mut lines = Vec::new();
    let mut width = 1;
    for row in rows(body) {
        let vertical = ["@V", "@A", "@|"].iter().any(|item| row.contains(item));
        let mut cells = vec![String::new()];
        let mut rest = row;
        while let Some(at) = rest.find('@') {
            if !vertical && let Some(cell) = cells.last_mut() {
                cell.push_str(rest.get(..at).unwrap_or_default());
            }
            let after = rest.get(at + 1..).unwrap_or_default();
            let kind = after.chars().next().unwrap_or('.');
            let after = after.get(kind.len_utf8()..).unwrap_or_default();
            let (first, second, tail) = if matches!(kind, '>' | '<' | 'V' | 'A') {
                let (first, tail) = until(after, kind);
                let (second, tail) = until(tail, kind);
                (first, second, tail)
            } else {
                ("", "", after)
            };
            let label = |text: &str| if text.is_empty() { String::new() } else { format!("\\substack{{{text}}}") };
            let drawn = match kind {
                '>' => boxes::arrow(Arrow::Right, first, second),
                '<' => boxes::arrow(Arrow::Left, first, second),
                '=' => "{=}\\hspace{-0.124em}{=}\\hspace{-0.124em}{=}".to_owned(),
                'V' => format!("{{}}{}\\Big\\downarrow{}{{}}", label(first), label(second)),
                'A' => format!("{{}}{}\\Big\\uparrow{}{{}}", label(first), label(second)),
                '|' => "\\Big\\Vert".to_owned(),
                _ => String::new(),
            };
            if vertical {
                // An arrow under each object, nothing under the arrows between them.
                if let Some(cell) = cells.last_mut() {
                    *cell = drawn;
                }
                cells.push(String::new());
                cells.push(String::new());
            } else {
                cells.push(drawn);
                cells.push(String::new());
            }
            rest = tail;
        }
        if vertical {
            cells.truncate(cells.len().saturating_sub(2).max(1));
        } else if let Some(cell) = cells.last_mut() {
            cell.push_str(rest);
        }
        width = width.max(cells.len());
        lines.push(cells.join("&"));
    }
    array(&"c".repeat(width), &lines.join("\\\\"))
}

/// The text before the next `stop` outside braces, and the rest after it.
fn until(text: &str, stop: char) -> (&str, &str) {
    let mut depth = 0usize;
    for (at, ch) in text.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ if ch == stop && depth == 0 => {
                return (text.get(..at).unwrap_or_default(), text.get(at + ch.len_utf8()..).unwrap_or_default());
            }
            _ => {}
        }
    }
    (text, "")
}

#[derive(Clone, Copy, PartialEq)]
enum Line {
    Solid,
    None,
}

/// bussproofs: each inference is an array of its premises over a rule and its conclusion, standing on the baseline
/// of the conclusion.
fn prooftree(body: &str) -> String {
    let mut stack: Vec<String> = Vec::new();
    let (mut left, mut right) = (None, None);
    let (mut always, mut once) = (Line::Solid, None);
    let mut rest = body;
    while let Some(at) = rest.find('\\') {
        let from = rest.get(at + 1..).unwrap_or_default();
        let len = from.chars().take_while(char::is_ascii_alphabetic).count();
        let name = from.get(..len).unwrap_or_default();
        rest = from.get(len..).unwrap_or_default();
        let premises = match name {
            "AxiomC" | "AXC" | "Axiom" | "AX" => 0,
            "UnaryInfC" | "UIC" | "UnaryInf" | "UI" => 1,
            "BinaryInfC" | "BIC" | "BinaryInf" | "BI" => 2,
            "TrinaryInfC" | "TIC" | "TrinaryInf" | "TI" => 3,
            "QuaternaryInfC" | "QuaternaryInf" => 4,
            "QuinaryInfC" | "QuinaryInf" => 5,
            "LeftLabel" | "LL" | "RightLabel" | "RL" => {
                let (text, after) = argument(rest);
                rest = after;
                let label = Some(text_tex(text.unwrap_or_default()));
                if name.starts_with('L') {
                    left = label
                } else {
                    right = label
                }
                continue;
            }
            "noLine" => {
                once = Some(Line::None);
                continue;
            }
            "singleLine" | "solidLine" => {
                once = Some(Line::Solid);
                continue;
            }
            "alwaysNoLine" => {
                always = Line::None;
                continue;
            }
            "alwaysSingleLine" | "alwaysSolidLine" => {
                always = Line::Solid;
                continue;
            }
            _ => continue,
        };
        // `\AxiomC{text}`, or `\Axiom$math$` with `\fCenter` in it.
        let (content, after) = if name.ends_with('C') {
            let (text, after) = argument(rest);
            (text_tex(text.unwrap_or_default()), after)
        } else {
            let trimmed = rest.trim_start();
            match trimmed.strip_prefix('$').and_then(|inside| inside.split_once('$')) {
                Some((math, after)) => (format!("{{{}}}", math.replace("\\fCenter", "")), after),
                None => (String::new(), rest),
            }
        };
        rest = after;
        if premises == 0 {
            stack.push(content);
            continue;
        }
        let above = stack.split_off(stack.len().saturating_sub(premises)).join("\\qquad ");
        let rule = if once.take().unwrap_or(always) == Line::Solid { "\\hline " } else { "" };
        let mut node = op(LAST_BASELINE, &array("c", &format!("{above}\\\\{rule}{content}")));
        if let Some(label) = left.take() {
            node = format!("{}\\;{node}", raise(0.5, &label));
        }
        if let Some(label) = right.take() {
            node = format!("{node}\\;{}", raise(0.5, &label));
        }
        stack.push(format!("{{{node}}}"));
    }
    stack.join("\\qquad ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligned_pairs_leave_space_for_nested_fractions() {
        use latex_rust::{BoxContent, MathBox};
        use std::sync::Arc;

        fn walk(node: &MathBox, x: f32, parent: f32, out: &mut Vec<(char, f32, f32, f32)>) {
            let y = parent - super::super::boxes::em(&node.shift);
            let em = super::super::boxes::em;
            match &node.content {
                BoxContent::Glyph { ch, .. } => out.push((*ch, x, x + em(&node.width), y)),
                BoxContent::HList(kids) => {
                    let mut at = x;
                    for kid in kids {
                        walk(kid, at, y, out);
                        at += em(&kid.width);
                    }
                }
                BoxContent::VList(kids) => {
                    let mut below = 0.;
                    for (index, kid) in kids.iter().enumerate() {
                        let at = if index == 0 { y } else { y + below + em(&kid.height) };
                        walk(kid, x, at, out);
                        below += if index == 0 { em(&kid.depth) } else { em(&kid.height) + em(&kid.depth) };
                    }
                }
                BoxContent::Overlap(kids) => kids.iter().for_each(|kid| walk(kid, x, y, out)),
                BoxContent::Color(_, inner) | BoxContent::BackColor(_, inner) => walk(inner, x, y, out),
                BoxContent::Frame { inner, .. } => walk(inner, x, y, out),
                _ => {}
            }
        }

        for (env, argument) in [("alignat", "{2}"), ("alignedat", "{2}"), ("align", ""), ("aligned", "")] {
            let source = format!(
                r"\begin{{{env}}}{argument} 1 &= \frac{{2}}{{\frac{{3}}{{4}}}} & 5 &= 6 \tag{{11}} \\ 7 &= 8 & 9 &= 0 \end{{{env}}}"
            );
            let text = format!("$$\n{source}\n$$");
            let resolved = super::super::pass::run(&olivin_markdown::syntax(&text), &text);
            let recipe = super::super::Recipe { source: Arc::clone(&resolved.first().unwrap().source), display: true };
            let layout = super::super::layout(&recipe).unwrap();
            let mut glyphs = Vec::new();
            walk(&layout, 0., 0., &mut glyphs);
            let glyph = |ch| {
                *glyphs
                    .iter()
                    .find(|(found, ..)| *found == ch)
                    .unwrap_or_else(|| panic!("{env}: missing {ch} from {glyphs:?}"))
            };
            let (a, c, d, e, f, g, h) =
                (glyph('1'), glyph('5'), glyph('6'), glyph('7'), glyph('8'), glyph('9'), glyph('0'));
            let (x, y, z) = (glyph('2'), glyph('3'), glyph('4'));
            assert!(c.1 > x.2.max(y.2).max(z.2) && g.1 > f.2, "{env}: {glyphs:?}");
            assert!(a.1 < c.1 && c.1 < d.1 && e.1 < f.1 && f.1 < g.1 && g.1 < h.1, "{env}: {glyphs:?}");
            assert!(x.3 < y.3 && y.3 < z.3, "{env}: {glyphs:?}");
        }
    }

    #[test]
    fn flalign_fills_available_width_but_align_remains_natural() {
        use latex_rust::{BoxContent, MathBox};
        use std::sync::Arc;

        fn glyph_x(node: &MathBox, x: f32, target: char) -> Option<f32> {
            let em = super::super::boxes::em;
            match &node.content {
                BoxContent::Glyph { ch, .. } if *ch == target => Some(x),
                BoxContent::HList(kids) => {
                    let mut at = x;
                    for kid in kids {
                        if let Some(found) = glyph_x(kid, at, target) {
                            return Some(found);
                        }
                        at += em(&kid.width);
                    }
                    None
                }
                BoxContent::VList(kids) | BoxContent::Overlap(kids) => {
                    kids.iter().find_map(|kid| glyph_x(kid, x, target))
                }
                BoxContent::Color(_, inner) | BoxContent::BackColor(_, inner) => glyph_x(inner, x, target),
                BoxContent::Frame { inner, .. } => glyph_x(inner, x, target),
                _ => None,
            }
        }

        let layout = |env: &str, width| {
            let text = format!(
                r"$$
\begin{{{env}}} 7 &= b & 9 &= d \\ e &= f & g &= h \end{{{env}}}
$$"
            );
            let resolved = super::super::pass::run(&olivin_markdown::syntax(&text), &text);
            let recipe = super::super::Recipe { source: Arc::clone(&resolved.first().unwrap().source), display: true };
            super::super::layout_at_width(&recipe, Some(width)).unwrap()
        };
        let em = super::super::boxes::em;
        for env in ["flalign*", "flalign"] {
            let narrow = layout(env, 30.);
            let wide = layout(env, 50.);
            assert!((em(&narrow.width) - 30.).abs() < 0.1, "{env}: {}", em(&narrow.width));
            assert!((em(&wide.width) - 50.).abs() < 0.1, "{env}: {}", em(&wide.width));
            assert!(glyph_x(&wide, 0., '9').unwrap() > glyph_x(&narrow, 0., '9').unwrap() + 10., "{env}");
            assert!((glyph_x(&wide, 0., '7').unwrap() - glyph_x(&narrow, 0., '7').unwrap()).abs() < 0.1, "{env}");
        }
        let narrow = layout("align*", 30.);
        let wide = layout("align*", 50.);
        assert!((em(&narrow.width) - em(&wide.width)).abs() < 0.1);
        assert!((glyph_x(&narrow, 0., '9').unwrap() - glyph_x(&wide, 0., '9').unwrap()).abs() < 0.1);
    }

    #[test]
    fn alignat_removes_pair_gaps_in_multiple_rows() {
        use std::sync::Arc;
        let width = |environment: &str, argument: &str| {
            let text = format!(
                r"$$\begin{{{environment}}}{argument} a &= b & c &= d \\ e &= f & g &= h \end{{{environment}}}$$"
            );
            let resolved = super::super::pass::run(&olivin_markdown::syntax(&text), &text);
            let recipe = super::super::Recipe { source: Arc::clone(&resolved.first().unwrap().source), display: true };
            super::super::boxes::em(&super::super::layout(&recipe).unwrap().width)
        };
        assert!(width("align", "") > width("alignat", "{2}") + 0.5);
        assert!(width("aligned", "") > width("alignedat", "{2}") + 0.5);
    }

    #[test]
    fn every_second_column_starts_with_an_empty_atom() {
        assert_eq!(relations(r"a &= b & c &= d \\ e &= f"), r"a &{}= b & c &{}= d \\ e &{}= f");
        let inner = r"\begin{matrix} c & d \end{matrix}";
        assert_eq!(relations(&format!(r"a \& b & {inner} & {{x & y}}")), format!(r"a \& b &{{}} {inner} & {{x & y}}"));
    }

    #[test]
    fn spaces_and_empty_groups_of_a_cell_are_held() {
        for (body, held) in [
            (r"a \, b & c\quad d", r"a \phantom{\,} b & c\phantom{\quad} d"),
            (r"{x\;y}\hspace{1em}z", r"{x\phantom{\;}y}\phantom{\hspace{1em}}z"),
            (r"{} = b {}^{2} \\[2pt] c", r"{\phantom{}} = b {}^{2} \\[2pt] c"),
            (r"\text{a\ b} \sqrt[3]{} x^{a\,b}", r"\text{a\ b} \sqrt[3]{} x^{a\,b}"),
            (r"\begin{matrix} a\,b \end{matrix} ü", r"\begin{matrix} a\,b \end{matrix} ü"),
            (r"a { \", r"a { \"),
        ] {
            assert_eq!(kept(body), held);
        }
    }

    #[test]
    fn nested_and_commented_environment_boundaries() {
        let nested = r"a & \begin {matrix} b & c \end {matrix} & d";
        assert_eq!(cells(nested).len(), 3);
        let source = "\\begin{matrix}a % \\end{matrix}\n \\begin{matrix}b\\end{matrix}\\end{matrix}";
        let (_, end) =
            environment_end(source.strip_prefix(r"\begin{matrix}").expect("prefix"), "matrix").expect("matching end");
        assert_eq!(end + r"\begin{matrix}".len(), source.len());
        let malformed = r"\begin{matrix}a\begin{aligned}b\end{matrix}";
        assert_eq!(rewrite(malformed), malformed);
    }

    #[test]
    fn preambles_cells_and_options() {
        assert_eq!(preamble("*{3}{c}|@{}p{2cm}:r"), "ccc|l|r");
        assert_eq!(
            cells(r"a & \begin{matrix} b & c \end{matrix} & {d & e}"),
            vec!["a ", r" \begin{matrix} b & c \end{matrix} ", " {d & e}"]
        );
        assert_eq!(optional("[t]{x}"), (Some("t"), "{x}"));
        assert_eq!(text_second("a & if x"), r"a &\text{if x}");
    }
}
