//! A block of raw HTML, drawn without its tags: which tags may stand in it, what
//! each of its lines draws, and where its `<details>` folds.
//!
//! Contract: `docs/contracts.md`, "olivin-editor: line breaks, links and blocks of
//! HTML". A block is a run of [`LineKind::Html`] lines: the Markdown syntax reads
//! no Markdown inside one, and a blank line ends it. The lines of a block are
//! read here in one pass, because a tag may open on one line and close on the
//! next, and the syntax keeps no spans on the lines after the first.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui::TextAlign;
use olivin_markdown::syntax::{LineKind, Syntax};

use crate::Mode;
use crate::blocks::{Caret, Patch, content_start};
use crate::html::{Name, attributes, rgb, style_colour};
use crate::inline::{Face, Tone};
use crate::reading;

/// The text a `<details>` without a `<summary>` draws.
pub(crate) const DETAILS: &str = "Details";

/// A run of lines of HTML, and whether it may be drawn without its tags.
pub(crate) struct Block {
    /// The index of the first line of the block.
    pub(crate) start: usize,
    /// The index after its last line.
    pub(crate) end: usize,
    /// The bytes of those lines.
    pub(crate) range: Range<usize>,
    /// Whether every tag of the block is one a block may be drawn without.
    pub(crate) supported: bool,
    /// What each line draws, in source order.
    pub(crate) lines: Vec<Plan>,
    pub(crate) details: Option<Rc<Details>>,
    /// The block drawn as a browser draws it, when it holds more than lines can show:
    /// tables, lists, pictures, CSS of more than a colour, `<details>` in `<details>`.
    pub(crate) page: Option<Rc<crate::html::Page>>,
}

/// What one line of a block draws of its own.
pub(crate) struct Plan {
    /// The bytes of the line and where it starts: what the plan is kept for.
    pub(crate) text: String,
    pub(crate) start: usize,
    /// The ranges left out of the drawing.
    pub(crate) hidden: Vec<Range<usize>>,
    /// A range drawn as other text in its place.
    pub(crate) shown: Option<(Range<usize>, &'static str)>,
    /// The `<br>`s of the line: the text behind each starts a new row.
    pub(crate) breaks: Vec<Range<usize>>,
    pub(crate) faces: Vec<(Range<usize>, Face)>,
    pub(crate) patches: Vec<(Range<usize>, Patch)>,
    /// The line holds an `<hr>`: it draws the rule that `---` draws.
    pub(crate) rule: bool,
    /// The level of the heading the line stands in: its look, not a heading of
    /// the note.
    pub(crate) grade: Option<u8>,
    pub(crate) align: TextAlign,
    /// Whether the line draws text of its own: a line of only tags takes no room.
    pub(crate) has_text: bool,
}

/// The `<details>` of a block: the line of its triangle, the lines it folds, and
/// whether it is open. The state lives while the note is open and is not saved.
pub(crate) struct Details {
    /// The index of the line that draws the triangle and the summary.
    pub(crate) line: usize,
    /// The index of its `</details>`, or of its last line.
    pub(crate) end: usize,
    pub(crate) open: Rc<Cell<bool>>,
    /// The frame of the last click it answered: one click is told to the editor
    /// more than once, and turns the details once.
    pub(crate) toggled: Cell<u64>,
}

impl Block {
    /// The block the line at `start` begins, or `None` when it is no such line.
    /// `open` is the state the `<details>` of a block at `start` had before: it
    /// is kept while the note is open, through the edits that read the block again.
    #[cfg(test)]
    pub(crate) fn read(syntax: &Syntax, note: &str, start: usize, open: Option<Rc<Cell<bool>>>) -> Option<Self> {
        Self::read_with(syntax, note, start, open, Rc::default())
    }

