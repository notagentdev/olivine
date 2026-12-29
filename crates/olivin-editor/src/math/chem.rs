//! `\ce{…}` and `\pu{…}`, turned into TeX that the typesetter reads.
//!
//! A port of mhchemParser 4.2.1 (<https://github.com/mhchem/mhchemParser>), Copyright (c) 2015-2023 Martin Hensel,
//! Apache License 2.0. The state machines are those of the original, in its order; only the TeX that comes out uses the
//! commands of `latex_rust`, and the operations of [`boxes`] for `\smash`, `\llap`, `\rlap`, `\raise`, `\lower`,
//! `\textstyle` and `\tripledash`.

use std::collections::HashMap;
use std::sync::LazyLock;

use fancy_regex::Regex;

use super::boxes::{self, Arrow, DASH, LLAP, RLAP, SMASH_TOP, TEXT_STYLE, op, raise};

type Res<T> = Result<T, String>;

/// Every `\ce{…}` and `\pu{…}` of `source`, also inside the TeX they write, replaced by plain TeX.
pub(crate) fn expand(source: &str) -> Res<String> {
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(at) = rest.find('\\') {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let name_len = from.chars().skip(1).take_while(char::is_ascii_alphabetic).count();
        let name = from.get(1..1 + name_len).unwrap_or_default();
        let after = from.get(1 + name_len..).unwrap_or_default();
        let body = (name == "ce" || name == "pu").then(|| argument(after)).flatten();
        match body {
            Some((body, tail)) => {
                let tex = to_tex(body, if name == "ce" { Mach::Ce } else { Mach::Pu })?;
                out.push_str(&expand(&tex)?);
                rest = tail;
            }
            None => {
                // A control symbol such as `\{` is copied whole, so that its character is not read again.
                let len = if name_len == 0 { from.chars().take(2).map(char::len_utf8).sum() } else { 1 + name_len };
                out.push_str(from.get(..len).unwrap_or(from));
                rest = from.get(len..).unwrap_or_default();
            }
        }
    }
    out.push_str(rest);
    Ok(out)
}

/// The argument of a command at the start of `text`: a brace group, a control word or one character.
fn argument(text: &str) -> Option<(&str, &str)> {
    let text = text.trim_start();
    if text.starts_with('{') {
        return group(text);
    }
    let first = text.chars().next()?;
    let len = if first == '\\' {
        let letters = text.chars().skip(1).take_while(char::is_ascii_alphabetic).count();
        if letters == 0 { 1 + text.chars().nth(1).map_or(0, char::len_utf8) } else { 1 + letters }
    } else {
        first.len_utf8()
    };
    Some((text.get(..len)?, text.get(len..)?))
}

/// The text of the brace group at the start of `text`, and what follows it.
fn group(text: &str) -> Option<(&str, &str)> {
    let inner = text.strip_prefix('{')?;
    let mut depth = 0usize;
    let mut escaped = false;
    for (at, ch) in inner.char_indices() {
        match ch {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' if depth == 0 => return Some((inner.get(..at)?, inner.get(at + 1..)?)),
            '}' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// mhchem's TeX for one argument of `\ce` or `\pu`.
fn to_tex(input: &str, machine: Mach) -> Res<String> {
    let tex = texify(&go(input, machine)?, true)?;
    // `~` is a space in MathJax; the typesetter would draw a tilde.
    Ok(tex.replace("\\~", "\u{0}").replace('~', "\\ ").replace('\u{0}', "\\~"))
}

// ---------------------------------------------------------------------------------------------------------------------
// Patterns

#[derive(Clone, Debug)]
enum M {
    One(String),
    Many(Vec<String>),
}

impl M {
    fn s(&self) -> String {
        match self {
            M::One(text) => text.clone(),
            M::Many(parts) => parts.concat(),
        }
    }

    fn part(&self, index: usize) -> String {
        match self {
            M::One(text) if index == 0 => text.clone(),
            M::One(_) => String::new(),
            M::Many(parts) => parts.get(index).cloned().unwrap_or_default(),
        }
    }
}

const GREEK: &str = "alpha|beta|gamma|delta|epsilon|zeta|eta|theta|iota|kappa|lambda|mu|nu|xi|omicron|pi|rho|sigma|tau|upsilon|phi|chi|psi|omega|Gamma|Delta|Theta|Lambda|Xi|Pi|Sigma|Upsilon|Phi|Psi|Omega";
const GREEK_LOWER: &str = "alpha|beta|gamma|delta|epsilon|zeta|eta|theta|iota|kappa|lambda|mu|nu|xi|omicron|pi|rho|sigma|tau|upsilon|phi|chi|psi|omega";

static REGEXES: LazyLock<Result<HashMap<&'static str, Regex>, String>> = LazyLock::new(|| {
    let letters = format!(r"^(?:[a-zA-Zα-ωΑ-Ω?@]|(?:\\(?:{GREEK})(?:\s+|\{{\}}|(?![a-zA-Z]))))+");
    let greek = format!(r"^\\(?:{GREEK})(?:\s+|\{{\}}|(?![a-zA-Z]))");
    let lower_greek = format!(r"^(?:\$?[α-ω]\$?|\$?\\(?:{GREEK_LOWER})\s*\$?)(?:\s+|\{{\}}|(?![a-zA-Z]))$");
    let sources: Vec<(&'static str, String)> = vec![
        ("empty", r"^$".into()),
        ("else", r"^.".into()),
        ("else2", r"^.".into()),
        ("space", r"^\s".into()),
        ("space A", r"^\s(?=[A-Z\\$])".into()),
        ("space$", r"^\s$".into()),
        ("a-z", r"^[a-z]".into()),
        ("x", r"^x".into()),
        ("x$", r"^x$".into()),
        ("i$", r"^i$".into()),
        ("letters", letters),
        ("\\greek", greek),
        ("one lowercase latin letter $", r"^(?:([a-z])(?:$|[^a-zA-Z]))$".into()),
        ("$one lowercase latin letter$ $", r"^\$(?:([a-z])(?:$|[^a-zA-Z]))\$$".into()),
        ("one lowercase greek letter $", lower_greek),
        ("digits", r"^[0-9]+".into()),
        ("-9.,9", r"^[+\-]?(?:[0-9]+(?:[,.][0-9]+)?|[0-9]*(?:\.[0-9]+))".into()),
        ("-9.,9 no missing 0", r"^[+\-]?[0-9]+(?:[.,][0-9]+)?".into()),
        (
            "(-)(9.,9)(e)(99)",
            r"^(\+\-|\+/\-|\+|\-|\\pm\s?)?([0-9]+(?:[,.][0-9]+)?|[0-9]*(?:\.[0-9]+))?(\((?:[0-9]+(?:[,.][0-9]+)?|[0-9]*(?:\.[0-9]+))\))?(?:(?:([eE])|\s*(\*|x|\\times|\x{00D7})\s*10\^)([+\-]?[0-9]+|\{[+\-]?[0-9]+\}))?".into(),
        ),
        (
            "(-)(9)^(-9)",
            r"^(\+\-|\+/\-|\+|\-|\\pm\s?)?([0-9]+(?:[,.][0-9]+)?|[0-9]*(?:\.[0-9]+)?)\^([+\-]?[0-9]+|\{[+\-]?[0-9]+\})"
                .into(),
        ),
        ("state of aggregation begin", r"^\([a-z]{1,3}(?=[\),])".into()),
        ("state of aggregation end", r"^($|[\s,;\)\]\}])".into()),
        ("crystal system", r"^(?:\((?:\\ca\s?)?\$[amothc]\$\))".into()),
        ("_{(state of aggregation)}$", r"^_\{(\([a-z]{1,3}\))\}".into()),
        ("{[(", r"^(?:\\\{|\[|\()".into()),
        (")]}", r"^(?:\)|\]|\\\})".into()),
        (", ", r"^[,;]\s*".into()),
        (",", r"^[,;]".into()),
        (".", r"^[.]".into()),
        (". __* ", r"^([.\x{22C5}\x{00B7}\x{2022}]|[*])\s*".into()),
        ("...", r"^\.\.\.(?=$|[^.])".into()),
        ("^a", r"^\^([0-9]+|[^\\_])".into()),
        ("^\\x", r"^\^(\\[a-zA-Z]+)\s*".into()),
        ("^(-1)", r"^\^(-?\d+)".into()),
        ("'", r"^'".into()),
        ("_9", r"^_([+\-]?[0-9]+|[^\\])".into()),
        ("_\\x", r"^_(\\[a-zA-Z]+)\s*".into()),
        ("^_", r"^(?:\^(?=_)|\_(?=\^)|[\^_]$)".into()),
        ("{}^", r"^\{\}(?=\^)".into()),
        ("{}", r"^\{\}".into()),
        ("=<>", r"^[=<>]".into()),
        ("#", r"^[#\x{2261}]".into()),
        ("+", r"^\+".into()),
        ("-$", r"^-(?=[\s_},;\]/]|$|\([a-z]+\))".into()),
        ("-9", r"^-(?=[0-9])".into()),
        ("- orbital overlap", r"^-(?=(?:[spd]|sp)(?:$|[\s,;\)\]\}]))".into()),
        ("-", r"^-".into()),
        ("pm-operator", r"^(?:\\pm|\$\\pm\$|\+-|\+/-)".into()),
        ("operator", r"^(?:\+|(?:[\-=<>]|<<|>>|\\approx|\$\\approx\$)(?=\s|$|-?[0-9]))".into()),
        ("arrowUpDown", r"^(?:v|\(v\)|\^|\(\^\))(?=$|[\s,;\)\]\}])".into()),
        ("->", r"^(?:<->|<-->|->|<-|<=>>|<<=>|<=>|[\x{2190}\x{2192}\x{2194}\x{27F5}\x{27F6}\x{27F7}\x{21CC}])".into()),
        ("CMT", r"^[CMT](?=\[)".into()),
        ("1st-level escape", r"^(&|\\\\|\\hline)\s*".into()),
        ("\\,", r"^(?:\\[, ;:])".into()),
        ("\\ca", r"^\\ca(?:\s+|(?![a-zA-Z]))".into()),
        ("\\x", r"^(?:\\[a-zA-Z]+\s*|\\[_&{}%])".into()),
        ("orbital", r"^(?:[0-9]{1,2}[spdfgh]|[0-9]{0,2}sp)(?=$|[^a-zA-Z])".into()),
        ("others", r"^[/~|]".into()),
        ("oxidation$", r"^(?:[+-][IVX]+|(?:\\pm|\$\\pm\$|\+-|\+/-)\s*0)$".into()),
        ("d-oxidation$", r"^(?:[+-]?[IVX]+|(?:\\pm|\$\\pm\$|\+-|\+/-)\s*0)$".into()),
        ("1/2$", r"^[+\-]?(?:[0-9]+|\$[a-z]\$|[a-z])/[0-9]+(?:\$[a-z]\$|[a-z])?$".into()),
        ("1/2 parts", r"^([0-9]+|\$[a-z]\$|[a-z])/([0-9]+)(\$[a-z]\$|[a-z])?$".into()),
        ("(KV letters),", r"^(?:[A-Z][a-z]{0,2}|i)(?=,)".into()),
        ("uprightEntities", r"^(?:pH|pOH|pC|pK|iPr|iBu)(?=$|[^a-zA-Z])".into()),
        ("/", r"^\s*(/)\s*".into()),
        ("//", r"^\s*(//)\s*".into()),
        ("*", r"^\s*[*.]\s*".into()),
        (
            "amount",
            r"^(?:(?:(?:\([+\-]?[0-9]+/[0-9]+\)|[+\-]?(?:[0-9]+|\$[a-z]\$|[a-z])/[0-9]+|[+\-]?[0-9]+[.,][0-9]+|[+\-]?\.[0-9]+|[+\-]?[0-9]+)(?:[a-z](?=\s*[A-Z]))?)|[+\-]?[a-z](?=\s*[A-Z])|\+(?!\s))".into(),
        ),
        (
            "amount $",
            r"^\$(?:\(?[+\-]?(?:[0-9]*[a-z]?[+\-])?[0-9]*[a-z](?:[+\-][0-9]*[a-z]?)?\)?|\+|-)\$$".into(),
        ),
        ("state $", r"^\([a-z]+\)$".into()),
        (
            "formula",
            r"^(?:[a-z]|(?:[0-9 +\-,.()]+[a-z])+[0-9 +\-,.()]*|(?:[a-z][0-9 +\-,.()]+)+[a-z]?)$".into(),
        ),
        ("\\x{", r"^\\[a-zA-Z]+\{".into()),
        ("(?={)", r"^(?=\{)".into()),
        ("^[+-]", r"^[+\-]".into()),
        ("[^_]", r"[\^_]".into()),
        ("[,.]", r"[,.]".into()),
        ("degree C", r"\x{00B0}C|\^oC|\^\{o\}C".into()),
        ("degree F", r"\x{00B0}F|\^oF|\^\{o\}F".into()),
    ];
    sources
        .into_iter()
        .map(|(name, source)| {
            Regex::new(&source).map(|regex| (name, regex)).map_err(|error| format!("{name}: {error}"))
        })
        .collect()
});

fn re(name: &str) -> Res<&'static Regex> {
    let regexes = REGEXES.as_ref().map_err(Clone::clone)?;
    regexes.get(name).ok_or_else(|| format!("mhchem bug P. Please report. ({name})"))
}

