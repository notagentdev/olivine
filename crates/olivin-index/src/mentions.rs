//! Mentions of a note's names in other notes, for the "unlinked mentions" list.
//! See `docs/contracts.md`.

use std::ops::Range;

use olivin_core::VaultPath;

use crate::search::{LineHit, MAX_LINES, Note, SearchIndex, SearchResult, line_hit_from};

impl SearchIndex {
    /// The notes other than `of` whose text holds one of `names` as whole
    /// words, without case, outside links, code and front matter, at most
    /// `limit`, sorted by path.
    ///
    /// `names` is the title of a note and its aliases. The result has the form
    /// of [`search`](SearchIndex::search): per note its first lines with the
    /// ranges of the matches, at most five per note.
    pub fn unlinked_mentions(&self, names: &[&str], of: &VaultPath, limit: usize) -> Vec<SearchResult> {
        if limit == 0 {
            return Vec::new();
        }
        let names: Vec<Vec<String>> = names
            .iter()
            .map(|name| name.split_whitespace().map(str::to_lowercase).collect())
            .filter(|words: &Vec<String>| !words.is_empty())
            .collect();
        if names.is_empty() {
            return Vec::new();
        }

        let mut ranges = Vec::new();
        let mut out = Vec::new();
        for (path, note) in &self.notes {
            if path == of || !may_hold(note, &names) {
                continue;
            }
            let (count, lines) = mentions_of(note, &names, &mut ranges);
            if lines.is_empty() {
                continue;
            }
            out.push(SearchResult { path: path.clone(), name_match: false, count, lines });
            if out.len() >= limit {
                break;
            }
        }
        out
    }
}

/// Whether any name's first word occurs in `note` at all, which is what a
/// mention needs; the narrowing `search` does.
/// Whether any name's first word occurs in `note` at all, which is what a
/// mention needs; the narrowing `search` does.
fn may_hold(note: &Note, names: &[Vec<String>]) -> bool {
    names.iter().filter_map(|words| words.first()).any(|word| note.lower.contains(word.as_str()))
}

/// The total count of the names in `note` and its first lines that hold them.
/// `ranges` is the buffer of the matches of one line, reused across notes.
fn mentions_of(note: &Note, names: &[Vec<String>], ranges: &mut Vec<Range<usize>>) -> (u32, Vec<LineHit>) {
    let front_matter = front_matter_lines(&note.text);
    let mut count = 0u32;
    let mut lines = Vec::new();
    let mut offset = 0;
    let mut fence: Option<&str> = None;
    for (number, raw) in note.text.split('\n').enumerate() {
        let start = offset;
        offset += raw.len() + 1;
        let Some(lower) = note.lower.get(start..start + raw.len()) else {
            continue;
        };
        // A line break is `\n`, and `\r\n` on Windows; neither belongs to the text.
        let text = raw.strip_suffix('\r').unwrap_or(raw);
        let lower = lower.get(..text.len()).unwrap_or(lower);
        let trimmed = text.trim();
        if number < front_matter {
            continue;
        }
        if let Some(marker) = fence {
            if trimmed.starts_with(marker) {
                fence = None;
            }
            continue;
        }
        if let Some(marker) = fence_marker(trimmed) {
            fence = Some(marker);
            continue;
        }

        find_ranges(lower, names, ranges);
        if ranges.is_empty() {
            continue;
        }
        count = count.saturating_add(u32::try_from(ranges.len()).unwrap_or(u32::MAX));
        if lines.len() < MAX_LINES
            && let Some(hit) =
                line_hit_from(u32::try_from(number).unwrap_or(u32::MAX), start, text, lower, std::mem::take(ranges))
        {
            lines.push(hit);
        }
        ranges.clear();
    }
    (count, lines)
}

/// How many lines of the leading front matter a note has, none without one.
fn front_matter_lines(text: &str) -> usize {
    let mut lines = text.split('\n');
    if lines.next().is_none_or(|first| first.trim() != "---") {
        return 0;
    }
    for (index, line) in lines.enumerate() {
        if line.trim() == "---" {
            return index + 2;
        }
    }
    0
}

/// The marker a line opens a fenced code block with, if it does.
fn fence_marker(trimmed: &str) -> Option<&'static str> {
    ["```", "~~~"].into_iter().find(|marker| trimmed.starts_with(*marker))
}