    /// [`Block::read`], with the state the page of the block at `start` had before.
    pub(crate) fn read_with(
        syntax: &Syntax,
        note: &str,
        start: usize,
        open: Option<Rc<Cell<bool>>>,
        shared: Rc<crate::html::Shared>,
    ) -> Option<Self> {
        let first = syntax.lines.get(start)?;
        if first.kind != LineKind::Html {
            return None;
        }
        let mut reader = Reader::default();
        let mut lines = Vec::new();
        let mut end = start;
        let mut range = first.range.start..first.range.start;
        while let Some(line) = syntax.lines.get(end).filter(|line| line.kind == LineKind::Html) {
            let text = note.get(line.range.clone())?;
            lines.push(reader.line(end, text, line.range.start, content_start(line) - line.range.start));
            range.end = line.range.end;
            end += 1;
        }
        let others = reader.others || lines.iter().any(|plan| plan.has_text);
        let paged = reader.paged || reader.images && others;
        let supported = !reader.unsupported && !lines.is_empty() && (!reader.images || paged);
        let page = (supported && paged)
            .then(|| note.get(range.clone()).map(|source| Rc::new(crate::html::Page::new(source, shared))))
            .flatten();
        let mut block = Self { start, end, range, supported, lines, details: None, page };
        if block.page.is_none() {
            block.details = block.details(&reader, open);
        }
        Some(block)
    }

    /// The `<details>` of the block, and the line of the block that draws it.
    fn details(&mut self, reader: &Reader, open: Option<Rc<Cell<bool>>>) -> Option<Rc<Details>> {
        let (tag_line, tag) = reader.details.clone()?;
        if !self.supported {
            return None;
        }
        let line = reader.summary.as_ref().map_or(tag_line, |(line, _)| *line);
        let end = reader.closed.unwrap_or(self.end.saturating_sub(1));
        let plan = self.lines.get_mut(line.checked_sub(self.start)?)?;
        let line_end = plan.start + plan.text.len();
        match &reader.summary {
            // Only the text of the `<summary>` is drawn: the rest of the line, and
            // the lines the details holds, wait behind its triangle.
            Some((_, summary)) => {
                let from = summary.start.clamp(plan.start, line_end);
                let to = summary.end.min(line_end).max(from);
                plan.hidden = vec![plan.start..from, to..line_end];
                plan.faces.push((from..to, Face::tone(Tone::Muted)));
                plan.has_text =
                    plan.text.get(from - plan.start..to - plan.start).is_some_and(|text| !text.trim().is_empty());
            }
            // A `<details>` without a summary draws the word of its own.
            None => {
                let from = tag.start.clamp(plan.start, line_end);
                let to = tag.end.clamp(from, line_end);
                plan.hidden = vec![plan.start..from, to..line_end];
                plan.shown = Some((from..to, DETAILS));
                plan.has_text = true;
            }
        }
        let open = open.unwrap_or_else(|| Rc::new(Cell::new(reader.open)));
        Some(Rc::new(Details { line, end, open, toggled: Cell::new(0) }))
    }

    /// Whether the block is drawn without its tags: in Reading, and in Live
    /// Preview while the caret is outside the block.
    pub(crate) fn drawn(&self, mode: Mode, caret: &Caret<'_>) -> bool {
        self.supported && reading::formats(mode) && !self.touched(caret)
    }

    /// Whether the caret is in the block. A caret after its last character is
    /// not: a note that is one block of HTML would never be drawn otherwise.
    fn touched(&self, caret: &Caret<'_>) -> bool {
        let after = caret.cursor == self.range.end && caret.selection.is_none() && caret.extra.is_empty();
        caret.touches(&self.range) && !after
    }

    /// What the line at `index` draws.
    pub(crate) fn plan(&self, index: usize) -> Option<&Plan> {
        self.lines.get(index.checked_sub(self.start)?)
    }

    /// Whether a closed `<details>` folds the line at `index` away.
    pub(crate) fn folded(&self, index: usize) -> bool {
        self.details.as_ref().is_some_and(|details| !details.open.get() && index > details.line && index <= details.end)
    }

    /// The details the line at `index` draws the triangle of.
    pub(crate) fn triangle(&self, index: usize) -> Option<Rc<Details>> {
        self.details.as_ref().filter(|details| details.line == index).cloned()
    }

