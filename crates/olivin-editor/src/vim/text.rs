//! Text helpers of the Vim keys: lines, words, sentences, pairs and text objects, on byte offsets of the source.

use std::ops::Range;

use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

use super::Motion;

/// The source as the motions see it: what is folded or hidden is passed.
pub(super) struct Text<'a> {
    pub(super) source: &'a str,
    pub(super) first: usize,
    pub(super) hidden: &'a [Range<usize>],
}

impl Text<'_> {
    pub(super) fn visible(&self, at: usize, forward: bool) -> usize {
        let at = at.max(self.first);
        let i = self.hidden.partition_point(|range| range.end <= at);
        if let Some(range) = self.hidden.get(i).filter(|range| range.contains(&at)) {
            if forward && range.end <= last_line(self.source) {
                range.end
            } else {
                prev(self.source, range.start).max(self.first)
            }
        } else {
            at
        }
    }

    pub(super) fn normal(&self, at: usize) -> usize {
        let on_line = normal_on_line(self.source, at.min(self.source.len()));
        let visible = self.visible(on_line, true);
        normal_on_line(self.source, visible).max(self.first)
    }

    pub(super) fn line_steps(&self, mut row: usize, count: usize, down: bool) -> usize {
        let source = self.source;
        let last = last_line(source);
        for _ in 0..count {
            let to = if down { after_line(source, row) } else { prev(source, row) };
            let to = line_start(source, self.visible(to.min(last), down));
            if to == row {
                break;
            }
            row = to;
        }
        row
    }

    fn step(&self, from: usize, forward: bool) -> usize {
        let raw = if forward { next(self.source, from) } else { prev(self.source, from) };
        let visible = self.visible(raw, forward);
        // A terminal fold has no visible row after it. Word scans still need to reach EOF.
        if forward && visible <= from { self.source.len() } else { visible }
    }

    /// `w b e W B E`; `big` takes runs of non-blanks as words.
    pub(super) fn word(
        &self,
        mut at: usize,
        motion: Motion,
        count: usize,
        operator: bool,
        inclusive: bool,
        big: bool,
    ) -> usize {
        let source = self.source;
        let kind_at = |at| kind(source, at, big);
        for index in 0..count {
            let before = at;
            match motion {
                Motion::Back => {
                    at = self.step(at, false);
                    while kind_at(at) == Kind::Space && at > self.first {
                        at = self.step(at, false);
                    }
                    let current = kind_at(at);
                    if current != Kind::Empty {
                        while at > self.first {
                            let prev = self.step(at, false);
                            if kind_at(prev) != current {
                                break;
                            }
                            at = prev;
                        }
                    }
                }
                Motion::EndWord | Motion::Word if inclusive => {
                    // cw on nonblank text includes the current word's end, even
                    // when already standing on its last character.
                    if !matches!(motion, Motion::Word) || index != 0 {
                        at = self.step(at, true);
                    }
                    while at < source.len() && matches!(kind_at(at), Kind::Space | Kind::Empty) {
                        at = self.step(at, true);
                    }
                    if at == source.len() {
                        return self.normal(at);
                    }
                    let current = kind_at(at);
                    while at < source.len() {
                        let next = self.step(at, true);
                        if kind_at(next) != current {
                            break;
                        }
                        at = next;
                    }
                }
                Motion::Word => {
                    let current = kind_at(at);
                    if current == Kind::Empty {
                        at = self.step(at, true);
                    } else if current != Kind::Space {
                        while at < source.len() && kind_at(at) == current {
                            at = self.step(at, true);
                        }
                    }
                    while at < source.len() && kind_at(at) == Kind::Space {
                        at = self.step(at, true);
                    }
                    if operator && index == count - 1 && current != Kind::Empty && at > line_end(source, before) {
                        return line_end(source, before);
                    }
                }
                _ => {}
            }
            if at == before {
                break;
            }
        }
        at
    }

    /// `ge gE`: back to the end of a word.
    pub(super) fn back_end(&self, mut at: usize, count: usize, big: bool) -> usize {
        let source = self.source;
        for _ in 0..count {
            let start = kind(source, at, big);
            // Leave the word the caret stands in.
            while at > self.first && kind(source, at, big) == start && start != Kind::Empty {
                at = self.step(at, false);
            }
            if at == self.first && kind(source, at, big) == start {
                break;
            }
            while at > self.first && kind(source, at, big) == Kind::Space {
                at = self.step(at, false);
            }
        }
        at
    }

    pub(super) fn paragraph(&self, from: usize, count: usize, down: bool) -> usize {
        let source = self.source;
        let mut row = line_start(source, from);
        for _ in 0..count {
            let mut in_text = row < line_end(source, row);
            loop {
                let next = self.line_steps(row, 1, down);
                if row == next {
                    return if down { line_end(source, row) } else { row };
                }
                row = next;
                let line = source.get(row..line_end(source, row)).unwrap_or_default();
                if line.is_empty() {
                    if in_text {
                        break;
                    }
                } else if line.starts_with('\u{c}') || paragraph_macro(line) {
                    break;
                } else {
                    in_text = true;
                }
            }
        }
        row
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    Space,
    Empty,
    /// A word character; the number is its script class, as Vim tells kanji from kana.
    Word(u32),
    Punctuation,
    End,
}

