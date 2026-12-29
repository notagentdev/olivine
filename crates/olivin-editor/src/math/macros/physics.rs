//! The commands of the MathJax `physics` extension, expanded to plain TeX.
//!
//! The names and what they mean follow the `physics` package for MathJax
//! (part of the MathJax third-party extensions, Apache-2.0). Only the parts
//! that make sense for this typesetter are here, and the output is ordinary
//! TeX — nothing is replaced by dummy text and nothing is hidden.
//!
//! Two differences from MathJax are worth knowing:
//!
//! - `\middle` does not exist in this typesetter, so `\braket{a}{b}` puts a
//!   plain `\vert` between its two parts.
//! - `smallmatrix` does not exist either, so `\smallmatrixquantity` builds an
//!   ordinary `matrix`.
//!
//! `\div` is left alone: it is the division sign, and `\divisionsymbol` is
//! the command that means the sign of division as an operation.
//!
//! The expansion runs after the user's own macros, so a command the user
//! defined is never seen here, and the output is scanned again so that
//! physics commands can be nested inside one another.

type Res<T> = Result<T, String>;

/// Expands every physics command in `source` and leaves other TeX untouched.
pub(super) fn expand(source: &str) -> Res<String> {
    let mut out = String::with_capacity(source.len());
    let mut pending = vec![(source.to_owned(), 0usize)];
    let mut count = 0;
    while let Some((text, mut at)) = pending.pop() {
        while let Some(rest) = text.get(at..) {
            let Some(slash) = rest.find('\\') else {
                out.push_str(rest);
                break;
            };
            let (before, from) = rest.split_at(slash);
            out.push_str(before);
            let Some((name, len)) = super::control(from) else {
                out.push_str(from);
                break;
            };
            at += slash + len;
            let after = text.get(at..).unwrap_or_default();
            if let Some(done) = convert(name, after) {
                let mut done = done?;
                at += done.used;
                // The control word consumed its delimiter. Keep the next variable out of
                // the generated control word (e.g. `\grad f` must not produce `\nablaf`).
                if text.as_bytes().get(at).is_some_and(u8::is_ascii_alphabetic)
                    && done.tex.rsplit_once('\\').is_some_and(|(_, tail)| {
                        !tail.is_empty() && tail.bytes().all(|byte| byte.is_ascii_alphabetic())
                    })
                {
                    done.tex.push(' ');
                }
                count += 1;
                if count > super::MAX_MACROS
                    || done.tex.len().saturating_add(out.len()) > source.len().saturating_add(super::MAX_GROWTH)
                {
                    return Err("Physics macro expansion exceeds the formula budget".to_owned());
                }
                if done.math && done.tex.contains('\\') {
                    // Expand generated commands before continuing with the caller.
                    if at < text.len() {
                        pending.push((text, at));
                    }
                    pending.push((done.tex, 0));
                    break;
                }
                out.push_str(&done.tex);
            } else {
                out.push_str(from.get(..len).unwrap_or_default());
            }
        }
    }
    Ok(out)
}

/// One command that was read: what it becomes, how much input it used, and
/// whether its own output still has to be scanned for nested commands.
struct Done {
    tex: String,
    used: usize,
    math: bool,
}

impl Done {
    fn maths(tex: String, after: &str, tail: &str) -> Self {
        Self { tex, used: after.len().saturating_sub(tail.len()), math: true }
    }

    fn plain(tex: String, after: &str, tail: &str) -> Self {
        Self { tex, used: after.len().saturating_sub(tail.len()), math: false }
    }

    fn emit(tex: impl Into<String>) -> Self {
        Self { tex: tex.into(), used: 0, math: false }
    }
}

fn missing(name: &str) -> String {
    format!("Missing argument for \\{name}")
}

