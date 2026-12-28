//! Markdown analysis: what a note links to and how it is styled. See `docs/contracts.md` for the
//! public API this crate provides.
//!
//! One hand-written pass over the lines of a note, with a little state: in front matter, in a
//! fenced code block. Every other line is scanned inline, skipping inline code spans. `parse` and
//! `styles` share that walk and that scanner, so a link has the same range in both.

use std::ops::Range;

use olivin_core::{Heading, Link, LinkKind, ParsedNote};

pub mod blocks;
pub mod properties;
pub mod syntax;
mod tags;
pub use tags::{remove_tag, rename_tag};

#[cfg(test)]
#[path = "emphasis_tests.rs"]
mod emphasis_tests;

pub use blocks::{
    Block, BlockKind, block_at, block_by_id, blocks, blocks_of, crumbs, crumbs_of, id_edit, section, section_of,
};
pub use properties::{Property, PropertyValue, properties, remove_property, rename_property, set_property};
pub use syntax::{
    Alignment, Callout, CalloutKind, Line, LineKind, Prefix, Span, SpanKind, Syntax, SyntaxCache, Table, Task, syntax,
};

/// How a part of a note is to be shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Style {
    Heading(u8),
    Strong,
    Emphasis,
    Strikethrough,
    Code,
    CodeBlock,
    Quote,
    ListMarker,
    FrontMatter,
    Link,
    Tag,
    Markup,
}

/// One styled part of a note: a byte range of the source text and the style to draw it with.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct StyleRun {
    pub range: Range<usize>,
    pub style: Style,
}

/// Parse a note: what it says about itself and what it points to.
///
/// Never panics, on any input.
pub fn parse(text: &str) -> ParsedNote {
    let mut note = ParsedNote::default();
    analyse(text, Some(&mut note), &mut ());
    note
}

/// Both what a note says and how it is styled, from one pass over it.
///
/// A view that draws the text and its styles asks once per change instead of twice.
pub fn parse_and_styles(text: &str) -> (ParsedNote, Vec<StyleRun>) {
    let mut note = ParsedNote::default();
    let mut runs = Vec::new();
    analyse(text, Some(&mut note), &mut runs);
    (note, runs)
}

/// The styles of a note, for a view that draws the source text itself.
///
/// Never panics, on any input: the ranges are byte ranges on character boundaries, sorted by
/// start, the longer run first where two start together. Runs may lie inside one another.
pub fn styles(text: &str) -> Vec<StyleRun> {
    let mut runs = Vec::new();
    analyse(text, None, &mut runs);
    runs
}

/// The one pass: front matter, fenced blocks and body lines, styled, and read when `note` is `Some`.
fn analyse<S: StyleSink>(text: &str, mut note: Option<&mut ParsedNote>, runs: &mut S) {
    let lines = walk(text);
    if let Some(note) = note.as_deref_mut() {
        parse_front_matter(
            lines.iter().filter(|line| line.kind == NoteLineKind::FrontMatter).map(|line| line.text),
            note,
        );
    }
    let mut i = 0;
    while let Some(line) = lines.get(i) {
        match line.kind {
            NoteLineKind::FrontMatterFence => {
                let end = front_matter_end(&lines).unwrap_or(i);
                let last = lines.get(end).unwrap_or(line);
                runs.style(line.offset..last.end(), Style::FrontMatter);
                for fence in [Some(line), Some(last)] {
                    if let Some(range) = fence.and_then(NoteLine::repeated) {
                        runs.style(range, Style::Markup);
                    }
                }
                i = end + 1;
            }
            NoteLineKind::FenceOpen => {
                let mut end = i;
                // Without a closing fence the code ends with the note, or with its list item.
                while let Some(next) = lines.get(end + 1)
                    && matches!(next.kind, NoteLineKind::FenceBody | NoteLineKind::FenceClose)
                {
                    end += 1;
                    if next.kind == NoteLineKind::FenceClose {
                        break;
                    }
                }
                let last = lines.get(end).unwrap_or(line);
                runs.style(line.offset..last.end(), Style::CodeBlock);
                // A fence that is never closed has no closing fence to mark.
                let closing = (last.kind == NoteLineKind::FenceClose).then_some(last);
                for fence in [Some(line), closing] {
                    if let Some(range) = fence.and_then(NoteLine::repeated) {
                        runs.style(range, Style::Markup);
                    }
                }
                i = end + 1;
            }
            NoteLineKind::FrontMatter | NoteLineKind::FenceBody | NoteLineKind::FenceClose => i += 1,
            NoteLineKind::Body => {
                if let (Some(heading), Some(note)) = (heading_at(line.text, line.offset), note.as_deref_mut()) {
                    if heading.level == 1 && note.title.is_none() {
                        note.title = Some(heading.text.clone());
                    }
                    note.headings.push(heading);
                }
                body_line(runs, line, note.as_deref_mut());
                i += 1;
            }
        }
    }
    runs.finished();
}

