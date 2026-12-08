//! Markdown analysis: what a note links to. See `docs/contracts.md` for the public API this crate provides.
//!
//! One hand-written pass over the lines of a note, with a little state: in front matter, in a
//! fenced code block. Every other line is scanned inline, skipping inline code spans.

use std::ops::Range;

use olivin_core::{Heading, Link, LinkKind, ParsedNote};

/// Parse a note: what it says about itself and what it points to.
///
/// Never panics, on any input.
pub fn parse(text: &str) -> ParsedNote {
    let mut note = ParsedNote::default();
    let lines: Vec<(usize, &str)> = split_lines(text).collect();

    let mut body = 0;
    if let Some(end) = front_matter_end(&lines) {
        parse_front_matter(lines.get(1..end).unwrap_or_default(), &mut note);
        body = end + 1;
    }

    let mut fence: Option<(char, usize)> = None;
    for &(offset, line) in lines.iter().skip(body) {
        if let Some((ch, count)) = fence {
            if fence_closes(line, ch, count) {
                fence = None;
            }
            continue;
        }
        if let Some(opened) = fence_open(line) {
            fence = Some(opened);
            continue;
        }
        if let Some(heading) = heading_at(line, offset) {
            if heading.level == 1 && note.title.is_none() {
                note.title = Some(heading.text.clone());
            }
            note.headings.push(heading);
        }
        scan_inline(line, offset, &mut note);
    }

    note
}

// ---------------------------------------------------------------- lines

/// Every line of `text` as its byte offset and its text without the line ending.
fn split_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut pos = 0;
    let mut done = text.is_empty();
    std::iter::from_fn(move || {
        if done {
            return None;
        }
        let rest = text.get(pos..).unwrap_or_default();
        let (line, next) = match rest.split_once('\n') {
            Some((line, _)) => (line, Some(pos + line.len() + 1)),
            None => (rest, None),
        };
        let start = pos;
        match next {
            Some(next) => pos = next,
            None => done = true,
        }
        Some((start, line.strip_suffix('\r').unwrap_or(line)))
    })
}

// ---------------------------------------------------------------- front matter

/// Index of the line that closes the front matter, if the note opens with one.
fn front_matter_end(lines: &[(usize, &str)]) -> Option<usize> {
    if lines.first()?.1.trim() != "---" {
        return None;
    }
    lines.iter().enumerate().skip(1).find(|(_, line)| line.1.trim() == "---").map(|(i, _)| i)
}

fn parse_front_matter(lines: &[(usize, &str)], note: &mut ParsedNote) {
    let mut list_key: Option<String> = None;
    for &(_, line) in lines {
        let text = line.trim();
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        if let Some(item) = text.strip_prefix('-') {
            if let Some(key) = list_key.as_deref() {
                front_matter_value(key, item.trim(), note);
            }
            continue;
        }
        let Some((key, value)) = text.split_once(':') else { continue };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim();
        if value.is_empty() {
            list_key = Some(key);
        } else {
            front_matter_value(&key, value, note);
            list_key = None;
        }
    }
}

fn front_matter_value(key: &str, value: &str, note: &mut ParsedNote) {
    match key {
        "title" => {
            let title = unquote(value);
            if !title.is_empty() {
                note.title = Some(title.to_string());
            }
        }
        "alias" | "aliases" => {
            for item in list_items(value) {
                let alias = unquote(&item).to_string();
                if !alias.is_empty() && !note.aliases.contains(&alias) {
                    note.aliases.push(alias);
                }
            }
        }
        "tag" | "tags" => {
            for item in list_items(value) {
                for part in unquote(&item).split(|c: char| c.is_whitespace() || c == ',') {
                    let tag = part.trim().trim_start_matches('#');
                    if !tag.is_empty() && !note.tags.iter().any(|known| known == tag) {
                        note.tags.push(tag.to_string());
                    }
                }
            }
        }
        _ => {}
    }
}

/// The items of a front matter value: `[a, b]`, or the single value.
fn list_items(value: &str) -> Vec<String> {
    match value.trim().strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
        Some(inner) => inner.split(',').map(|item| item.trim().to_string()).filter(|item| !item.is_empty()).collect(),
        None => {
            let single = unquote(value).to_string();
            if single.is_empty() { Vec::new() } else { vec![single] }
        }
    }
}