    /// Whether the block was edited: a line of it moved or changed, or the run of
    /// lines it holds is not the run it was read from.
    pub(crate) fn stale(&self, syntax: &Syntax, note: &str, end: usize) -> bool {
        if self.end != end || self.lines.len() != end.saturating_sub(self.start) {
            return true;
        }
        self.lines.iter().enumerate().any(|(offset, plan)| {
            syntax.lines.get(self.start + offset).is_none_or(|line| {
                line.range.start != plan.start || note.get(line.range.clone()) != Some(plan.text.as_str())
            })
        })
    }
}

/// The tags of the lines read so far: what is open on the line being read, and
/// what was found of the `<details>` and `<summary>` of the block.
#[derive(Default)]
struct Reader {
    stack: Vec<Open>,
    /// A tag was seen that a block may not be drawn without.
    unsupported: bool,
    /// The `<details>` of the block: the line it opens on and its bytes.
    details: Option<(usize, Range<usize>)>,
    /// Whether it was written `<details open>`.
    open: bool,
    /// The line its `</details>` is on.
    closed: Option<usize>,
    /// A tag or a style was seen that only a page can draw.
    paged: bool,
    /// An `<img>` was seen, and a tag that is not one.
    images: bool,
    others: bool,
    /// The `<summary>` of the block: the line it opens on and the bytes of its text.
    summary: Option<(usize, Range<usize>)>,
}

/// A tag open on the line being read.
struct Open {
    name: String,
    /// Where the content of the element starts.
    end: usize,
    face: Option<Face>,
    patch: Option<Patch>,
    align: TextAlign,
    grade: Option<u8>,
}

impl Reader {
    /// The alignment the inner open element sets, without one it inherits.
    fn align(&self) -> TextAlign {
        self.stack.last().map_or(TextAlign::Left, |open| open.align)
    }

    /// The level of the heading the text stands in.
    fn grade(&self) -> Option<u8> {
        self.stack.iter().rev().find_map(|open| open.grade)
    }

    /// What the line at `index`, whose bytes start at `base`, draws.
    /// `lead` bytes of the text are the marks of a quote or an item, which are no text of the block.
    fn line(&mut self, index: usize, text: &str, base: usize, lead: usize) -> Plan {
        let mut plan = Plan::new(text, base);
        let mut align: Option<TextAlign> = None;
        let mut grade: Option<u8> = None;
        let mut at = 0;
        loop {
            let tag_at = text.get(at..).and_then(|rest| rest.find('<')).map(|found| at + found);
            let end = tag_at.unwrap_or(text.len());
            // The text between two tags is what the line draws, in the align and
            // the size of the elements around it.
            if text.get(at.max(lead).min(end)..end).is_some_and(|text| !text.trim().is_empty()) {
                plan.has_text = true;
                align.get_or_insert_with(|| self.align());
                grade = grade.or_else(|| self.grade());
            }
            let Some(tag_at) = tag_at else { break };
            let Some(tag) = text.get(tag_at..).and_then(token) else {
                at = tag_at + 1;
                continue;
            };
            at = tag_at + tag.len;
            self.tag(&mut plan, &tag, base + tag_at..base + at, index);
        }
        plan.align = align.unwrap_or(TextAlign::Left);
        plan.grade = grade;
        plan
    }

