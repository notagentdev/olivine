//! A display-only subset of the HTML already identified by the Markdown syntax.

pub(crate) mod css;
mod dom;
mod page;

pub(crate) use page::{Page, Shared};

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, Bounds, Pixels, Point, ShapedLine, SharedString, Size, TextAlign, TextRun, Window, WindowTextSystem,
    WrappedLine, point, px, size,
};
use olivin_core::{Link, LinkKind};
use olivin_markdown::syntax::{Line, LineKind, Span, SpanKind, Syntax};

use crate::Mode;
use crate::bidi::{Carets, Edge, levels};
use crate::blocks::{Caret, Drawn, Own, Patch, Space, content_start, embed};
use crate::buffer::Buffer;
use crate::display::Piece;
use crate::html_block;
use crate::inline::{Face, Tone};

/// The profile of a supported pair, independent of how its spelling was cased.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Name {
    /// The `<a href>` of a link: its face is the face of a Markdown link.
    A,
    B,
    Strong,
    I,
    Em,
    U,
    S,
    Del,
    Strike,
    Mark,
    Code,
    Kbd,
    Sub,
    Sup,
    Small,
    Span,
    Font,
}

impl Name {
    pub(crate) fn read(name: &str) -> Option<Self> {
        Some(match name {
            "a" => Self::A,
            "b" => Self::B,
            "strong" => Self::Strong,
            "i" => Self::I,
            "em" => Self::Em,
            "u" => Self::U,
            "s" => Self::S,
            "del" => Self::Del,
            "strike" => Self::Strike,
            "mark" => Self::Mark,
            "code" => Self::Code,
            "kbd" => Self::Kbd,
            "sub" => Self::Sub,
            "sup" => Self::Sup,
            "small" => Self::Small,
            "span" => Self::Span,
            "font" => Self::Font,
            _ => return None,
        })
    }

    pub(crate) fn look(self, tone: Tone) -> (Face, Option<Patch>) {
        let mut face = Face::tone(tone);
        let mut patch = None;
        match self {
            Self::A => {
                face.underline = true;
                face.tone = Tone::Accent;
            }
            Self::B | Self::Strong => face.bold = true,
            Self::I | Self::Em => face.italic = true,
            Self::U => face.underline = true,
            Self::S | Self::Del | Self::Strike => face.struck = true,
            Self::Mark => patch = Some(Patch::Highlight),
            Self::Code | Self::Kbd => {
                face.mono = true;
                patch = Some(Patch::Code);
            }
            Self::Sub | Self::Sup | Self::Small => face.small = true,
            Self::Span | Self::Font => {}
        }
        (face, patch)
    }
}

enum Tag {
    Start(Name, Tone),
    End(Name),
    /// A `<br>`, `<br/>` or `<br />`: the text behind it starts a new row.
    Break,
    Image(SpanKind),
    Comment,
}

fn tag(text: &str) -> Option<Tag> {
    let body = text.strip_prefix('<')?.strip_suffix('>')?;
    if body.strip_prefix("!--").is_some_and(|comment| comment.ends_with("--")) {
        return Some(Tag::Comment);
    }
    let (end, body) = body.strip_prefix('/').map_or((false, body), |body| (true, body));
    let split = body.find(|ch: char| !ch.is_ascii_alphanumeric()).unwrap_or(body.len());
    let name = body.get(..split)?.to_ascii_lowercase();
    let rest = body.get(split..)?;
    if end {
        return rest.trim().is_empty().then(|| Name::read(&name).map(Tag::End)).flatten();
    }
    let (attrs, closed) = attributes(rest)?;
    let get = |key| attrs.iter().find(|(name, _)| name.eq_ignore_ascii_case(key)).map(|(_, value)| *value);
    if name == "img" {
        let target = get("src")?.trim();
        if target.is_empty() {
            return None;
        }
        let dimension = |key| get(key)?.trim().parse::<u32>().ok().filter(|n| *n > 0);
        return Some(Tag::Image(SpanKind::Image {
            target: target.to_owned(),
            width: dimension("width"),
            height: dimension("height"),
        }));
    }
    if name == "br" {
        return Some(Tag::Break);
    }
    if closed {
        return None;
    }
    if name == "a" {
        // An address a click may follow; any other `<a>` stays the text it is.
        let href = get("href")?.trim();
        let lower = href.to_ascii_lowercase();
        if href.is_empty() || lower.starts_with("javascript:") || lower.starts_with("data:") {
            return None;
        }
        return Some(Tag::Start(Name::A, Tone::Accent));
    }
    let name = Name::read(&name)?;
    let colour = match name {
        Name::Span => get("style").and_then(style_colour),
        Name::Font => get("color"),
        _ => None,
    };
    Some(Tag::Start(name, colour.and_then(rgb).map_or(Tone::Body, Tone::Rgb)))
}

/// The colour a `style` attribute writes, when it writes one.
pub(crate) fn style_colour(style: &str) -> Option<&str> {
    style
        .split(';')
        .filter_map(|property| property.split_once(':'))
        .rev()
        .find(|(key, _)| key.trim().eq_ignore_ascii_case("color"))
        .map(|(_, value)| value)
}