fn unquote(value: &str) -> &str {
    let value = value.trim();
    for quote in ['"', '\''] {
        if let Some(inner) = value.strip_prefix(quote).and_then(|rest| rest.strip_suffix(quote)) {
            return inner.trim();
        }
    }
    value
}

// ---------------------------------------------------------------- code blocks

fn fence_open(line: &str) -> Option<(char, usize)> {
    let rest = line.trim_start();
    let ch = rest.chars().next()?;
    if ch != '`' && ch != '~' {
        return None;
    }
    let count = rest.chars().take_while(|c| *c == ch).count();
    (count >= 3).then_some((ch, count))
}

fn fence_closes(line: &str, ch: char, count: usize) -> bool {
    let rest = line.trim_start();
    let closing = rest.chars().take_while(|c| *c == ch).count();
    // `ch` is ASCII, so the number of characters in the run is its byte length.
    closing >= count && rest.get(closing..).is_some_and(|tail| tail.trim().is_empty())
}

// ---------------------------------------------------------------- headings

fn heading_at(line: &str, offset: usize) -> Option<Heading> {
    let rest = line.trim_start();
    // `#` is ASCII, so the count of them is the byte offset after them.
    let level = rest.bytes().take_while(|b| *b == b'#').count();
    if level == 0 || level > 6 {
        return None;
    }
    let content = rest.get(level..)?.strip_prefix([' ', '\t'])?;
    let content = content.trim_end().trim_start();
    let without_closing = content.trim_end_matches('#');
    let text = if without_closing.is_empty() || without_closing.ends_with([' ', '\t']) {
        without_closing.trim_end()
    } else {
        content
    };
    Some(Heading { level: level as u8, text: text.to_string(), offset })
}

// ---------------------------------------------------------------- inline

fn scan_inline(line: &str, offset: usize, note: &mut ParsedNote) {
    for segment in plain_segments(line) {
        if let Some(part) = line.get(segment.clone()) {
            scan_segment(part, offset + segment.start, note);
        }
    }
}

/// The parts of a line that are not inside backtick code spans.
fn plain_segments(line: &str) -> Vec<Range<usize>> {
    let bytes = line.as_bytes();
    let mut segments = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while let Some(byte) = bytes.get(i) {
        if *byte != b'`' {
            i += 1;
            continue;
        }
        // Scanning byte by byte is safe: a continuation byte is never `b'`'`, so every
        // offset used below is the offset of an ASCII byte, which is a char boundary.
        let opened = backtick_run(bytes, i);
        let mut j = i + opened;
        let mut closed = None;
        while let Some(byte) = bytes.get(j) {
            if *byte == b'`' {
                let run = backtick_run(bytes, j);
                if run == opened {
                    closed = Some(j + run);
                    break;
                }
                j += run;
            } else {
                j += 1;
            }
        }
        match closed {
            Some(end) => {
                if start < i {
                    segments.push(start..i);
                }
                start = end;
                i = end;
            }
            None => i += opened,
        }
    }
    if start < bytes.len() {
        segments.push(start..bytes.len());
    }
    segments
}

fn backtick_run(bytes: &[u8], from: usize) -> usize {
    bytes.get(from..).unwrap_or_default().iter().take_while(|b| **b == b'`').count()
}

fn scan_segment(text: &str, base: usize, note: &mut ParsedNote) {
    let mut i = 0;
    while i < text.len() {
        let Some(ch) = text.get(i..).and_then(|rest| rest.chars().next()) else { break };
        let found = match ch {
            '#' => {
                if let Some((tag, end)) = tag_at(text, i) {
                    if !note.tags.contains(&tag) {
                        note.tags.push(tag);
                    }
                    i = end;
                } else {
                    i += 1;
                }
                continue;
            }
            '[' => wiki_at(text, i).or_else(|| markdown_at(text, i)),
            '!' => {
                let start = i + 1;
                let opens_wiki = text.get(start..).is_some_and(|rest| rest.starts_with("[["));
                let link = if opens_wiki { wiki_at(text, start) } else { markdown_at(text, start) };
                link.map(|(mut link, end)| {
                    link.embed = true;
                    link.range.start = i;
                    (link, end)
                })
            }
            _ => {
                i += ch.len_utf8();
                continue;
            }
        };
        let Some((mut link, end)) = found else {
            i += 1;
            continue;
        };
        link.range = base + link.range.start..base + link.range.end;
        note.links.push(link);
        i = end;
    }
}