/// Something that can receive a style: `parse` drops them, `styles` collects them.
trait StyleSink {
    fn style(&mut self, range: Range<usize>, style: Style);

    /// Called once the whole note has been walked.
    fn finished(&mut self) {}
}

impl StyleSink for () {
    fn style(&mut self, _: Range<usize>, _: Style) {}
}

impl StyleSink for Vec<StyleRun> {
    fn style(&mut self, range: Range<usize>, style: Style) {
        self.push(StyleRun { range, style });
    }

    fn finished(&mut self) {
        self.sort_by(|one, other| one.range.start.cmp(&other.range.start).then(other.range.end.cmp(&one.range.end)));
    }
}

// ---------------------------------------------------------------- lines

struct NoteLine<'a> {
    offset: usize,
    text: &'a str,
    kind: NoteLineKind,
}

impl NoteLine<'_> {
    /// Byte offset just past the line, without its line ending.
    fn end(&self) -> usize {
        self.offset + self.text.len()
    }

    /// The leading run of one repeated character, whatever it is: a fence, a rule. A fence may stand behind the marker
    /// of a list item.
    fn repeated(&self) -> Option<Range<usize>> {
        let from = if self.kind == NoteLineKind::FenceOpen { item_content(self.text) } else { 0 };
        let indent = self.text.len() - self.text.get(from..)?.trim_start().len();
        let rest = self.text.get(indent..)?;
        let first = rest.chars().next()?;
        let len = rest.len() - rest.trim_start_matches(first).len();
        Some(self.offset + indent..self.offset + indent + len)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NoteLineKind {
    FrontMatterFence,
    FrontMatter,
    FenceOpen,
    FenceClose,
    FenceBody,
    Body,
}

/// Every line of a note, with what it is: front matter, a fence, code, or body text.
fn walk(text: &str) -> Vec<NoteLine<'_>> {
    let mut lines: Vec<NoteLine<'_>> = split_lines(text, bom_len(text))
        .map(|(offset, text)| NoteLine { offset, text, kind: NoteLineKind::Body })
        .collect();

    let mut body = 0;
    if let Some(end) = front_matter_end(&lines) {
        for (index, line) in lines.iter_mut().enumerate().take(end + 1) {
            line.kind =
                if index == 0 || index == end { NoteLineKind::FrontMatterFence } else { NoteLineKind::FrontMatter };
        }
        body = end + 1;
    }

    let mut fence: Option<(char, usize)> = None;
    // The column where the text of the list item begins that the open fence is in.
    let mut item = 0;
    for line in lines.iter_mut().skip(body) {
        let indent = line.text.len() - line.text.trim_start().len();
        let indent = columns(line.text.get(..indent).unwrap_or_default());
        if indent < item && !line.text.trim().is_empty() {
            // The list item is over, and its code with it.
            fence = None;
            item = 0;
        }
        match fence {
            Some((ch, count)) if fence_closes(line.text, ch, count) => {
                item = 0;
                line.kind = NoteLineKind::FenceClose;
                fence = None;
            }
            Some(_) => line.kind = NoteLineKind::FenceBody,
            None => {
                let content = item_content(line.text);
                if let Some(opened) = line.text.get(content..).and_then(fence_open) {
                    line.kind = NoteLineKind::FenceOpen;
                    fence = Some(opened);
                    item = columns(line.text.get(..content).unwrap_or_default());
                }
            }
        }
    }
    lines
}

