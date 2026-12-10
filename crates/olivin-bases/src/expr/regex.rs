use std::sync::Arc;

use fancy_regex::{Captures, Regex, RegexBuilder};

use super::Value;
use super::value::MAX_BYTES;

#[derive(Clone, Debug)]
pub struct RegexValue {
    pub(super) pattern: String,
    pub(super) flags: String,
    regex: Arc<Regex>,
}

impl RegexValue {
    pub(super) fn compile(pattern: &str, flags: &str) -> Result<Self, String> {
        if pattern.len() > 4096 {
            return Err("regular expression is too large".into());
        }
        let mut seen = String::new();
        for flag in flags.chars() {
            if !"dgimsuy".contains(flag) || seen.contains(flag) {
                return Err(format!("invalid regular expression flag: {flag}"));
            }
            seen.push(flag);
        }
        let flags_sorted = "dgimsuy".chars().filter(|flag| seen.contains(*flag)).collect();
        let mut builder = RegexBuilder::new(pattern);
        builder
            .case_insensitive(flags.contains('i'))
            .multi_line(flags.contains('m'))
            .dot_matches_new_line(flags.contains('s'))
            .backtrack_limit(100_000)
            .delegate_size_limit(1_000_000);
        let regex = builder.build().map_err(|error| error.to_string())?;
        Ok(Self { pattern: pattern.into(), flags: flags_sorted, regex: Arc::new(regex) })
    }

    pub(super) fn matches(&self, text: &str) -> Result<bool, String> {
        self.regex
            .find(text)
            .map(|found| found.is_some_and(|found| !self.flags.contains('y') || found.start() == 0))
            .map_err(|error| error.to_string())
    }

    pub(super) fn replace(&self, text: &str, template: &str) -> Result<String, String> {
        let mut out = String::new();
        let mut end = 0;
        for captures in self.regex.captures_iter(text) {
            let captures = captures.map_err(|error| error.to_string())?;
            let Some(found) = captures.get(0) else { continue };
            if self.flags.contains('y') && found.start() != end {
                break;
            }
            push(&mut out, segment(text, end, found.start()))?;
            replacement(&mut out, template, text, &captures, found.start(), found.end())?;
            end = found.end();
            if !self.flags.contains('g') {
                break;
            }
        }
        push(&mut out, segment(text, end, text.len()))?;
        Ok(out)
    }

    pub(super) fn split(&self, text: &str, limit: usize) -> Result<Vec<Value>, String> {
        let mut parts = Vec::new();
        let mut bytes = MAX_BYTES;
        if limit == 0 || (text.is_empty() && self.matches(text)?) {
            return Ok(parts);
        }
        let mut end = 0;
        for captures in self.regex.captures_iter(text) {
            let captures = captures.map_err(|error| error.to_string())?;
            let Some(found) = captures.get(0) else { continue };
            if found.start() == found.end() && (found.start() == end || found.start() == text.len()) {
                continue;
            }
            parts.push(split_part(segment(text, end, found.start()), &mut bytes)?);
            for i in 1..captures.len() {
                if parts.len() >= limit {
                    break;
                }
                parts.push(captures.get(i).map_or(Ok(Value::Null), |found| split_part(found.as_str(), &mut bytes))?);
            }
            if parts.len() == limit {
                return Ok(parts);
            }
            end = found.end();
        }
        parts.push(split_part(segment(text, end, text.len()), &mut bytes)?);
        Ok(parts)
    }
}

fn split_part(text: &str, bytes: &mut usize) -> Result<Value, String> {
    *bytes = bytes.checked_sub(text.len()).ok_or_else(|| "split result is too large".to_owned())?;
    Ok(Value::Text(text.into()))
}

fn segment(text: &str, start: usize, end: usize) -> &str {
    text.get(start..end).unwrap_or_default()
}

fn replacement(
    out: &mut String,
    mut template: &str,
    text: &str,
    captures: &Captures<'_>,
    start: usize,
    end: usize,
) -> Result<(), String> {
    while let Some((before, after)) = template.split_once('$') {
        push(out, before)?;
        let mut consumed = 1;
        let source = match after.as_bytes().first() {
            Some(b'$') => "$",
            Some(b'&') => segment(text, start, end),
            Some(b'`') => segment(text, 0, start),
            Some(b'\'') => segment(text, end, text.len()),
            Some(digit) if digit.is_ascii_digit() => {
                let mut index = usize::from(digit - b'0');
                if let Some(next) = after.as_bytes().get(1).filter(|digit| digit.is_ascii_digit()) {
                    let pair = index * 10 + usize::from(next - b'0');
                    if (1..captures.len()).contains(&pair) {
                        index = pair;
                        consumed = 2;
                    }
                }
                if (1..captures.len()).contains(&index) {
                    captures.get(index).map_or("", |value| value.as_str())
                } else {
                    consumed = 0;
                    "$"
                }
            }
            _ => {
                consumed = 0;
                "$"
            }
        };
        push(out, source)?;
        template = after.get(consumed..).unwrap_or_default();
    }
    push(out, template)
}

pub(super) fn push(out: &mut String, text: &str) -> Result<(), String> {
    if out.len() + text.len() > MAX_BYTES {
        return Err("text result is too large".into());
    }
    out.push_str(text);
    Ok(())
}