/// Restrict the fallback for raw HTML lines to a single valid tag.
pub(crate) fn attributes(mut rest: &str) -> Option<(Vec<(&str, &str)>, bool)> {
    let mut attrs = Vec::new();
    while !rest.is_empty() {
        if rest == "/" {
            return Some((attrs, true));
        }
        let tail = rest.trim_start();
        if tail.is_empty() || tail == "/" {
            return Some((attrs, tail == "/"));
        }
        if tail.len() == rest.len() {
            return None;
        }
        let end = tail
            .find(|ch: char| !(ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | ':' | '.')))
            .unwrap_or(tail.len());
        let name = tail.get(..end).filter(|name| !name.is_empty())?;
        rest = tail.get(end..)?;
        let Some(value) = rest.trim_start().strip_prefix('=') else {
            attrs.push((name, ""));
            continue;
        };
        let value = value.trim_start();
        if let Some(quote @ ('\'' | '"')) = value.chars().next() {
            let (value, tail) = value.strip_prefix(quote)?.split_once(quote)?;
            attrs.push((name, value));
            rest = tail;
        } else {
            let end = value.find(char::is_whitespace).unwrap_or(value.len());
            let value_text = value
                .get(..end)
                .filter(|value| !value.is_empty() && !value.contains(['<', '>', '"', '\'', '=', '`']))?;
            attrs.push((name, value_text));
            rest = value.get(end..)?;
        }
    }
    Some((attrs, false))
}

pub(crate) fn rgb(colour: &str) -> Option<u32> {
    let colour = colour.trim();
    if let Some(hex) = colour.strip_prefix('#') {
        if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        let value = u32::from_str_radix(hex, 16).ok()?;
        return match hex.len() {
            3 => Some(((value & 0xf00) << 8 | (value & 0x0f0) << 4 | value & 0x00f) * 17),
            6 => Some(value),
            _ => None,
        };
    }
    Some(match colour.to_ascii_lowercase().as_str() {
        "black" => 0x000000,
        "silver" => 0xc0c0c0,
        "gray" => 0x808080,
        "white" => 0xffffff,
        "maroon" => 0x800000,
        "red" => 0xff0000,
        "purple" => 0x800080,
        "fuchsia" => 0xff00ff,
        "green" => 0x008000,
        "lime" => 0x00ff00,
        "olive" => 0x808000,
        "yellow" => 0xffff00,
        "navy" => 0x000080,
        "blue" => 0x0000ff,
        "teal" => 0x008080,
        "aqua" => 0x00ffff,
        _ => return None,
    })
}

#[derive(Default)]
pub(crate) struct Cache {
    lines: HashMap<usize, Parsed>,
    /// The blocks of HTML read so far, by the index of their first line: a block
    /// is read as a whole, because a tag may span its lines.
    blocks: HashMap<usize, Rc<html_block::Block>>,
    /// Whether the `<details>` of a block is open, by the index of its first line:
    /// kept while the note is open, and not saved.
    opens: HashMap<usize, Rc<Cell<bool>>>,
    /// What the page of a block keeps, by the index of its first line: its open
    /// `<details>` and the sizes of its pictures.
    pages: HashMap<usize, Rc<Shared>>,
    open_comments: Offsets,
    close_comments: Offsets,
    #[cfg(test)]
    pub repairs: usize,
}

struct Pair {
    start: Range<usize>,
    end: Range<usize>,
    face: Face,
    patch: Option<Patch>,
}

pub(crate) struct Parsed {
    /// The index of the line, so a block of HTML finds its plan.
    index: usize,
    text: String,
    spans: Vec<Range<usize>>,
    raw: bool,
    block_comment: Option<Range<usize>>,
    pairs: Vec<Pair>,
    /// The `<br>`s of the line: the text behind each starts a new row.
    breaks: Vec<Range<usize>>,
    comments: Vec<Range<usize>>,
    images: Vec<Span>,
    /// The block of HTML the line is in, when it is one.
    block: Option<Rc<html_block::Block>>,
}

fn html_spans<'a>(syntax: &'a Syntax, line: &'a Line) -> impl Iterator<Item = &'a Span> + Clone {
    syntax.spans.get(line.spans.clone()).unwrap_or_default().iter().filter(|span| span.kind == SpanKind::Html)
}

/// Whether two cached blocks are the same block, not a reading of it that changed.
fn same(one: Option<&Rc<html_block::Block>>, other: Option<&Rc<html_block::Block>>) -> bool {
    match (one, other) {
        (Some(one), Some(other)) => Rc::ptr_eq(one, other),
        (None, None) => true,
        _ => false,
    }
}

impl Cache {
    pub(crate) fn update(&mut self, buffer: &Buffer) {
        self.open_comments.update(buffer, b"<!--");
        self.close_comments.update(buffer, b"-->");
    }

    fn comment(&self, syntax: &Syntax, line: &Line, note: &str) -> Option<Range<usize>> {
        let ends = &self.close_comments.starts;
        let nearby = ends.partition_point(|&end| end + 3 <= line.range.start);
        let before = nearby.checked_sub(1).and_then(|i| ends.get(i)).map_or(0, |end| end + 3);
        let opens = &self.open_comments.starts;
        opens
            .get(opens.partition_point(|&start| start < before)..)?
            .iter()
            .copied()
            .take_while(|&start| start < line.range.end)
            .find_map(|start| {
                let end = ends.get(ends.partition_point(|&end| end < start + 4))? + 3;
                let (index, first) = line_at(syntax, start)?;
                let raw = raw_start(syntax, index, first) && note.get(first.range.start..start)?.trim().is_empty();
                let clip = start.max(line.range.start)..end.min(line.range.end);
                if raw && line.kind == LineKind::Html {
                    return Some(clip.start - line.range.start..clip.end - line.range.start);
                }
                let split = end > first.range.end && html_spans(syntax, first).any(|span| span.range.start == start);
                let part = html_spans(syntax, line)
                    .find(|span| span.range.start >= clip.start && span.range.end <= clip.end)?;
                split.then(|| part.range.start - line.range.start..part.range.end - line.range.start)
            })
    }