/// `#tag` at `start`: a `#` at the start or after whitespace, then tag characters.
fn tag_at(text: &str, start: usize) -> Option<(String, usize)> {
    if !text.get(..start)?.chars().next_back().is_none_or(char::is_whitespace) {
        return None;
    }
    let body = text.get(start + 1..)?;
    let tag = match body.find(|ch: char| !(ch.is_alphanumeric() || matches!(ch, '_' | '-' | '/'))) {
        Some(end) => body.get(..end)?,
        None => body,
    };
    (!tag.is_empty() && tag.chars().any(|ch| !ch.is_numeric())).then(|| (tag.to_string(), start + 1 + tag.len()))
}

/// `[[target#heading|alias]]` at `start`.
fn wiki_at(text: &str, start: usize) -> Option<(Link, usize)> {
    let rest = text.get(start..)?;
    if !rest.starts_with("[[") {
        return None;
    }
    let inner_start = start + 2;
    let after = text.get(inner_start..)?;
    let inner = after.get(..after.find("]]")?)?;
    let inner_end = inner_start + inner.len();
    if inner.contains("[[") {
        // An inner link opens before this one closes; let the scan find that one instead.
        return None;
    }
    let (target, alias) = match inner.split_once('|') {
        Some((target, alias)) => (target, value(alias)),
        None => (inner, None),
    };
    let (target, heading) = match target.split_once('#') {
        Some((target, heading)) => (target.trim(), value(heading)),
        None => (target.trim(), None),
    };
    if target.is_empty() && heading.is_none() {
        return None;
    }
    let end = inner_end + 2;
    let link =
        Link { kind: LinkKind::Wiki, target: target.to_string(), heading, alias, embed: false, range: start..end };
    Some((link, end))
}

/// `[text](dest)` at `start`.
fn markdown_at(text: &str, start: usize) -> Option<(Link, usize)> {
    let bytes = text.as_bytes();
    if *bytes.get(start)? != b'[' {
        return None;
    }
    let close = matching(bytes, start, b'[', b']')?;
    if *bytes.get(close + 1)? != b'(' {
        return None;
    }
    let dest_end = matching(bytes, close + 1, b'(', b')')?;
    let dest = destination(text.get(close + 2..dest_end)?)?;
    if has_scheme(dest) {
        return None;
    }
    let (target, heading) = match dest.split_once('#') {
        Some((target, heading)) => (target, value(heading)),
        None => (dest, None),
    };
    if target.is_empty() && heading.is_none() {
        return None;
    }
    let end = dest_end + 1;
    let link = Link {
        kind: LinkKind::Markdown,
        target: percent_decode(target),
        heading,
        alias: value(text.get(start + 1..close)?),
        embed: false,
        range: start..end,
    };
    Some((link, end))
}

/// Offset of the byte that closes the bracket opened at `open`, counting nested pairs.
fn matching(bytes: &[u8], open: usize, opening: u8, closing: u8) -> Option<usize> {
    let mut depth = 0;
    let mut i = open;
    while let Some(&byte) = bytes.get(i) {
        if byte == b'\\' {
            i += 1;
        } else if byte == opening {
            depth += 1;
        } else if byte == closing {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

/// The link destination inside `(...)`: without angle brackets, without the title.
fn destination(inner: &str) -> Option<&str> {
    let trimmed = inner.trim_start();
    match trimmed.strip_prefix('<') {
        Some(rest) => rest.split_once('>').map(|(head, _)| head),
        None => Some(match trimmed.split_once(char::is_whitespace) {
            Some((head, _)) => head,
            None => trimmed,
        }),
    }
}

fn has_scheme(dest: &str) -> bool {
    let Some((scheme, _)) = dest.split_once(':') else { return false };
    let mut chars = scheme.chars();
    matches!(chars.next(), Some(first) if first.is_ascii_alphabetic())
        && chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'))
}

fn percent_decode(dest: &str) -> String {
    let bytes = dest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let hex_at = |offset: usize| bytes.get(offset).and_then(|byte| hex(*byte));
    while i < bytes.len() {
        match (bytes.get(i).copied(), hex_at(i + 1), hex_at(i + 2)) {
            (Some(b'%'), Some(high), Some(low)) => {
                out.push(high * 16 + low);
                i += 3;
            }
            (Some(byte), ..) => {
                out.push(byte);
                i += 1;
            }
            (None, ..) => break,
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn value(part: &str) -> Option<String> {
    let trimmed = part.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}