/// Reads one command; `None` means it is not a physics command.
fn convert(name: &str, after: &str) -> Option<Res<Done>> {
    let done = match name {
        "abs" | "absolutevalue" | "norm" | "pqty" | "bqty" | "Bqty" | "vqty" => paired(name, after),
        "qty" | "quantity" => quantity(name, after),

        "bra" => side(name, after, "\\langle", "|"),
        "ket" => side(name, after, "|", "\\rangle"),
        "braket" | "innerproduct" | "ip" => braket(name, after),
        "ketbra" | "dyad" | "outerproduct" => ketbra(name, after),
        "expval" | "ev" | "expectationvalue" => expectation(name, after),
        "mel" | "matrixel" | "matrixelement" => matrixel(name, after),

        "eval" | "evaluated" => evaluation(name, after),
        "comm" | "commutator" => commutator(name, after, "[", "]"),
        "acomm" | "anticommutator" | "pb" | "poissonbracket" => commutator(name, after, "\\{", "\\}"),

        "derivative" | "dv" => derivative(name, after, "d", 1),
        "partialderivative" | "pderivative" | "pdv" => derivative(name, after, "\\partial", 2),
        "functionalderivative" | "fderivative" | "fdv" => derivative(name, after, "\\delta", 1),
        "dd" | "diffd" | "differential" => differential(name, after),
        "variation" | "var" => Ok(Done::emit("\\delta")),
        "flatfrac" => flatfrac(name, after),

        "vb" | "vectorbold" => wrap(name, after, "\\mathbf"),
        "va" | "vectorarrow" => wrap(name, after, "\\vec"),
        "vu" | "vectorunit" => wrap(name, after, "\\hat"),
        "vdot" => product(name, after, "\\cdot"),
        "cross" | "cp" => product(name, after, "\\times"),
        "crossproduct" => Ok(Done::emit("\\times")),
        "dotproduct" => Ok(Done::emit("\\cdot")),
        "divisionsymbol" | "divsymbol" => Ok(Done::emit("\\div")),
        "grad" | "gradient" | "gradientnabla" => Ok(Done::emit("\\nabla")),
        "divergence" => Ok(Done::emit("\\nabla\\cdot")),
        "curl" => Ok(Done::emit("\\nabla\\times")),
        "laplacian" => Ok(Done::emit("\\nabla^{2}")),
        "vnabla" => Ok(Done::emit("\\mathbf{\\nabla}")),

        "mqty" | "matrixquantity" | "smqty" | "smallmatrixquantity" => matrix(name, after, "matrix"),
        "pmqty" | "spmqty" | "pmat" => matrix(name, after, "pmatrix"),
        "bmqty" | "sbmqty" | "bmat" => matrix(name, after, "bmatrix"),
        "Bmqty" => matrix(name, after, "Bmatrix"),
        "vmqty" | "svmqty" | "vmat" => matrix(name, after, "vmatrix"),
        "Pmqty" | "sPmqty" => paren_matrix(name, after),
        "mdet" | "matrixdeterminant" | "determinant" | "smdet" => matrix(name, after, "vmatrix"),
        "imat" | "identitymatrix" => identity(after),
        "zeromatrix" => zero_matrix(after),
        "xmat" | "xmatrix" => Ok(Done::emit("\\begin{pmatrix}0&1\\\\1&0\\end{pmatrix}")),
        "zmat" => Ok(Done::emit("\\begin{pmatrix}1&0\\\\0&-1\\end{pmatrix}")),
        "dmat" | "diagonalmatrix" => diagonal(name, after, false),
        "admat" | "antidiagonalmatrix" => diagonal(name, after, true),
        "paulimatrix" => wrap(name, after, "\\sigma"),

        "op" => operator_argument(name, after),
        "tr" | "trace" => Ok(Done::emit("\\operatorname{tr}")),
        "Tr" | "Trace" => Ok(Done::emit("\\operatorname{Tr}")),
        "rank" => Ok(Done::emit("\\operatorname{rank}")),
        "erf" => Ok(Done::emit("\\operatorname{erf}")),
        "Res" | "Residue" => Ok(Done::emit("\\operatorname{Res}")),
        "pv" | "PV" | "principalvalue" => Ok(Done::emit("\\operatorname{PV}")),
        "Probability" => Ok(Done::emit("\\operatorname{P}")),
        "real" => Ok(Done::emit("\\operatorname{Re}")),
        "imaginary" => Ok(Done::emit("\\operatorname{Im}")),
        "order" => Ok(Done::emit("\\mathcal{O}")),
        "exponential" => Ok(Done::emit("\\exp")),
        "logarithm" => Ok(Done::emit("\\log")),
        "naturallogarithm" => Ok(Done::emit("\\ln")),

        "sine" => Ok(Done::emit("\\sin")),
        "cosine" => Ok(Done::emit("\\cos")),
        "tangent" => Ok(Done::emit("\\tan")),
        "cotangent" => Ok(Done::emit("\\cot")),
        "secant" => Ok(Done::emit("\\sec")),
        "cosecant" => Ok(Done::emit("\\csc")),
        "asin" | "asine" | "arcsine" => Ok(Done::emit("\\arcsin")),
        "acos" | "acosine" | "arccosine" => Ok(Done::emit("\\arccos")),
        "atan" | "atangent" | "arctangent" => Ok(Done::emit("\\arctan")),
        "acot" | "acotangent" | "arccot" | "arccotangent" => Ok(Done::emit("\\operatorname{arccot}")),
        "asec" | "asecant" | "arcsec" | "arcsecant" => Ok(Done::emit("\\operatorname{arcsec}")),
        "acsc" | "acosecant" | "arccsc" | "arccosecant" => Ok(Done::emit("\\operatorname{arccsc}")),
        "sech" | "hypsecant" => Ok(Done::emit("\\operatorname{sech}")),
        "csch" | "hypcosecant" => Ok(Done::emit("\\operatorname{csch}")),
        "hypsine" => Ok(Done::emit("\\sinh")),
        "hypcosine" => Ok(Done::emit("\\cosh")),
        "hyptangent" => Ok(Done::emit("\\tanh")),
        "hypcotangent" => Ok(Done::emit("\\coth")),

        "qq" | "qqtext" => quantum_text(name, after),
        "qif" => Ok(Done::emit("\\quad\\text{if}\\quad")),
        "qthen" => Ok(Done::emit("\\text{then}")),
        "qelse" => Ok(Done::emit("\\text{else}")),
        "qotherwise" => Ok(Done::emit("\\text{otherwise}")),
        "qunless" => Ok(Done::emit("\\text{unless}")),
        "qgiven" => Ok(Done::emit("\\text{given}")),
        "qusing" => Ok(Done::emit("\\text{using}")),
        "qassume" => Ok(Done::emit("\\text{assume}")),
        "qsince" => Ok(Done::emit("\\text{since}")),
        "qlet" => Ok(Done::emit("\\text{let}")),
        "qfor" => Ok(Done::emit("\\text{for}")),
        "qall" => Ok(Done::emit("\\text{all}")),
        "qeven" => Ok(Done::emit("\\text{even}")),
        "qodd" => Ok(Done::emit("\\text{odd}")),
        "qinteger" => Ok(Done::emit("\\text{integer}")),
        "qas" => Ok(Done::emit("\\text{as}")),
        "qin" => Ok(Done::emit("\\text{in}")),
        "qand" => Ok(Done::emit("\\text{and}")),
        "qor" => Ok(Done::emit("\\text{or}")),
        "qcomma" => Ok(Done::emit("\\text{,}\\;")),
        "qc" | "qcc" => Ok(Done::emit("\\text{c.c.}")),

        _ => return None,
    };
    Some(done)
}