pub(super) fn kind(source: &str, at: usize, big: bool) -> Kind {
    match source.get(at..).and_then(|tail| tail.chars().next()) {
        None => Kind::End,
        Some('\n' | '\r') if at == line_start(source, at) => Kind::Empty,
        Some(c) if c.is_whitespace() => Kind::Space,
        Some(_) if big => Kind::Word(0),
        Some(c) => class(c),
    }
}

fn class(c: char) -> Kind {
    match u32::from(c) {
        0x3000..=0x303f | 0xff01..=0xff0f => Kind::Punctuation,
        0x3040..=0x309f => Kind::Word(0x3040),
        0x30a0..=0x30ff => Kind::Word(0x30a0),
        0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff => Kind::Word(0x4e00),
        0xac00..=0xd7a3 => Kind::Word(0xac00),
        _ if c.is_alphanumeric() || c == '_' => Kind::Word(2),
        _ => Kind::Punctuation,
    }
}

/// A keyword character of Vim (`iskeyword`): letters, digits and `_`.
pub(super) fn keyword(c: char) -> bool {
    matches!(class(c), Kind::Word(_))
}

pub(super) fn paragraph_macro(line: &str) -> bool {
    matches!(line.split_whitespace().next(), Some(".IP" | ".LP" | ".PP" | ".QP" | ".TP" | ".P" | ".LI" | ".p" | ".bp"))
}

pub(super) fn normal_on_line(source: &str, at: usize) -> usize {
    let at = if at == source.len() && source.ends_with('\n') { prev(source, at) } else { at };
    if at == line_end(source, at) && at > line_start(source, at) { prev(source, at) } else { at }
}

pub(super) fn line_start(source: &str, at: usize) -> usize {
    source.get(..at).and_then(|prefix| prefix.rfind('\n')).map_or(0, |at| at + 1)
}

pub(super) fn line_end(source: &str, at: usize) -> usize {
    let ending = source.get(at..).and_then(|tail| tail.find('\n')).map_or(source.len(), |index| at + index);
    source.get(..ending).and_then(|prefix| prefix.strip_suffix('\r')).map_or(ending, str::len)
}

pub(super) fn after_line(source: &str, at: usize) -> usize {
    source.get(at..).and_then(|tail| tail.find('\n')).map_or(source.len(), |index| at + index + 1)
}

pub(super) fn last_line(source: &str) -> usize {
    line_start(source, source.strip_suffix('\n').unwrap_or(source).len())
}

/// How many lines Vim sees: a final line break ends the last line, it starts none.
pub(super) fn line_count(source: &str) -> usize {
    source.strip_suffix('\n').unwrap_or(source).matches('\n').count() + 1
}

/// The 0-based number of the line `at` is on.
pub(super) fn line_of(source: &str, at: usize) -> usize {
    source.get(..at).map_or_else(|| line_count(source) - 1, |before| before.matches('\n').count())
}

/// The start of the 0-based line `n`, or of the last line.
pub(super) fn start_of(source: &str, n: usize) -> usize {
    if n == 0 {
        return 0;
    }
    source.match_indices('\n').nth(n - 1).map_or_else(|| last_line(source), |(at, _)| at + 1).min(last_line(source))
}

pub(super) fn first_nonblank(source: &str, start: usize, end: usize) -> usize {
    source.get(start..end).map_or(start, |line| end - line.trim_start_matches([' ', '\t']).len())
}

