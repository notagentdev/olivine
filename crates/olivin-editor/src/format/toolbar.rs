//! Toolbar commands share the editor's mark, line and selection mapping rules.

use super::*;
use crate::host_toolbar::{Brush, plain};

pub(super) const UNDERLINE: Mark = Mark::Html("<u>", "</u>");
pub(super) const SUP: Mark = Mark::Html("<sup>", "</sup>");
pub(super) const SUB: Mark = Mark::Html("<sub>", "</sub>");
pub(super) const LEFT: Mark = Mark::Html("<p align=\"left\">", "</p>");
pub(super) const CENTER: Mark = Mark::Html("<center>", "</center>");
pub(super) const RIGHT: Mark = Mark::Html("<p align=\"right\">", "</p>");
pub(super) const JUSTIFY: Mark = Mark::Html("<p align=\"justify\">", "</p>");

pub(super) fn wrap(text: &str, sel: &Range<usize>, open: &str, close: &str) -> Option<Change> {
    let body = text.get(sel.clone())?;
    let edit = Edit { range: sel.clone(), text: format!("{open}{body}{close}") };
    Some(Change { edit, select: sel.start + open.len()..sel.end + open.len() })
}

pub(super) fn block(text: &str, sel: &Range<usize>, kind: &str) -> Option<Change> {
    let first = span_at(text, sel.start);
    let nl = line_break_of(text, first);
    let body = text.get(sel.clone())?;
    let before = if first.start < sel.start { nl } else { "" };
    let after = if sel.end < span_at(text, sel.end).end { nl } else { "" };
    let (open, body, close) = match kind {
        "callout" => (format!("> [!note]{nl}> "), body.replace('\n', "\n> "), String::new()),
        "table" => (
            "| ".into(),
            body.replace("\r\n", "<br>").replace('\n', "<br>"),
            format!(" |  |{nl}| --- | --- |{nl}|  |  |"),
        ),
        "---" => (format!("---{nl}"), body.to_owned(), String::new()),
        fence => (format!("{fence}{nl}"), body.to_owned(), format!("{nl}{fence}")),
    };
    let start = sel.start + before.len() + open.len();
    let edit = Edit { range: sel.clone(), text: format!("{before}{open}{body}{close}{after}") };
    Some(Change { edit, select: start..start + body.len() })
}

pub(super) fn list(text: &str, sel: &Range<usize>, cmd: Cmd) -> Option<Change> {
    on_rows(text, sel, |rows, _, splice| {
        let mut counters = std::collections::BTreeMap::new();
        for row in rows {
            let item = row.item.as_ref();
            let start = item.map_or(row.content, |item| item.marker.start);
            match cmd {
                Cmd::Cycle => match item {
                    None => splice.push(start..start, "- "),
                    Some(item) if item.task.is_none() => splice.push(start..row.content, "- [ ] "),
                    Some(_) => splice.push(start..row.content, ""),
                },
                Cmd::Indent(true) => splice.push(start..start, "\t"),
                Cmd::Indent(false) => {
                    let lead = text.get(row.span.start..start).unwrap_or_default();
                    let width = if lead.ends_with('\t') {
                        1
                    } else {
                        lead.bytes().rev().take(4).take_while(|b| *b == b' ').count()
                    };
                    splice.push(start - width..start, "");
                }
                Cmd::Renumber if item.is_some_and(|item| item.number.is_some()) => {
                    let depth = start - row.span.start;
                    counters.retain(|d, _| *d <= depth);
                    let next = counters.entry(depth).or_insert(0);
                    *next += 1;
                    let digits = text.get(start..).unwrap_or_default().bytes().take_while(u8::is_ascii_digit).count();
                    splice.push(start..start + digits, next.to_string());
                }
                _ => {}
            }
        }
    })
}

fn color_tags(font: bool) -> (&'static str, &'static str) {
    if font { ("<font color=\"", "</font>") } else { ("<mark style=\"background-color: ", "</mark>") }
}

