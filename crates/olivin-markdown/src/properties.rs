//! Lossless edits to top-level front matter properties.

use std::ops::Range;

use olivin_core::Edit;

use crate::{NoteLine, NoteLineKind, bom_len, flow_lines, front_matter_end, split_lines};

#[derive(Clone, Debug, PartialEq)]
pub enum PropertyValue {
    Text(String),
    List(Vec<String>),
    Number(f64),
    Checkbox(bool),
    Date(String),
    DateTime(String),
    Other(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Property {
    pub key: String,
    pub value: PropertyValue,
    pub range: Range<usize>,
}

// Stop at the closing fence rather than walking the body of the note.
fn fences(text: &str) -> Option<(usize, usize, usize)> {
    let mut lines = Vec::new();
    for (offset, line) in split_lines(text, bom_len(text)) {
        lines.push(NoteLine { offset, text: line, kind: NoteLineKind::Body });
        if lines.len() == 1 && line.trim() != "---" {
            return None;
        }
        if lines.len() > 1 && line.trim() == "---" {
            break;
        }
    }
    let end = front_matter_end(&lines)?;
    let first = lines.first()?;
    let last = lines.get(end)?;
    let after_line =
        |offset: usize| text.get(offset..).and_then(|s| s.find('\n')).map_or(text.len(), |n| offset + n + 1);
    Some((after_line(first.offset), last.offset, after_line(last.offset)))
}

fn key_line(line: &str) -> Option<(&str, usize)> {
    if line.starts_with(char::is_whitespace) || line.starts_with(['#', '-']) {
        return None;
    }
    let mut quote = None;
    let mut escaped = false;
    for (i, c) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if c == '\\' && quote == Some('"') {
            escaped = true;
            continue;
        }
        if c == '\'' || c == '"' {
            if quote == Some(c) {
                quote = None;
            } else if quote.is_none() && i == 0 {
                quote = Some(c);
            }
        } else if c == ':' && quote.is_none() {
            let key = line.get(..i)?.trim();
            if !key.is_empty() {
                return Some((key, i));
            }
        }
    }
    None
}

fn scalar(s: &str) -> (String, bool) {
    let s = s.trim();
    if let Some(inner) = s.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        return (inner.replace("''", "'"), true);
    }
    if let Some(inner) = s.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        let mut out = String::new();
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('r') => out.push('\r'),
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => out.push('\\'),
                }
            } else {
                out.push(c);
            }
        }
        return (out, true);
    }
    (if s.starts_with('#') { "" } else { s.split_once(" #").map_or(s, |(v, _)| v).trim_end() }.to_owned(), false)
}

fn flow(s: &str) -> Option<Result<Vec<String>, ()>> {
    let inner = s.strip_prefix('[')?.strip_suffix(']')?;
    if inner.trim().is_empty() {
        return Some(Ok(Vec::new()));
    }
    let mut result = Vec::new();
    let mut start = 0;
    let mut quote = None;
    let mut escaped = false;
    for (i, c) in inner.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if c == '\\' && quote == Some('"') {
            escaped = true;
            continue;
        }
        if c == '\'' || c == '"' {
            if quote == Some(c) {
                quote = None;
            } else if quote.is_none() && inner.get(start..i)?.trim().is_empty() {
                quote = Some(c);
            }
        } else if c == ',' && quote.is_none() {
            let item = inner.get(start..i)?.trim();
            if item.starts_with(['{', '[']) {
                return Some(Err(()));
            }
            result.push(scalar(item).0);
            start = i + 1;
        }
    }
    if quote.is_some() {
        return None;
    }
    let item = inner.get(start..)?.trim();
    if item.starts_with(['{', '[']) {
        return Some(Err(()));
    }
    result.push(scalar(item).0);
    Some(Ok(result))
}

fn date(s: &str) -> Option<bool> {
    let bytes = s.as_bytes();
    if bytes.len() < 10 || bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return None;
    }
    let digits = |r: Range<usize>| -> Option<u32> {
        let part = s.get(r)?;
        if !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        part.parse().ok()
    };
    let y = digits(0..4)?;
    let m = digits(5..7)?;
    let d = digits(8..10)?;
    let max = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
        2 => 28,
        _ => return None,
    };
    if d == 0 || d > max {
        return None;
    }
    if bytes.len() == 10 {
        return Some(false);
    }
    if !matches!(bytes.get(10), Some(b'T' | b' ')) || !matches!(bytes.len(), 16 | 19) || bytes.get(13) != Some(&b':') {
        return None;
    }
    if digits(11..13)? > 23 || digits(14..16)? > 59 {
        return None;
    }
    if bytes.len() == 19 && (bytes.get(16) != Some(&b':') || digits(17..19)? > 59) {
        return None;
    }
    Some(true)
}