/// The first non-blank of the line `at` is on.
pub(super) fn line_first(source: &str, at: usize) -> usize {
    let start = line_start(source, at);
    first_nonblank(source, start, line_end(source, start))
}

pub(super) fn newline(source: &str) -> &'static str {
    if source.find('\n').is_some_and(|at| source.as_bytes().get(at.wrapping_sub(1)) == Some(&b'\r')) {
        "\r\n"
    } else {
        "\n"
    }
}

pub(super) fn next(source: &str, at: usize) -> usize {
    GraphemeCursor::new(at, source.len(), true).next_boundary(source, 0).ok().flatten().unwrap_or(source.len())
}

pub(super) fn prev(source: &str, at: usize) -> usize {
    GraphemeCursor::new(at, source.len(), true).prev_boundary(source, 0).ok().flatten().unwrap_or(0)
}

pub(super) fn advance(source: &str, from: usize, limit: usize, count: usize) -> usize {
    source.get(from..limit).unwrap_or_default().grapheme_indices(true).nth(count).map_or(limit, |(at, _)| from + at)
}

pub(super) fn repeated(text: &str, count: usize) -> Option<String> {
    let mut out = String::new();
    if !text.is_empty() {
        out.try_reserve_exact(text.len().checked_mul(count)?).ok()?;
        for _ in 0..count {
            out.push_str(text);
        }
    }
    Some(out)
}

/// The width of the indent of a line, with tabs to `tabstop`.
pub(super) fn indent_width(line: &str, tabstop: usize) -> usize {
    let mut width = 0;
    for c in line.chars() {
        match c {
            ' ' => width += 1,
            '\t' => width += tabstop.max(1) - width % tabstop.max(1),
            _ => break,
        }
    }
    width
}

/// An indent of `width` columns: tabs first when `tabs`, then spaces.
pub(super) fn indent_text(width: usize, tabstop: usize, tabs: bool) -> String {
    let tabstop = tabstop.max(1);
    if tabs { "\t".repeat(width / tabstop) + &" ".repeat(width % tabstop) } else { " ".repeat(width) }
}

fn blank_line(source: &str, start: usize) -> bool {
    source.get(start..line_end(source, start)).is_some_and(|line| line.trim().is_empty())
}

/// Where the sentences start, in order; an empty line is a sentence of its own.
pub(super) fn sentence_starts(source: &str) -> Vec<usize> {
    let mut starts = vec![0];
    let mut row = 0;
    let mut previous_empty = false;
    loop {
        let end = line_end(source, row);
        let line = source.get(row..end).unwrap_or_default();
        if line.trim().is_empty() {
            if !previous_empty || line.is_empty() {
                starts.push(row);
            }
            previous_empty = true;
        } else {
            if previous_empty {
                starts.push(first_nonblank(source, row, end));
            }
            previous_empty = false;
            let mut chars = line.char_indices().peekable();
            while let Some((i, c)) = chars.next() {
                if !matches!(c, '.' | '!' | '?') {
                    continue;
                }
                while chars.peek().is_some_and(|(_, c)| matches!(c, ')' | ']' | '"' | '\'')) {
                    chars.next();
                }
                match chars.peek() {
                    Some((_, ' ' | '\t')) => {
                        while chars.peek().is_some_and(|(_, c)| matches!(c, ' ' | '\t')) {
                            chars.next();
                        }
                        if let Some((j, _)) = chars.peek() {
                            starts.push(row + j);
                        }
                    }
                    None if i + c.len_utf8() <= line.len() => {
                        let next = after_line(source, row);
                        if next < source.len() && !blank_line(source, next) {
                            starts.push(line_first(source, next));
                        }
                    }
                    _ => {}
                }
            }
        }
        let next = after_line(source, row);
        if next >= source.len() || next == row {
            break;
        }
        row = next;
    }
    starts.sort_unstable();
    starts.dedup();
    starts
}

/// `(` and `)`.
pub(super) fn sentence(source: &str, at: usize, count: usize, forward: bool) -> usize {
    let starts = sentence_starts(source);
    let mut at = at;
    for _ in 0..count {
        at = if forward {
            starts.iter().copied().find(|start| *start > at).unwrap_or(source.len())
        } else {
            starts.iter().rev().copied().find(|start| *start < at).unwrap_or(0)
        };
    }
    at
}