/// `\abs{x}`, `\norm{x}`, `\pqty{x}`, `\bqty{x}`, `\Bqty{x}`, `\vqty{x}`.
fn paired(name: &str, after: &str) -> Res<Done> {
    let (open, close) = match name {
        "abs" | "absolutevalue" | "vqty" => ("|", "|"),
        "norm" => ("\\lVert", "\\rVert"),
        "pqty" => ("(", ")"),
        "bqty" => ("[", "]"),
        "Bqty" => ("\\{", "\\}"),
        _ => return Err(missing(name)),
    };
    let (size, tail) = sizing(after);
    let (body, tail) = argument(tail).ok_or_else(|| missing(name))?;
    Ok(Done::maths(delimited(size.as_deref(), open, &body, close), after, tail))
}

/// `\qty(...)` and friends: the delimiter is written by the user.
fn quantity(name: &str, after: &str) -> Res<Done> {
    let (size, tail) = sizing(after);
    let rest = skip(tail);
    let (tex, tail) = if let Some((body, tail)) = group(rest) {
        (delimited(size.as_deref(), "\\{", body, "\\}"), tail)
    } else if let Some(from) = rest.strip_prefix("\\{") {
        let (body, tail) = until(from, '}').ok_or_else(|| missing(name))?;
        (delimited(size.as_deref(), "\\{", body, "\\}"), tail)
    } else {
        let start = rest.chars().next().ok_or_else(|| missing(name))?;
        let from = rest.get(start.len_utf8()..).ok_or_else(|| missing(name))?;
        if start == '.' {
            let (body, tail) = until(from, '.').ok_or_else(|| missing(name))?;
            (body.to_string(), tail)
        } else {
            let close = match start {
                '(' => ')',
                '[' => ']',
                '<' => '>',
                other => other,
            };
            let (body, tail) = until(from, close).ok_or_else(|| missing(name))?;
            let open = start.to_string();
            let close = close.to_string();
            (delimited(size.as_deref(), &open, body, &close), tail)
        }
    };
    Ok(Done::maths(tex, after, tail))
}

/// `\bra{x}` and `\ket{x}`: one angled side and one plain bar.
fn side(name: &str, after: &str, open: &str, close: &str) -> Res<Done> {
    let (size, tail) = sizing(after);
    let (body, tail) = argument(tail).ok_or_else(|| missing(name))?;
    Ok(Done::maths(delimited(size.as_deref(), open, &body, close), after, tail))
}

fn braket(name: &str, after: &str) -> Res<Done> {
    let (size, tail) = sizing(after);
    let (first, tail) = argument(tail).ok_or_else(|| missing(name))?;
    let (body, tail) = match grouped(tail) {
        Some((second, tail)) => (format!("{first}\\,\\vert\\,{second}"), tail),
        None => (first, tail),
    };
    Ok(Done::maths(delimited(size.as_deref(), "\\langle", &body, "\\rangle"), after, tail))
}

fn ketbra(name: &str, after: &str) -> Res<Done> {
    let (_, tail) = sizing(after);
    let (first, tail) = argument(tail).ok_or_else(|| missing(name))?;
    let (second, tail) = argument(tail).ok_or_else(|| missing(name))?;
    Ok(Done::maths(format!("\\left|{first}\\right\\rangle\\!\\left\\langle {second}\\right|"), after, tail))
}

fn expectation(name: &str, after: &str) -> Res<Done> {
    let (size, tail) = sizing(after);
    let (operator, tail) = optional_text(tail);
    let (body, tail) = argument(tail).ok_or_else(|| missing(name))?;
    let tex = match operator {
        Some(operator) if !operator.trim().is_empty() => {
            format!("\\left\\langle {operator}\\right|{body}\\left|{operator}\\right\\rangle")
        }
        _ => delimited(size.as_deref(), "\\langle", &body, "\\rangle"),
    };
    Ok(Done::maths(tex, after, tail))
}

fn matrixel(name: &str, after: &str) -> Res<Done> {
    let (_, tail) = sizing(after);
    let (state, tail) = argument(tail).ok_or_else(|| missing(name))?;
    let (operator, tail) = argument(tail).ok_or_else(|| missing(name))?;
    let (other, tail) = argument(tail).ok_or_else(|| missing(name))?;
    Ok(Done::maths(format!("\\left\\langle {state}\\right|{operator}\\left|{other}\\right\\rangle"), after, tail))
}