/// The length of the UTF-8 byte order mark a note may start with: 3, or 0. Every reader of a whole
/// note starts its first line after it, and every offset stays an offset of the full text.
pub(crate) fn bom_len(text: &str) -> usize {
    if text.starts_with('\u{feff}') { '\u{feff}'.len_utf8() } else { 0 }
}

/// Every line of `text` from byte `from` on, as its byte offset and its text without the line ending.
pub(crate) fn split_lines(text: &str, from: usize) -> impl Iterator<Item = (usize, &str)> {
    let mut pos = from;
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
fn front_matter_end(lines: &[NoteLine]) -> Option<usize> {
    if lines.first()?.text.trim() != "---" {
        return None;
    }
    lines.iter().enumerate().skip(1).find(|(_, line)| line.text.trim() == "---").map(|(i, _)| i)
}

fn parse_front_matter<'a>(lines: impl Iterator<Item = &'a str>, note: &mut ParsedNote) {
    let lines: Vec<&str> = lines.collect();
    let mut list_key: Option<String> = None;
    let mut index = 0;
    while let Some(line) = lines.get(index) {
        index += 1;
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
            list_key = None;
            if value.starts_with('[') && matches!(key.as_str(), "tag" | "tags" | "alias" | "aliases") {
                // A flow list may go on over the next lines; one that never closes has no items.
                let after = lines.iter().skip(index).copied();
                if let Some((joined, used)) = flow_lines(std::iter::once(value).chain(after)) {
                    front_matter_value(&key, &joined, note);
                    index += used;
                }
            } else {
                front_matter_value(&key, value, note);
            }
        }
    }
}

/// The part of a line that belongs to a flow list: up to its closing `]` or a comment; `true` when
/// the list closes there. A quote opens only where an item starts.
pub(crate) fn flow_part(line: &str) -> (&str, bool) {
    let mut quote = None;
    let mut item_start = true;
    let mut space = true;
    for (at, c) in line.char_indices() {
        match quote {
            Some(q) => quote = (c != q).then_some(q),
            None => match c {
                // `#a` is a tag, `# a` a comment.
                '#' if space && line.get(at + 1..).is_none_or(|rest| rest.starts_with(char::is_whitespace)) => {
                    return (line.get(..at).unwrap_or_default(), false);
                }
                ']' => return (line.get(..at).unwrap_or_default(), true),
                '\'' | '"' if item_start => quote = Some(c),
                _ => {}
            },
        }
        space = c.is_whitespace();
        if !space {
            item_start = quote.is_none() && matches!(c, '[' | ',');
        }
    }
    (line, false)
}

/// A flow list that starts on the first of `lines` as one line, `[a, b]`, and how many lines after
/// the first it went on. `None` when it is never closed.
pub(crate) fn flow_lines<'a>(lines: impl Iterator<Item = &'a str>) -> Option<(String, usize)> {
    let mut joined = String::new();
    for (used, line) in lines.enumerate() {
        let (part, closed) = flow_part(line);
        joined.push_str(part);
        if closed {
            joined.push(']');
            return Some((joined, used));
        }
        joined.push(' ');
    }
    None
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
    // Backticks behind the fence make it code inside the line: "```code``` and text".
    let inline = ch == '`' && rest.get(count..).is_some_and(|info| info.contains('`'));
    (count >= 3 && !inline).then_some((ch, count))
}

/// How wide the start of a line is: a tab goes to the next multiple of four.
fn columns(text: &str) -> usize {
    text.chars().fold(0, |at, ch| if ch == '\t' { at + 4 - at % 4 } else { at + 1 })
}

/// Where the text behind the markers of list items begins; 0 without a marker.
fn item_content(line: &str) -> usize {
    let mut at = 0;
    while let Some(rest) = line.get(at..) {
        let marker = rest.trim_start();
        let digits = marker.bytes().take_while(u8::is_ascii_digit).count();
        let after = match digits {
            0 => marker.strip_prefix(['-', '*', '+']),
            1..=9 => marker.get(digits..).and_then(|rest| rest.strip_prefix(['.', ')'])),
            _ => None,
        };
        let Some(after) = after.filter(|after| after.starts_with([' ', '\t'])) else { break };
        at = line.len() - after.trim_start().len();
    }
    at
}