/// The bracket `%` jumps to from the first bracket at or after `at` on its line.
pub(super) fn matching(source: &str, at: usize) -> Option<usize> {
    let end = line_end(source, at);
    let (from, c) = source.get(at..end)?.char_indices().find(|(_, c)| "(){}[]".contains(*c))?;
    let from = at + from;
    let (open, close, forward) = match c {
        '(' => ('(', ')', true),
        ')' => ('(', ')', false),
        '{' => ('{', '}', true),
        '}' => ('{', '}', false),
        '[' => ('[', ']', true),
        _ => ('[', ']', false),
    };
    if forward { close_of(source, from, open, close) } else { open_of(source, from, open, close, 1) }
}

/// The close that matches the open at `at`.
fn close_of(source: &str, at: usize, open: char, close: char) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in source.get(at..)?.char_indices() {
        if escaped(source, at + i) {
            continue;
        }
        if c == open {
            depth += 1;
        } else if c == close {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                return Some(at + i);
            }
        }
    }
    None
}

/// The `count`th unclosed open before `at`, a close at `at` belonging to its own open.
fn open_of(source: &str, at: usize, open: char, close: char, count: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut found = 0;
    let before = source.get(..next(source, at).min(source.len()))?;
    for (i, c) in before.char_indices().rev() {
        if escaped(source, i) {
            continue;
        }
        if c == close && i != at {
            depth += 1;
        } else if c == open {
            if depth == 0 {
                found += 1;
                if found == count {
                    return Some(i);
                }
            } else {
                depth -= 1;
            }
        }
    }
    None
}

fn escaped(source: &str, at: usize) -> bool {
    source.get(..at).is_some_and(|before| (before.len() - before.trim_end_matches('\\').len()) % 2 == 1)
}

/// A text object.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Object {
    Word,
    BigWord,
    Sentence,
    Paragraph,
    Block(char, char),
    Quote(char),
    Tag,
}

/// The range an object covers around `at`, and whether it is whole lines. `around` is the "a" form.
pub(super) fn object(
    source: &str,
    at: usize,
    object: Object,
    around: bool,
    count: usize,
) -> Option<(Range<usize>, bool)> {
    let count = count.max(1);
    match object {
        Object::Word | Object::BigWord => {
            Some((word_object(source, at, around, count, object == Object::BigWord)?, false))
        }
        Object::Sentence => Some((sentence_object(source, at, around, count), false)),
        Object::Paragraph => Some((paragraph_object(source, at, around, count)?, true)),
        Object::Block(open, close) => block_object(source, at, open, close, around, count),
        Object::Quote(quote) => Some((quote_object(source, at, quote, around, count)?, false)),
        Object::Tag => Some((tag_object(source, at, around, count)?, false)),
    }
}

fn word_object(source: &str, at: usize, around: bool, count: usize, big: bool) -> Option<Range<usize>> {
    let start_line = line_start(source, at);
    let end_line = line_end(source, at);
    if start_line == end_line {
        return Some(start_line..after_line(source, start_line).min(source.len()));
    }
    let class = |at: usize| match kind(source, at, big) {
        Kind::Space => Kind::Space,
        Kind::Empty | Kind::End => Kind::End,
        other => other,
    };
    let run_end = |from: usize| {
        let c = class(from);
        let mut to = from;
        while to < line_end(source, from) && class(to) == c {
            to = next(source, to);
        }
        to
    };
    let mut start = at;
    let c = class(at);
    while start > start_line && class(prev(source, start)) == c {
        start = prev(source, start);
    }
    let on_space = c == Kind::Space;
    let mut end = at;
    for index in 0..count {
        if end >= line_end(source, end) {
            // A count goes on over the line break, which counts as white space.
            if end >= source.len() {
                break;
            }
            end = after_line(source, end);
            if index + 1 == count && !around {
                break;
            }
            continue;
        }
        end = run_end(end);
        if around {
            if on_space && index == 0 || class(end) == Kind::Space && !on_space {
                end = run_end(end);
            }
            if on_space
                && index == 0
                && class(end) != Kind::Space
                && class(end) != Kind::End
                && end < line_end(source, end)
            {
                end = run_end(end);
            }
        }
    }
    if around && !on_space {
        let trailing = source.get(..end).is_some_and(|before| before.ends_with([' ', '\t']));
        if !trailing {
            while start > start_line && class(prev(source, start)) == Kind::Space {
                start = prev(source, start);
            }
        }
    }
    Some(start..end)
}