    pub(crate) fn line(&mut self, syntax: &Syntax, index: usize, note: &str, text: &str) -> Option<&Parsed> {
        let line = syntax.lines.get(index)?;
        let raw = raw_start(syntax, index, line)
            && text
                .get(content_start(line) - line.range.start..)
                .is_some_and(|text| text.trim_start().starts_with('<'));
        let relative = |span: &Span| {
            span.range.start.saturating_sub(line.range.start)..span.range.end.saturating_sub(line.range.start)
        };
        let mut spans = html_spans(syntax, line).map(relative).peekable();
        let block_comment =
            (line.kind == LineKind::Html || spans.peek().is_some()).then(|| self.comment(syntax, line, note)).flatten();
        let block = self.block(syntax, index, note);
        if !raw && block_comment.is_none() && spans.peek().is_none() && block.is_none() {
            self.lines.remove(&index);
            return None;
        }
        let cached = self.lines.entry(index).or_insert_with(|| Parsed::new(index, "", Vec::new(), false, None, None));
        if cached.raw != raw
            || cached.block_comment != block_comment
            || cached.text != text
            || !cached.spans.iter().cloned().eq(spans.clone())
            || !same(cached.block.as_ref(), block.as_ref())
        {
            *cached = Parsed::new(index, text, spans.collect(), raw, block_comment, block);
            cached.read(syntax, line, note);
            #[cfg(test)]
            {
                self.repairs += 1;
            }
        }
        Some(cached)
    }

    /// The block of HTML the line at `index` is in, read again when a line of it
    /// moved or changed.
    fn block(&mut self, syntax: &Syntax, index: usize, note: &str) -> Option<Rc<html_block::Block>> {
        if syntax.lines.get(index)?.kind != LineKind::Html {
            return None;
        }
        let mut start = index;
        while let Some(above) = start.checked_sub(1).and_then(|above| syntax.lines.get(above)) {
            if above.kind != LineKind::Html {
                break;
            }
            start -= 1;
        }
        let mut end = index;
        while syntax.lines.get(end).is_some_and(|line| line.kind == LineKind::Html) {
            end += 1;
        }
        if let Some(block) = self.blocks.get(&start).filter(|block| !block.stale(syntax, note, end)) {
            return Some(block.clone());
        }
        let open = self.opens.get(&start).cloned();
        let shared = self.pages.entry(start).or_default().clone();
        let block = Rc::new(html_block::Block::read_with(syntax, note, start, open, shared)?);
        if let Some(details) = &block.details {
            self.opens.insert(start, details.open.clone());
        }
        self.blocks.insert(start, block.clone());
        Some(block)
    }
}

impl Parsed {
    fn new(
        index: usize,
        text: &str,
        spans: Vec<Range<usize>>,
        raw: bool,
        block_comment: Option<Range<usize>>,
        block: Option<Rc<html_block::Block>>,
    ) -> Self {
        Self {
            text: text.to_owned(),
            spans,
            raw,
            pairs: Vec::new(),
            breaks: Vec::new(),
            comments: block_comment.iter().cloned().collect(),
            block_comment,
            images: Vec::new(),
            block,
            index,
        }
    }

    fn read(&mut self, syntax: &Syntax, line: &Line, note: &str) {
        let mut open: HashMap<Name, Vec<(Range<usize>, Tone)>> = HashMap::new();
        // Every start is recorded in source order, so the inner colour wins.
        for (span, range) in html_spans(syntax, line).zip(&self.spans) {
            let Some(tag) = note.get(span.range.clone()).and_then(tag) else { continue };
            match tag {
                Tag::Start(name, tone) if span.range.start >= line.range.start && range.end <= self.text.len() => {
                    open.entry(name).or_default().push((range.clone(), tone));
                }
                Tag::End(name) if range.end <= self.text.len() => {
                    if let Some((start, tone)) = open.get_mut(&name).and_then(Vec::pop) {
                        let (face, patch) = name.look(tone);
                        self.pairs.push(Pair { start, end: range.clone(), face, patch });
                    }
                }
                Tag::Comment => self.comments.push(range.start..range.end.min(self.text.len())),
                Tag::Break if range.end <= self.text.len() => self.breaks.push(range.clone()),
                Tag::Image(kind) if span.range.start >= line.range.start && range.end <= self.text.len() => {
                    self.images.push(Span { range: range.clone(), kind })
                }
                _ => {}
            }
        }
        if self.raw && self.spans.is_empty() && self.block_comment.is_none() {
            let raw = self.text.get(content_start(line) - line.range.start..).unwrap_or_default();
            let trimmed = raw.trim();
            let start = self.text.len() - raw.trim_start().len();
            if let Some(Tag::Image(kind)) = tag(trimmed) {
                self.images.push(Span { range: start..start + trimmed.len(), kind });
            }
        }
        self.pairs.sort_unstable_by_key(|pair| pair.start.start);
    }