/// `\eval{f}`: the vertical bar of "taken at".
fn evaluation(name: &str, after: &str) -> Res<Done> {
    let (size, tail) = sizing(after);
    let (body, tail) = argument(tail).ok_or_else(|| missing(name))?;
    let tex = match size {
        Some(size) => {
            let base = size.trim_end_matches(['l', 'r', 'm']);
            format!("\\{base}l.{body}\\{base}r|")
        }
        None => format!("\\left.{body}\\right|"),
    };
    Ok(Done::maths(tex, after, tail))
}

fn commutator(name: &str, after: &str, open: &str, close: &str) -> Res<Done> {
    let (first, tail) = argument(after).ok_or_else(|| missing(name))?;
    let (second, tail) = argument(tail).ok_or_else(|| missing(name))?;
    Ok(Done::maths(delimited(None, open, &format!("{first},{second}"), close), after, tail))
}

fn derivative(name: &str, after: &str, symbol: &str, variables: usize) -> Res<Done> {
    let (order, tail) = derivative_order(name, after)?;
    let input = skip(tail);
    let (first, tail) = if input.starts_with('{') {
        let (body, tail) = derivative_group(name, input, '{', '}')?;
        (body.to_string(), tail)
    } else {
        argument(input).ok_or_else(|| missing(name))?
    };
    let mut rest = tail;
    let mut found: Vec<String> = Vec::new();
    while found.len() < variables && skip(rest).starts_with('{') {
        let (variable, tail) = derivative_group(name, skip(rest), '{', '}')?;
        found.push(variable.to_string());
        rest = tail;
    }
    let (function, found) = if found.is_empty() { (String::new(), vec![first]) } else { (first, found) };
    let explicit = order.as_deref().map(str::trim).filter(|n| !n.is_empty() && *n != "1");
    let power = match explicit {
        Some(n) => format!("^{{{n}}}"),
        None if found.len() > 1 => format!("^{{{}}}", found.len()),
        None => String::new(),
    };
    let join = |prefix: &str, suffix: &str| {
        let space = if prefix.starts_with('\\')
            && prefix.ends_with(|ch: char| ch.is_ascii_alphabetic())
            && suffix.starts_with(|ch: char| ch.is_ascii_alphabetic())
        {
            " "
        } else {
            ""
        };
        format!("{prefix}{space}{suffix}")
    };
    let top = join(&format!("{symbol}{power}"), &function);
    let mut denominator: String = found.iter().map(|variable| join(symbol, variable)).collect();
    if found.len() == 1 {
        denominator.push_str(&power);
    }
    Ok(Done::maths(format!("\\frac{{{top}}}{{{denominator}}}"), after, rest))
}

fn differential(name: &str, after: &str) -> Res<Done> {
    let (order, tail) = derivative_order(name, after)?;
    let tex = match order.as_deref().map(str::trim) {
        Some(order) if !order.is_empty() => format!("\\mathrm{{d}}^{{{order}}}"),
        _ => "\\mathrm{d}".to_string(),
    };
    Ok(Done::plain(tex, after, tail))
}

// Bound nesting and reject incomplete derivative groups instead of consuming `{` as a token.
fn derivative_group<'a>(name: &str, text: &'a str, open: char, close: char) -> Res<(&'a str, &'a str)> {
    const MAX_DEPTH: usize = 128;
    let rest = text.strip_prefix(open).ok_or_else(|| missing(name))?;
    let mut stack = vec![close];
    let mut chars = rest.char_indices();
    while let Some((at, ch)) = chars.next() {
        match ch {
            '\\' => {
                chars.next();
            }
            '{' => {
                if stack.len() >= MAX_DEPTH {
                    return Err(format!("\\{name}: argument nesting is too deep"));
                }
                stack.push('}');
            }
            '[' if stack.last() == Some(&']') => {
                if stack.len() >= MAX_DEPTH {
                    return Err(format!("\\{name}: argument nesting is too deep"));
                }
                stack.push(']');
            }
            '}' | ']' if stack.last() == Some(&ch) => {
                stack.pop();
                if stack.is_empty() {
                    return Ok((
                        rest.get(..at).ok_or_else(|| missing(name))?,
                        rest.get(at + ch.len_utf8()..).ok_or_else(|| missing(name))?,
                    ));
                }
            }
            _ => {}
        }
    }
    Err(format!("\\{name}: unterminated argument"))
}

fn derivative_order<'a>(name: &str, text: &'a str) -> Res<(Option<String>, &'a str)> {
    let rest = skip(text);
    if rest.starts_with('[') {
        let (order, tail) = derivative_group(name, rest, '[', ']')?;
        Ok((Some(order.to_string()), tail))
    } else {
        Ok((None, text))
    }
}

fn flatfrac(name: &str, after: &str) -> Res<Done> {
    let (first, tail) = argument(after).ok_or_else(|| missing(name))?;
    let (second, tail) = argument(tail).ok_or_else(|| missing(name))?;
    Ok(Done::maths(format!("{{{first}}}/{{{second}}}"), after, tail))
}

fn wrap(name: &str, after: &str, command: &str) -> Res<Done> {
    let (body, tail) = argument(after).ok_or_else(|| missing(name))?;
    Ok(Done::maths(format!("{command}{{{body}}}"), after, tail))
}

fn product(name: &str, after: &str, symbol: &str) -> Res<Done> {
    let (first, tail) = argument(after).ok_or_else(|| missing(name))?;
    let (second, tail) = argument(tail).ok_or_else(|| missing(name))?;
    Ok(Done::maths(format!("\\mathbf{{{first}}}{symbol}\\mathbf{{{second}}}"), after, tail))
}