fn fence_closes(line: &str, ch: char, count: usize) -> bool {
    let rest = line.trim_start();
    let closing = rest.chars().take_while(|c| *c == ch).count();
    // `ch` is ASCII, so the number of characters in the run is its byte length.
    closing >= count && rest.get(closing..).is_some_and(|tail| tail.trim().is_empty())
}

// ---------------------------------------------------------------- headings

/// Where the `#`s of an ATX heading line start, and its level.
fn heading_marks(line: &str) -> Option<(u8, usize)> {
    let indent = line.len() - line.trim_start().len();
    let rest = line.get(indent..)?;
    let level = rest.bytes().take_while(|b| *b == b'#').count();
    if level == 0 || level > 6 {
        return None;
    }
    rest.get(level..)?.strip_prefix([' ', '\t'])?;
    Some((level as u8, indent))
}

fn heading_at(line: &str, offset: usize) -> Option<Heading> {
    let (level, indent) = heading_marks(line)?;
    let content = line.get(indent + usize::from(level)..)?.strip_prefix([' ', '\t'])?;
    let content = content.trim_end().trim_start();
    let without_closing = content.trim_end_matches('#');
    let text = if without_closing.is_empty() || without_closing.ends_with([' ', '\t']) {
        without_closing.trim_end()
    } else {
        content
    };
    Some(Heading { level, text: text.to_string(), offset })
}

// ---------------------------------------------------------------- block lines

/// The styles of one line of body text: its quote, heading or list marker, then its inline ones.
fn body_line<S: StyleSink>(runs: &mut S, line: &NoteLine, note: Option<&mut ParsedNote>) {
    let text = line.text;
    let offset = line.offset;

    let mut start = text.len() - text.trim_start().len();
    if text.get(start..).is_some_and(|rest| rest.starts_with('>')) {
        let quote = start;
        while let Some(ch) = text.get(start..).and_then(|rest| rest.chars().next()) {
            match ch {
                '>' => {
                    runs.style(offset + start..offset + start + 1, Style::Markup);
                    start += 1;
                }
                ' ' | '\t' => start += 1,
                _ => break,
            }
        }
        runs.style(offset + quote..offset + text.len(), Style::Quote);
    }

    let content = text.get(start..).unwrap_or_default();
    match heading_marks(content) {
        Some((level, indent)) => {
            let begin = offset + start + indent;
            runs.style(begin..offset + text.len(), Style::Heading(level));
            let hashes = content.get(indent..).unwrap_or_default().bytes().take_while(|b| *b == b'#').count();
            runs.style(begin..begin + hashes, Style::Markup);
        }
        None => {
            let indent = content.len() - content.trim_start().len();
            if let Some(len) = list_marker(content, indent) {
                let begin = offset + start + indent;
                runs.style(begin..begin + len, Style::ListMarker);
                if let Some(boxed) = task_box(content, indent + len) {
                    runs.style(offset + start + boxed.start..offset + start + boxed.end, Style::ListMarker);
                }
            }
        }
    }

    scan_line(text, offset, note, runs);
}

/// The length of a list marker at `from` (`-`, `*`, `+` or `1.`), if it is one.
fn list_marker(text: &str, from: usize) -> Option<usize> {
    let rest = text.get(from..)?;
    let len = match rest.chars().next()? {
        '-' | '*' | '+' => 1,
        '1'..='9' => {
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            if rest.as_bytes().get(digits) != Some(&b'.') {
                return None;
            }
            digits + 1
        }
        _ => return None,
    };
    rest.get(len..).filter(|after| after.is_empty() || after.starts_with([' ', '\t'])).map(|_| len)
}

/// The byte range of a task box (`[ ]`, `[x]`) at `from`, if it is one.
fn task_box(text: &str, from: usize) -> Option<Range<usize>> {
    let rest = text.get(from..)?;
    let start = from + (rest.len() - rest.trim_start_matches([' ', '\t']).len());
    let rest = text.get(start..)?;
    let mut chars = rest.get(..3)?.chars();
    let open = chars.next()?;
    let state = chars.next()?;
    let close = chars.next()?;
    (open == '[' && close == ']' && matches!(state, ' ' | 'x' | 'X')).then(|| start..start + 3)
}

// ---------------------------------------------------------------- inline

