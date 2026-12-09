//! Blocks and their source ranges in a Markdown note.

use std::ops::Range;

use olivin_core::Edit;

use crate::syntax::continues_text;
use crate::{Line, LineKind, Prefix, SpanKind, Syntax, syntax};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Heading(u8),
    Paragraph,
    ListItem,
    Quote,
    Callout,
    Code,
    Table,
    Math,
    Rule,
    FrontMatter,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub kind: BlockKind,
    pub own: Range<usize>,
    pub whole: Range<usize>,
    pub parent: Option<usize>,
    pub id: Option<String>,
}

pub fn blocks(text: &str) -> Vec<Block> {
    blocks_of(text, &syntax(text))
}

fn end(text: &str, line: &Line) -> usize {
    let rest = text.get(line.range.end..).unwrap_or_default();
    line.range.end
        + if rest.starts_with("\r\n") {
            2
        } else if rest.starts_with('\n') {
            1
        } else {
            0
        }
}

fn line_id(text: &str, syntax: &Syntax, line: &Line) -> Option<String> {
    syntax.spans.get(line.spans.clone())?.iter().find_map(|span| {
        if span.kind != SpanKind::BlockId || !text.get(span.range.end..line.range.end)?.trim().is_empty() {
            return None;
        }
        let id = text.get(span.range.clone())?.strip_prefix('^')?;
        (!id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')).then(|| id.to_owned())
    })
}

fn push(out: &mut Vec<Block>, kind: BlockKind, range: Range<usize>, parent: Option<usize>) -> usize {
    let index = out.len();
    out.push(Block { kind, own: range.clone(), whole: range, parent, id: None });
    index
}

/// Construct blocks from syntax already read for `text`.
pub fn blocks_of(text: &str, syntax: &Syntax) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut headings: Vec<usize> = Vec::new();
    let mut items: Vec<usize> = Vec::new();
    let mut active: Option<usize> = None;
    let mut blank = false;
    let mut in_fence = false;
    for (line_index, line) in syntax.lines.iter().enumerate() {
        if line.kind == LineKind::Blank {
            blank = true;
            active = None;
            continue;
        }
        if line.kind == LineKind::Fence {
            if !in_fence && active.and_then(|i| out.get(i)).is_some_and(|block| block.kind == BlockKind::Code) {
                active = None;
            }
            in_fence = !in_fence;
        }
        let finish = end(text, line);
        let id = line_id(text, syntax, line);
        let raw = text.get(line.range.clone()).unwrap_or_default();
        if blank && id.as_deref().is_some_and(|id| raw.trim().strip_prefix('^') == Some(id)) {
            if let Some(last) = out.last_mut() {
                last.id = id;
                last.whole.end = finish;
            }
            for index in headings.iter().chain(&items) {
                if let Some(parent) = out.get_mut(*index) {
                    parent.whole.end = finish;
                }
            }
            blank = false;
            continue;
        }
        if matches!(line.kind, LineKind::HeadingUnderline(_))
            && let Some(index) = headings.last().copied()
            && let Some(block) = out.get_mut(index)
        {
            block.own.end = finish;
            for index in &headings {
                if let Some(block) = out.get_mut(*index) {
                    block.whole.end = finish;
                }
            }
            blank = false;
            continue;
        }
        let item_prefixes: Vec<_> = line
            .prefix
            .iter()
            .filter_map(|prefix| match prefix {
                Prefix::Item { marker, .. } => Some(marker),
                _ => None,
            })
            .collect();
        if let LineKind::Heading(level) = line.kind {
            while headings
                .last()
                .and_then(|i| out.get(*i))
                .is_some_and(|b| matches!(b.kind, BlockKind::Heading(n) if n >= level))
            {
                headings.pop();
            }
            items.clear();
            let index = push(&mut out, BlockKind::Heading(level), line.range.start..finish, headings.last().copied());
            headings.push(index);
            active = None;
        } else {
            items.truncate(item_prefixes.len());
            if let Some(last) = item_prefixes.iter().rposition(|marker| !marker.is_empty()) {
                for (depth, marker) in item_prefixes.iter().enumerate() {
                    if !marker.is_empty() {
                        items.truncate(depth);
                        let parent = items.last().copied().or_else(|| headings.last().copied());
                        // When markers share a line, only the innermost item owns its text.
                        let own_end = if depth == last { finish } else { line.range.start };
                        let index = push(&mut out, BlockKind::ListItem, line.range.start..own_end, parent);
                        items.push(index);
                        active = Some(index);
                    }
                }
                if let Some(block) = active.and_then(|i| out.get_mut(i)) {
                    block.id = id;
                }
            } else {
                let kind = if line.prefix.iter().any(|p| matches!(p, Prefix::Quote { callout: Some(_), .. })) {
                    BlockKind::Callout
                } else if line.prefix.iter().any(|p| matches!(p, Prefix::Quote { .. })) {
                    BlockKind::Quote
                } else {
                    match line.kind {
                        LineKind::Text => BlockKind::Paragraph,
                        LineKind::Fence | LineKind::Code => BlockKind::Code,
                        LineKind::TableHead(_) | LineKind::TableDelimiter(_) | LineKind::TableRow(_) => {
                            BlockKind::Table
                        }
                        LineKind::MathEdge | LineKind::Math => BlockKind::Math,
                        LineKind::FrontMatterEdge | LineKind::FrontMatter => BlockKind::FrontMatter,
                        LineKind::Rule => BlockKind::Rule,
                        _ => BlockKind::Other,
                    }
                };
                let continues = !blank
                    && active.and_then(|i| out.get(i)).is_some_and(|block| match block.kind {
                        BlockKind::ListItem | BlockKind::Paragraph => {
                            line_index.checked_sub(1).and_then(|i| syntax.lines.get(i)).is_some_and(|previous| {
                                previous.kind == LineKind::Text
                                    && continues_text(text, &previous.prefix, line.kind, &line.prefix, &line.range)
                            })
                        }
                        _ => block.kind == kind && !matches!(kind, BlockKind::Rule | BlockKind::Other),
                    });
                if continues {
                    if let Some(block) = active.and_then(|i| out.get_mut(i)) {
                        block.own.end = finish;
                        block.whole.end = finish;
                        if id.is_some() {
                            block.id = id;
                        }
                    }
                } else {
                    let parent = items.last().copied().or_else(|| headings.last().copied());
                    let index = push(&mut out, kind, line.range.start..finish, parent);
                    if let Some(block) = out.get_mut(index) {
                        block.id = id;
                    }
                    active = Some(index);
                }
            }
        }
        for index in headings.iter().chain(&items) {
            if let Some(block) = out.get_mut(*index) {
                block.whole.end = finish;
            }
        }
        blank = false;
    }
    out
}