/// The matrix commands: the body is written with `,` between columns and `;`
/// between rows, and becomes an ordinary environment.
fn matrix(name: &str, after: &str, environment: &str) -> Res<Done> {
    let (_, tail) = sizing(after);
    let (body, tail) = argument(tail).ok_or_else(|| missing(name))?;
    Ok(Done::maths(format!("\\begin{{{environment}}}{}\\end{{{environment}}}", cells(&body)), after, tail))
}

fn paren_matrix(name: &str, after: &str) -> Res<Done> {
    let (_, tail) = sizing(after);
    let (body, tail) = argument(tail).ok_or_else(|| missing(name))?;
    Ok(Done::maths(format!("\\left(\\begin{{matrix}}{}\\end{{matrix}}\\right)", cells(&body)), after, tail))
}

fn identity(after: &str) -> Res<Done> {
    let (_, tail) = sizing(after);
    let (count, _, tail) = size_pair(tail)?;
    check_grid(count, count)?;
    Ok(Done::maths(grid(count, count, "pmatrix", |row, column| if row == column { "1" } else { "0" }), after, tail))
}

fn zero_matrix(after: &str) -> Res<Done> {
    let (_, tail) = sizing(after);
    let (rows, columns, tail) = size_pair(tail)?;
    check_grid(rows, columns)?;
    Ok(Done::maths(grid(rows, columns, "pmatrix", |_, _| "0"), after, tail))
}

fn diagonal(name: &str, after: &str, anti: bool) -> Res<Done> {
    let (_, tail) = sizing(after);
    let (body, tail) = argument(tail).ok_or_else(|| missing(name))?;
    let entries: Vec<String> =
        split_top(&body, ',').iter().map(|entry| entry.trim().to_string()).filter(|entry| !entry.is_empty()).collect();
    let count = entries.len().max(1);
    check_grid(count, count)?;
    Ok(Done::maths(
        grid(count, count, "pmatrix", |row, column| {
            let diagonal = if anti { row + column + 1 == count } else { row == column };
            if diagonal { entries.get(row).map_or("", String::as_str) } else { "0" }
        }),
        after,
        tail,
    ))
}

fn operator_argument(name: &str, after: &str) -> Res<Done> {
    let (body, tail) = argument(after).ok_or_else(|| missing(name))?;
    Ok(Done::plain(format!("\\operatorname{{{body}}}"), after, tail))
}

fn quantum_text(name: &str, after: &str) -> Res<Done> {
    let (body, tail) = argument(after).ok_or_else(|| missing(name))?;
    Ok(Done::plain(format!("\\quad\\text{{{body}}}\\quad"), after, tail))
}

/// `\left…\right` around `body`, or the sized form `\Bigl…\Bigr` when the user
/// asked for a size.
fn delimited(size: Option<&str>, open: &str, body: &str, close: &str) -> String {
    let (left, right) = match size {
        Some(size) => {
            let base = size.trim_end_matches(['l', 'r', 'm']);
            (format!("\\{base}l{open}"), format!("\\{base}r{close}"))
        }
        None => (format!("\\left{open}"), format!("\\right{close}")),
    };
    let mut out = String::with_capacity(left.len() + right.len() + body.len() + 2);
    out.push_str(&left);
    out.push_str(pad(open));
    out.push_str(body);
    out.push_str(&right);
    out.push_str(pad(close));
    out
}

/// A delimiter that is a control word has to be followed by a space, or the
/// letters of the body would become part of its name.
fn pad(delimiter: &str) -> &'static str {
    match delimiter.chars().last() {
        Some(last) if last.is_ascii_alphabetic() => " ",
        _ => "",
    }
}

fn skip(text: &str) -> &str {
    text.trim_start()
}

fn group(text: &str) -> Option<(&str, &str)> {
    let rest = skip(text).strip_prefix('{')?;
    let mut depth = 1usize;
    let mut characters = rest.char_indices();
    while let Some((at, character)) = characters.next() {
        match character {
            '\\' => {
                characters.next();
            }
            '{' => depth += 1,
            '}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some((rest.get(..at)?, rest.get(at + 1..)?));
                }
            }
            _ => {}
        }
    }
    None
}

fn brackets(text: &str) -> Option<(String, &str)> {
    let rest = skip(text).strip_prefix('[')?;
    let at = rest.find(']')?;
    Some((rest.get(..at)?.to_string(), rest.get(at + 1..)?))
}

/// One required argument: a brace group, a control word, or a single
/// character. The single character keeps a probe with too few braces from
/// turning into an error the user cannot see the cause of.
fn argument(text: &str) -> Option<(String, &str)> {
    let rest = skip(text);
    if let Some((body, tail)) = group(rest) {
        return Some((body.to_string(), tail));
    }
    if let Some(from) = rest.strip_prefix('\\') {
        let letters = from.find(|character: char| !character.is_ascii_alphabetic()).unwrap_or(from.len());
        if letters == 0 {
            let symbol = from.chars().next()?;
            return Some((rest.get(..1 + symbol.len_utf8())?.to_string(), from.get(symbol.len_utf8()..)?));
        }
        let word = from.get(..letters)?;
        return Some((format!("\\{word}"), from.get(letters..)?));
    }
    let character = rest.chars().next()?;
    Some((character.to_string(), rest.get(character.len_utf8()..)?))
}