    pub(crate) fn draw(&self, drawn: &mut Drawn, line: &Line, mode: Mode, caret: &Caret<'_>, embeds: &embed::State) {
        let base = line.range.start;
        let absolute = |range: &Range<usize>| base + range.start..base + range.end;
        let hide = |range| Piece { range, shown: None };
        if crate::reading::formats(mode) {
            if let Some(block) = self.block.as_ref().filter(|block| block.drawn(mode, caret)) {
                self.draw_block(drawn, block, line);
            } else {
                for pair in &self.pairs {
                    let content = base + pair.start.end..base + pair.end.start;
                    drawn.faces.push((content.clone(), pair.face));
                    if let Some(patch) = pair.patch {
                        drawn.patches.push((content, patch));
                    }
                    if !caret.touches(&(base + pair.start.start..base + pair.end.end)) {
                        drawn.pieces.extend([hide(absolute(&pair.start)), hide(absolute(&pair.end))]);
                    }
                }
                if let Some(image) = self.image(embeds) {
                    let range = absolute(&image.range);
                    if !caret.touches(&range) {
                        drawn.pieces.push(hide(range));
                    }
                }
                // A cell of a table has one line: a break in it stays the text it is.
                let table =
                    matches!(line.kind, LineKind::TableHead(_) | LineKind::TableDelimiter(_) | LineKind::TableRow(_));
                if !table && !self.breaks.is_empty() && !caret.touches(&line.range) {
                    for range in &self.breaks {
                        drawn.pieces.push(hide(absolute(range)));
                        drawn.breaks.push(absolute(range));
                    }
                }
            }
        }
        if crate::reading::on(mode) {
            drawn.pieces.extend(self.comments.iter().map(|range| hide(absolute(range))));
        }
    }

    /// The line as its block draws it: without its tags, with a row for every
    /// `<br>`, and with the space a closed `<details>` takes.
    fn draw_block(&self, drawn: &mut Drawn, block: &html_block::Block, line: &Line) {
        // A page paints the block itself, from its first line.
        if block.folded(self.index) || block.page.is_some() {
            drawn.pieces.push(Piece { range: line.range.clone(), shown: None });
            return;
        }
        let Some(plan) = block.plan(self.index) else { return };
        drawn.pieces.extend(plan.hidden.iter().map(|range| Piece { range: range.clone(), shown: None }));
        if let Some((range, shown)) = &plan.shown {
            drawn.pieces.push(Piece { range: range.clone(), shown: Some((*shown).to_owned()) });
        }
        drawn.breaks.extend(plan.breaks.iter().cloned());
        drawn.faces.extend(plan.faces.iter().cloned());
        drawn.patches.extend(plan.patches.iter().cloned());
        drawn.align = plan.align;
        drawn.grade = plan.grade;
        if plan.rule {
            drawn.patches.push((line.range.clone(), Patch::Rule));
        }
    }

    /// Whether the line is drawn as part of a block of HTML, without its tags.
    pub(crate) fn block_drawn(&self, mode: Mode, caret: &Caret<'_>) -> bool {
        self.block.as_ref().is_some_and(|block| block.drawn(mode, caret))
    }

    /// The page the line paints: the block of HTML drawn as a browser draws it, on its first line.
    pub(crate) fn page(&self, mode: Mode, caret: &Caret<'_>) -> Option<Rc<Page>> {
        let block = self.block.as_ref().filter(|block| block.start == self.index && block.drawn(mode, caret))?;
        block.page.clone()
    }

    /// The `<details>` the line draws the triangle of, and its state.
    pub(crate) fn details(&self, mode: Mode, caret: &Caret<'_>) -> Option<Rc<html_block::Details>> {
        let block = self.block.as_ref().filter(|block| block.drawn(mode, caret))?;
        block.triangle(self.index)
    }

    pub(crate) fn own(
        &self,
        line: &Line,
        state: &mut embed::State,
        space: &Space<'_>,
        text_system: &WindowTextSystem,
    ) -> Option<(Own, bool)> {
        if space.style.single_line || !crate::reading::formats(space.mode) {
            return None;
        }
        if crate::reading::on(space.mode)
            && self.comments.iter().any(|range| {
                self.text.get(..range.start).is_some_and(|text| text.trim().is_empty())
                    && self.text.get(range.end..).is_some_and(|text| text.trim().is_empty())
            })
        {
            return Some((Own { height: px(0.), instead: true }, false));
        }
        if let Some(block) = self.block.as_ref().filter(|block| block.drawn(space.mode, &space.caret))
            && let Some(page) = &block.page
        {
            // The first line owns the whole page; the others take no room.
            let height = if block.start == self.index { page.layout(space, state, text_system) } else { px(0.) };
            return Some((Own { height, instead: true }, false));
        }
        if let Some(block) = self.block.as_ref().filter(|block| block.drawn(space.mode, &space.caret)) {
            // A line of only tags takes no room, and so does every line a closed
            // `<details>` holds. The rest keeps its text, and asks for no space.
            let empty =
                block.folded(self.index) || block.plan(self.index).is_some_and(|plan| !plan.has_text && !plan.rule);
            return Some((Own { height: px(0.), instead: empty }, false));
        }
        let image = self.image(state)?;
        let base = line.range.start;
        let range = if self.text.get(image.range.clone()).is_some_and(|tag| tag == self.text.trim()) {
            line.range.clone()
        } else {
            base + image.range.start..base + image.range.end
        };
        let image = Span { range, kind: image.kind.clone() };
        embed::own_span(line, state, space, text_system, &image).map(|own| (own, true))
    }

    fn image(&self, embeds: &embed::State) -> Option<&Span> {
        // shortcut: the embed owner places one image per line, show the rest as source until it can place several.
        self.images
            .iter()
            .find(|image| matches!(&image.kind, SpanKind::Image { target, .. } if embeds.supports_html(target)))
    }
}