fn sentence_object(source: &str, at: usize, around: bool, count: usize) -> Range<usize> {
    let starts = sentence_starts(source);
    let index = starts.iter().rposition(|start| *start <= at).unwrap_or(0);
    let start = starts.get(index).copied().unwrap_or(0);
    let unit_end = |i: usize| starts.get(i + 1).copied().unwrap_or(source.len());
    let body_end = |i: usize| {
        let s = starts.get(i).copied().unwrap_or(0);
        let e = unit_end(i);
        s + source.get(s..e).unwrap_or_default().trim_end().len()
    };
    let on_white = at >= body_end(index) && body_end(index) < unit_end(index);
    if around {
        let last = index + count - 1;
        let end = unit_end(last);
        let mut from = if on_white { body_end(index) } else { start };
        if !on_white && body_end(last) == end {
            from = start - source.get(..start).unwrap_or_default().len()
                + source.get(..start).unwrap_or_default().trim_end_matches([' ', '\t']).len();
        }
        let end = if on_white { body_end(last + 1).max(end) } else { end };
        return from..end.min(source.len());
    }
    // The inner form counts the white space between sentences as one more.
    let mut pieces = Vec::new();
    for i in index..starts.len().max(index + 1) {
        let s = starts.get(i).copied().unwrap_or(0);
        pieces.push(s..body_end(i));
        if body_end(i) < unit_end(i) {
            pieces.push(body_end(i)..unit_end(i));
        }
    }
    let first = pieces.iter().position(|piece| piece.contains(&at) || piece.start == at).unwrap_or(0);
    let from = pieces.get(first).map_or(at, |piece| piece.start);
    let to = pieces.get(first + count - 1).or(pieces.last()).map_or(at, |piece| piece.end);
    from..to
}

fn paragraph_object(source: &str, at: usize, around: bool, count: usize) -> Option<Range<usize>> {
    let run = |start: usize| {
        let blank = blank_line(source, start);
        let mut end = start;
        while end < source.len() && blank_line(source, end) == blank {
            end = after_line(source, end);
        }
        (end, blank)
    };
    let mut start = line_start(source, at);
    let blank = blank_line(source, start);
    while start > 0 && blank_line(source, line_start(source, start - 1)) == blank {
        start = line_start(source, start - 1);
    }
    let mut end = start;
    for index in 0..count {
        if end >= source.len() {
            return (index > 0).then_some(start..end);
        }
        let (to, was_blank) = run(end);
        end = to;
        if around && end < source.len() && (index == 0 && blank == was_blank) {
            end = run(end).0;
        }
    }
    if around && !blank {
        let trailing = source.get(..end).is_some_and(|before| {
            let last = line_start(source, before.len().saturating_sub(1));
            blank_line(source, last) && last >= start
        });
        if !trailing {
            while start > 0 && blank_line(source, line_start(source, start - 1)) {
                start = line_start(source, start - 1);
            }
        }
    }
    Some(start..end)
}

fn block_object(
    source: &str,
    at: usize,
    open: char,
    close: char,
    around: bool,
    count: usize,
) -> Option<(Range<usize>, bool)> {
    let start = open_of(source, at, open, close, count).or_else(|| {
        // Outside of every block: the next one.
        let from = source.get(at..)?.find(open)? + at;
        Some(from)
    })?;
    let end = close_of(source, start, open, close)?;
    if around {
        return Some((start..end + close.len_utf8(), false));
    }
    let mut inner = start + open.len_utf8()..end;
    if inner.is_empty() {
        return None;
    }
    let mut lines = false;
    if source.get(inner.clone()).is_some_and(|text| text.starts_with('\n') || text.starts_with("\r\n")) {
        inner.start = after_line(source, inner.start);
        let last = line_start(source, end);
        if source.get(last..end).is_some_and(|indent| indent.trim().is_empty()) && last >= inner.start {
            inner.end = last;
            lines = inner.start < inner.end;
        }
    }
    Some((inner, lines))
}