/// An optional further argument, which must be a brace group so that an
/// operator or a bracket that follows is never eaten.
fn grouped(text: &str) -> Option<(String, &str)> {
    let (body, tail) = group(text)?;
    Some((body.to_string(), tail))
}

fn optional_text(text: &str) -> (Option<String>, &str) {
    match brackets(text) {
        Some((value, tail)) => (Some(value), tail),
        None => (None, text),
    }
}

/// An optional size such as `[\Big]`, with the star MathJax accepts as well.
fn sizing(text: &str) -> (Option<String>, &str) {
    let rest = skip(text);
    let rest = rest.strip_prefix('*').unwrap_or(rest);
    match brackets(rest) {
        Some((size, tail)) => match size_name(&size) {
            Some(name) => (Some(name), tail),
            None => (None, rest),
        },
        None => (None, rest),
    }
}

fn size_name(text: &str) -> Option<String> {
    let text = text.trim();
    let name = text.strip_prefix('\\').unwrap_or(text);
    match name {
        "big" | "Big" | "bigg" | "Bigg" | "bigl" | "bigr" | "Bigl" | "Bigr" | "biggl" | "biggr" | "Biggl" | "Biggr"
        | "bigm" | "Bigm" | "biggm" | "Biggm" => Some(name.to_string()),
        _ => None,
    }
}

fn until(text: &str, close: char) -> Option<(&str, &str)> {
    let mut depth = 0usize;
    let mut characters = text.char_indices();
    while let Some((at, character)) = characters.next() {
        match character {
            '\\' => {
                characters.next();
            }
            '{' => depth += 1,
            '}' => depth = depth.checked_sub(1)?,
            found if found == close && depth == 0 => {
                return Some((text.get(..at)?, text.get(at + character.len_utf8()..)?));
            }
            _ => {}
        }
    }
    None
}

fn split_top(text: &str, separator: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut depth = 0usize;
    let mut characters = text.char_indices();
    while let Some((at, character)) = characters.next() {
        match character {
            '\\' => {
                characters.next();
            }
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            found if found == separator && depth == 0 => {
                parts.push(text.get(start..at).unwrap_or_default());
                start = at + character.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(text.get(start..).unwrap_or_default());
    parts
}

fn cells(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut depth = 0usize;
    let mut characters = text.char_indices();
    while let Some((_, character)) = characters.next() {
        match character {
            '\\' => {
                out.push(character);
                if let Some((_, escaped)) = characters.next() {
                    out.push(escaped);
                }
                continue;
            }
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                out.push('&');
                continue;
            }
            ';' if depth == 0 => {
                out.push_str("\\\\");
                continue;
            }
            _ => {}
        }
        out.push(character);
    }
    out
}

fn grid<'a>(rows: usize, columns: usize, environment: &str, cell: impl Fn(usize, usize) -> &'a str) -> String {
    let mut body = format!("\\begin{{{environment}}}");
    for row in 0..rows {
        if row > 0 {
            body.push_str("\\\\");
        }
        for column in 0..columns {
            if column > 0 {
                body.push('&');
            }
            body.push_str(cell(row, column));
        }
    }
    body.push_str(&format!("\\end{{{environment}}}"));
    body
}

fn check_grid(rows: usize, columns: usize) -> Res<()> {
    let cells = rows.checked_mul(columns).ok_or("Matrix dimensions overflow")?;
    if cells > super::MAX_GROWTH / 2 {
        return Err("Matrix exceeds the formula budget".to_string());
    }
    Ok(())
}

fn size_pair(text: &str) -> Res<(usize, usize, &str)> {
    let pair = brackets(text).or_else(|| group(text).map(|(body, tail)| (body.to_owned(), tail)));
    let Some((value, tail)) = pair else { return Ok((2, 2, text)) };
    let dimension = |value: &str| {
        value
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|n| *n > 0)
            .ok_or_else(|| "Expected a positive matrix dimension".to_string())
    };
    let (rows, columns) = if let Some((rows, columns)) = value.split_once(',') {
        (dimension(rows)?, dimension(columns)?)
    } else {
        let count = dimension(&value)?;
        (count, count)
    };
    Ok((rows, columns, tail))
}

#[cfg(test)]
mod tests {
    use super::expand;

    fn tex(source: &str) -> String {
        match expand(source) {
            Ok(tex) => tex,
            Err(error) => panic!("{source} did not expand: {error}"),
        }
    }

    #[test]
    fn derivatives_spell_out_the_quotient() {
        assert_eq!(tex("\\dv{f}{x}"), "\\frac{df}{dx}");
        assert_eq!(tex("\\dv[2]{f}{x}"), "\\frac{d^{2}f}{dx^{2}}");
        assert_eq!(tex("\\dv{x}"), "\\frac{d}{dx}");
        assert_eq!(tex("\\pdv{f}{x}{y}"), "\\frac{\\partial^{2}f}{\\partial x\\partial y}");
        assert_eq!(tex("\\fdv{F}{\\phi}"), "\\frac{\\delta F}{\\delta\\phi}");
        assert_eq!(tex("\\dd"), "\\mathrm{d}");
        assert_eq!(tex("\\dd[3]"), "\\mathrm{d}^{3}");
        assert_eq!(tex("\\var"), "\\delta");
    }