fn painted<'a>(text: &'a str, part: &Range<usize>, font: bool) -> Option<(Range<usize>, &'a str)> {
    let (open, close) = color_tags(font);
    let inner = text.get(part.clone())?;
    let range = if inner.starts_with(open) && inner.ends_with(close) {
        let start = part.start + inner.find('>')? + 1;
        start..part.end - close.len()
    } else {
        part.clone()
    };
    let head = text.get(..range.start)?.strip_suffix("\">")?;
    let (_, color) = head.rsplit_once(open)?;
    (crate::host_toolbar::valid_color(color) && text.get(range.end..)?.starts_with(close)).then_some((range, color))
}

pub(crate) fn color_change(
    text: &str,
    sel: &Range<usize>,
    font: bool,
    color: Option<&str>,
    toggle: bool,
) -> Option<Change> {
    let (open, close) = color_tags(font);
    let mut splice = Splice::default();
    let mut first = None;
    let mut last = None;
    for span in touched(text, sel) {
        let part = span.start.max(sel.start)..span.end.min(sel.end);
        let value = text.get(part.clone())?;
        if value.trim().is_empty() {
            continue;
        }
        let old = painted(text, &part, font);
        let (body, previous) = old.unwrap_or((part, ""));
        let (mut start, mut end) = (body.start, body.end);
        if !previous.is_empty() {
            start -= open.len() + previous.len() + 2;
            end += close.len();
        }
        let new = color.filter(|c| !toggle || !c.eq_ignore_ascii_case(previous));
        splice.push(start..body.start, new.map(|c| format!("{open}{c}\">")).unwrap_or_default());
        splice.push(body.end..end, if new.is_some() { close } else { "" });
        first.get_or_insert(body.start);
        last = Some(body.end);
    }
    splice.finish(text, (first?, true), (last?, false))
}

const MARKS: [Mark; 14] = [
    UNDERLINE,
    SUP,
    SUB,
    LEFT,
    CENTER,
    RIGHT,
    JUSTIFY,
    Mark::Bold,
    Mark::Italic,
    Mark::Strike,
    Mark::Highlight,
    Mark::Code,
    Mark::Math,
    Mark::Comment,
];

pub(crate) fn sample(text: &str, sel: &Range<usize>) -> Option<Brush> {
    if sel.is_empty() {
        return None;
    }
    for font in [true, false] {
        if let Some((_, color)) = painted(text, sel, font) {
            return Some(Brush::Color(font, color.into()));
        }
    }
    if let Some(mark) = MARKS.into_iter().find(|mark| removal(text, sel, *mark).is_some()) {
        return Some(Brush::Command(Cmd::Mark(mark)));
    }
    let span = span_at(text, sel.start);
    let line = text.get(span.start..span.end)?;
    let hashes = line.bytes().take_while(|c| *c == b'#').count();
    if (1..=6).contains(&hashes) && line.get(hashes..)?.starts_with(' ') {
        return Some(Brush::Command(Cmd::Heading(hashes)));
    }
    let mut lines = text.get(..span.end)?.lines().rev().map_while(|s| s.strip_prefix('>'));
    let title = lines.find(|s| s.trim_start().starts_with("[!"))?.trim_start();
    let (kind, _) = title.split_once(']')?;
    Some(Brush::Callout(format!("{kind}]")))
}

pub(super) fn clear(text: &str, sel: &Range<usize>) -> Option<Change> {
    let mut range = if sel.is_empty() { word_at(text, sel.start)? } else { sel.clone() };
    loop {
        let mut outer = range.clone();
        for mark in MARKS {
            if let Some((left, right)) = removal(text, &range, mark)
                && left.start < range.start
            {
                outer = left.start..right.end;
                break;
            }
        }
        for font in [true, false] {
            if let Some((body, color)) = painted(text, &range, font)
                && body == range
            {
                let (open, close) = color_tags(font);
                outer = body.start - open.len() - color.len() - 2..body.end + close.len();
            }
        }
        if outer == range {
            break;
        }
        range = outer;
    }
    let value = plain(text.get(range.clone())?);
    Some(Change { select: range.start..range.start + value.len(), edit: Edit { range, text: value } })
}