fn quote_object(source: &str, at: usize, quote: char, around: bool, count: usize) -> Option<Range<usize>> {
    let start = line_start(source, at);
    let line = source.get(start..line_end(source, start))?;
    let quotes: Vec<usize> = line
        .char_indices()
        .filter(|(i, c)| *c == quote && !escaped(source, start + i))
        .map(|(i, _)| start + i)
        .collect();
    let (open, close) = if let Some(index) = quotes.iter().position(|q| *q == at) {
        if index % 2 == 0 { (at, *quotes.get(index + 1)?) } else { (*quotes.get(index - 1)?, at) }
    } else {
        let before = quotes.iter().rev().find(|q| **q < at).copied();
        match before {
            Some(open) => (open, *quotes.iter().find(|q| **q > at)?),
            None => {
                let mut after = quotes.iter().filter(|q| **q > at);
                (*after.next()?, *after.next()?)
            }
        }
    };
    let width = quote.len_utf8();
    if !around {
        return Some(if count >= 2 { open..close + width } else { open + width..close });
    }
    let end = close + width;
    let line_end = start + line.len();
    let trailing = source.get(end..line_end).map_or(0, |rest| rest.len() - rest.trim_start_matches([' ', '\t']).len());
    if trailing > 0 {
        return Some(open..end + trailing);
    }
    let leading = source.get(start..open).map_or(0, |rest| rest.len() - rest.trim_end_matches([' ', '\t']).len());
    Some(open - leading..end)
}

/// The elements of the text: the range of the opening tag and of the closing one.
fn elements(source: &str) -> Vec<(Range<usize>, Range<usize>)> {
    let mut open: Vec<(String, Range<usize>)> = Vec::new();
    let mut pairs = Vec::new();
    let mut at = 0;
    while let Some(lt) = source.get(at..).and_then(|rest| rest.find('<')).map(|i| at + i) {
        let Some(gt) = source.get(lt..).and_then(|rest| rest.find('>')).map(|i| lt + i) else { break };
        let inside = source.get(lt + 1..gt).unwrap_or_default();
        at = lt + 1;
        let closing = inside.starts_with('/');
        let name: String = inside
            .trim_start_matches('/')
            .chars()
            .take_while(|c| c.is_alphanumeric() || matches!(c, '-' | ':' | '_'))
            .collect();
        if name.is_empty() || inside.ends_with('/') || name.contains('\n') {
            continue;
        }
        let name = name.to_lowercase();
        if closing {
            if let Some(index) = open.iter().rposition(|(other, _)| *other == name) {
                let (_, range) = open.swap_remove(index);
                open.truncate(index);
                pairs.push((range, lt..gt + 1));
            }
        } else {
            open.push((name, lt..gt + 1));
        }
        at = gt + 1;
    }
    pairs
}

fn tag_object(source: &str, at: usize, around: bool, count: usize) -> Option<Range<usize>> {
    let mut around_caret: Vec<_> =
        elements(source).into_iter().filter(|(open, close)| open.start <= at && at < close.end).collect();
    around_caret.sort_by_key(|(open, _)| std::cmp::Reverse(open.start));
    let (open, close) = around_caret.get(count - 1)?;
    Some(if around { open.start..close.end } else { open.end..close.start })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences_start_after_ends_and_at_paragraphs() {
        let text = "One. Two!  Three\nfour.\n\nFive (six.) Seven";
        let starts = sentence_starts(text);
        let at = |s: &str| text.find(s).unwrap();
        assert_eq!(starts, [0, at("Two"), at("Three"), at("\n\n") + 1, at("Five"), at("Seven")]);
    }

    #[test]
    fn objects_of_blocks_quotes_and_tags() {
        let text = "a (b [c] d) \"x\" <p>in <b>bold</b></p>";
        let at = |s: &str| text.find(s).unwrap();
        let get = |o, a, c| object(text, at("c]"), o, a, c).map(|(r, _)| text[r].to_owned());
        assert_eq!(get(Object::Block('[', ']'), false, 1).as_deref(), Some("c"));
        assert_eq!(get(Object::Block('(', ')'), true, 1).as_deref(), Some("(b [c] d)"));
        assert_eq!(object(text, at("x"), Object::Quote('"'), true, 1).map(|(r, _)| &text[r]), Some("\"x\" "));
        assert_eq!(object(text, at("old"), Object::Tag, false, 1).map(|(r, _)| &text[r]), Some("bold"));
        assert_eq!(object(text, at("old"), Object::Tag, true, 2).map(|(r, _)| &text[r]), Some("<p>in <b>bold</b></p>"));
        assert_eq!(matching(text, 0), Some(at(")")));
    }
}