    /// What one tag of the line draws, and what it changes for the lines below it.
    fn tag(&mut self, plan: &mut Plan, tag: &Tagged<'_>, range: Range<usize>, index: usize) {
        let name = tag.name.to_ascii_lowercase();
        let name = name.as_str();
        if name == "img" {
            // A picture alone is an embed; with more around it the block is a page.
            self.images = true;
            plan.hidden.push(range);
            return;
        }
        self.others = true;
        if !tag.closing {
            match name {
                "br" => {
                    plan.hidden.push(range.clone());
                    plan.breaks.push(range);
                    return;
                }
                "hr" => {
                    plan.hidden.push(range);
                    plan.rule = true;
                    return;
                }
                _ => {}
            }
        }
        if !supported(name) {
            // A tag of a kind a block may not hold: the block is drawn as its source.
            self.unsupported = true;
            return;
        }
        if !tag.closing && needs_page(name, tag) || name == "details" && !tag.closing && self.details.is_some() {
            self.paged = true;
        }
        if tag.closing {
            if let Some(position) = self.stack.iter().rposition(|open| open.name == name) {
                let open = self.stack.split_off(position).swap_remove(0);
                if let Some(face) = open.face {
                    plan.faces.push((open.end..range.start, face));
                }
                if let Some(patch) = open.patch {
                    plan.patches.push((open.end..range.start, patch));
                }
                match name {
                    "details" => self.closed = Some(index),
                    "summary" => {
                        if let Some((_, summary)) = self.summary.as_mut().filter(|(line, _)| *line == index) {
                            summary.end = summary.end.min(range.start);
                        }
                    }
                    _ => {}
                }
            } else if name == "a" {
                // The `<a>` this closes was no link, and both of them stay text.
                return;
            }
            plan.hidden.push(range);
            return;
        }
        if name == "a" && tag.href().is_none() {
            // An `<a>` whose address no click may follow stays text.
            return;
        }
        let level = heading(name);
        let mut align = self.align();
        let mut grade = self.grade();
        if let Some(found) = tag.alignment().or((name == "center").then_some(TextAlign::Center)) {
            align = found;
        }
        if let Some(level) = level {
            grade = Some(level);
        }
        let (face, patch) = match name {
            "a" => (Some(Face::accent()), None),
            _ if level.is_some() => (Some(Face::bold()), None),
            _ => look(name, tag).map_or((None, None), |(face, patch)| (Some(face), patch)),
        };
        self.stack.push(Open { name: name.to_owned(), end: range.end, face, patch, align, grade });
        plan.hidden.push(range.clone());
        match name {
            "details" => {
                // shortcut: a block draws one `<details>`; a second one is drawn
                // open until a note needs both to fold.
                self.details = Some((index, range.clone()));
                self.open = tag.get("open").is_some();
            }
            "summary" => self.summary = Some((index, range.end..usize::MAX)),
            _ => {}
        }
    }
}

impl Plan {
    fn new(text: &str, base: usize) -> Self {
        Self {
            text: text.to_owned(),
            start: base,
            hidden: Vec::new(),
            shown: None,
            breaks: Vec::new(),
            faces: Vec::new(),
            patches: Vec::new(),
            rule: false,
            grade: None,
            align: TextAlign::Left,
            has_text: false,
        }
    }
}

/// One tag of a line, from its `<` to its `>`.
pub(crate) struct Tagged<'a> {
    pub(crate) name: &'a str,
    pub(crate) closing: bool,
    /// The bytes the tag covers.
    pub(crate) len: usize,
    attrs: Vec<(&'a str, &'a str)>,
    /// Written `<x/>`: an element that holds nothing.
    closed: bool,
}

impl<'a> Tagged<'a> {
    /// Every attribute of the tag, as written.
    pub(crate) fn attributes(&self) -> &[(&'a str, &'a str)] {
        &self.attrs
    }

    /// Whether the tag closes itself, `<x/>`.
    pub(crate) fn self_closing(&self) -> bool {
        self.closed
    }

    /// The value of the attribute `key`, in any casing.
    fn get(&self, key: &str) -> Option<&str> {
        self.attrs.iter().find(|(name, _)| name.eq_ignore_ascii_case(key)).map(|(_, value)| *value)
    }

    /// The address of an `<a href>` a click may follow: not one that runs, and
    /// not one that loads.
    pub(crate) fn href(&self) -> Option<String> {
        let href = self.get("href")?.trim();
        let lower = href.to_ascii_lowercase();
        (!href.is_empty() && !lower.starts_with("javascript:") && !lower.starts_with("data:")).then(|| href.to_owned())
    }

    /// Where `<div align="right">` puts its lines.
    fn alignment(&self) -> Option<TextAlign> {
        match self.get("align")?.trim().to_ascii_lowercase().as_str() {
            "center" => Some(TextAlign::Center),
            "right" => Some(TextAlign::Right),
            _ => None,
        }
    }
}