#[derive(Default)]
pub(crate) struct Images(Offsets);

impl Images {
    pub(crate) fn starts(&mut self, buffer: &Buffer) -> &[usize] {
        self.0.update(buffer, b"<img");
        &self.0.starts
    }
}

/// Possible HTML markers. Advance across buffer splices without rescanning the note.
#[derive(Default)]
pub(crate) struct Offsets {
    version: u64,
    starts: Vec<usize>,
}

impl Offsets {
    pub(crate) fn starts(&mut self, buffer: &Buffer, marker: &[u8]) -> &[usize] {
        self.update(buffer, marker);
        &self.starts
    }

    fn update(&mut self, buffer: &Buffer, marker: &[u8]) {
        let version = buffer.version();
        let bytes = buffer.text().as_bytes();
        if self.version == version {
            return;
        }
        let positions = |bytes: &[u8], base: usize| {
            bytes
                .windows(marker.len())
                .enumerate()
                .filter(|(_, bytes)| bytes.eq_ignore_ascii_case(marker))
                .map(move |(at, _)| base + at)
                .collect::<Vec<_>>()
        };
        if let Some(splice) =
            buffer.last_splice.as_ref().filter(|_| self.version.wrapping_add(1) == version && self.version != 0)
        {
            let (old, inserted) = splice.change();
            let vicinity = marker.len().saturating_sub(1);
            let first = old.start.saturating_sub(vicinity);
            let new_end = old.start + inserted;
            let from = self.starts.partition_point(|start| *start < first);
            let to = self.starts.partition_point(|start| *start < old.end);
            for start in self.starts.iter_mut().skip(to) {
                *start = *start - old.end + new_end;
            }
            let changed = bytes.get(first..(new_end + vicinity).min(bytes.len())).unwrap_or_default();
            self.starts.splice(from..to, positions(changed, first));
        } else {
            self.starts = positions(bytes, 0);
        }
        self.version = version;
    }
}

pub(crate) fn line_at(syntax: &Syntax, at: usize) -> Option<(usize, &Line)> {
    let index = syntax.lines.partition_point(|line| line.range.end < at);
    Some((index, syntax.lines.get(index)?))
}

fn raw_start(syntax: &Syntax, index: usize, line: &Line) -> bool {
    // shortcut: the syntax drops raw HTML block boundaries, only interpret tags at the start of an HTML run until it exposes them.
    line.kind == LineKind::Html
        && index.checked_sub(1).and_then(|i| syntax.lines.get(i)).is_none_or(|above| above.kind != LineKind::Html)
}

/// Whether `at` is in a `<script>`, a `<style>` or a comment of its block of HTML: text that is never drawn.
fn in_dead_text(syntax: &Syntax, text: &str, index: usize, at: usize) -> bool {
    let mut first = index;
    while let Some(above) = first.checked_sub(1).and_then(|above| syntax.lines.get(above)) {
        if above.kind != LineKind::Html {
            break;
        }
        first -= 1;
    }
    let Some(start) = syntax.lines.get(first).map(|line| line.range.start) else { return false };
    let before = text.get(start..at).unwrap_or_default().to_ascii_lowercase();
    let open = |opening: &str, closing: &str| before.rfind(opening) > before.rfind(closing);
    open("<script", "</script") || open("<style", "</style") || open("<!--", "-->")
}

pub(crate) fn image_link(syntax: &Syntax, text: &str, at: usize) -> Option<(Range<usize>, String)> {
    let (index, line) = line_at(syntax, at)?;
    let range = html_spans(syntax, line)
        .find(|span| span.range.start == at)
        .map(|span| span.range.clone())
        .or_else(|| {
            let start = content_start(line);
            let raw = text.get(start..line.range.end)?;
            (raw_start(syntax, index, line) && start + raw.len() - raw.trim_start().len() == at)
                .then(|| at..at + raw.trim().len())
        })
        .or_else(|| {
            // An `<img>` anywhere in a block of HTML, which the syntax keeps no spans for.
            let tag = (line.kind == LineKind::Html && !in_dead_text(syntax, text, index, at))
                .then(|| html_block::token(text.get(at..line.range.end)?))
                .flatten()?;
            (tag.name.eq_ignore_ascii_case("img") && !tag.closing).then(|| at..at + tag.len)
        })?;
    let Tag::Image(SpanKind::Image { target, .. }) = tag(text.get(range.clone())?)? else { return None };
    Some((range, target))
}

pub(crate) fn add_links(syntax: &Syntax, text: &str, starts: &[usize], links: &mut Vec<Link>) {
    links.extend(starts.iter().filter_map(|&at| {
        let (range, target) = image_link(syntax, text, at)?;
        (!embed::is_web(&target)).then_some(Link {
            kind: LinkKind::Markdown,
            target,
            heading: None,
            alias: None,
            embed: true,
            range,
        })
    }));
    links.sort_by_key(|link| link.range.start);
    let mut seen = std::collections::HashSet::new();
    links.retain(|link| seen.insert((link.kind, link.target.clone(), link.heading.clone())));
}

/// The link an `<a href>` at byte `at` of the note is: the Markdown link
/// `[T](H)`, as a click opens it.
pub(crate) fn link_at(text: &str, at: usize) -> Option<Link> {
    let mut open: Option<(usize, usize, String)> = None;
    let mut found = None;
    each_tag(text, |offset, tag| {
        if !tag.name.eq_ignore_ascii_case("a") {
            return None;
        }
        if !tag.closing {
            open = tag.href().map(|href| (offset, offset + tag.len, href));
            return None;
        }
        let (start, content, target) = open.take()?;
        // A click on either tag opens the link, as a click on `[T](H)` does.
        if start <= at && at < offset {
            found = Some(Link {
                kind: LinkKind::Markdown,
                target,
                heading: None,
                alias: None,
                embed: false,
                range: content..offset,
            });
            return Some(());
        }
        None
    });
    found
}