pub fn block_at(blocks: &[Block], offset: usize) -> Option<usize> {
    blocks.iter().rposition(|b| b.whole.start <= offset && offset < b.whole.end)
}

pub fn block_by_id(blocks: &[Block], id: &str) -> Option<usize> {
    blocks.iter().position(|b| b.id.as_deref().is_some_and(|value| value.eq_ignore_ascii_case(id)))
}

fn plain(text: &str, parsed: &Syntax, range: Range<usize>) -> String {
    let index = parsed.lines.partition_point(|line| line.range.start < range.start);
    let Some(line) = parsed.lines.get(index).filter(|line| line.range.start == range.start) else {
        return String::new();
    };
    let Some(source) = text.get(line.range.clone()) else { return String::new() };
    let start = line
        .prefix
        .iter()
        .map(|p| match p {
            Prefix::Item { marker, task, .. } => task.as_ref().map_or(marker.end, |task| task.range.end),
            Prefix::Quote { marker, .. } | Prefix::Footnote { marker } => marker.end,
        })
        .max()
        .unwrap_or(line.range.start);
    let mut result = String::new();
    for (relative, ch) in source.char_indices() {
        let offset = line.range.start + relative;
        if offset < start || offset >= line.range.end {
            continue;
        }
        let spans = parsed.spans.get(line.spans.clone()).unwrap_or_default();
        if spans
            .iter()
            .any(|span| matches!(span.kind, SpanKind::Markup | SpanKind::BlockId) && span.range.contains(&offset))
        {
            continue;
        }
        if let Some(span) =
            spans.iter().find(|span| matches!(span.kind, SpanKind::Shown(_)) && span.range.contains(&offset))
        {
            if span.range.start == offset
                && let SpanKind::Shown(shown) = &span.kind
            {
                result.push_str(shown);
            }
            continue;
        }
        result.push(ch);
    }
    result.trim().to_owned()
}

fn normalized(s: &str) -> String {
    s.replace("%%", "").replace("[[", "").replace("]]", "").replace(['#', '|', '^', ':'], "").trim().to_lowercase()
}

pub fn section(text: &str, blocks: &[Block], heading: &str) -> Option<usize> {
    section_of(text, &syntax(text), blocks, heading)
}

pub fn section_of(text: &str, parsed: &Syntax, blocks: &[Block], heading: &str) -> Option<usize> {
    let mut scope = 0..text.len();
    let mut found = None;
    for part in heading.split('#') {
        let index = blocks
            .iter()
            .enumerate()
            .find(|(_, block)| {
                matches!(block.kind, BlockKind::Heading(_))
                    && block.own.start >= scope.start
                    && block.own.start < scope.end
                    && normalized(&plain(text, parsed, block.own.clone())) == normalized(part)
            })
            .map(|(i, _)| i)?;
        let block = blocks.get(index)?;
        scope = block.own.end..block.whole.end;
        found = Some(index);
    }
    found
}

pub fn crumbs(text: &str, blocks: &[Block], index: usize) -> Vec<String> {
    crumbs_of(text, &syntax(text), blocks, index)
}

pub fn crumbs_of(text: &str, parsed: &Syntax, blocks: &[Block], index: usize) -> Vec<String> {
    let mut result = Vec::new();
    let mut next = blocks.get(index).and_then(|b| b.parent);
    while let Some(index) = next {
        let Some(block) = blocks.get(index) else { break };
        result.push(plain(text, parsed, block.own.clone()));
        next = block.parent.filter(|parent| *parent < index);
    }
    result.reverse();
    result
}

pub fn id_edit(text: &str, block: &Block, id: &str) -> Edit {
    if block.id.is_some()
        || block.own.is_empty()
        || matches!(block.kind, BlockKind::FrontMatter | BlockKind::Rule | BlockKind::Heading(_) | BlockKind::Other)
    {
        return Edit { range: 0..0, text: String::new() };
    }
    let range = if matches!(
        block.kind,
        BlockKind::Quote | BlockKind::Callout | BlockKind::Code | BlockKind::Table | BlockKind::Math
    ) {
        &block.whole
    } else {
        &block.own
    };
    let source = text.get(range.clone()).unwrap_or_default();
    let end = range.start + source.trim_end_matches(['\r', '\n']).len();
    let newline = if source.contains("\r\n") { "\r\n" } else { "\n" };
    let inserted = if matches!(
        block.kind,
        BlockKind::Quote | BlockKind::Callout | BlockKind::Code | BlockKind::Table | BlockKind::Math
    ) {
        format!("{newline}{newline}^{id}")
    } else {
        format!(" ^{id}")
    };
    Edit { range: end..end, text: inserted }
}