fn value(key: &str, first: &str, rest: &str) -> PropertyValue {
    let raw = first;
    let first = first.trim();
    let lines: Vec<_> = rest.lines().filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#')).collect();
    if first.is_empty() && !lines.is_empty() {
        let items: Option<Vec<_>> = lines
            .iter()
            .map(|line| {
                let item = line.trim().strip_prefix('-')?.strip_prefix(' ')?;
                let (decoded, quoted) = scalar(item);
                if !quoted && (item.starts_with(['{', '[', '|', '>', '&', '*', '!']) || item.contains(": ")) {
                    return None;
                }
                Some(decoded)
            })
            .collect();
        if let Some(items) = items {
            return PropertyValue::List(items);
        }
    }
    if first.starts_with('[')
        && !lines.is_empty()
        && let Some((joined, used)) = flow_lines(first.lines().chain(rest.lines()))
        && used > 0
        && rest.lines().skip(used).all(|l| l.trim().is_empty() || l.trim_start().starts_with('#'))
    {
        return match flow(&joined) {
            Some(Ok(items)) => PropertyValue::List(items),
            _ => PropertyValue::Other(format!("{raw}{rest}")),
        };
    }
    if !lines.is_empty() || first.starts_with(['{', '|', '>', '&', '*', '!']) {
        return PropertyValue::Other(format!("{raw}{rest}"));
    }
    if let Some(items) = flow(first) {
        return match items {
            Ok(items) => PropertyValue::List(items),
            Err(()) => PropertyValue::Other(format!("{raw}{rest}")),
        };
    }
    let (s, quoted) = scalar(first);
    if matches!(key, "tags" | "aliases" | "cssclasses") {
        return PropertyValue::List(if key == "tags" && !quoted {
            s.split(',').map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned).collect()
        } else if s.is_empty() {
            Vec::new()
        } else {
            vec![s]
        });
    }
    if quoted {
        return PropertyValue::Text(s);
    }
    match s.as_str() {
        "true" => return PropertyValue::Checkbox(true),
        "false" => return PropertyValue::Checkbox(false),
        "null" | "~" => return PropertyValue::Text(String::new()),
        _ => {}
    }
    if let Some(with_time) = date(&s) {
        return if with_time { PropertyValue::DateTime(s) } else { PropertyValue::Date(s) };
    }
    if s.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.' | b'e' | b'E'))
        && s.trim_start_matches(['+', '-']).starts_with(|c: char| c.is_ascii_digit())
        && let Ok(n) = s.parse::<f64>()
        && n.is_finite()
    {
        return PropertyValue::Number(n);
    }
    PropertyValue::Text(s)
}

pub fn properties(text: &str) -> Vec<Property> {
    let Some((start, end, _)) = fences(text) else { return Vec::new() };
    let Some(front) = text.get(start..end) else { return Vec::new() };
    let mut entries: Vec<(usize, String, usize)> = Vec::new();
    for (offset, line) in split_lines(front, 0) {
        if let Some((key, colon)) = key_line(line) {
            entries.push((start + offset, scalar(key).0, colon));
        }
    }
    entries
        .iter()
        .enumerate()
        .map(|(i, (offset, key, colon))| {
            let end = entries.get(i + 1).map_or(end, |entry| entry.0);
            let source = text.get(*offset..end).unwrap_or_default();
            let (first, rest) = source.split_once('\n').map_or((source, ""), |(a, b)| (a.trim_end_matches('\r'), b));
            let raw = first.get(colon + 1..).unwrap_or_default();
            Property {
                key: key.clone(),
                value: value(
                    key,
                    raw,
                    if rest.is_empty() { "" } else { source.get(first.len()..).unwrap_or_default() },
                ),
                range: *offset..end,
            }
        })
        .collect()
}