/// The address of the web the `<a href>` at byte `at` of the note opens.
pub(crate) fn url_at(text: &str, at: usize) -> Option<String> {
    link_at(text, at).map(|link| link.target).filter(|target| embed::is_web(target))
}

/// Every tag of `text`, with the byte it starts at, until `visit` answers.
fn each_tag<T>(text: &str, mut visit: impl FnMut(usize, html_block::Tagged<'_>) -> Option<T>) -> Option<T> {
    let mut at = 0;
    while let Some(found) = text.get(at..).and_then(|rest| rest.find('<')) {
        let offset = at + found;
        let Some(tag) = text.get(offset..).and_then(html_block::token) else {
            at = offset + 1;
            continue;
        };
        at = offset + tag.len;
        if let Some(value) = visit(offset, tag) {
            return Some(value);
        }
    }
    None
}

#[test]
fn invalid_colours_and_empty_or_self_closing_inline_tags_have_no_style() {
    assert_eq!(rgb("#xyz"), None);
    assert_eq!(rgb("#1234"), None);
    assert!(tag("<img src=' '>").is_none());
    assert!(tag("<b/>").is_none());
}

#[test]
fn link_hit_testing_skips_malformed_text_and_earlier_anchors() {
    let source = "< <b>one</b> <a href='one'>x</a><a href='two'>y</a>";
    let at = source.find('y').unwrap();
    let link = link_at(source, at).unwrap();
    assert_eq!(link.target, "two");
    assert_eq!(link.range, at..at + 1);
    assert!(link_at(source, 0).is_none());
}

/// GPUI shapes one font size per line. Only lines with small HTML text need
/// separate shapes; they share the ordinary line height and baseline.
#[derive(Clone)]
pub(crate) enum TextLine {
    Plain(Box<WrappedLine>),
    Mixed(Mixed),
}

#[derive(Clone)]
pub(crate) struct Mixed {
    rows: Vec<Row>,
}

#[derive(Clone, Default)]
struct Row {
    start: usize,
    width: Pixels,
    parts: Vec<ShapedLine>,
}

impl Row {
    fn baseline_offset(&self) -> Pixels {
        self.parts.iter().map(|part| (part.ascent - part.descent) / 2.).fold(px(0.), Pixels::max)
    }
}

const SMALL: f32 = 0.8;

/// What a line of mixed sizes is shaped with, besides its text.
pub(crate) struct Shaping<'a> {
    pub(crate) runs: &'a [TextRun],
    /// Whether the run is drawn smaller.
    pub(crate) small: &'a [bool],
    /// The pictures of the line, where they stand and how wide they are.
    pub(crate) objects: &'a [(usize, Pixels)],
    /// Where a row starts whatever the width, one for every `<br>`.
    pub(crate) breaks: &'a [usize],
    pub(crate) font_size: Pixels,
    pub(crate) wrap: Option<Pixels>,
    pub(crate) tab_width: Option<u8>,
}

