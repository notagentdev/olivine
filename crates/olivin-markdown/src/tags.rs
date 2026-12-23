//! Source edits for body tags and top-level tag properties.

use std::{collections::HashSet, ops::Range};

use olivin_core::Edit;

use crate::{SpanKind, flow_part, properties, syntax, unquote};

/// Rename a tag and its descendants. Names do not include the leading `#`.
pub fn rename_tag(text: &str, from: &str, to: &str) -> Vec<Edit> {
    edits(text, from, Some(to))
}

/// Remove a tag and its descendants without removing line breaks in the body.
pub fn remove_tag(text: &str, tag: &str) -> Vec<Edit> {
    edits(text, tag, None)
}

// Find the boundary in the original spelling: folding can change the byte length.
fn suffix<'a>(tag: &'a str, from: &str) -> Option<&'a str> {
    let mut parts = tag.split('/');
    let mut end = 0;
    for segment in from.split('/') {
        let part = parts.next()?;
        if part.to_lowercase() != segment {
            return None;
        }
        end += part.len() + 1;
    }
    tag.get(end - 1..)
}

fn edits(text: &str, from: &str, to: Option<&str>) -> Vec<Edit> {
    if from.is_empty() || to == Some("") {
        return Vec::new();
    }
    let from = from.to_lowercase();
    let mut result = Vec::new();
    for property in properties(text) {
        if matches!(property.key.to_ascii_lowercase().as_str(), "tag" | "tags")
            && let Some(source) = text.get(property.range.clone())
        {
            front(source, property.range.start, &from, to, &mut result);
        }
    }
    let body = result.len();
    for span in syntax(text).spans {
        if span.kind != SpanKind::Tag {
            continue;
        }
        let range = span.range;
        let Some(tag) = text.get(range.start + 1..range.end) else { continue };
        let Some(rest) = suffix(tag, &from) else { continue };
        if let Some(to) = to {
            let new = format!("{to}{rest}");
            if new != tag {
                result.push(Edit { range: range.start + 1..range.end, text: new });
            }
        } else if let Some(previous) = result.last_mut()
            && text.get(previous.range.end..range.start) == Some(" ")
        {
            previous.range.end = range.end;
        } else {
            result.push(Edit { range, text: String::new() });
        }
    }
    if to.is_none() {
        for edit in result.iter_mut().skip(body) {
            if text.as_bytes().get(edit.range.end) == Some(&b' ') {
                edit.range.end += 1;
            } else if text.get(..edit.range.start).is_some_and(|s| s.ends_with(' ')) {
                edit.range.start -= 1;
            }
        }
    }
    result
}

struct Item<'a> {
    range: Range<usize>,
    tag: &'a str,
    line: Option<Range<usize>>,
}

fn front(source: &str, base: usize, from: &str, to: Option<&str>, edits: &mut Vec<Edit>) {
    let Some((_, value)) = source.split_once(':') else { return };
    let colon = base + source.len() - value.len();
    let mut offset = colon;
    let mut items = Vec::new();
    let mut block = false;
    let mut flow = false;
    let mut open = false;
    let mut scalar = None;
    for (index, line) in value.split_inclusive('\n').enumerate() {
        let start = offset;
        offset += line.len();
        let mut raw = line.trim();
        if index == 0 {
            block = raw.is_empty() || raw.starts_with("# ");
            if block {
                continue;
            }
            flow = raw.starts_with('[');
            if flow {
                let (part, closed) = flow_part(raw);
                open = !closed;
                raw = part.trim_start_matches('[');
            } else {
                let value = unquote(raw);
                if value != raw
                    && let Some(at) = line.find(raw)
                {
                    scalar = Some(start + at..start + at + raw.len());
                    raw = value;
                }
            }
        } else if block {
            if raw.is_empty() || raw.starts_with('#') {
                continue;
            }
            let Some(item) = raw.strip_prefix("- ") else { return };
            raw = item.trim_start();
        } else if open {
            let (part, closed) = flow_part(raw);
            open = !closed;
            raw = part.trim();
        } else {
            break;
        }
        let Some(at) = (if block { line.rfind(raw) } else { line.find(raw) }) else { continue };
        let mut pos = 0;
        for (end, separator) in raw.match_indices(|c: char| c == ',' || c.is_whitespace()).chain([(raw.len(), "")]) {
            let token = raw.get(pos..end).unwrap_or_default();
            let range = start + at + pos..start + at + end;
            pos = end + separator.len();
            if token.is_empty() {
                continue;
            }
            if token == "#" {
                break;
            }
            let tag = unquote(token).trim_start_matches('#');
            items.push(Item { range, tag, line: block.then_some(start..offset) });
            if block {
                break;
            }
        }
    }
    if open {
        return;
    }
    let mut keep: HashSet<_> =
        items.iter().filter(|item| suffix(item.tag, from).is_none()).map(|item| item.tag.to_lowercase()).collect();
    let mut before = None;
    let mut pending = None;
    let initial = edits.len();
    for item in &items {
        let mut replacement = None;
        if let Some(rest) = suffix(item.tag, from) {
            let new = to.map(|to| format!("{to}{rest}"));
            if let Some(new) = new.filter(|new| keep.insert(new.to_lowercase())) {
                if item.tag != new {
                    let token = source.get(item.range.start - base..item.range.end - base).unwrap_or_default();
                    let start = item.range.start + token.find(item.tag).unwrap_or_default();
                    replacement = Some(Edit { range: start..start + item.tag.len(), text: new });
                }
            } else {
                if let Some(range) = &item.line {
                    edits.push(Edit { range: range.clone(), text: String::new() });
                } else {
                    pending.get_or_insert(item.range.start);
                }
                continue;
            }
        }
        // Delete a run with the following separator, or the preceding one at the end.
        if let Some(start) = pending.take() {
            edits.push(Edit { range: start..item.range.start, text: String::new() });
        }
        edits.extend(replacement);
        before = Some(item.range.end);
    }
    if block && before.is_none() && !items.is_empty() {
        edits.insert(initial, Edit { range: colon..colon, text: " []".into() });
    } else if let Some(start) = pending
        && let Some(last) = items.last()
    {
        let mut range = before.unwrap_or(start)..last.range.end;
        let mut text = String::new();
        if before.is_none() && !flow {
            range = scalar.unwrap_or(range);
            text.push_str("[]");
        } else if before.is_none()
            && flow
            && let Some(tail) = source.get(last.range.end - base..)
            && let Some((rest, _)) = tail.split_once(']')
        {
            range.end += rest.len();
        }
        edits.push(Edit { range, text });
    }
}