/// The inline styles of a line: its code spans, then everything between them scanned.
fn scan_line<S: StyleSink>(line: &str, offset: usize, mut note: Option<&mut ParsedNote>, sink: &mut S) {
    let bytes = line.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while let Some(byte) = bytes.get(i) {
        if *byte != b'`' {
            i += 1;
            continue;
        }
        // Scanning byte by byte is safe: a continuation byte is never `b'`'`, so every offset
        // used here is the offset of an ASCII byte, which is a char boundary.
        let opened = backtick_run(bytes, i);
        let Some(end) = closing_backticks(bytes, i + opened, opened) else {
            i += opened;
            continue;
        };
        if start < i {
            scan_span(line, start, i, offset, note.as_deref_mut(), sink);
        }
        sink.style(offset + i..offset + end, Style::Code);
        sink.style(offset + i..offset + i + opened, Style::Markup);
        sink.style(offset + end - opened..offset + end, Style::Markup);
        start = end;
        i = end;
    }
    if start < bytes.len() {
        scan_span(line, start, bytes.len(), offset, note, sink);
    }
}

fn backtick_run(bytes: &[u8], from: usize) -> usize {
    bytes.get(from..).unwrap_or_default().iter().take_while(|b| **b == b'`').count()
}

/// End of the run of `count` backticks that closes the code span opened before `from`.
fn closing_backticks(bytes: &[u8], from: usize, count: usize) -> Option<usize> {
    let mut i = from;
    while let Some(byte) = bytes.get(i) {
        if *byte == b'`' {
            let run = backtick_run(bytes, i);
            if run == count {
                return Some(i + run);
            }
            i += run;
        } else {
            i += 1;
        }
    }
    None
}

/// One mark that opens emphasis and waits for its closer: where it is, which of the five kinds of
/// mark it is, and how many bytes of it the pair takes.
#[derive(Clone, Copy)]
struct Opener {
    at: usize,
    mark: usize,
    len: usize,
}

fn scan_span<S: StyleSink>(
    text: &str,
    from: usize,
    to: usize,
    base: usize,
    mut note: Option<&mut ParsedNote>,
    sink: &mut S,
) {
    // Emphasis nests as deeply as the note writes it, so the marks that are open wait on a stack and a
    // mark that closes pairs with the nearest one of its kind still open. No mark walks the text after
    // it looking for a partner and none of them recurses: ten thousand open marks are one pass over the
    // text and a few bytes of heap each, never a stack frame each.
    let mut openers = Delimiters::default();
    let mut i = from;
    while i < to {
        let Some(byte) = text.as_bytes().get(i) else { break };
        let ch = match *byte {
            b'#' | b'[' | b'!' | b'*' | b'_' | b'~' => char::from(*byte),
            // Plain ASCII is most of any note; only a wider character needs decoding.
            byte if byte < 0x80 => {
                i += 1;
                continue;
            }
            _ => match text.get(i..to).and_then(|rest| rest.chars().next()) {
                Some(ch) => ch,
                None => break,
            },
        };
        match ch {
            '#' => match tag_at(text, i, to) {
                Some((tag, end)) => {
                    sink.style(base + i..base + end, Style::Tag);
                    if let Some(note) = note.as_mut()
                        && !note.tags.iter().any(|known| known == tag)
                    {
                        note.tags.push(tag.to_string());
                    }
                    i = end;
                }
                None => i += 1,
            },
            '[' | '!' => match link_at(text, i, to, base, note.is_some()) {
                Some((link, end)) => {
                    sink.style(link.range.clone(), Style::Link);
                    if let Some(note) = note.as_mut() {
                        note.links.push(link);
                    }
                    i = end;
                }
                None => i += 1,
            },
            '*' | '_' | '~' => {
                let end = i + marker_run(text, i, to, ch);
                let before = text.get(from..i).and_then(|part| part.chars().next_back());
                let after = text.get(end..to).and_then(|part| part.chars().next());
                let opens = after.is_some_and(|c| !c.is_whitespace()) && !(ch == '_' && after_word(text, i));
                let closes = before.is_some_and(|c| !c.is_whitespace()) && !(ch == '_' && word_at(text, end));

                // Consume existing openers before adding any from this run. A
                // run of marks alone cannot create a pair with an empty body.
                while closes && i < end {
                    let Some(opener) = openers.close(ch, end - i) else { break };
                    let style = match (ch, opener.len) {
                        ('~', _) => Style::Strikethrough,
                        (_, 2) => Style::Strong,
                        _ => Style::Emphasis,
                    };
                    sink.style(base + opener.at..base + i + opener.len, style);
                    sink.style(base + opener.at..base + opener.at + opener.len, Style::Markup);
                    sink.style(base + i..base + i + opener.len, Style::Markup);
                    i += opener.len;
                }
                // In `***word***` a single outer delimiter encloses a double one.
                if opens {
                    if !(end - i).is_multiple_of(2) {
                        if ch != '~' {
                            openers.push(Opener { at: i, mark: slot(ch, 1), len: 1 });
                        }
                        i += 1;
                    }
                    while i < end {
                        openers.push(Opener { at: i, mark: slot(ch, 2), len: 2 });
                        i += 2;
                    }
                }
                i = end;
            }
            _ => i += ch.len_utf8(),
        }
    }
}