    #[test]
    fn derivative_orders_and_arguments_are_balanced_and_bounded() {
        assert_eq!(tex(r"\dv[{n[1]}]{f}{x}"), r"\frac{d^{{n[1]}}f}{dx^{{n[1]}}}");
        assert_eq!(tex(r"\dd[{n[1]}]"), r"\mathrm{d}^{{n[1]}}");
        assert_eq!(tex(r"\dv{f[0]}{x}"), r"\frac{df[0]}{dx}");
        assert_eq!(tex(r"\dvextra{x}"), r"\dvextra{x}");
        for source in [r"\dv[2{f}{x}", r"\dv{f", r"\pdv{f}{x}{y", r"\dd[2"] {
            assert!(expand(source).is_err(), "{source}");
        }
        let deep = format!("\\dv{}x{}", "{".repeat(129), "}".repeat(129));
        assert!(expand(&deep).is_err());
    }

    #[test]
    fn diagonal_matrices_keep_every_entry() {
        let entries = (1..=34).map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let matrix = tex(&format!("\\dmat{{{entries}}}"));
        assert!(matrix.ends_with("34\\end{pmatrix}"));
        assert_eq!(matrix.matches('&').count(), 34 * 33);
    }

    #[test]
    fn bras_kets_and_their_combinations() {
        assert_eq!(tex("\\bra{x}"), "\\left\\langle x\\right|");
        assert_eq!(tex("\\ket{\\psi}"), "\\left|\\psi\\right\\rangle ");
        assert_eq!(tex("\\braket{a}{b}"), "\\left\\langle a\\,\\vert\\,b\\right\\rangle ");
        assert_eq!(tex("\\ketbra{a}{b}"), "\\left|a\\right\\rangle\\!\\left\\langle b\\right|");
        assert_eq!(tex("\\mel{a}{A}{b}"), "\\left\\langle a\\right|A\\left|b\\right\\rangle");
        assert_eq!(tex("\\ev{A}"), "\\left\\langle A\\right\\rangle ");
        assert_eq!(tex("\\ev[\\psi]{A}"), "\\left\\langle \\psi\\right|A\\left|\\psi\\right\\rangle");
        assert_eq!(tex("\\op{f}"), "\\operatorname{f}");
    }

    #[test]
    fn evaluation_and_commutators() {
        assert_eq!(tex("\\eval{f}"), "\\left.f\\right|");
        assert_eq!(tex("\\eval[\\Big]{f}"), "\\Bigl.f\\Bigr|");
        assert_eq!(tex("\\comm{A}{B}"), "\\left[A,B\\right]");
        assert_eq!(tex("\\acomm{A}{B}"), "\\left\\{A,B\\right\\}");
        assert_eq!(tex("\\pb{A}{B}"), "\\left\\{A,B\\right\\}");
    }

    #[test]
    fn paired_delimiters_take_their_size() {
        assert_eq!(tex("\\abs{x}"), "\\left|x\\right|");
        assert_eq!(tex("\\abs[\\Big]{x}"), "\\Bigl|x\\Bigr|");
        assert_eq!(tex("\\norm{x}"), "\\left\\lVert x\\right\\rVert ");
        assert_eq!(tex("\\pqty{x}"), "\\left(x\\right)");
        assert_eq!(tex("\\bqty{x}"), "\\left[x\\right]");
        assert_eq!(tex("\\Bqty{x}"), "\\left\\{x\\right\\}");
        assert_eq!(tex("\\vqty{x}"), "\\left|x\\right|");
        assert_eq!(tex("\\qty(x)"), "\\left(x\\right)");
        assert_eq!(tex("\\qty|x|"), "\\left|x\\right|");
        assert_eq!(tex("\\qty{a}"), "\\left\\{a\\right\\}");
        assert_eq!(tex("\\qty.\\phi."), "\\phi");
    }

    #[test]
    fn vectors_and_operators() {
        assert_eq!(tex("\\vb{x}"), "\\mathbf{x}");
        assert_eq!(tex("\\va{x}"), "\\vec{x}");
        assert_eq!(tex("\\vu{x}"), "\\hat{x}");
        assert_eq!(tex("\\vdot{a}{b}"), "\\mathbf{a}\\cdot\\mathbf{b}");
        assert_eq!(tex("\\cross{a}{b}"), "\\mathbf{a}\\times\\mathbf{b}");
        assert_eq!(tex("\\grad"), "\\nabla");
        assert_eq!(tex(r"\grad f"), r"\nabla f");
        assert_eq!(tex(r"\curl x"), r"\nabla\times x");
        assert_eq!(tex("\\divergence"), "\\nabla\\cdot");
        assert_eq!(tex("\\curl"), "\\nabla\\times");
        assert_eq!(tex("\\laplacian"), "\\nabla^{2}");
        assert_eq!(tex("\\vnabla"), "\\mathbf{\\nabla}");
        assert_eq!(tex("\\divisionsymbol"), "\\div");
        assert_eq!(tex("\\tr{A}"), "\\operatorname{tr}{A}");
        assert_eq!(tex("\\order{1}"), "\\mathcal{O}{1}");
        assert_eq!(tex("\\Res"), "\\operatorname{Res}");
        assert_eq!(tex("\\real"), "\\operatorname{Re}");
        assert_eq!(tex("\\pderivative{f}{x}"), "\\frac{\\partial f}{\\partial x}");
    }