/// The JavaScript `input.match(regex)` of the original: the groups when there are two or more, else the first group
/// or the whole match. The second value is the length of the whole match.
fn regex_match(name: &str, input: &str) -> Res<Option<(M, usize)>> {
    let regex = re(name)?;
    let Some(captures) = regex.captures(input).map_err(|error| error.to_string())? else { return Ok(None) };
    let whole = captures.get(0).map_or(0, |found| found.end());
    let groups = captures.len() - 1;
    let text = |index: usize| captures.get(index).map(|found| found.as_str().to_owned()).unwrap_or_default();
    let m = if groups >= 2 {
        M::Many((1..=groups).map(text).collect())
    } else {
        let first = text(1);
        M::One(if first.is_empty() { text(0) } else { first })
    };
    Ok(Some((m, whole)))
}

fn is_match(name: &str, input: &str) -> Res<bool> {
    re(name)?.is_match(input).map_err(|error| error.to_string())
}

#[derive(Clone, Copy)]
enum Pat {
    Text(&'static str),
    Re(&'static str),
}

impl Pat {
    fn truthy(self) -> bool {
        !matches!(self, Pat::Text(""))
    }

    fn at_start(self, input: &str) -> Res<Option<usize>> {
        match self {
            Pat::Text(text) => Ok(input.starts_with(text).then_some(text.len())),
            Pat::Re(name) => Ok(re(name)?.find(input).map_err(|error| error.to_string())?.map(|found| found.end())),
        }
    }
}

type Found<'a> = Option<(M, &'a str)>;

/// `findObserveGroups` of the original: `[begExcl, begIncl, endIncl, endExcl]`, and the same for a second group.
fn observe<'a>(input: &'a str, first: [Pat; 4], second: Option<[Pat; 4]>, combine: bool) -> Res<Found<'a>> {
    let [beg_excl, beg_incl, end_incl, end_excl] = first;
    let Some(len) = beg_excl.at_start(input)? else { return Ok(None) };
    let input = input.get(len..).unwrap_or_default();
    let Some(begin) = beg_incl.at_start(input)? else { return Ok(None) };
    let end = if end_incl.truthy() { end_incl } else { end_excl };
    let mut braces = 0usize;
    let mut found = None;
    for (at, ch) in input.char_indices().filter(|(at, _)| *at >= begin) {
        let rest = input.get(at..).unwrap_or_default();
        if braces == 0
            && let Some(len) = end.at_start(rest)?
        {
            found = Some((at, at + len));
            break;
        }
        if ch == '{' {
            braces += 1;
        } else if ch == '}' {
            if braces == 0 {
                return Err("Extra close brace or missing open brace".into());
            }
            braces -= 1;
        }
    }
    let Some((match_begin, match_end)) = found else { return Ok(None) };
    let found_text =
        input.get(..if end_incl.truthy() { match_end } else { match_begin }).unwrap_or_default().to_owned();
    let rest = input.get(match_end..).unwrap_or_default();
    let Some(second) = second else { return Ok(Some((M::One(found_text), rest))) };
    let Some((group2, rest)) = observe(rest, second, None, false)? else { return Ok(None) };
    let parts = vec![found_text, group2.s()];
    Ok(Some((if combine { M::One(parts.concat()) } else { M::Many(parts) }, rest)))
}

fn simple<'a>(input: &'a str, beg_excl: &'static str, end_excl: &'static str) -> Res<Found<'a>> {
    observe(input, [Pat::Text(beg_excl), Pat::Text(""), Pat::Text(""), Pat::Text(end_excl)], None, false)
}

fn two<'a>(input: &'a str, beg_excl: &'static str, end_excl: &'static str) -> Res<Found<'a>> {
    let second = [Pat::Text("{"), Pat::Text(""), Pat::Text(""), Pat::Text("}")];
    observe(input, [Pat::Text(beg_excl), Pat::Text(""), Pat::Text(""), Pat::Text(end_excl)], Some(second), false)
}

/// Read an arrow label while keeping square-bracketed compounds inside it intact.
fn arrow_label(input: &str) -> Res<Found<'_>> {
    let Some(body) = input.strip_prefix('[') else { return Ok(None) };
    let mut brackets = 1usize;
    let mut braces = 0usize;
    let mut chars = body.char_indices();
    while let Some((at, ch)) = chars.next() {
        match ch {
            '\\' => {
                chars.next();
            }
            '{' => {
                braces += 1;
                if braces > 128 {
                    return Err("Arrow label nesting limit exceeded".into());
                }
            }
            '}' if braces > 0 => braces -= 1,
            '[' if braces == 0 => {
                brackets += 1;
                if brackets > 128 {
                    return Err("Arrow label nesting limit exceeded".into());
                }
            }
            ']' if braces == 0 => {
                brackets -= 1;
                if brackets == 0 {
                    let label = body.get(..at).unwrap_or_default().to_owned();
                    let rest = body.get(at + 1..).unwrap_or_default();
                    return Ok(Some((M::One(label), rest)));
                }
            }
            _ => {}
        }
    }
    Ok(None)
}