/// Remember the positions of each delimiter kind. A closer need only
/// compare the two nearest eligible openers, even on a deeply nested line.
#[derive(Default)]
struct Delimiters {
    open: Vec<Opener>,
    by_kind: [Vec<usize>; 5],
}

impl Delimiters {
    fn push(&mut self, opener: Opener) {
        if let Some(positions) = self.by_kind.get_mut(opener.mark) {
            positions.push(self.open.len());
            self.open.push(opener);
        }
    }

    fn close(&mut self, ch: char, available: usize) -> Option<Opener> {
        let first = if ch == '~' { 2 } else { 1 };
        let index =
            (first..=available.min(2)).filter_map(|len| self.by_kind.get(slot(ch, len))?.last().copied()).max()?;
        // Crossed pairs are not valid. Discard any unmatched inner marks.
        while let Some(opener) = self.open.pop() {
            self.by_kind.get_mut(opener.mark)?.pop();
            if self.open.len() == index {
                return Some(opener);
            }
        }
        None
    }
}

/// Which of the five kinds of mark `len` bytes of `ch` is: `*`, `**`, `_`, `__` and `~~`.
fn slot(ch: char, len: usize) -> usize {
    match (ch, len) {
        ('*', 1) => 0,
        ('*', _) => 1,
        ('_', 1) => 2,
        ('_', _) => 3,
        _ => 4,
    }
}

fn marker_run(text: &str, from: usize, to: usize, ch: char) -> usize {
    text.get(from..to).unwrap_or_default().chars().take_while(|current| *current == ch).count()
}

fn word_at(text: &str, at: usize) -> bool {
    text.get(at..).and_then(|rest| rest.chars().next()).is_some_and(char::is_alphanumeric)
}

fn after_word(text: &str, at: usize) -> bool {
    text.get(..at).and_then(|before| before.chars().next_back()).is_some_and(char::is_alphanumeric)
}

/// Where the parts of a link of `text` are written: the target, and the part after `#` without the `#`. In a table
/// the backslash before the bar of a wikilink belongs to neither.
pub fn destination_ranges(text: &str, link: &Link) -> Option<(Range<usize>, Option<Range<usize>>)> {
    let source = text.get(link.range.clone())?;
    let source = source.strip_prefix('!').unwrap_or(source);
    let at = |part: &str| {
        let start = part.as_ptr() as usize - text.as_ptr() as usize;
        start..start + part.len()
    };
    let dest = match link.kind {
        LinkKind::Wiki => {
            let inner = source.strip_prefix("[[")?.strip_suffix("]]")?;
            inner.split_once('|').map_or(inner, |(dest, _)| dest.strip_suffix('\\').unwrap_or(dest))
        }
        LinkKind::Markdown => {
            let close = matching(source.as_bytes(), 0, b'[', b']')?;
            destination(source.get(close + 2..source.len().checked_sub(1)?)?)?
        }
    };
    let (target, heading) = dest.split_once('#').map_or((dest, None), |(target, heading)| (target, Some(heading)));
    Some((at(target.trim()), heading.map(|heading| at(heading.trim()))))
}