/// The tag `text` starts with, or `None` when its `<` begins no tag.
pub(crate) fn token(text: &str) -> Option<Tagged<'_>> {
    if !text.starts_with('<') {
        return None;
    }
    let mut at = 1;
    let closing = text.get(at..)?.starts_with('/');
    if closing {
        at += 1;
    }
    let length = text.get(at..)?.find(|ch: char| !ch.is_ascii_alphanumeric()).unwrap_or(text.len() - at);
    let name = text.get(at..at + length).filter(|name| name.starts_with(|ch: char| ch.is_ascii_alphabetic()))?;
    at += length;
    let len = end_of_tag(text)?;
    let body = text.get(at..len.checked_sub(1)?)?;
    if closing {
        if !body.trim().is_empty() {
            return None;
        }
        return Some(Tagged { name, closing, len, attrs: Vec::new(), closed: false });
    }
    let body = body.trim_end();
    let closed = body.ends_with('/');
    let body = body.strip_suffix('/').unwrap_or(body).trim_end();
    let (attrs, _) = attributes(body)?;
    Some(Tagged { name, closing, len, attrs, closed })
}

/// The bytes from the `<` of `text` through the `>` that ends the tag, when it is
/// closed on the line and holds no other `<`.
fn end_of_tag(text: &str) -> Option<usize> {
    let mut quote = None;
    for (at, ch) in text.char_indices().skip(1) {
        match (quote, ch) {
            (Some(open), found) if found == open => quote = None,
            (Some(_), _) => {}
            (None, '\'' | '"') => quote = Some(ch),
            (None, '>') => return Some(at + 1),
            (None, '<') => return None,
            (None, _) => {}
        }
    }
    None
}

/// The level of a heading tag, `<h1>` to `<h6>`.
fn heading(name: &str) -> Option<u8> {
    let level = name.strip_prefix('h')?.parse::<u8>().ok().filter(|level| (1..=6).contains(level))?;
    Some(level)
}

/// Whether a block may hold the tag `name` and still be drawn without its tags.
fn supported(name: &str) -> bool {
    matches!(name, "div" | "p" | "center" | "details" | "summary" | "a" | "br" | "hr")
        || heading(name).is_some()
        || Name::read(name).is_some()
        || page_tag(name)
}

/// The tags only a page draws: the lines of a block cannot show them.
fn page_tag(name: &str) -> bool {
    matches!(
        name,
        "table"
            | "caption"
            | "thead"
            | "tbody"
            | "tfoot"
            | "tr"
            | "th"
            | "td"
            | "colgroup"
            | "col"
            | "ul"
            | "ol"
            | "li"
            | "dl"
            | "dt"
            | "dd"
            | "blockquote"
            | "pre"
            | "figure"
            | "figcaption"
            | "section"
            | "article"
            | "header"
            | "footer"
            | "main"
            | "nav"
            | "aside"
            | "address"
            | "script"
            | "style"
            | "big"
            | "cite"
            | "ins"
            | "var"
            | "dfn"
            | "samp"
            | "tt"
            | "wbr"
            | "abbr"
            | "q"
    )
}

/// Whether a tag asks for a page: a tag of its own, or a style or an old
/// attribute that sets more than a colour.
fn needs_page(name: &str, tag: &Tagged<'_>) -> bool {
    page_tag(name)
        || tag.attrs.iter().any(|(key, value)| {
            let key = key.to_ascii_lowercase();
            match key.as_str() {
                "style" => crate::html::css::declarations(value).iter().any(|(property, _)| property != "color"),
                "bgcolor" | "width" | "height" | "border" | "size" | "face" | "valign" | "type" => true,
                _ => false,
            }
        })
}

/// The face and the patch of an inline tag, in the colour it writes.
fn look(name: &str, tag: &Tagged<'_>) -> Option<(Face, Option<Patch>)> {
    let name = Name::read(name)?;
    let colour = match name {
        Name::Span => tag.get("style").and_then(style_colour),
        Name::Font => tag.get("color"),
        _ => None,
    };
    Some(name.look(colour.and_then(rgb).map_or(Tone::Body, Tone::Rgb)))
}