fn quote(s: &str) -> String {
    let typed = value("", s, "") != PropertyValue::Text(s.to_owned());
    if typed
        || s.is_empty()
        || s.trim() != s
        || s.starts_with([
            '-', '?', ':', ',', '[', ']', '{', '}', '#', '&', '*', '!', '|', '>', '\'', '"', '%', '@', '`',
        ])
        || s.contains(": ")
        || s.contains(" #")
        || s.contains(['\n', '\r', '\t'])
    {
        quoted(s)
    } else {
        s.to_owned()
    }
}

fn quoted(s: &str) -> String {
    format!(
        "\"{}\"",
        s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\r', "\\r").replace('\t', "\\t")
    )
}

fn render(key: &str, v: &PropertyValue, newline: &str) -> String {
    if matches!(key, "tags" | "aliases" | "cssclasses") && !matches!(v, PropertyValue::List(_)) {
        let item = match v {
            PropertyValue::Text(s) | PropertyValue::Date(s) | PropertyValue::DateTime(s) | PropertyValue::Other(s) => {
                s.clone()
            }
            PropertyValue::Number(n) => n.to_string(),
            PropertyValue::Checkbox(b) => b.to_string(),
            PropertyValue::List(_) => String::new(),
        };
        return render(key, &PropertyValue::List(vec![item]), newline);
    }
    let k = if key.contains(':') { quoted(key) } else { quote(key) };
    match v {
        PropertyValue::List(items) if items.is_empty() => format!("{k}: []{newline}"),
        PropertyValue::List(items) => {
            format!("{k}:{newline}{}", items.iter().map(|s| format!("  - {}{newline}", quote(s))).collect::<String>())
        }
        PropertyValue::Other(s) => format!("{k}:{s}{}", if s.ends_with('\n') { "" } else { newline }),
        PropertyValue::Text(s) => format!("{k}: {}{newline}", quote(s)),
        PropertyValue::Number(n) if !n.is_finite() => format!("{k}: {}{newline}", quoted(&n.to_string())),
        PropertyValue::Number(n) => format!("{k}: {n}{newline}"),
        PropertyValue::Checkbox(b) => format!("{k}: {b}{newline}"),
        PropertyValue::Date(s) if date(s) != Some(false) => format!("{k}: {}{newline}", quoted(s)),
        PropertyValue::DateTime(s) if date(s) != Some(true) => format!("{k}: {}{newline}", quoted(s)),
        PropertyValue::Date(s) | PropertyValue::DateTime(s) => format!("{k}: {s}{newline}"),
    }
}

/// Special keys are always written as lists; non-finite numbers and invalid dates are written as quoted text.
pub fn set_property(text: &str, key: &str, v: &PropertyValue) -> Edit {
    let Some((start, end, _)) = fences(text) else {
        let bom = bom_len(text);
        return Edit { range: bom..bom, text: format!("---\n{}---\n", render(key, v, "\n")) };
    };
    let newline = if text.get(..start).is_some_and(|s| s.ends_with("\r\n")) { "\r\n" } else { "\n" };
    if let Some(p) = properties(text).into_iter().find(|p| p.key == key) {
        let source = text.get(p.range.clone()).unwrap_or_default();
        let mut keep = source.len();
        for (offset, line) in split_lines(source, 0).skip(1).collect::<Vec<_>>().into_iter().rev() {
            if line.trim().is_empty() || line.trim_start().starts_with('#') {
                keep = offset;
            } else {
                break;
            }
        }
        return Edit { range: p.range.start..p.range.start + keep, text: render(key, v, newline) };
    }
    Edit { range: end..end, text: render(key, v, newline) }
}

pub fn remove_property(text: &str, key: &str) -> Option<Edit> {
    let entries = properties(text);
    let entry = entries.iter().find(|p| p.key == key)?;
    let range = if entries.len() == 1 { bom_len(text)..fences(text)?.2 } else { entry.range.clone() };
    Some(Edit { range, text: String::new() })
}

pub fn rename_property(text: &str, from: &str, to: &str) -> Option<Edit> {
    let entries = properties(text);
    if entries.iter().any(|p| p.key == to && p.key != from) {
        return None;
    }
    let entry = entries.iter().find(|p| p.key == from)?;
    let line = text.get(entry.range.clone())?.lines().next()?;
    let (_, colon) = key_line(line)?;
    let key = line.get(..colon)?;
    Some(Edit {
        range: entry.range.start..entry.range.start + key.trim_end().len(),
        text: if to.contains(':') { quoted(to) } else { quote(to) },
    })
}