/// `#tag` at `start`: a `#` at the start of the line or after whitespace, then tag characters.
fn tag_at(text: &str, start: usize, to: usize) -> Option<(&str, usize)> {
    if !text.get(..start)?.chars().next_back().is_none_or(char::is_whitespace) {
        return None;
    }
    let body = text.get(start + 1..to)?;
    let len = match body.find(|ch: char| !(ch.is_alphanumeric() || matches!(ch, '_' | '-' | '/'))) {
        Some(len) => len,
        None => body.len(),
    };
    let tag = body.get(..len)?;
    (!tag.is_empty() && tag.chars().any(|ch| !ch.is_numeric())).then_some((tag, start + 1 + len))
}

/// A link or embed at `start`, with the offset just past it. Without `detail` its parts are left
/// empty, which saves an allocation per link for a view that only wants the range.
fn link_at(text: &str, start: usize, to: usize, base: usize, detail: bool) -> Option<(Link, usize)> {
    let bounded = text.get(..to)?;
    let (marker, embed) = match bounded.get(start..)?.chars().next()? {
        '!' => (start + 1, true),
        '[' => (start, false),
        _ => return None,
    };
    let found = if bounded.get(marker..).is_some_and(|rest| rest.starts_with("[[")) {
        wiki_at(bounded, marker, detail)
    } else {
        markdown_at(bounded, marker, detail)
    };
    let (mut link, end) = found?;
    if embed {
        link.embed = true;
        link.range.start = start;
    }
    link.range = base + link.range.start..base + link.range.end;
    Some((link, end))
}

/// `[[target#heading|alias]]` at `start`.
fn wiki_at(text: &str, start: usize, detail: bool) -> Option<(Link, usize)> {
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
    let (target, heading, alias) = if detail {
        (target.to_string(), heading.map(str::to_string), alias.map(str::to_string))
    } else {
        (String::new(), None, None)
    };
    let link = Link { kind: LinkKind::Wiki, target, heading, alias, embed: false, range: start..end };
    Some((link, end))
}

/// `[text](dest)` at `start`.
fn markdown_at(text: &str, start: usize, detail: bool) -> Option<(Link, usize)> {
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
    // `C:/plot.png` is a file on Windows, and only a picture may lie outside the vault.
    let picture = start.checked_sub(1).and_then(|before| bytes.get(before)) == Some(&b'!');
    if has_scheme(dest) && !(picture && on_a_drive(dest)) {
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
    let alias = value(text.get(start + 1..close)?);
    let (target, heading, alias) = if detail {
        (percent_decode(target), heading.map(str::to_string), alias.map(str::to_string))
    } else {
        (String::new(), None, None)
    };
    let link = Link { kind: LinkKind::Markdown, target, heading, alias, embed: false, range: start..end };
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

/// `C:/…` or `C:\…`: no scheme of the web has one letter.
fn on_a_drive(dest: &str) -> bool {
    matches!(dest.as_bytes(), [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic())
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

fn value(part: &str) -> Option<&str> {
    let trimmed = part.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

#[cfg(test)]
mod destination_ranges_tests {
    use super::{destination_ranges, parse};

    #[test]
    fn destination_ranges_name_the_target_and_the_heading_of_every_form() {
        for (note, target, heading) in [
            ("[[Paper.pdf#page=2|Paper.pdf]]", "Paper.pdf", Some("page=2")),
            ("äöü ![[ Paper.pdf #page=2 ]]", "Paper.pdf", Some("page=2")),
            ("| [[Paper.pdf#page=2\\|text]] |", "Paper.pdf", Some("page=2")),
            ("[[Paper.pdf\\|text]]", "Paper.pdf", None),
            ("[C# guide](Paper.pdf#page=3)", "Paper.pdf", Some("page=3")),
            ("[Paper.pdf](Paper.pdf#page=3 \"a # title\")", "Paper.pdf", Some("page=3")),
            ("ü [x](<My Paper.pdf#page=3>)", "My Paper.pdf", Some("page=3")),
            ("![x](My%20Paper.pdf)", "My%20Paper.pdf", None),
        ] {
            let links = parse(note).links;
            let ranges = links.first().and_then(|link| destination_ranges(note, link));
            let (at, hash) = ranges.unwrap_or_else(|| panic!("no ranges in {note}"));
            assert_eq!(note.get(at), Some(target), "{note}");
            assert_eq!(hash.and_then(|range| note.get(range)), heading, "{note}");
        }
    }
}