/// The whole-word occurrences of the names in a lower-cased line, outside
/// links and code, in `out` sorted and without overlaps.
fn find_ranges(lower: &str, names: &[Vec<String>], out: &mut Vec<Range<usize>>) {
    out.clear();
    // A mention needs the first word of a name; most lines do not hold it.
    if !names.iter().filter_map(|words| words.first()).any(|word| lower.contains(word.as_str())) {
        return;
    }
    if lower.contains(['[', '`']) {
        let blocked = blocked_mask(lower);
        let mut start: Option<usize> = None;
        for (at, is_blocked) in blocked.iter().enumerate() {
            match (is_blocked, start) {
                (true, Some(from)) => {
                    push_occurrences(lower.get(from..at).unwrap_or_default(), from, names, out);
                    start = None;
                }
                (false, None) => start = Some(at),
                _ => {}
            }
        }
        if let Some(from) = start {
            push_occurrences(lower.get(from..).unwrap_or_default(), from, names, out);
        }
    } else {
        push_occurrences(lower, 0, names, out);
    }
    out.sort_by_key(|range| (range.start, range.end));
    out.dedup();
    // Two names can overlap; a mention counts once.
    let mut end = 0;
    out.retain(|range| {
        let keep = range.start >= end;
        if keep {
            end = range.end;
        }
        keep
    });
}

/// Appends the occurrences of `words` in `text`, which starts at `offset` of
/// the line, as whole words with spaces between them.
fn push_occurrences(text: &str, offset: usize, names: &[Vec<String>], out: &mut Vec<Range<usize>>) {
    for words in names {
        let Some(first) = words.first() else {
            continue;
        };
        for (start, _) in text.match_indices(first.as_str()) {
            let Some(end) = words_end(text, start, words) else {
                continue;
            };
            if whole_word(text, start, end) {
                out.push((start + offset)..(end + offset));
            }
        }
    }
}

/// Where the words of a name end when they start at `start`, with a run of
/// spaces between two of them.
fn words_end(text: &str, start: usize, words: &[String]) -> Option<usize> {
    let mut at = start;
    for (index, word) in words.iter().enumerate() {
        if index > 0 {
            let rest = text.get(at..)?;
            let spaces = rest.len() - rest.trim_start_matches([' ', '\t']).len();
            if spaces == 0 {
                return None;
            }
            at += spaces;
        }
        if !text.get(at..)?.starts_with(word.as_str()) {
            return None;
        }
        at += word.len();
    }
    Some(at)
}

/// Whether `start..end` stands on its own: no letter, digit or `_` beside it.
fn whole_word(text: &str, start: usize, end: usize) -> bool {
    let before = text.get(..start).and_then(|head| head.chars().next_back());
    let after = text.get(end..).and_then(|tail| tail.chars().next());
    !before.is_some_and(word_char) && !after.is_some_and(word_char)
}

fn word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// Which bytes of a line are inside a link or code, where a mention cannot be.
fn blocked_mask(line: &str) -> Vec<bool> {
    let mut mask = vec![false; line.len()];
    let mut at = 0;
    while let Some(rest) = line.get(at..) {
        // The next position that can open a span: `[[`, a backtick, or a
        // Markdown link's `](`.
        let mut next: Option<(usize, u8)> = None;
        for (kind, found) in [(0u8, rest.find("[[")), (1, rest.find('`')), (2, rest.find("]("))] {
            if let Some(found) = found
                && next.is_none_or(|(best, _)| found < best)
            {
                next = Some((found, kind));
            }
        }
        let Some((found, kind)) = next else {
            break;
        };
        at += found;
        let (start, end) = match kind {
            0 => {
                (at, line.get(at + 2..).and_then(|tail| tail.find("]]")).map_or(line.len(), |close| at + 2 + close + 2))
            }
            1 => (at, code_end(line, at)),
            _ => {
                // A Markdown link starts at the `[` before the `](`.
                let start = line.get(..at).and_then(|head| head.rfind('[')).unwrap_or(at);
                let end =
                    line.get(at + 2..).and_then(|tail| tail.find(')')).map_or(line.len(), |paren| at + 2 + paren + 1);
                (start, end)
            }
        };
        if let Some(span) = mask.get_mut(start..end.min(line.len())) {
            span.fill(true);
        }
        at = if end > at { end } else { at + 1 };
    }
    mask
}

/// The end of the inline code span that starts with the backtick run at `at`,
/// or the end of the run when the span is never closed.
fn code_end(line: &str, at: usize) -> usize {
    let Some(rest) = line.get(at..) else {
        return at;
    };
    let run = rest.len() - rest.trim_start_matches('`').len();
    let open_end = at + run;
    let mut search = open_end;
    while let Some(tail) = line.get(search..) {
        let Some(found) = tail.find('`') else {
            break;
        };
        let close = search + found;
        let after = line.get(close..).unwrap_or_default();
        let close_run = after.len() - after.trim_start_matches('`').len();
        if close_run == run {
            return close + close_run;
        }
        search = close + close_run;
    }
    open_end
}
