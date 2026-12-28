//! The patterns of Vim, translated for `fancy_regex`: the search, `:s`, `:g`.

use std::ops::Range;

use fancy_regex::{Captures, Regex};

/// A Vim pattern, compiled.
pub(crate) struct Pattern {
    regex: Regex,
    /// Whether the reported match is group 1, because `\zs` or `\ze` narrowed it.
    group: bool,
}

impl Pattern {
    /// Compiles what the user typed on the foot line: `\v \m \M \V \c \C \< \> \+ \=
    /// \{n,m} \| \( \) \1 \zs \ze` are Vim's, the rest is a regular expression.
    pub(crate) fn new(source: &str, caseless: bool) -> Result<Self, String> {
        let (before, body, after) = split_marks(source);
        let caseless = caseless || has_flag(source, 'c');
        let no_case = has_flag(source, 'C');
        let mut pattern = String::new();
        if caseless && !no_case {
            pattern.push_str("(?i)");
        }
        let group = before.is_some() || after.is_some();
        if let Some(before) = before {
            pattern.push_str("(?:");
            pattern.push_str(&translate(before)?);
            pattern.push(')');
            pattern.push('(');
            pattern.push_str(&translate(body)?);
            pattern.push(')');
        } else if after.is_some() {
            pattern.push('(');
            pattern.push_str(&translate(body)?);
            pattern.push(')');
        } else {
            pattern.push_str(&translate(body)?);
        }
        if let Some(after) = after {
            pattern.push_str("(?=");
            pattern.push_str(&translate(after)?);
            pattern.push(')');
        }
        let regex = Regex::new(&pattern).map_err(|error| error.to_string())?;
        Ok(Self { regex, group })
    }

    /// Every match, in order, as the pattern reports it.
    pub(crate) fn ranges(&self, text: &str) -> Vec<Range<usize>> {
        self.regex
            .captures_iter(text)
            .filter_map(|captures| {
                let captures = captures.ok()?;
                let found = if self.group { captures.get(1)? } else { captures.get(0)? };
                (found.start() <= found.end()).then(|| found.start()..found.end())
            })
            .collect()
    }

    /// The match at or after `from` going forward, or at or before it going back,
    /// skipping what a fold hides and starting again at the other end of the text
    /// when nothing is left.
    pub(crate) fn find(&self, text: &str, from: usize, forward: bool, hidden: &[Range<usize>]) -> Option<Range<usize>> {
        let ranges = self.ranges(text);
        let shown = |range: &Range<usize>| !hidden.iter().any(|fold| fold.contains(&range.start));
        let from = from.min(text.len());
        if forward {
            ranges
                .iter()
                .find(|range| range.start >= from && shown(range))
                .or_else(|| ranges.iter().find(|range| shown(range)))
                .cloned()
        } else {
            ranges
                .iter()
                .rev()
                .find(|range| range.end < from && shown(range))
                .or_else(|| ranges.iter().rev().find(|range| shown(range)))
                .cloned()
        }
    }

    /// The captures of the match at `at`, for the replacement of `:s`.
    pub(crate) fn captures<'a>(&self, text: &'a str, at: usize) -> Option<Captures<'a>> {
        self.regex.captures_from_pos(text, at).ok().flatten()
    }
}

/// The pattern split at `\zs` and `\ze`.
fn split_marks(source: &str) -> (Option<&str>, &str, Option<&str>) {
    let mut start = 0;
    let mut end = source.len();
    let mut zs = None;
    let mut ze = None;
    let bytes = source.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes.get(i) == Some(&b'\\') {
            let mark = bytes.get(i + 1).copied();
            let tail = source.get(i..).unwrap_or_default();
            if mark == Some(b'z') && tail.starts_with("\\zs") && zs.is_none() {
                zs = Some(i);
                i += 3;
                continue;
            }
            if mark == Some(b'z') && tail.starts_with("\\ze") && ze.is_none() {
                ze = Some(i);
                i += 3;
                continue;
            }
            if mark == Some(b'z') && (tail.starts_with("\\zs") || tail.starts_with("\\ze")) {
                i += 3;
                continue;
            }
            i += 2;
            continue;
        }
        i += 1;
    }
    if let Some(at) = zs {
        start = at + 3;
    }
    if let Some(at) = ze.filter(|at| *at >= start) {
        end = at;
    }
    let before = zs.map(|at| source.get(..at).unwrap_or_default()).filter(|part| !part.is_empty());
    let after = ze.map(|at| source.get(at + 3..).unwrap_or_default()).filter(|part| !part.is_empty());
    (before, source.get(start..end).unwrap_or_default(), after)
}

/// Whether the pattern carries the flag `\c` or `\C`.
fn has_flag(source: &str, flag: char) -> bool {
    let mut chars = source.chars();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.next() == Some(flag) {
            return true;
        }
    }
    false
}