    #[test]
    fn matrices_are_built_from_commas_and_semicolons() {
        assert_eq!(tex("\\pmqty{a,b\\\\c,d}"), "\\begin{pmatrix}a&b\\\\c&d\\end{pmatrix}");
        assert_eq!(tex("\\pmat{a,b;c,d}"), "\\begin{pmatrix}a&b\\\\c&d\\end{pmatrix}");
        assert_eq!(tex("\\Pmqty{a,b}"), "\\left(\\begin{matrix}a&b\\end{matrix}\\right)");
        assert_eq!(tex("\\mdet{a}"), "\\begin{vmatrix}a\\end{vmatrix}");
        assert_eq!(tex("\\imat"), "\\begin{pmatrix}1&0\\\\0&1\\end{pmatrix}");
        assert_eq!(tex("\\imat[3]"), "\\begin{pmatrix}1&0&0\\\\0&1&0\\\\0&0&1\\end{pmatrix}");
        assert_eq!(tex("\\zeromatrix[2]"), "\\begin{pmatrix}0&0\\\\0&0\\end{pmatrix}");
        assert_eq!(tex("\\dmat{a,b}"), "\\begin{pmatrix}a&0\\\\0&b\\end{pmatrix}");
        assert_eq!(tex("\\admat{a,b}"), "\\begin{pmatrix}0&a\\\\b&0\\end{pmatrix}");
        assert_eq!(tex("\\xmat"), "\\begin{pmatrix}0&1\\\\1&0\\end{pmatrix}");
        assert_eq!(tex("\\zmat"), "\\begin{pmatrix}1&0\\\\0&-1\\end{pmatrix}");
        assert_eq!(tex("\\paulimatrix{1}"), "\\sigma{1}");
    }

    #[test]
    fn the_trigonometry_aliases_are_the_same_commands() {
        assert_eq!(tex("\\sine"), "\\sin");
        assert_eq!(tex("\\sin"), "\\sin");
        assert_eq!(tex("\\asine"), "\\arcsin");
        assert_eq!(tex("\\hypsine"), "\\sinh");
        assert_eq!(tex("\\sech"), "\\operatorname{sech}");
        assert_eq!(tex("\\naturallogarithm"), "\\ln");
    }

    #[test]
    fn the_quantum_words_become_text() {
        assert_eq!(tex("\\qif"), "\\quad\\text{if}\\quad");
        assert_eq!(tex("\\qthen"), "\\text{then}");
        assert_eq!(tex("\\qq{and}"), "\\quad\\text{and}\\quad");
        assert_eq!(tex("\\qcc"), "\\text{c.c.}");
        assert_eq!(tex("\\qcomma"), "\\text{,}\\;");
    }

    #[test]
    fn nested_commands_are_expanded_too() {
        assert_eq!(tex("\\abs{\\vb{x}}"), "\\left|\\mathbf{x}\\right|");
        assert_eq!(tex("\\dv{\\ket{a}}{t}"), "\\frac{d\\left|a\\right\\rangle }{dt}");
        assert_eq!(tex("\\abs{\\frac{1}{2}}"), "\\left|\\frac{1}{2}\\right|");
    }

    #[test]
    fn everything_else_is_left_alone() {
        assert_eq!(tex("\\frac{1}{2}"), "\\frac{1}{2}");
        assert_eq!(tex("x \\div y"), "x \\div y");
        assert_eq!(tex("\\foo{x}"), "\\foo{x}");
        assert_eq!(tex("a \\\\ b"), "a \\\\ b");
        assert_eq!(tex(""), "");
        assert_eq!(tex("plain text"), "plain text");
    }

    #[test]
    fn a_missing_argument_is_an_error_with_the_command_in_it() {
        assert_eq!(expand("\\vdot{a}"), Err("Missing argument for \\vdot".to_string()));
        assert_eq!(expand("\\bra"), Err("Missing argument for \\bra".to_string()));
    }

    #[test]
    fn a_probe_with_odd_arguments_still_expands_without_an_error() {
        for probe in [
            "\\abs{a}[b]{c} x",
            "\\dv{a}[b]{c} x",
            "\\comm{a}[b]{c} x",
            "\\pmqty{a}[b]{c} x",
            "\\qty{a}[b]{c} x",
            "\\qif",
        ] {
            assert!(expand(probe).is_ok(), "{probe} did not expand");
        }
    }
}

#[cfg(test)]
mod rendering {
    use crate::math::{Recipe, macros::Macros, pass, typeset};
    #[test]
    fn physics_commands_are_drawn_and_explicit_definitions_win() {
        for command in
            [r"\dv[2]{f}{x}", r"\dv[{n[1]}]{f}{x}", r"\pdv{f}{x}{y}", r"\abs{\vb{x}}", r"\ket{\psi}", r"\grad f"]
        {
            let note = format!("$$\n{command}\n$$");
            let resolved = pass::run(&olivin_markdown::syntax(&note), &note);
            let formula = typeset(&Recipe { source: resolved[0].source.clone(), display: true })
                .unwrap_or_else(|error| panic!("{command} failed: {error}"));
            assert!(formula.width > 0. && formula.svg.contains("path"), "{command}");
        }
        let mut macros = Macros::default();
        assert_eq!(macros.expand(r"\renewcommand{\grad}{Q}\grad").unwrap(), "Q");
        assert_eq!(macros.expand(r"\\grad").unwrap(), r"\\grad");
        assert!(macros.expand(r"\imat[999999999]").is_err());
    }
}