fn command<'a>(input: &'a str, prefix: &'static str, args: usize) -> Res<Found<'a>> {
    let x = Pat::Re("\\x{");
    if args == 2 {
        let second = [Pat::Text(""), Pat::Text("{"), Pat::Text("}"), Pat::Text("")];
        observe(input, [Pat::Text(prefix), x, Pat::Text("}"), Pat::Text("")], Some(second), true)
    } else {
        observe(input, [Pat::Text(prefix), x, Pat::Text("}"), Pat::Text("")], None, false)
    }
}

/// The match of the pattern `name` at the start of `input`, and the length it takes.
fn pattern(name: &str, input: &str) -> Res<Option<(M, usize)>> {
    let found: Found<'_> = match name {
        "^{(...)}" => simple(input, "^{", "}")?,
        "^($...$)" => observe(input, [Pat::Text("^"), Pat::Text("$"), Pat::Text("$"), Pat::Text("")], None, false)?,
        "^\\x{}{}" => command(input, "^", 2)?,
        "^\\x{}" => command(input, "^", 1)?,
        "_{(...)}" => simple(input, "_{", "}")?,
        "_($...$)" => observe(input, [Pat::Text("_"), Pat::Text("$"), Pat::Text("$"), Pat::Text("")], None, false)?,
        "_\\x{}{}" => command(input, "_", 2)?,
        "_\\x{}" => command(input, "_", 1)?,
        "{...}" => observe(input, [Pat::Text(""), Pat::Text("{"), Pat::Text("}"), Pat::Text("")], None, false)?,
        "{(...)}" => simple(input, "{", "}")?,
        "$...$" => observe(input, [Pat::Text(""), Pat::Text("$"), Pat::Text("$"), Pat::Text("")], None, false)?,
        "${(...)}$__$(...)$" => match simple(input, "${", "}$")? {
            Some(found) => Some(found),
            None => simple(input, "$", "$")?,
        },
        "\\bond{(...)}" => simple(input, "\\bond{", "}")?,
        "[(...)]" => arrow_label(input)?,
        "\\x{}{}" => command(input, "", 2)?,
        "\\x{}" => command(input, "", 1)?,
        "\\frac{(...)}" => two(input, "\\frac{", "}")?,
        "\\overset{(...)}" => two(input, "\\overset{", "}")?,
        "\\underset{(...)}" => two(input, "\\underset{", "}")?,
        "\\underbrace{(...)}" => two(input, "\\underbrace{", "}_")?,
        "\\color{(...)}" => simple(input, "\\color{", "}")?,
        "\\color{(...)}{(...)}" => match two(input, "\\color{", "}")? {
            Some(found) => Some(found),
            None => {
                let second = [Pat::Text("{"), Pat::Text(""), Pat::Text(""), Pat::Text("}")];
                let end = Pat::Re("(?={)");
                observe(input, [Pat::Text("\\color"), Pat::Text("\\"), Pat::Text(""), end], Some(second), false)?
            }
        },
        "\\ce{(...)}" => simple(input, "\\ce{", "}")?,
        "\\pu{(...)}" => simple(input, "\\pu{", "}")?,
        "state of aggregation $" => {
            let begin = Pat::Re("state of aggregation begin");
            match observe(input, [Pat::Text(""), begin, Pat::Text(")"), Pat::Text("")], None, false)? {
                Some((m, rest)) if is_match("state of aggregation end", rest)? => Some((m, rest)),
                _ => {
                    return regex_match("crystal system", input).map(|found| {
                        found.map(|(_, len)| (M::One(input.get(..len).unwrap_or_default().to_owned()), len))
                    });
                }
            }
        }
        "amount" | "amount2" => {
            if let Some((_, len)) = regex_match("amount", input)? {
                return Ok(Some((M::One(input.get(..len).unwrap_or_default().to_owned()), len)));
            }
            match pattern("$...$", input)? {
                Some((m, _)) if is_match("amount $", &m.s())? => {
                    let len = m.s().len();
                    return Ok(Some((m, len)));
                }
                _ => None,
            }
        }
        "formula$" => {
            if is_match("state $", input)? {
                return Ok(None);
            }
            return regex_match("formula", input).map(|found| found.map(|(_, len)| (M::One(input.to_owned()), len)));
        }
        // The original returns no match when this pattern matches the empty string.
        "(-)(9.,9)(e)(99)" => return Ok(regex_match(name, input)?.filter(|(_, len)| *len > 0)),
        _ => return regex_match(name, input),
    };
    Ok(found.map(|(m, rest)| (m, input.len() - rest.len())))
}

// ---------------------------------------------------------------------------------------------------------------------
// Parsed pieces