impl Mixed {
    pub(crate) fn new(text: &SharedString, shaping: &Shaping<'_>, system: &WindowTextSystem) -> Self {
        let Shaping { runs, small, objects, breaks, font_size, wrap, tab_width } = *shaping;
        // Shape a regular space in the face of each tab. Keeping it one byte
        // long preserves every source, run and wrap offset.
        let spaces = tab_width.map(|_| text.replace('\t', " "));
        let shaped_text = spaces.as_deref().unwrap_or(text);
        let shape = |text: &str, size, runs: &[TextRun]| system.shape_line(SharedString::new(text), size, runs, None);
        let mut objects = objects.iter().peekable();
        let mut breaks_at = breaks.iter().peekable();
        let mut left = px(0.);
        let mut x = px(0.);
        let mut widths = Vec::new();
        let mut start = 0;
        let mut groups = Vec::new();
        let mut runs = runs;
        for sizes in small.chunk_by(|a, b| a == b) {
            let Some((group, rest)) = runs.split_at_checked(sizes.len()) else { break };
            runs = rest;
            let end = start + group.iter().map(|run| run.len).sum::<usize>();
            let Some(slice) = shaped_text.get(start..end) else { break };
            let size = if sizes.first() == Some(&true) { font_size * SMALL } else { font_size };
            let mut line = shape(slice, size, group);
            if tab_width.is_some() || objects.peek().is_some_and(|(at, _)| *at < end) {
                *line = Arc::new(crate::math::fit_advances(&line, |index, position, space| {
                    let at = start + index;
                    let position = x + position;
                    if breaks_at.next_if(|next| **next <= at).is_some() {
                        left = position;
                    }
                    let width = crate::math::width_at(&mut objects, at).or_else(|| {
                        let columns = tab_width?;
                        (text.as_bytes().get(at) == Some(&b'\t') && space > px(0.)).then(|| {
                            let stop = f32::from(space) * f32::from(columns);
                            let offset = f32::from(position - left);
                            px(stop - offset.rem_euclid(stop))
                        })
                    })?;
                    widths.push((at, width));
                    Some(width)
                }));
            }
            x += line.width;
            groups.push((start, line, group));
            start = end;
        }
        let mut cuts = vec![0];
        if let Some(width) = wrap {
            let mut x = px(0.);
            let mut glyphs = Vec::new();
            for (start, line, _) in &groups {
                glyphs.extend(
                    line.runs
                        .iter()
                        .flat_map(|run| &run.glyphs)
                        .map(|glyph| (*start + glyph.index, x + glyph.position.x)),
                );
                x += line.width;
            }
            // Treat a cluster as one glyph when measuring line breaks.
            glyphs.sort_by_key(|(index, _)| *index);
            glyphs.dedup_by_key(|(index, _)| *index);
            glyphs.push((text.len(), x));
            let mut last = (0, px(0.));
            let mut word = last;
            let mut space = false;
            let mut starts = breaks.iter().copied().peekable();
            for (at, after) in glyphs.iter().zip(glyphs.iter().skip(1)) {
                // A row a `<br>` starts is measured from there.
                while starts.next_if(|start| *start <= at.0).is_some() {
                    last = *at;
                    word = *at;
                }
                let whitespace = text.get(at.0..).and_then(|tail| tail.chars().next()).is_some_and(char::is_whitespace);
                if space && !whitespace {
                    word = *at;
                }
                if after.1 - last.1 > width && at.0 > last.0 {
                    last = if word.0 > last.0 && after.1 - word.1 <= width { word } else { *at };
                    cuts.push(last.0);
                }
                space = whitespace;
            }
        }
        // Two `<br>`s in a row leave a blank row between them; one at the very end starts no row, as in a browser.
        cuts.extend_from_slice(breaks.strip_suffix(&[text.len()]).unwrap_or(breaks));
        cuts.sort_unstable();
        cuts.push(text.len());
        let mut groups = groups.into_iter().peekable();
        let mut rows = Vec::new();
        for range in cuts.windows(2) {
            let &[start, end] = range else { continue };
            let mut row = Row { start, ..Row::default() };
            if start == end {
                rows.push(row);
                continue;
            }
            while let Some((base, line, runs)) = groups.peek() {
                if *base >= end {
                    break;
                }
                let group_end = *base + line.len();
                let line = if start <= *base && group_end <= end {
                    line.clone()
                } else {
                    let from = start.max(*base);
                    let to = end.min(group_end);
                    let mut at = *base;
                    let runs: Vec<_> = runs
                        .iter()
                        .filter_map(|run| {
                            let begin = at;
                            at += run.len;
                            let len = at.min(to).saturating_sub(begin.max(from));
                            (len > 0).then(|| TextRun { len, ..run.clone() })
                        })
                        .collect();
                    let slice = shaped_text.get(from..to).unwrap_or_default();
                    let mut line = shape(slice, line.font_size, &runs);
                    let first = widths.partition_point(|(at, _)| *at < from);
                    if let Some(widths) =
                        widths.get(first..).filter(|widths| widths.first().is_some_and(|(at, _)| *at < to))
                    {
                        let mut widths = widths.iter().peekable();
                        *line = Arc::new(crate::math::fit_advances(&line, |index, _, _| {
                            crate::math::width_at(&mut widths, from + index)
                        }));
                    }
                    line
                };
                row.width += line.width;
                row.parts.push(line);
                if group_end > end {
                    break;
                }
                groups.next();
            }
            rows.push(row);
        }
        Self { rows }
    }

    pub(crate) fn boundaries(&self, len: usize) -> Vec<usize> {
        self.rows.iter().map(|row| row.start).chain([len]).collect()
    }

    /// Where each row starts in the text, and how wide it is drawn.
    pub(crate) fn rows(&self) -> impl Iterator<Item = (usize, Pixels)> + '_ {
        self.rows.iter().map(|row| (row.start, row.width))
    }
}

impl TextLine {
    pub(crate) fn size(&self, height: Pixels) -> Size<Pixels> {
        match self {
            Self::Plain(line) => line.size(height),
            Self::Mixed(line) => {
                size(line.rows.iter().map(|row| row.width).fold(px(0.), Pixels::max), height * line.rows.len() as f32)
            }
        }
    }

    pub(crate) fn position_for_index(&self, index: usize, height: Pixels) -> Option<Point<Pixels>> {
        let Self::Mixed(line) = self else {
            return match self {
                Self::Plain(line) => line.position_for_index(index, height),
                _ => None,
            };
        };
        let mut rows = line.rows.iter().enumerate().peekable();
        while let Some((number, row)) = rows.next() {
            if rows.peek().is_some_and(|(_, next)| index > next.start) {
                continue;
            }
            let mut at = row.start;
            let mut x = px(0.);
            for part in &row.parts {
                if index <= at + part.len() {
                    return Some(point(x + part.x_for_index(index.saturating_sub(at)), height * number as f32));
                }
                x += part.width;
                at += part.len();
            }
        }
        None
    }

    /// Unlike caret positions, an object on a wrap boundary belongs to the new row.
    pub(crate) fn object_baseline(&self, index: usize, height: Pixels) -> Option<Point<Pixels>> {
        match self {
            Self::Plain(line) => {
                let layout = &line.unwrapped_layout;
                let (row, left) = line
                    .wrap_boundaries
                    .iter()
                    .filter_map(|boundary| layout.runs.get(boundary.run_ix)?.glyphs.get(boundary.glyph_ix))
                    .take_while(|glyph| glyph.index <= index)
                    .enumerate()
                    .last()
                    .map_or((0, px(0.)), |(row, glyph)| (row + 1, glyph.position.x));
                let baseline = (height + layout.ascent - layout.descent) / 2.;
                Some(point(layout.x_for_index(index) - left, height * row as f32 + baseline))
            }
            Self::Mixed(line) => {
                let (number, row) = line.rows.iter().enumerate().rfind(|(_, row)| row.start <= index)?;
                let mut at = row.start;
                let mut x = px(0.);
                for part in &row.parts {
                    if index < at + part.len() {
                        let y = height * (number as f32 + 0.5) + row.baseline_offset();
                        return Some(point(x + part.x_for_index(index - at), y));
                    }
                    at += part.len();
                    x += part.width;
                }
                None
            }
        }
    }