/// One Vim pattern without its `\zs`/`\ze` parts, as a regular expression.
fn translate(source: &str) -> Result<String, String> {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::new();
    // 0 magic, 1 very magic, 2 nomagic, 3 very nomagic.
    let mut magic = 0_u8;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        if c == '\\' {
            let Some(&next) = chars.get(i) else {
                out.push_str("\\\\");
                break;
            };
            i += 1;
            match next {
                'v' => magic = 1,
                'm' => magic = 0,
                'M' => magic = 2,
                'V' => magic = 3,
                'c' | 'C' => {}
                '<' | '>' => out.push_str("\\b"),
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                'e' => out.push_str("\\x1b"),
                'a' => out.push_str("\\p{Alphabetic}"),
                'A' => out.push_str("[^\\p{Alphabetic}]"),
                's' => out.push_str("[ \\t]"),
                'S' => out.push_str("[^ \\t]"),
                'd' => out.push_str("\\d"),
                'D' => out.push_str("\\D"),
                'w' => out.push_str("\\w"),
                'W' => out.push_str("\\W"),
                'k' => out.push_str("\\w"),
                '+' => out.push('+'),
                '=' => out.push('?'),
                '?' => out.push('?'),
                '{' => out.push('{'),
                '}' => out.push('}'),
                '*' => out.push('*'),
                '[' => out.push('['),
                ']' => out.push(']'),
                '/' => out.push_str("\\/"),
                '|' => out.push('|'),
                '(' => out.push('('),
                ')' => out.push(')'),
                digit @ '1'..='9' => {
                    out.push('\\');
                    out.push(digit);
                }
                other => out.push(other),
            }
            continue;
        }
        if c == '[' {
            out.push('[');
            if chars.get(i) == Some(&'^') {
                out.push('^');
                i += 1;
            }
            if chars.get(i) == Some(&']') {
                out.push(']');
                i += 1;
            }
            while let Some(&next) = chars.get(i) {
                i += 1;
                out.push(next);
                if next == '\\' {
                    if let Some(&escaped) = chars.get(i) {
                        i += 1;
                        out.push(escaped);
                    }
                    continue;
                }
                if next == ']' {
                    break;
                }
            }
            continue;
        }
        let special = match magic {
            1 => true,
            0 | 2 => matches!(c, '.' | '*' | '^' | '$' | '['),
            _ => matches!(c, '^' | '$'),
        };
        if matches!(c, '.' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|' | '^' | '$') && !special {
            out.push('\\');
        }
        out.push(c);
    }
    Ok(out)
}

/// The replacement of `:s`, as Vim writes it: `&`, `~`, `\1`, `\n`, `\t`, `\u`,
/// `\l`, `\U`, `\L`, `\e`, `\E`, and `\\` for a backslash.
pub(crate) fn expand(template: &str, captures: &Captures<'_>, previous: Option<&str>) -> String {
    let text = captures.get(0).map_or("", |found| found.as_str());
    let mut out = Sink::default();
    let chars: Vec<char> = template.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        match c {
            '&' => out.push_str(text),
            '~' => out.push_str(previous.unwrap_or_default()),
            '\\' => {
                let Some(&next) = chars.get(i) else {
                    out.push('\\');
                    break;
                };
                i += 1;
                match next {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'r' => out.push('\r'),
                    'u' => out.once = Some(true),
                    'l' => out.once = Some(false),
                    'U' => out.all = Some(true),
                    'L' => out.all = Some(false),
                    'e' | 'E' => out.all = None,
                    '\\' => out.push('\\'),
                    digit @ '0'..='9' => {
                        let group = captures.get(digit as usize - '0' as usize).map_or("", |group| group.as_str());
                        out.push_str(group);
                    }
                    other => out.push(other),
                }
            }
            other => out.push(other),
        }
    }
    out.text
}

/// The replacement being written: the characters, and what `\u`, `\l`, `\U`,
/// `\L` and `\e` do to the characters after them.
#[derive(Default)]
struct Sink {
    /// `\U` and `\L`: every character that follows.
    all: Option<bool>,
    /// `\u` and `\l`: the next character only.
    once: Option<bool>,
    text: String,
}

impl Sink {
    fn push(&mut self, c: char) {
        match self.once.take().or(self.all) {
            Some(true) => self.text.extend(c.to_uppercase()),
            Some(false) => self.text.extend(c.to_lowercase()),
            None => self.text.push(c),
        }
    }

    fn push_str(&mut self, text: &str) {
        for c in text.chars() {
            self.push(c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magic_and_very_magic_translate_alike() {
        let pattern = Pattern::new("\\vfoo(bar|baz)+", false).expect("pattern");
        assert_eq!(pattern.ranges("a foobarbaz"), vec![2..10]);
        let pattern = Pattern::new("foo\\(bar\\|baz\\)\\+", false).expect("pattern");
        assert_eq!(pattern.ranges("a foobarbaz"), vec![2..10]);
    }

    #[test]
    fn case_flags_and_marks_narrow_the_match() {
        let pattern = Pattern::new("\\cfoo", false).expect("pattern");
        assert_eq!(pattern.ranges("FOO foo"), vec![0..3, 4..7]);
        let pattern = Pattern::new("bar\\zsqux", false).expect("pattern");
        assert_eq!(pattern.ranges("barqux"), vec![3..6]);
        let pattern = Pattern::new("bar\\zequx", false).expect("pattern");
        assert_eq!(pattern.ranges("barqux"), vec![0..3]);
    }

    #[test]
    fn words_and_bounds_are_vims() {
        let pattern = Pattern::new("\\<qux\\>", false).expect("pattern");
        assert_eq!(pattern.ranges("qux quxx"), vec![0..3]);
        let pattern = Pattern::new("a\\{2,3}b", false).expect("pattern");
        assert_eq!(pattern.ranges("aaab"), vec![0..4]);
    }

    #[test]
    fn replacement_takes_groups_and_case() {
        let pattern = Pattern::new("(\\w+) (\\w+)", false).expect("pattern");
        let text = "one two";
        let captures = pattern.captures(text, 0).expect("match");
        assert_eq!(expand("\\2 \\1", &captures, None), "two one");
        assert_eq!(expand("\\u&!", &captures, None), "One two!");
        assert_eq!(expand("<&>", &captures, Some("prev")), "<one two>");
        assert_eq!(expand("~", &captures, Some("prev")), "prev");
    }
}