#[derive(Clone, Debug)]
enum P {
    Str(String),
    Five {
        a: Vec<P>,
        b: Vec<P>,
        p: Vec<P>,
        o: Vec<P>,
        q: Vec<P>,
        d: Vec<P>,
        d_type: &'static str,
    },
    /// `rm`, `text`, `roman numeral`, `tex-math`, `1st-level escape`, `comma enumeration L|M|S`, `bond`, `operator`.
    One(&'static str, String),
    /// `frac-ce`, `overset`, `underset`, `underbrace`, `pu-frac`.
    Two(&'static str, Vec<P>, Vec<P>),
    /// `state of aggregation`, `state of aggregation subscript`.
    List(&'static str, Vec<P>),
    Frac(String, String),
    Color(String, Vec<P>),
    Color0(String),
    Arrow {
        r: String,
        rd: Vec<P>,
        rq: Vec<P>,
    },
    Simple(&'static str),
}

#[derive(Default)]
struct Buffer {
    a: String,
    b: String,
    p: String,
    o: String,
    q: String,
    d: String,
    rm: String,
    text: String,
    r: String,
    rd: String,
    rq: String,
    rdt: String,
    rqt: String,
    d_type: &'static str,
    sb: bool,
    begins_with_bond: bool,
    parenthesis_level: i32,
}

impl Buffer {
    /// What `output` of `ce` deletes: everything but the level of parentheses and `beginsWithBond`.
    fn clear(&mut self) {
        *self = Buffer {
            begins_with_bond: self.begins_with_bond,
            parenthesis_level: self.parenthesis_level,
            ..Buffer::default()
        };
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// State machines

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mach {
    Ce,
    A,
    O,
    Text,
    Pq,
    Bd,
    Oxidation,
    TexMath,
    TexMathTight,
    NineNine,
    Pu,
    Pu2,
    Pu99,
}

#[derive(Clone, Copy)]
enum O {
    N,
    S(&'static str),
    I(u8),
    B(bool),
}

#[derive(Clone, Copy)]
struct A(&'static str, O);

struct T {
    patterns: &'static str,
    states: &'static str,
    actions: &'static [A],
    next: &'static str,
    revisit: bool,
    to_continue: bool,
}

const fn a(name: &'static str) -> A {
    A(name, O::N)
}
const fn s(name: &'static str, option: &'static str) -> A {
    A(name, O::S(option))
}
const fn n(name: &'static str, option: u8) -> A {
    A(name, O::I(option))
}
const fn b(name: &'static str, option: bool) -> A {
    A(name, O::B(option))
}
const fn t(patterns: &'static str, states: &'static str, actions: &'static [A], next: &'static str) -> T {
    T { patterns, states, actions, next, revisit: false, to_continue: false }
}
const fn rv(patterns: &'static str, states: &'static str, actions: &'static [A], next: &'static str) -> T {
    T { patterns, states, actions, next, revisit: true, to_continue: false }
}

const OUT_WRITE_PU: &[A] = &[s("write", "{"), a("pu"), s("write", "}")];

static CE: &[T] = &[
    t("empty", "*", &[a("output")], ""),
    T {
        patterns: "else",
        states: "0|1|2",
        actions: &[a("beginsWithBond=false")],
        next: "",
        revisit: true,
        to_continue: true,
    },
    t("oxidation$", "0", &[a("oxidation-output")], ""),
    t("CMT", "r", &[a("rdt=")], "rt"),
    t("CMT", "rd", &[a("rqt=")], "rdt"),
    t("arrowUpDown", "0|1|2|as", &[a("sb=false"), a("output"), a("operator")], "1"),
    t("uprightEntities", "0|1|2", &[a("o="), a("output")], "1"),
    t("orbital", "0|1|2|3", &[a("o=")], "o"),
    t("->", "0|1|2|3", &[a("r=")], "r"),
    t("->", "a|as", &[a("output"), a("r=")], "r"),
    t("->", "*", &[a("output"), a("r=")], "r"),
    t("+", "3", &[a("sb=false"), a("output"), a("operator")], "0"),
    t("+", "o", &[a("d= kv")], "d"),
    t("+", "d|D", &[a("d=")], "d"),
    t("+", "q", &[a("d=")], "qd"),
    t("+", "qd|qD", &[a("d=")], "qd"),
    t("+", "dq", &[a("output"), a("d=")], "d"),
    t("amount", "0|2", &[a("a=")], "a"),
    t("pm-operator", "0|1|2|a|as", &[a("sb=false"), a("output"), s("operator", "\\pm")], "0"),
    t("operator", "0|1|2|a|as", &[a("sb=false"), a("output"), a("operator")], "0"),
    t("-$", "o|q", &[a("charge or bond"), a("output")], "qd"),
    t("-$", "d", &[a("d=")], "d"),
    t("-$", "D", &[a("output"), s("bond", "-")], "3"),
    t("-$", "q", &[a("d=")], "qd"),
    t("-$", "qd", &[a("d=")], "qd"),
    t("-$", "qD|dq", &[a("output"), s("bond", "-")], "3"),
    t("-9", "3|o", &[a("output"), s("insert", "hyphen")], "3"),
    t("- orbital overlap", "o", &[a("output"), s("insert", "hyphen")], "2"),
    t("- orbital overlap", "d", &[a("output"), s("insert", "hyphen")], "2"),
    t("-", "3", &[s("bond", "-")], ""),
    t("-", "0|1|2", &[n("output", 1), a("beginsWithBond=true"), s("bond", "-")], "3"),
    t("-", "a", &[a("output"), s("insert", "hyphen")], "2"),
    t("-", "as", &[n("output", 2), s("bond", "-")], "3"),
    t("-", "b", &[a("b=")], ""),
    t("-", "o", &[b("- after o/d", false)], "2"),
    t("-", "q", &[b("- after o/d", false)], "2"),
    t("-", "d|qd|dq", &[b("- after o/d", true)], "2"),
    t("-", "D|qD|p", &[a("output"), s("bond", "-")], "3"),
    t("amount2", "1|3", &[a("a=")], "a"),
    t("letters", "0|1|2|3|a|as|b|p|bp|o", &[a("o=")], "o"),
    t("letters", "q|dq", &[a("output"), a("o=")], "o"),
    t("letters", "d|D|qd|qD", &[a("o after d")], "o"),
    t("digits", "o", &[a("q=")], "q"),
    t("digits", "d|D", &[a("q=")], "dq"),
    t("digits", "q", &[a("output"), a("o=")], "o"),
    t("digits", "a", &[a("o=")], "o"),
    t("space A", "b|p|bp", &[], ""),
    t("space", "0", &[a("sb=false")], ""),
    t("space", "a", &[], "as"),
    t("space", "1|2", &[a("sb=true")], ""),
    t("space", "r|rt|rd|rdt|rdq", &[a("output")], "0"),
    t("space", "*", &[a("output"), a("sb=true")], "1"),
    t("1st-level escape", "1|2", &[a("output"), s("insert+p1", "1st-level escape")], ""),
    t("1st-level escape", "*", &[a("output"), s("insert+p1", "1st-level escape")], "0"),
    t("[(...)]", "r|rt", &[a("rd=")], "rd"),
    t("[(...)]", "rd|rdt", &[a("rq=")], "rdq"),
    t("...", "o|d|D|dq|qd|qD", &[a("output"), s("bond", "...")], "3"),
    t("...", "*", &[n("output", 1), s("insert", "ellipsis")], "1"),
    t(". __* ", "*", &[a("output"), s("insert", "addition compound")], "1"),
    t("state of aggregation $", "*", &[a("output"), a("state of aggregation")], "1"),
    t("{[(", "a|as|o", &[a("o="), a("output"), a("parenthesisLevel++")], "2"),
    t("{[(", "0|1|2|3", &[a("o="), a("output"), a("parenthesisLevel++")], "2"),
    t("{[(", "*", &[a("output"), a("o="), a("output"), a("parenthesisLevel++")], "2"),
    t(")]}", "0|1|2|3|b|p|bp|o", &[a("o="), a("parenthesisLevel--")], "o"),
    t(")]}", "a|as|d|D|q|qd|qD|dq", &[a("output"), a("o="), a("parenthesisLevel--")], "o"),
    t(", ", "*", &[a("output"), a("comma")], "0"),
    t("^_", "*", &[], ""),
    t("^{(...)}|^($...$)", "0|1|2|as", &[a("b=")], "b"),
    t("^{(...)}|^($...$)", "p", &[a("b=")], "bp"),
    t("^{(...)}|^($...$)", "3|o", &[a("d= kv")], "D"),
    t("^{(...)}|^($...$)", "q", &[a("d=")], "qD"),
    t("^{(...)}|^($...$)", "d|D|qd|qD|dq", &[a("output"), a("d=")], "D"),
    t("^a|^\\x{}{}|^\\x{}|^\\x|'", "0|1|2|as", &[a("b=")], "b"),
    t("^a|^\\x{}{}|^\\x{}|^\\x|'", "p", &[a("b=")], "bp"),
    t("^a|^\\x{}{}|^\\x{}|^\\x|'", "3|o", &[a("d= kv")], "d"),
    t("^a|^\\x{}{}|^\\x{}|^\\x|'", "q", &[a("d=")], "qd"),
    t("^a|^\\x{}{}|^\\x{}|^\\x|'", "d|qd|D|qD", &[a("d=")], ""),
    t("^a|^\\x{}{}|^\\x{}|^\\x|'", "dq", &[a("output"), a("d=")], "d"),
    t("_{(state of aggregation)}$", "d|D|q|qd|qD|dq", &[a("output"), a("q=")], "q"),
    t("_{(...)}|_($...$)|_9|_\\x{}{}|_\\x{}|_\\x", "0|1|2|as", &[a("p=")], "p"),
    t("_{(...)}|_($...$)|_9|_\\x{}{}|_\\x{}|_\\x", "b", &[a("p=")], "bp"),
    t("_{(...)}|_($...$)|_9|_\\x{}{}|_\\x{}|_\\x", "3|o", &[a("q=")], "q"),
    t("_{(...)}|_($...$)|_9|_\\x{}{}|_\\x{}|_\\x", "d|D", &[a("q=")], "dq"),
    t("_{(...)}|_($...$)|_9|_\\x{}{}|_\\x{}|_\\x", "q|qd|qD|dq", &[a("output"), a("q=")], "q"),
    t("=<>", "0|1|2|3|a|as|o|q|d|D|qd|qD|dq", &[n("output", 2), a("bond")], "3"),
    t("#", "0|1|2|3|a|as|o", &[n("output", 2), s("bond", "#")], "3"),
    t("{}^", "*", &[n("output", 1), s("insert", "tinySkip")], "1"),
    t("{}", "*", &[n("output", 1)], "1"),
    t("{...}", "0|1|2|3|a|as|b|p|bp", &[a("o=")], "o"),
    t("{...}", "o|d|D|q|qd|qD|dq", &[a("output"), a("o=")], "o"),
    t("$...$", "a", &[a("a=")], ""),
    t("$...$", "0|1|2|3|as|b|p|bp|o", &[a("o=")], "o"),
    t("$...$", "as|o", &[a("o=")], ""),
    t("$...$", "q|d|D|qd|qD|dq", &[a("output"), a("o=")], "o"),
    t("\\bond{(...)}", "*", &[n("output", 2), a("bond")], "3"),
    t("\\frac{(...)}", "*", &[n("output", 1), a("frac-output")], "3"),
    t("\\overset{(...)}", "*", &[n("output", 2), a("overset-output")], "3"),
    t("\\underset{(...)}", "*", &[n("output", 2), a("underset-output")], "3"),
    t("\\underbrace{(...)}", "*", &[n("output", 2), a("underbrace-output")], "3"),
    t("\\color{(...)}{(...)}", "*", &[n("output", 2), a("color-output")], "3"),
    t("\\color{(...)}", "*", &[n("output", 2), a("color0-output")], ""),
    t("\\ce{(...)}", "*", &[n("output", 2), a("ce")], "3"),
    t("\\,", "*", &[n("output", 1), a("copy")], "1"),
    t("\\pu{(...)}", "*", &[a("output"), s("write", "{"), a("pu"), s("write", "}")], "3"),
    t("\\x{}{}|\\x{}|\\x", "0|1|2|3|a|as|b|p|bp|o|c0", &[a("o="), a("output")], "3"),
    t("\\x{}{}|\\x{}|\\x", "*", &[a("output"), a("o="), a("output")], "3"),
    t("others", "*", &[n("output", 1), a("copy")], "3"),
    rv("else2", "a", &[a("a to o")], "o"),
    rv("else2", "as", &[a("output"), a("sb=true")], "1"),
    rv("else2", "r|rt|rd|rdt|rdq", &[a("output")], "0"),
    t("else2", "*", &[a("output"), a("copy")], "3"),
];

static A_MACHINE: &[T] = &[
    t("empty", "*", &[], ""),
    t("1/2$", "0", &[a("1/2")], ""),
    rv("else", "0", &[], "1"),
    t("${(...)}$__$(...)$", "*", &[a("tex-math tight")], "1"),
    t(",", "*", &[s("insert", "commaDecimal")], ""),
    t("else2", "*", &[a("copy")], ""),
];

static O_MACHINE: &[T] = &[
    t("empty", "*", &[], ""),
    t("1/2$", "0", &[a("1/2")], ""),
    rv("else", "0", &[], "1"),
    t("letters", "*", &[a("rm")], ""),
    t("\\ca", "*", &[s("insert", "circa")], ""),
    t("\\pu{(...)}", "*", OUT_WRITE_PU, ""),
    t("\\x{}{}|\\x{}|\\x", "*", &[a("copy")], ""),
    t("${(...)}$__$(...)$", "*", &[a("tex-math")], ""),
    t("{(...)}", "*", &[s("write", "{"), a("text"), s("write", "}")], ""),
    t("else2", "*", &[a("copy")], ""),
];

static TEXT: &[T] = &[
    t("empty", "*", &[a("output")], ""),
    t("{...}", "*", &[a("text=")], ""),
    t("${(...)}$__$(...)$", "*", &[a("tex-math")], ""),
    t("\\greek", "*", &[a("output"), a("rm")], ""),
    t("\\pu{(...)}", "*", &[a("output"), s("write", "{"), a("pu"), s("write", "}")], ""),
    t("\\,|\\x{}{}|\\x{}|\\x", "*", &[a("output"), a("copy")], ""),
    t("else", "*", &[a("text=")], ""),
];

static PQ: &[T] = &[
    t("empty", "*", &[], ""),
    t("state of aggregation $", "*", &[a("state of aggregation")], ""),
    rv("i$", "0", &[], "!f"),
    t("(KV letters),", "0", &[a("rm")], "0"),
    rv("formula$", "0", &[], "f"),
    t("1/2$", "0", &[a("1/2")], ""),
    rv("else", "0", &[], "!f"),
    t("${(...)}$__$(...)$", "*", &[a("tex-math")], ""),
    t("{(...)}", "*", &[a("text")], ""),
    t("a-z", "f", &[a("tex-math")], ""),
    t("letters", "*", &[a("rm")], ""),
    t("-9.,9", "*", &[a("9,9")], ""),
    t(",", "*", &[s("insert+p1", "comma enumeration S")], ""),
    t("\\color{(...)}{(...)}", "*", &[a("color-output")], ""),
    t("\\color{(...)}", "*", &[a("color0-output")], ""),
    t("\\ce{(...)}", "*", &[a("ce")], ""),
    t("\\pu{(...)}", "*", OUT_WRITE_PU, ""),
    t("\\,|\\x{}{}|\\x{}|\\x", "*", &[a("copy")], ""),
    t("else2", "*", &[a("copy")], ""),
];

static BD: &[T] = &[
    t("empty", "*", &[], ""),
    rv("x$", "0", &[], "!f"),
    rv("formula$", "0", &[], "f"),
    rv("else", "0", &[], "!f"),
    t("-9.,9 no missing 0", "*", &[a("9,9")], ""),
    t(".", "*", &[s("insert", "electron dot")], ""),
    t("a-z", "f", &[a("tex-math")], ""),
    t("x", "*", &[s("insert", "KV x")], ""),
    t("letters", "*", &[a("rm")], ""),
    t("'", "*", &[s("insert", "prime")], ""),
    t("${(...)}$__$(...)$", "*", &[a("tex-math")], ""),
    t("{(...)}", "*", &[a("text")], ""),
    t("\\color{(...)}{(...)}", "*", &[a("color-output")], ""),
    t("\\color{(...)}", "*", &[a("color0-output")], ""),
    t("\\ce{(...)}", "*", &[a("ce")], ""),
    t("\\pu{(...)}", "*", OUT_WRITE_PU, ""),
    t("\\,|\\x{}{}|\\x{}|\\x", "*", &[a("copy")], ""),
    t("else2", "*", &[a("copy")], ""),
];

static OXIDATION: &[T] = &[
    t("empty", "*", &[a("roman-numeral")], ""),
    t("pm-operator", "*", &[s("o=+p1", "\\pm")], ""),
    t("else", "*", &[a("o=")], ""),
];

static TEX_MATH: &[T] = &[
    t("empty", "*", &[a("output")], ""),
    t("\\ce{(...)}", "*", &[a("output"), a("ce")], ""),
    t("\\pu{(...)}", "*", &[a("output"), s("write", "{"), a("pu"), s("write", "}")], ""),
    t("{...}|\\,|\\x{}{}|\\x{}|\\x", "*", &[a("o=")], ""),
    t("else", "*", &[a("o=")], ""),
];

static TEX_MATH_TIGHT: &[T] = &[
    t("empty", "*", &[a("output")], ""),
    t("\\ce{(...)}", "*", &[a("output"), a("ce")], ""),
    t("\\pu{(...)}", "*", &[a("output"), s("write", "{"), a("pu"), s("write", "}")], ""),
    t("{...}|\\,|\\x{}{}|\\x{}|\\x", "*", &[a("o=")], ""),
    t("-|+", "*", &[a("tight operator")], ""),
    t("else", "*", &[a("o=")], ""),
];

static NINE_NINE: &[T] = &[t("empty", "*", &[], ""), t(",", "*", &[a("comma")], ""), t("else", "*", &[a("copy")], "")];

static PU: &[T] = &[
    t("empty", "*", &[a("output")], ""),
    t("space$", "*", &[a("output"), a("space")], ""),
    t("{[(|)]}", "0|a", &[a("copy")], ""),
    t("(-)(9)^(-9)", "0", &[a("number^")], "a"),
    t("(-)(9.,9)(e)(99)", "0", &[a("enumber")], "a"),
    t("space", "0|a", &[], ""),
    t("pm-operator", "0|a", &[s("operator", "\\pm")], "0"),
    t("operator", "0|a", &[a("copy")], "0"),
    t("//", "d", &[a("o=")], "/"),
    t("/", "d", &[a("o=")], "/"),
    t("{...}|else", "0|d", &[a("d=")], "d"),
    t("{...}|else", "a", &[a("space"), a("d=")], "d"),
    t("{...}|else", "/|q", &[a("q=")], "q"),
];

static PU2: &[T] = &[
    t("empty", "*", &[a("output")], ""),
    t("*", "*", &[a("output"), a("cdot")], "0"),
    t("\\x", "*", &[a("rm=")], ""),
    t("space", "*", &[a("output"), a("space")], "0"),
    t("^{(...)}|^(-1)", "1", &[a("^(-1)")], ""),
    t("-9.,9", "0", &[a("rm=")], "0"),
    t("-9.,9", "1", &[a("^(-1)")], "0"),
    t("{...}|else", "*", &[a("rm=")], "1"),
];

static PU99: &[T] = &[
    t("empty", "0", &[a("output-0")], ""),
    t("empty", "o", &[a("output-o")], ""),
    t(",", "0", &[a("output-0"), a("comma")], "o"),
    t(".", "0", &[a("output-0"), a("copy")], "o"),
    t("else", "*", &[a("text=")], ""),
];

fn table(machine: Mach) -> &'static [T] {
    match machine {
        Mach::Ce => CE,
        Mach::A => A_MACHINE,
        Mach::O => O_MACHINE,
        Mach::Text => TEXT,
        Mach::Pq => PQ,
        Mach::Bd => BD,
        Mach::Oxidation => OXIDATION,
        Mach::TexMath => TEX_MATH,
        Mach::TexMathTight => TEX_MATH_TIGHT,
        Mach::NineNine => NINE_NINE,
        Mach::Pu => PU,
        Mach::Pu2 => PU2,
        Mach::Pu99 => PU99,
    }
}

/// `_mhchemParser.go` of the original.
fn go(input: &str, machine: Mach) -> Res<Vec<P>> {
    if input.is_empty() {
        return Ok(Vec::new());
    }
    let mut input = input
        .replace('\n', " ")
        .replace(['\u{2212}', '\u{2013}', '\u{2014}', '\u{2010}'], "-")
        .replace('\u{2026}', "...");
    let mut state: &'static str = "0";
    let mut buffer = Buffer::default();
    let mut output = Vec::new();
    let mut last_input: Option<String> = None;
    let mut watchdog = 10;
    loop {
        if last_input.as_deref() == Some(input.as_str()) {
            watchdog -= 1;
        } else {
            watchdog = 10;
            last_input = Some(input.clone());
        }
        let from = state;
        let transitions = table(machine)
            .iter()
            .filter(|t| t.states.split('|').any(|name| name == from || name == "*"))
            .flat_map(|t| t.patterns.split('|').map(move |name| (t, name)));
        for (transition, name) in transitions {
            let Some((m, len)) = pattern(name, &input)? else { continue };
            for action in transition.actions {
                output.extend(act(machine, *action, &mut buffer, &m)?);
            }
            if !transition.next.is_empty() {
                state = transition.next;
            }
            if input.is_empty() {
                return Ok(output);
            }
            if !transition.revisit {
                input = input.get(len..).unwrap_or_default().to_owned();
            }
            if !transition.to_continue {
                break;
            }
        }
        if watchdog <= 0 {
            return Err("mhchem bug U. Please report.".into());
        }
    }
}

fn act(machine: Mach, action: A, buffer: &mut Buffer, m: &M) -> Res<Vec<P>> {
    let A(name, option) = action;
    let text = m.s();
    let opt = match option {
        O::S(value) => value,
        _ => "",
    };
    let none = Ok(Vec::new());
    match (machine, name) {
        // ce
        (Mach::Ce, "o after d") => {
            let mut ret;
            if is_whole_digits(&buffer.d) && !buffer.d.starts_with('0') {
                let kept = std::mem::take(&mut buffer.d);
                ret = output_ce(buffer, 0)?;
                ret.push(P::Simple("tinySkip"));
                buffer.b = kept;
            } else {
                ret = output_ce(buffer, 0)?;
            }
            buffer.o.push_str(&text);
            Ok(ret)
        }
        (Mach::Ce, "d= kv") => {
            buffer.d = text;
            buffer.d_type = "kv";
            none
        }
        (Mach::Ce, "charge or bond") => {
            if buffer.begins_with_bond {
                let mut ret = output_ce(buffer, 0)?;
                ret.push(P::One("bond", "-".into()));
                Ok(ret)
            } else {
                buffer.d = text;
                none
            }
        }
        (Mach::Ce, "- after o/d") => {
            let after_d = matches!(option, O::B(true));
            let c1 = pattern("orbital", &buffer.o)?;
            let c2 = pattern("one lowercase greek letter $", &buffer.o)?.is_some();
            let c3 = pattern("one lowercase latin letter $", &buffer.o)?.is_some();
            let c4 = pattern("$one lowercase latin letter$ $", &buffer.o)?.is_some();
            let c1_whole = c1.as_ref().is_some_and(|(_, len)| *len == buffer.o.len());
            let hyphen = text == "-" && (c1_whole || c2 || c3 || c4);
            if hyphen
                && buffer.a.is_empty()
                && buffer.b.is_empty()
                && buffer.p.is_empty()
                && buffer.d.is_empty()
                && buffer.q.is_empty()
                && c1.is_none()
                && c3
            {
                buffer.o = format!("${}$", buffer.o);
            }
            let mut ret = Vec::new();
            if hyphen {
                ret.extend(output_ce(buffer, 0)?);
                ret.push(P::Simple("hyphen"));
            } else if after_d && is_whole_digits(&buffer.d) {
                buffer.d.push_str(&text);
                ret.extend(output_ce(buffer, 0)?);
            } else {
                ret.extend(output_ce(buffer, 0)?);
                ret.push(P::One("bond", "-".into()));
            }
            Ok(ret)
        }
        (Mach::Ce, "a to o") => {
            buffer.o = std::mem::take(&mut buffer.a);
            none
        }
        (Mach::Ce, "sb=true") => {
            buffer.sb = true;
            none
        }
        (Mach::Ce, "sb=false") => {
            buffer.sb = false;
            none
        }
        (Mach::Ce, "beginsWithBond=true") => {
            buffer.begins_with_bond = true;
            none
        }
        (Mach::Ce, "beginsWithBond=false") => {
            buffer.begins_with_bond = false;
            none
        }
        (Mach::Ce, "parenthesisLevel++") => {
            buffer.parenthesis_level += 1;
            none
        }
        (Mach::Ce, "parenthesisLevel--") => {
            buffer.parenthesis_level -= 1;
            none
        }
        (Mach::Ce, "state of aggregation") => Ok(vec![P::List("state of aggregation", go(&text, Mach::O)?)]),
        (Mach::Ce, "comma") => {
            let trimmed = text.trim_end().to_owned();
            let spaced = trimmed != text;
            let kind =
                if spaced && buffer.parenthesis_level == 0 { "comma enumeration L" } else { "comma enumeration M" };
            Ok(vec![P::One(kind, trimmed)])
        }
        (Mach::Ce, "output") => output_ce(buffer, if let O::I(value) = option { value } else { 0 }),
        (Mach::Ce, "oxidation-output") => {
            let mut ret = vec![P::Str("{".into())];
            ret.extend(go(&text, Mach::Oxidation)?);
            ret.push(P::Str("}".into()));
            Ok(ret)
        }
        (Mach::Ce, "frac-output" | "overset-output" | "underset-output" | "underbrace-output") => {
            let kind = match name {
                "frac-output" => "frac-ce",
                "overset-output" => "overset",
                "underset-output" => "underset",
                _ => "underbrace",
            };
            Ok(vec![P::Two(kind, go(&m.part(0), Mach::Ce)?, go(&m.part(1), Mach::Ce)?)])
        }
        (Mach::Ce | Mach::Pq | Mach::Bd, "color-output") => {
            let inner = match machine {
                Mach::Ce => Mach::Ce,
                Mach::Pq => Mach::Pq,
                _ => Mach::Bd,
            };
            Ok(vec![P::Color(m.part(0), go(&m.part(1), inner)?)])
        }
        (Mach::Ce, "r=") => {
            buffer.r = text;
            none
        }
        (Mach::Ce, "rdt=") => {
            buffer.rdt = text;
            none
        }
        (Mach::Ce, "rd=") => {
            buffer.rd = text;
            none
        }
        (Mach::Ce, "rqt=") => {
            buffer.rqt = text;
            none
        }
        (Mach::Ce, "rq=") => {
            buffer.rq = text;
            none
        }
        (Mach::Ce | Mach::Pu, "operator") => {
            Ok(vec![P::One("operator", if opt.is_empty() { text } else { opt.to_owned() })])
        }
        // text, tex-math
        (Mach::Text, "output") => {
            if buffer.text.is_empty() {
                return none;
            }
            let ret = P::One("text", std::mem::take(&mut buffer.text));
            *buffer = Buffer::default();
            Ok(vec![ret])
        }
        (Mach::TexMath | Mach::TexMathTight, "output") => {
            if buffer.o.is_empty() {
                return none;
            }
            let ret = P::One("tex-math", std::mem::take(&mut buffer.o));
            *buffer = Buffer::default();
            Ok(vec![ret])
        }
        (Mach::TexMathTight, "tight operator") => {
            buffer.o.push_str(&format!("{{{text}}}"));
            none
        }
        // pq, oxidation, 9,9
        (Mach::Pq, "state of aggregation") => Ok(vec![P::List("state of aggregation subscript", go(&text, Mach::O)?)]),
        (Mach::Oxidation, "roman-numeral") => Ok(vec![P::One("roman numeral", buffer.o.clone())]),
        (Mach::NineNine | Mach::Pu99, "comma") => Ok(vec![P::Simple("commaDecimal")]),
        // pu
        (Mach::Pu, "enumber") => {
            let mut ret = Vec::new();
            let sign = m.part(0);
            if sign == "+-" || sign == "+/-" {
                ret.push(P::Str("\\pm ".into()));
            } else if !sign.is_empty() {
                ret.push(P::Str(sign));
            }
            let (number, error, e, times, power) = (m.part(1), m.part(2), m.part(3), m.part(4), m.part(5));
            if !number.is_empty() {
                ret.extend(go(&number, Mach::Pu99)?);
                if !error.is_empty() {
                    if is_match("[,.]", &error)? {
                        ret.extend(go(&error, Mach::Pu99)?);
                    } else {
                        ret.push(P::Str(error));
                    }
                }
                if !e.is_empty() || !times.is_empty() {
                    ret.push(P::Simple(if e == "e" || times == "*" { "cdot" } else { "times" }));
                }
            }
            if !power.is_empty() {
                ret.push(P::Str(format!("10^{{{power}}}")));
            }
            Ok(ret)
        }
        (Mach::Pu, "number^") => {
            let mut ret = Vec::new();
            let sign = m.part(0);
            if sign == "+-" || sign == "+/-" {
                ret.push(P::Str("\\pm ".into()));
            } else if !sign.is_empty() {
                ret.push(P::Str(sign));
            }
            ret.extend(go(&m.part(1), Mach::Pu99)?);
            ret.push(P::Str(format!("^{{{}}}", m.part(2))));
            Ok(ret)
        }
        (Mach::Pu, "space") => Ok(vec![P::Simple("pu-space-1")]),
        (Mach::Pu, "output") => output_pu(buffer),
        (Mach::Pu2, "cdot") => Ok(vec![P::Simple("tight cdot")]),
        (Mach::Pu2, "^(-1)") => {
            buffer.rm.push_str(&format!("^{{{text}}}"));
            none
        }
        (Mach::Pu2, "space") => Ok(vec![P::Simple("pu-space-2")]),
        (Mach::Pu2, "output") => {
            let mut ret = Vec::new();
            if !buffer.rm.is_empty() {
                match pattern("{(...)}", &buffer.rm)? {
                    Some((inner, len)) if len == buffer.rm.len() => ret = go(&inner.s(), Mach::Pu)?,
                    _ => ret.push(P::One("rm", buffer.rm.clone())),
                }
            }
            *buffer = Buffer::default();
            Ok(ret)
        }
        (Mach::Pu99, "output-0") => {
            let digits = std::mem::take(&mut buffer.text);
            *buffer = Buffer::default();
            Ok(group_digits(&digits, true))
        }
        (Mach::Pu99, "output-o") => {
            let digits = std::mem::take(&mut buffer.text);
            *buffer = Buffer::default();
            Ok(group_digits(&digits, false))
        }
        // generic actions
        (_, "a=") => {
            buffer.a.push_str(&text);
            none
        }
        (_, "b=") => {
            buffer.b.push_str(&text);
            none
        }
        (_, "p=") => {
            buffer.p.push_str(&text);
            none
        }
        (_, "o=") => {
            buffer.o.push_str(&text);
            none
        }
        (_, "o=+p1") => {
            buffer.o.push_str(opt);
            none
        }
        (_, "q=") => {
            buffer.q.push_str(&text);
            none
        }
        (_, "d=") => {
            buffer.d.push_str(&text);
            none
        }
        (_, "rm=") => {
            buffer.rm.push_str(&text);
            none
        }
        (_, "text=") => {
            buffer.text.push_str(&text);
            none
        }
        (_, "insert") => Ok(vec![P::Simple(opt)]),
        (_, "insert+p1") => Ok(vec![P::One(opt, text)]),
        (_, "copy") => Ok(vec![P::Str(text)]),
        (_, "write") => Ok(vec![P::Str(opt.to_owned())]),
        (_, "rm") => Ok(vec![P::One("rm", text)]),
        (_, "text") => go(&text, Mach::Text),
        (_, "tex-math") => go(&text, Mach::TexMath),
        (_, "tex-math tight") => go(&text, Mach::TexMathTight),
        (_, "bond") => Ok(vec![P::One("bond", if opt.is_empty() { text } else { opt.to_owned() })]),
        (_, "color0-output") => Ok(vec![P::Color0(text)]),
        (_, "ce") => go(&text, Mach::Ce),
        (_, "pu") => go(&text, Mach::Pu),
        (_, "1/2") => {
            let mut ret = Vec::new();
            let mut rest = text.as_str();
            if is_match("^[+-]", rest)? {
                ret.push(P::Str(rest.get(..1).unwrap_or_default().to_owned()));
                rest = rest.get(1..).unwrap_or_default();
            }
            let Some((parts, _)) = regex_match("1/2 parts", rest)? else { return Ok(ret) };
            ret.push(P::Frac(parts.part(0).replace('$', ""), parts.part(1)));
            let after = parts.part(2).replace('$', "");
            if !after.is_empty() {
                ret.push(P::One("tex-math", after));
            }
            Ok(ret)
        }
        (_, "9,9") => go(&text, Mach::NineNine),
        _ => Err(format!("mhchem bug A. Please report. ({name})")),
    }
}

fn is_whole_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// Groups of three digits with a thin space between them, for more than four digits (`output-0` and `output-o`).
fn group_digits(digits: &str, integer: bool) -> Vec<P> {
    let chars: Vec<char> = digits.chars().collect();
    if chars.len() <= 4 {
        return vec![P::Str(digits.to_owned())];
    }
    let mut groups: Vec<String> = Vec::new();
    if integer {
        let head = match chars.len() % 3 {
            0 => 3,
            other => other,
        };
        groups.push(chars.iter().take(head).collect());
        groups.extend(chars.get(head..).unwrap_or_default().chunks(3).map(|chunk| chunk.iter().collect()));
    } else {
        groups.extend(chars.chunks(3).map(|chunk| chunk.iter().collect()));
    }
    let mut ret = Vec::new();
    for (index, group) in groups.into_iter().enumerate() {
        if index > 0 {
            ret.push(P::Simple("1000 separator"));
        }
        ret.push(P::Str(group));
    }
    ret
}

/// `output` of the `ce` machine. `entity_follows`: 0 = undefined, 1 or 2 as in the original.
fn output_ce(buffer: &mut Buffer, entity_follows: u8) -> Res<Vec<P>> {
    let mut ret = Vec::new();
    if buffer.r.is_empty() {
        let empty = buffer.a.is_empty()
            && buffer.b.is_empty()
            && buffer.p.is_empty()
            && buffer.o.is_empty()
            && buffer.q.is_empty()
            && buffer.d.is_empty();
        if !empty || entity_follows != 0 {
            if buffer.sb {
                ret.push(P::Simple("entitySkip"));
            }
            let no_oqd = buffer.o.is_empty() && buffer.q.is_empty() && buffer.d.is_empty();
            if no_oqd && buffer.b.is_empty() && buffer.p.is_empty() && entity_follows != 2 {
                buffer.o = std::mem::take(&mut buffer.a);
            } else if no_oqd && (!buffer.b.is_empty() || !buffer.p.is_empty()) {
                buffer.o = std::mem::take(&mut buffer.a);
                buffer.d = std::mem::take(&mut buffer.b);
                buffer.q = std::mem::take(&mut buffer.p);
            } else if !buffer.o.is_empty() && buffer.d_type == "kv" && is_match("d-oxidation$", &buffer.d)? {
                buffer.d_type = "oxidation";
            } else if !buffer.o.is_empty() && buffer.d_type == "kv" && buffer.q.is_empty() {
                buffer.d_type = "";
            }
            let d_machine = if buffer.d_type == "oxidation" { Mach::Oxidation } else { Mach::Bd };
            ret.push(P::Five {
                a: go(&buffer.a, Mach::A)?,
                b: go(&buffer.b, Mach::Bd)?,
                p: go(&buffer.p, Mach::Pq)?,
                o: go(&buffer.o, Mach::O)?,
                q: go(&buffer.q, Mach::Pq)?,
                d: go(&buffer.d, d_machine)?,
                d_type: buffer.d_type,
            });
        }
    } else {
        let side = |kind: &str, text: &str| -> Res<Vec<P>> {
            match kind {
                "M" => go(text, Mach::TexMath),
                "T" => Ok(vec![P::One("text", text.to_owned())]),
                _ => go(text, Mach::Ce),
            }
        };
        ret.push(P::Arrow {
            r: buffer.r.clone(),
            rd: side(&buffer.rdt, &buffer.rd)?,
            rq: side(&buffer.rqt, &buffer.rq)?,
        });
    }
    buffer.clear();
    Ok(ret)
}

/// `output` of the `pu` machine.
fn output_pu(buffer: &mut Buffer) -> Res<Vec<P>> {
    for value in [&mut buffer.d, &mut buffer.q] {
        if let Some((inner, len)) = pattern("{(...)}", value)?
            && len == value.len()
        {
            *value = inner.s();
        }
        let celsius = re("degree C")?.replace_all(value, "{}^{\\circ}C").into_owned();
        *value = re("degree F")?.replace_all(&celsius, "{}^{\\circ}F").into_owned();
    }
    let ret = if !buffer.q.is_empty() {
        let d = go(&buffer.d, Mach::Pu)?;
        let q = go(&buffer.q, Mach::Pu)?;
        if buffer.o == "//" {
            vec![P::Two("pu-frac", d, q)]
        } else {
            let wide = d.len() > 1 || q.len() > 1;
            let mut ret = d;
            ret.push(P::Simple(if wide { " / " } else { "/" }));
            ret.extend(q);
            ret
        }
    } else {
        go(&buffer.d, Mach::Pu2)?
    };
    *buffer = Buffer::default();
    Ok(ret)
}

// ---------------------------------------------------------------------------------------------------------------------
// TeX

fn texify(input: &[P], outer_braces: bool) -> Res<String> {
    let mut res = String::new();
    let mut escape = false;
    for piece in input {
        res.push_str(&piece_tex(piece)?);
        escape |= matches!(piece, P::One("1st-level escape", _));
    }
    if outer_braces && !escape && !res.is_empty() {
        res = format!("{{{res}}}");
    }
    Ok(res)
}

fn inner(input: &[P]) -> Res<String> {
    texify(input, false)
}

fn braced_sign(text: String) -> String {
    if text.starts_with(['+', '-']) { format!("{{{text}}}") } else { text }
}

fn smash_top(text: &str) -> String {
    op(SMASH_TOP, text)
}

fn piece_tex(piece: &P) -> Res<String> {
    Ok(match piece {
        P::Str(text) => text.clone(),
        P::Five { a, b, p, o, q, d, d_type } => {
            let (a, b, p, o, q, d) = (inner(a)?, inner(b)?, inner(p)?, inner(o)?, inner(q)?, inner(d)?);
            let mut res = String::new();
            if !a.is_empty() {
                res.push_str(&braced_sign(a));
                res.push_str("\\,");
            }
            if !b.is_empty() || !p.is_empty() {
                res.push_str(&format!(
                    "{{\\vphantom{{A}}}}^{{\\hphantom{{{b}}}}}_{{\\hphantom{{{p}}}}}\\hspace{{-1.5mu}}"
                ));
                res.push_str(&format!(
                    "{{\\vphantom{{A}}}}^{{{}{}}}_{{\\vphantom{{2}}{}}}",
                    smash_top("\\vphantom{2}"),
                    op(LLAP, &b),
                    op(LLAP, &smash_top(&p))
                ));
            }
            if !o.is_empty() {
                res.push_str(&braced_sign(o));
            }
            match *d_type {
                "kv" => {
                    if !d.is_empty() || !q.is_empty() {
                        res.push_str("{\\vphantom{A}}");
                    }
                    if !d.is_empty() {
                        res.push_str(&format!("^{{{d}}}"));
                    }
                    if !q.is_empty() {
                        res.push_str(&format!("_{{{q}}}"));
                    }
                }
                "oxidation" => {
                    if !d.is_empty() {
                        res.push_str(&format!("{{\\vphantom{{A}}}}^{{{d}}}"));
                    }
                    if !q.is_empty() {
                        res.push_str(&format!("{{\\vphantom{{A}}}}_{{{q}}}"));
                    }
                }
                _ => {
                    if !q.is_empty() {
                        res.push_str(&format!("{{\\vphantom{{A}}}}_{{{q}}}"));
                    }
                    if !d.is_empty() {
                        res.push_str(&format!("{{\\vphantom{{A}}}}^{{{d}}}"));
                    }
                }
            }
            res
        }
        P::One("rm" | "roman numeral", text) => format!("\\mathrm{{{text}}}"),
        P::One("text", text) => {
            if is_match("[^_]", text)? {
                let text = text.replacen(' ', "\\ ", 1).replacen('-', "\\text{-}", 1);
                format!("\\mathrm{{{text}}}")
            } else {
                format!("\\text{{{text}}}")
            }
        }
        P::One("tex-math", text) => format!("{text} "),
        P::One("1st-level escape", text) => format!("{text} "),
        P::One("comma enumeration L", text) => format!("{{{text}}}\\hspace{{6mu}}"),
        P::One("comma enumeration M", text) => format!("{{{text}}}\\hspace{{3mu}}"),
        P::One("comma enumeration S", text) => format!("{{{text}}}\\hspace{{1mu}}"),
        P::One("bond", kind) => bond(kind)?.to_owned(),
        P::One("operator", kind) => operator(kind)?.to_owned(),
        P::One(kind, _) => return Err(format!("mhchem bug T. Please report. ({kind})")),
        P::Two("pu-frac", top, bottom) => small_frac(&inner(top)?, &inner(bottom)?),
        P::Two("frac-ce", top, bottom) => format!("\\frac{{{}}}{{{}}}", inner(top)?, inner(bottom)?),
        P::Two("overset", top, bottom) => format!("\\overset{{{}}}{{{}}}", inner(top)?, inner(bottom)?),
        P::Two("underset", top, bottom) => format!("\\underset{{{}}}{{{}}}", inner(top)?, inner(bottom)?),
        P::Two("underbrace", top, bottom) => format!("\\underbrace{{{}}}_{{{}}}", inner(top)?, inner(bottom)?),
        P::Two(kind, _, _) => return Err(format!("mhchem bug T. Please report. ({kind})")),
        P::List("state of aggregation", list) => format!("\\hspace{{2mu}}{}", inner(list)?),
        P::List(_, list) => format!("\\hspace{{1mu}}{}", inner(list)?),
        P::Frac(top, bottom) => small_frac(top, bottom),
        P::Color(colour, list) => format!("{{\\color{{{colour}}}{{{}}}}}", inner(list)?),
        P::Color0(colour) => format!("\\color{{{colour}}}"),
        P::Arrow { r, rd, rq } => format!(" {{}}{}{{}} ", boxes::arrow(arrow_kind(r)?, &inner(rd)?, &inner(rq)?)),
        P::Simple(kind) => simple_tex(kind)?.to_owned(),
    })
}

fn simple_tex(kind: &str) -> Res<&'static str> {
    Ok(match kind {
        "space" => " ",
        "tinySkip" | "1000 separator" => "\\hspace{2mu}",
        "entitySkip" | "pu-space-1" => "\\ ",
        "pu-space-2" => "\\hspace{3mu}",
        "commaDecimal" => "{,}",
        "hyphen" => "\\text{-}",
        "addition compound" => "\\,{\\cdot}\\,",
        "electron dot" => "\\hspace{1mu}\\bullet\\hspace{1mu}",
        "KV x" => "{\\times}",
        "prime" => "\\prime ",
        "cdot" => "\\cdot ",
        "tight cdot" => "\\hspace{1mu}{\\cdot}\\hspace{1mu}",
        "times" => "\\times ",
        "circa" => "{\\sim}",
        "^" => "uparrow",
        "v" => "downarrow",
        "ellipsis" => "\\ldots ",
        "/" => "/",
        " / " => "\\,/\\,",
        other => return Err(format!("mhchem bug T. Please report. ({other})")),
    })
}

/// `\mathchoice{\textstyle\frac…}…` of mhchem: a fraction in text style also in a display formula.
fn small_frac(top: &str, bottom: &str) -> String {
    op(TEXT_STYLE, &format!("\\begin{{matrix}}\\frac{{{top}}}{{{bottom}}}\\end{{matrix}}"))
}

fn arrow_kind(arrow: &str) -> Res<Arrow> {
    Ok(match arrow {
        "->" | "\u{2192}" | "\u{27F6}" => Arrow::Right,
        "<-" | "\u{2190}" | "\u{27F5}" => Arrow::Left,
        "<->" | "\u{2194}" | "\u{27F7}" => Arrow::Both,
        "<-->" => Arrow::LeftRight,
        "<=>" | "\u{21CC}" => Arrow::Equilibrium,
        "<=>>" => Arrow::RightLies,
        "<<=>" => Arrow::LeftLies,
        _ => return Err("mhchem bug T. Please report.".into()),
    })
}

/// `\tripledash` of mhchem: three dashes on the line of a `-`.
fn tripledash() -> String {
    op(DASH, "{-}")
}

/// `\rlap{\lower…{…}}` and the like of mhchem's bonds.
fn lap(amount: f32, text: &str) -> String {
    op(RLAP, &raise(amount, text))
}

fn bond(kind: &str) -> Res<String> {
    Ok(match kind {
        "-" | "1" => "{-}".into(),
        "=" | "2" => "{=}".into(),
        "#" | "3" => "{\\equiv}".into(),
        "~" => format!("{{{}}}", tripledash()),
        "~-" => format!("{{{}{}}}", lap(-0.1, "{-}"), raise(0.1, &tripledash())),
        "~=" | "~--" => format!("{{{}{}{{-}}}}", lap(-0.2, "{-}"), lap(0.2, &tripledash())),
        "-~-" => format!("{{{}{}{}}}", lap(-0.2, "{-}"), lap(0.2, "{-}"), tripledash()),
        "..." => "{{\\cdot}{\\cdot}{\\cdot}}".into(),
        "...." => "{{\\cdot}{\\cdot}{\\cdot}{\\cdot}}".into(),
        "->" => "{\\rightarrow}".into(),
        "<-" => "{\\leftarrow}".into(),
        "<" => "{<}".into(),
        ">" => "{>}".into(),
        other => return Err(format!("mhchem Error. Unknown bond type ({other})")),
    })
}

fn operator(kind: &str) -> Res<&'static str> {
    Ok(match kind {
        "+" => " {}+{} ",
        "-" => " {}-{} ",
        "=" => " {}={} ",
        "<" => " {}<{} ",
        ">" => " {}>{} ",
        "<<" => " {}\\ll{} ",
        ">>" => " {}\\gg{} ",
        "\\pm" => " {}\\pm{} ",
        "\\approx" | "$\\approx$" => " {}\\approx{} ",
        "v" | "(v)" => " \\downarrow{} ",
        "^" | "(^)" => " \\uparrow{} ",
        other => return Err(format!("mhchem bug T. Please report. ({other})")),
    })
}

#[cfg(test)]
mod arrow_label_tests {
    use super::{M, arrow_label};

    #[test]
    fn embedded_delimiters_do_not_end_labels() {
        for (input, expected, tail) in [
            (r"[[A[B]]^-][next]", r"[A[B]]^-", "[next]"),
            (r"[{text ] more}][next]", r"{text ] more}", "[next]"),
            (r"[A\]B][next]", r"A\]B", "[next]"),
        ] {
            match arrow_label(input).unwrap() {
                Some((M::One(label), rest)) => {
                    assert_eq!(label, expected);
                    assert_eq!(rest, tail);
                }
                other => panic!("unexpected label: {other:?}"),
            }
        }
        assert!(arrow_label("[[A]").unwrap().is_none());
        assert!(arrow_label(&format!("{}A{}", "[".repeat(130), "]".repeat(130))).is_err());
    }
}

#[cfg(test)]
pub(crate) fn ce(input: &str) -> Res<String> {
    to_tex(input, Mach::Ce)
}

#[cfg(test)]
pub(crate) fn pu(input: &str) -> Res<String> {
    to_tex(input, Mach::Pu)
}