    pub(crate) fn closest_index_for_position(&self, position: Point<Pixels>, height: Pixels) -> Result<usize, usize> {
        let Self::Mixed(line) = self else {
            return match self {
                Self::Plain(line) => line.closest_index_for_position(position, height),
                _ => Err(0),
            };
        };
        let Some(row) = line.rows.get((position.y / height) as usize) else { return Err(0) };
        let mut at = row.start;
        let mut x = position.x;
        for part in &row.parts {
            if x < part.width {
                return Ok(at + part.closest_index_for_x(x));
            }
            at += part.len();
            x -= part.width;
        }
        Err(at)
    }

    pub(crate) fn paint(
        &self,
        origin: Point<Pixels>,
        height: Pixels,
        align: TextAlign,
        bounds: Option<Bounds<Pixels>>,
        window: &mut Window,
        cx: &mut App,
    ) -> gpui::Result<()> {
        let Self::Mixed(line) = self else {
            return match self {
                Self::Plain(line) => line.paint(origin, height, align, bounds, window, cx),
                _ => Ok(()),
            };
        };
        let width = bounds.map(|bounds| bounds.size.width);
        for (index, row) in line.rows.iter().enumerate() {
            let mut x = match (align, width) {
                (TextAlign::Center, Some(width)) => origin.x + (width - row.width) / 2.,
                (TextAlign::Right, Some(width)) => origin.x + width - row.width,
                _ => origin.x,
            };
            let y = origin.y + height * index as f32;
            let baseline = row.baseline_offset();
            for part in &row.parts {
                part.paint(point(x, y + baseline - (part.ascent - part.descent) / 2.), height, window, cx)?;
                x += part.width;
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn font_sizes(&self) -> Vec<Pixels> {
        match self {
            Self::Plain(line) => vec![line.unwrapped_layout.font_size],
            Self::Mixed(line) => line.rows.iter().flat_map(|row| row.parts.iter().map(|part| part.font_size)).collect(),
        }
    }

    /// Where the carets of the line stand, one for every glyph in the order the
    /// text system drew it: a line read right to left turns them around.
    pub(crate) fn carets(&self, boundaries: &[usize]) -> Carets {
        match self {
            Self::Plain(line) => {
                let layout = &line.unwrapped_layout;
                let len = line.len();
                let byte_levels = levels(&line.text);
                let glyphs: Vec<(usize, Pixels)> = layout
                    .runs
                    .iter()
                    .flat_map(|run| run.glyphs.iter().map(|glyph| (glyph.index, glyph.position.x)))
                    .collect();
                let count = boundaries.len().saturating_sub(1).max(1);
                let mut rows: Vec<Vec<Edge>> = vec![Vec::new(); count];
                for (at, &(offset, left)) in glyphs.iter().enumerate() {
                    let right = glyphs.get(at + 1).map_or(layout.width, |next| next.1);
                    let row =
                        boundaries.partition_point(|boundary| *boundary <= offset).saturating_sub(1).min(count - 1);
                    if let Some(edges) = rows.get_mut(row) {
                        let right_to_left = byte_levels.get(offset).copied().unwrap_or(false);
                        edges.push(Edge { offset, left, right, right_to_left });
                    }
                }
                let rows = rows
                    .into_iter()
                    .enumerate()
                    .map(|(index, edges)| {
                        let start = boundaries.get(index).copied().unwrap_or_default();
                        let end = boundaries.get(index + 1).copied().unwrap_or(len);
                        (start, end, edges)
                    })
                    .collect();
                Carets::of(rows)
            }
            Self::Mixed(line) => {
                let mut rows = Vec::with_capacity(line.rows.len());
                for row in &line.rows {
                    // The parts of a row are drawn as one text, cut by size: read
                    // them as one, so the digits, the punctuation and the neutral
                    // runs of a part take the level of the row around them.
                    let text: String = row.parts.iter().map(|part| part.text.as_str()).collect();
                    let byte_levels = levels(&text);
                    let mut edges = Vec::new();
                    let mut x = px(0.);
                    let mut base = 0;
                    for part in &row.parts {
                        let glyphs: Vec<(usize, Pixels)> = part
                            .runs
                            .iter()
                            .flat_map(|run| run.glyphs.iter().map(|glyph| (glyph.index, glyph.position.x)))
                            .collect();
                        for (at, &(offset, left)) in glyphs.iter().enumerate() {
                            let right = glyphs.get(at + 1).map_or(part.width, |next| next.1);
                            let right_to_left = byte_levels.get(base + offset).copied().unwrap_or(false);
                            edges.push(Edge {
                                offset: row.start + base + offset,
                                left: x + left,
                                right: x + right,
                                right_to_left,
                            });
                        }
                        x += part.width;
                        base += part.len();
                    }
                    rows.push((row.start, row.start + base, edges));
                }
                Carets::of(rows)
            }
        }
    }
}
