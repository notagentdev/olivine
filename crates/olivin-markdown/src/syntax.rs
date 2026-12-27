//! The structure of a note, block by block and span by span, for a view that formats it.
//!
//! One walk over the events of `pulldown-cmark` (CommonMark and the GitHub extensions) gives the
//! block structure; a scan over the bytes those events leave unclaimed gives Obsidian's own syntax:
//! `==highlight==`, `%%comment%%`, `#tag`, `^id`, callouts, image sizes, bare URLs. See
//! `docs/contracts.md` for the contract this implements.

use std::ops::Range;

use pulldown_cmark::{
    Alignment as CmAlignment, CodeBlockKind, Event, HeadingLevel, LinkType, Options, Parser, Tag, TagEnd,
};

use crate::{bom_len, fence_closes, fence_open, has_scheme, tag_at};

// ---------------------------------------------------------------- the public types

/// The structure of a note: its lines, the styled spans inside them and its tables.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Syntax {
    pub lines: Vec<Line>,
    pub spans: Vec<Span>,
    pub tables: Vec<Table>,
}

/// One line of the note, and the spans that lie on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// The line without its line break (`\n` or `\r\n`).
    pub range: Range<usize>,
    pub kind: LineKind,
    /// The quotes, list items and footnotes the line is in, outermost first.
    pub prefix: Vec<Prefix>,
    /// The spans of this line, as indices into [`Syntax::spans`].
    pub spans: Range<usize>,
}

/// What a line is: its block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Blank,
    Text,
    Heading(u8),
    HeadingUnderline(u8),
    Rule,
    Fence,
    Code,
    TableHead(usize),
    TableDelimiter(usize),
    TableRow(usize),
    FrontMatterEdge,
    FrontMatter,
    MathEdge,
    Math,
    Html,
    Definition,
}

/// What comes before a line's own text.
#[derive(Clone, Debug, PartialEq)]
pub enum Prefix {
    Quote { marker: Range<usize>, callout: Option<Callout> },
    Item { marker: Range<usize>, number: Option<u64>, task: Option<Task> },
    Footnote { marker: Range<usize> },
}

/// An Obsidian callout: `> [!note]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Callout {
    pub kind: CalloutKind,
    /// True on the first line of the callout, where its type is written.
    pub title: bool,
    pub fold: Option<bool>,
}

/// The kinds of callout Obsidian knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalloutKind {
    Note,
    Abstract,
    Info,
    Todo,
    Tip,
    Success,
    Question,
    Warning,
    Failure,
    Danger,
    Bug,
    Example,
    Quote,
}

/// The bracketed status of a task item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub range: Range<usize>,
    pub symbol: char,
    pub done: bool,
}

/// One styled part of a line.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub range: Range<usize>,
    pub kind: SpanKind,
}

/// How a span is drawn.
#[derive(Clone, Debug, PartialEq)]
pub enum SpanKind {
    Strong,
    Emphasis,
    Strikethrough,
    Highlight,
    Code,
    Math,
    Link {
        url: Option<String>,
    },
    Image {
        target: String,
        width: Option<u32>,
        height: Option<u32>,
    },
    FootnoteRef,
    Tag,
    Comment,
    Html,
    BlockId,
    Info,
    /// The syntax characters of an element, inside the span of the element.
    Markup,
    /// Syntax that is drawn as the given text while it is hidden.
    Shown(String),
}

/// One table of the note.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    /// The indices of the table's lines: the head, the delimiter, the rows.
    pub lines: Range<usize>,
    pub alignments: Vec<Alignment>,
    /// The cells of the head first, then of each body row.
    pub rows: Vec<Vec<Range<usize>>>,
}

/// The alignment of a table column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alignment {
    None,
    Left,
    Centre,
    Right,
}

/// The structure of a note.
///
/// Never panics, on any input.
pub fn syntax(text: &str) -> Syntax {
    Builder::new(text).build()
}

/// The source byte ranges of CommonMark soft breaks, in document order.
pub fn soft_breaks(text: &str) -> Vec<Range<usize>> {
    let base = front_matter_end(text).map_or(bom_len(text), |(_, end)| end);
    let body = text.get(base..).unwrap_or_default();
    parser(body)
        .into_offset_iter()
        .filter_map(|(event, range)| matches!(event, Event::SoftBreak).then(|| base + range.start..base + range.end))
        .collect()
}

fn parser(text: &str) -> Parser<'_> {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_MATH
        | Options::ENABLE_WIKILINKS;
    Parser::new_ext(text, options)
}

/// The closing delimiter's line index and byte end, including its line break.
fn front_matter_end(text: &str) -> Option<(usize, usize)> {
    let mut lines = text.split_inclusive('\n');
    let first = lines.next()?;
    if first.get(bom_len(text)..)?.trim() != "---" {
        return None;
    }
    let mut end = first.len();
    lines.enumerate().find_map(|(index, line)| {
        end += line.len();
        (line.trim() == "---").then_some((index + 1, end))
    })
}

// ---------------------------------------------------------------- the cache

/// A note kept between reads: `update` reads again only the part that changed.
#[derive(Default)]
pub struct SyntaxCache {
    text: String,
    syntax: Syntax,
    /// The note holds something a window of it cannot be cut out of safely; parse it whole.
    whole: bool,
    /// The syntax is a stand-in, moved to the note without reading it; it is not exact.
    guessed: bool,
}

impl SyntaxCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// What the last [`update`](Self::update) returned, for a reader that has no text at hand.
    /// Empty before the first update.
    pub fn syntax(&self) -> &Syntax {
        &self.syntax
    }

    /// The same as [`syntax`], using the work of the last call for the parts that did not change.
    pub fn update(&mut self, text: &str) -> &Syntax {
        self.renew(text, usize::MAX);
        &self.syntax
    }

    /// [`update`](Self::update), when it can be done by handing the reader at most `limit` bytes in
    /// all. Then `Some`, with the same result and the same state as after `update(text)`. Else
    /// `None`, and the cache is as it was before the call.
    pub fn try_update(&mut self, text: &str, limit: usize) -> Option<&Syntax> {
        self.renew(text, limit).then_some(&self.syntax)
    }

    /// The last syntax moved to fit `text`, without reading anything. The cache then holds `text` and
    /// this stand-in. With the text the cache already holds, nothing changes.
    pub fn stand_in(&mut self, text: &str) -> &Syntax {
        if text != self.text {
            stand_in_place(&mut self.syntax, &self.text, text);
            self.remember(text);
            self.guessed = true;
        }
        &self.syntax
    }

    /// True while a stand-in is what `syntax()` returns: after [`stand_in`](Self::stand_in), and not
    /// after an exact read or [`set`](Self::set).
    pub fn is_stand_in(&self) -> bool {
        self.guessed
    }

    /// Take a syntax that was read elsewhere for exactly `text`, as after `update(text)`.
    pub fn set(&mut self, text: &str, syntax: Syntax) {
        self.syntax = syntax;
        self.whole = volatile(text);
        self.guessed = false;
        self.remember(text);
    }

    /// Read the part of the note that changed, or all of it when that cannot be done safely, handing
    /// the reader at most `limit` bytes in all. `false` when that bound was too small, and then the
    /// cache is as it was before the call.
    fn renew(&mut self, text: &str, limit: usize) -> bool {
        if !self.guessed && text == self.text {
            return true;
        }
        // Bytes handed to the reader are spent even when what they read is then refused.
        let spent = match self.splice_in_place(text, limit) {
            Reused::Done => return true,
            Reused::Unread(spent) => spent,
        };
        if spent.saturating_add(text.len()) > limit {
            return false;
        }
        self.read(text);
        true
    }

    /// Read again the lines round the change and put them back in place, handing the reader at most
    /// `limit` bytes.
    fn splice_in_place(&mut self, text: &str, limit: usize) -> Reused {
        // Only a syntax that was read exactly can have a window cut out of it.
        if self.guessed || self.whole {
            return Reused::Unread(0);
        }
        let Some(plan) = Plan::find(&self.text, &self.syntax, text).filter(|plan| plan.window.len() <= limit) else {
            return Reused::Unread(0);
        };
        let Some(window) = plan.read(&self.syntax, text) else {
            return Reused::Unread(plan.window.len());
        };
        if !plan.apply(&mut self.syntax, &window) {
            // A window that read back the same must go back in; when it does not, being right goes
            // before the bound: read all of the note, whatever has been spent already.
            self.read(text);
            return Reused::Done;
        }
        self.whole = false;
        self.remember(text);
        Reused::Done
    }

    /// Read all of `text` and hold it.
    fn read(&mut self, text: &str) {
        self.syntax = syntax(text);
        self.whole = volatile(text);
        self.guessed = false;
        self.remember(text);
    }

    fn remember(&mut self, text: &str) {
        self.text.clear();
        self.text.push_str(text);
    }
}

/// What reusing the last read did.
enum Reused {
    /// The cache holds the text now.
    Done,
    /// The cache is as it was, and this many bytes went to the reader for nothing.
    Unread(usize),
}

// ---------------------------------------------------------------- the stand-in

/// Move the old syntax to fit `text`, in place, without reading anything: a guess for a few frames.
fn stand_in_place(cached: &mut Syntax, old: &str, new: &str) {
    if cached.lines.is_empty() {
        *cached = guessed_syntax(new);
        return;
    }
    let change = Change::find(old, new);
    let (Some(a), Some(b)) = (line_holding(cached, change.prefix), line_holding(cached, change.old_end)) else {
        return;
    };
    let breaks = |part: Option<&str>| part.is_some_and(|part| part.contains('\n'));
    let one_line =
        a == b && !breaks(old.get(change.prefix..change.old_end)) && !breaks(new.get(change.prefix..change.new_end));
    if one_line {
        within_a_line(cached, &change, a, new);
    } else {
        across_lines(cached, &change, a, b, new);
    }
}

/// The index of the line that holds the byte at `at`: the last line that starts at or before it.
fn line_holding(cached: &Syntax, at: usize) -> Option<usize> {
    cached.lines.iter().rposition(|line| line.range.start <= at)
}

/// Only spaces and tabs.
fn blank(text: &str) -> bool {
    text.bytes().all(|byte| byte == b' ' || byte == b'\t')
}

/// Every line of the text as a `Blank` or `Text` line: the guess for a note nobody has read.
fn guessed_syntax(text: &str) -> Syntax {
    let lines = split(text)
        .into_iter()
        .map(|range| Line {
            kind: if text.get(range.clone()).is_some_and(blank) { LineKind::Blank } else { LineKind::Text },
            range,
            prefix: Vec::new(),
            spans: 0..0,
        })
        .collect();
    Syntax { lines, spans: Vec::new(), tables: Vec::new() }
}

/// Where the markers of the line end: its last quote, item or footnote marker, or its task box.
fn marker_end(line: &Line) -> usize {
    let end = |marker: &Range<usize>| marker.end;
    line.prefix
        .iter()
        .map(|prefix| match prefix {
            Prefix::Quote { marker, .. } => end(marker),
            Prefix::Item { marker, task, .. } => {
                task.as_ref().map_or(end(marker), |task| end(marker).max(task.range.end))
            }
            Prefix::Footnote { marker } => end(marker),
        })
        .max()
        .unwrap_or(0)
}

/// Where a byte of the old line is in the new one: before the change it stays, after it moves, and
/// inside the change it lands on the typed text.
fn inside(at: usize, change: &Change) -> usize {
    if at >= change.old_end {
        after(at, change.old_end, change.new_end)
    } else if at > change.prefix {
        change.new_end
    } else {
        at
    }
}

/// Where the end of a range of the old line is: as [`inside`], but an end inside the change is cut
/// back to where the change starts.
fn inside_end(at: usize, change: &Change) -> usize {
    if at >= change.old_end {
        after(at, change.old_end, change.new_end)
    } else if at > change.prefix {
        change.prefix
    } else {
        at
    }
}

/// A span of the old line in the new one, or `None` when the change cut its end away.
fn inside_span(range: &Range<usize>, change: &Change) -> Option<Range<usize>> {
    if range.end > change.prefix && range.end < change.old_end {
        return None;
    }
    let moved = inside(range.start, change)..inside_end(range.end, change);
    (moved.start < moved.end).then_some(moved)
}

/// The change stays inside one line and adds or removes no line break: the line keeps its kind.
fn within_a_line(cached: &mut Syntax, change: &Change, at: usize, new: &str) {
    let Some(line) = cached.lines.get(at) else { return };
    let kind = line.kind;
    let in_table = matches!(kind, LineKind::TableHead(_) | LineKind::TableDelimiter(_) | LineKind::TableRow(_));
    // A change inside the marker leaves nothing of the line to keep, unless the line is a table row,
    // whose table would no longer hold it.
    // shortcut: a marker typed over loses its prefix until the read that follows, upgrade if the
    // editor ever shows a stand-in without a read after it.
    let demote = !in_table && !line.prefix.is_empty() && change.prefix < marker_end(line);
    let range = line.range.start..after(line.range.end, change.old_end, change.new_end);
    let prefix = if demote {
        Vec::new()
    } else {
        line.prefix.iter().map(|prefix| moved_prefix(prefix, &|byte| inside(byte, change))).collect()
    };
    let own = line.spans.clone();
    let mut spans = Vec::with_capacity(own.end.saturating_sub(own.start));
    if !demote && let Some(found) = cached.spans.get(own.clone()) {
        spans.extend(
            found.iter().filter_map(|span| {
                inside_span(&span.range, change).map(|range| Span { range, kind: span.kind.clone() })
            }),
        );
    }
    // A blank line that gets text, or a text line that is emptied, says what it now holds.
    let kind = if matches!(kind, LineKind::Blank | LineKind::Text) {
        if new.get(range.clone()).is_some_and(blank) { LineKind::Blank } else { LineKind::Text }
    } else if demote {
        LineKind::Text
    } else {
        kind
    };
    let added = spans.len();
    let ended = own.start.saturating_add(added);
    let byte_moved = |byte: usize| after(byte, change.old_end, change.new_end);
    cached.spans.splice(own.clone(), spans);
    // The spans after the line only move, in place and in the list.
    if let Some(tail) = cached.spans.get_mut(ended..) {
        for span in tail {
            span.range = moved(&span.range, &byte_moved);
        }
    }
    let index_moved = |index: usize| after(index, own.end, ended);
    if let Some(tail) = cached.lines.get_mut(at.saturating_add(1)..) {
        for line in tail {
            line.range = moved(&line.range, &byte_moved);
            line.prefix = line.prefix.iter().map(|prefix| moved_prefix(prefix, &byte_moved)).collect();
            line.spans = moved(&line.spans, &index_moved);
        }
    }
    if let Some(line) = cached.lines.get_mut(at) {
        line.range = range;
        line.kind = kind;
        line.prefix = prefix;
        line.spans = own.start..ended;
    }
    // The cells of the row on this line go through the same map; the others only move.
    for table in &mut cached.tables {
        let head = table.lines.start;
        for (row, cells) in table.rows.iter_mut().enumerate() {
            let on = if row == 0 { head } else { head.saturating_add(row).saturating_add(1) };
            for cell in cells {
                if on == at {
                    let start = inside(cell.start, change);
                    let end = inside_end(cell.end, change).max(start);
                    *cell = start..end;
                } else if on > at {
                    *cell = moved(cell, &byte_moved);
                }
            }
        }
    }
}

/// The change touches several lines or a line break: the old lines are replaced by new guesses.
fn across_lines(cached: &mut Syntax, change: &Change, a: usize, b: usize, new: &str) {
    let (Some(first), Some(last)) = (cached.lines.get(a), cached.lines.get(b)) else { return };
    let text_start = first.range.start;
    let text_end = after(last.range.end.max(change.old_end), change.old_end, change.new_end);
    let Some(part) = new.get(text_start..text_end) else {
        *cached = guessed_syntax(new);
        return;
    };
    let (block, own) = (first.spans.clone(), last.spans.clone());
    // Guessed lines hold no span; they sit where the spans of the replaced lines were.
    let lines: Vec<Line> = split(part)
        .into_iter()
        .map(|range| {
            let range = range.start.saturating_add(text_start)..range.end.saturating_add(text_start);
            let kind = if new.get(range.clone()).is_some_and(blank) { LineKind::Blank } else { LineKind::Text };
            Line { range, kind, prefix: Vec::new(), spans: block.start..block.start }
        })
        .collect();
    let (added, removed) = (lines.len(), b.saturating_sub(a).saturating_add(1));
    // A table with one of the replaced lines goes; the rest of it becomes text.
    let in_window = |table: &Table| table.lines.start <= b && table.lines.end > a;
    let mut dropped = 0;
    for table in &cached.tables {
        if in_window(table) {
            dropped += 1;
            for index in table.lines.clone() {
                if (index < a || index > b)
                    && let Some(line) = cached.lines.get_mut(index)
                {
                    line.kind = LineKind::Text;
                }
            }
        }
    }
    cached.tables.retain(|table| !in_window(table));
    let byte_moved = |byte: usize| after(byte, change.old_end, change.new_end);
    // The spans of the replaced lines go; the ones after them move with the text.
    cached.spans.drain(block.start..own.end);
    let index_moved = |index: usize| after(index, own.end, block.start);
    if let Some(tail) = cached.spans.get_mut(block.start..) {
        for span in tail {
            span.range = moved(&span.range, &byte_moved);
        }
    }
    let line_shift = |index: usize| index.saturating_sub(removed).saturating_add(added);
    if let Some(tail) = cached.lines.get_mut(b.saturating_add(1)..) {
        for line in tail {
            line.range = moved(&line.range, &byte_moved);
            line.prefix = line.prefix.iter().map(|prefix| moved_prefix(prefix, &byte_moved)).collect();
            line.spans = moved(&line.spans, &index_moved);
            line.kind = table_index(line.kind, |index| index.saturating_sub(dropped));
        }
    }
    // The tables after the replaced lines only move.
    for table in &mut cached.tables {
        if table.lines.start > b {
            table.lines = line_shift(table.lines.start)..line_shift(table.lines.end);
            for row in &mut table.rows {
                for cell in row {
                    *cell = moved(cell, &byte_moved);
                }
            }
        }
    }
    cached.lines.splice(a..=b, lines);
}

/// Something whose structure a window cannot be cut out of: it spills over blank lines
/// (`%%comment%%`), needs the whole text (`[^1]` definitions) or is a definition line that
/// `pulldown-cmark` does not report.
fn volatile(text: &str) -> bool {
    text.contains("%%") || text.contains("[^") || text.contains("$$") || text.lines().any(definition_like)
}

fn definition_like(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with('[') && line.contains("]:")
}

fn moved(range: &Range<usize>, at: &impl Fn(usize) -> usize) -> Range<usize> {
    at(range.start)..at(range.end)
}

fn moved_prefix(prefix: &Prefix, at: &impl Fn(usize) -> usize) -> Prefix {
    match prefix {
        Prefix::Quote { marker, callout } => Prefix::Quote { marker: moved(marker, at), callout: *callout },
        Prefix::Item { marker, number, task } => {
            let task = task.as_ref().map(|task| Task { range: moved(&task.range, at), ..*task });
            Prefix::Item { marker: moved(marker, at), number: *number, task }
        }
        Prefix::Footnote { marker } => Prefix::Footnote { marker: moved(marker, at) },
    }
}

/// A table line whose table index is moved by `at`.
fn table_index(kind: LineKind, at: impl Fn(usize) -> usize) -> LineKind {
    match kind {
        LineKind::TableHead(index) => LineKind::TableHead(at(index)),
        LineKind::TableDelimiter(index) => LineKind::TableDelimiter(at(index)),
        LineKind::TableRow(index) => LineKind::TableRow(at(index)),
        other => other,
    }
}

/// `at` moved from the old text into the new one, where `from..to` took the place of `from..from`.
fn after(at: usize, from: usize, to: usize) -> usize {
    at.saturating_sub(from).saturating_add(to)
}

/// Where two texts differ: the bytes before `prefix` are the same in both, and so are the bytes from
/// `old_end` and `new_end` on.
struct Change {
    prefix: usize,
    old_end: usize,
    new_end: usize,
}

impl Change {
    fn find(old: &str, new: &str) -> Change {
        let (old_len, new_len) = (old.len(), new.len());
        let (mut prefix, mut suffix) = (0, 0);
        while prefix < old_len.min(new_len) && old.as_bytes().get(prefix) == new.as_bytes().get(prefix) {
            prefix += 1;
        }
        while prefix > 0 && !new.is_char_boundary(prefix) {
            prefix -= 1;
        }
        let limit = old_len.min(new_len) - prefix;
        while suffix < limit && old.as_bytes().get(old_len - 1 - suffix) == new.as_bytes().get(new_len - 1 - suffix) {
            suffix += 1;
        }
        while suffix > 0 && (!new.is_char_boundary(new_len - suffix) || !old.is_char_boundary(old_len - suffix)) {
            suffix -= 1;
        }
        Change { prefix, old_end: old_len - suffix, new_end: new_len - suffix }
    }
}

/// A window of the note that has to be read again: which lines it covers and where it sits.
struct Plan {
    change: Change,
    /// The first and the last line the window covers.
    start: usize,
    end: usize,
    /// The window in the new text: its start is where the line at `start` begins.
    window: Range<usize>,
    /// How many tables the window held.
    tables: usize,
}

impl Plan {
    /// Where a window can be cut around the change, or `None` when no window can be cut safely.
    fn find(old: &str, cached: &Syntax, new: &str) -> Option<Plan> {
        if old.is_empty() || cached.lines.is_empty() {
            return None;
        }
        let change = Change::find(old, new);
        // A window may only be cut at a blank line that is not inside anything, and the line the change
        // is on must hold nothing that reaches over such a cut.
        let seam_start = new.get(..change.prefix)?.rfind('\n').map_or(0, |at| at + 1);
        let seam_end = new.get(change.new_end..)?.find('\n').map_or(new.len(), |at| change.new_end + at);
        if volatile(new.get(seam_start..seam_end)?) {
            return None;
        }
        let at = change.prefix.min(old.len().saturating_sub(1));
        let touched = cached.lines.iter().rev().find(|line| line.range.start <= at)?;
        if matches!(touched.kind, LineKind::Math | LineKind::MathEdge | LineKind::Html) {
            return None;
        }
        if cached
            .spans
            .get(touched.spans.clone())
            .is_some_and(|spans| spans.iter().any(|span| matches!(span.kind, SpanKind::Comment)))
        {
            return None;
        }
        let start = cached
            .lines
            .iter()
            .enumerate()
            // An edit to the seam line can also change the previous line's block id.
            .take_while(|(index, line)| *index == 0 || line.range.start < seam_start)
            .filter(|(index, _)| cut_at(&cached.lines, *index))
            .map(|(index, _)| index)
            .last()?;
        let end = cached
            .lines
            .iter()
            .enumerate()
            .skip(start)
            .find(|(index, line)| line.range.start >= change.old_end && cut_at(&cached.lines, *index))
            .map(|(index, _)| index)?;
        let base = cached.lines.get(start)?.range.start;
        let border = cached.lines.get(end)?.range.end;
        let window = base..after(border, change.old_end, change.new_end);
        new.get(window.clone())?;
        let tables =
            cached.tables.iter().filter(|table| table.lines.start >= start && table.lines.end <= end + 1).count();
        Some(Plan { change, start, end, window, tables })
    }

    /// Read the window again, or `None` when it does not read as the old one did.
    fn read(&self, cached: &Syntax, new: &str) -> Option<Syntax> {
        let reparsed = syntax(new.get(self.window.clone())?);
        if reparsed.lines.len() != self.end + 1 - self.start {
            return None;
        }
        let last = reparsed.lines.len().saturating_sub(1);
        if !cut_at(&reparsed.lines, 0) || !cut_at(&reparsed.lines, last) {
            return None;
        }
        if reparsed.tables.len() != self.tables {
            return None;
        }
        let at = |byte: usize| byte.saturating_sub(self.window.start);
        // The lines the window starts with, and the one it ends with, must read as they did.
        for (index, old_line) in cached.lines.iter().enumerate().skip(self.start) {
            if index != self.end && old_line.range.end > self.change.prefix {
                break;
            }
            let new_line = reparsed.lines.get(index - self.start)?;
            let reads = same(
                new_line,
                reparsed.spans.get(new_line.spans.clone())?,
                old_line,
                cached.spans.get(old_line.spans.clone())?,
                &at,
            );
            if !reads {
                return None;
            }
        }
        Some(reparsed)
    }

    /// Put the window, read again, back into the note, in place.
    ///
    /// The window holds as many lines and tables as the old one did, so only the bytes inside it move;
    /// the lines and tables after it keep their places and only their offsets follow the change.
    ///
    /// `false` only when the window does not fit the note as it stands, and then nothing has moved.
    fn apply(&self, cached: &mut Syntax, window: &Syntax) -> bool {
        let base = |byte: usize| byte.saturating_add(self.window.start);
        let (Some(first), Some(last)) = (cached.lines.get(self.start), cached.lines.get(self.end)) else {
            return false;
        };
        // Where the window's spans were, and how many tables come before it.
        let block = first.spans.start..last.spans.end;
        let head = cached.tables.iter().filter(|table| table.lines.end <= self.start).count();
        let mut lines = Vec::with_capacity(window.lines.len());
        let mut spans = Vec::with_capacity(window.spans.len());
        for line in &window.lines {
            let Some(own) = window.spans.get(line.spans.clone()) else { return false };
            let start = spans.len();
            spans.extend(own.iter().map(|span| Span { range: moved(&span.range, &base), kind: span.kind.clone() }));
            lines.push(Line {
                range: moved(&line.range, &base),
                kind: table_index(line.kind, |index| index.saturating_add(head)),
                prefix: line.prefix.iter().map(|prefix| moved_prefix(prefix, &base)).collect(),
                spans: start..spans.len(),
            });
        }
        // Every slot the window goes into must be there before anything moves: from here on nothing
        // can fail, so a `false` never leaves the cache half changed.
        let scope = head..head.saturating_add(window.tables.len());
        if cached.spans.get(block.clone()).is_none()
            || cached.lines.get(self.start..=self.end).is_none()
            || cached.tables.get(scope.clone()).is_none()
        {
            return false;
        }
        let added = spans.len();
        cached.spans.splice(block.clone(), spans);
        let ended = block.start.saturating_add(added);
        // The spans after the window only move; the window's own are the ones just read.
        let (old_end, new_end) = (self.change.old_end, self.change.new_end);
        let byte_moved = |at: usize| after(at, old_end, new_end);
        if let Some(tail) = cached.spans.get_mut(ended..) {
            for span in tail {
                span.range = moved(&span.range, &byte_moved);
            }
        }
        let span_moved = |at: usize| after(at, block.end, ended);
        for line in &mut lines {
            line.spans = block.start.saturating_add(line.spans.start)..block.start.saturating_add(line.spans.end);
        }
        // The lines after the window only move: the window still holds as many lines as it did.
        if let Some(tail) = cached.lines.get_mut(self.end + 1..) {
            for line in tail {
                line.range = moved(&line.range, &byte_moved);
                line.prefix = line.prefix.iter().map(|prefix| moved_prefix(prefix, &byte_moved)).collect();
                line.spans = moved(&line.spans, &span_moved);
            }
        }
        if let Some(slots) = cached.lines.get_mut(self.start..=self.end) {
            for (slot, line) in slots.iter_mut().zip(lines) {
                *slot = line;
            }
        }
        // The window's tables take the old ones' places; the ones after only move inside their cells.
        if let Some(slots) = cached.tables.get_mut(scope) {
            for (slot, table) in slots.iter_mut().zip(window.tables.iter()) {
                *slot = Table {
                    lines: moved(&table.lines, &|index| index.saturating_add(self.start)),
                    alignments: table.alignments.clone(),
                    rows: table.rows.iter().map(|row| row.iter().map(|cell| moved(cell, &base)).collect()).collect(),
                };
            }
        }
        for index in head.saturating_add(self.tables)..cached.tables.len() {
            let Some(table) = cached.tables.get_mut(index) else { continue };
            for row in &mut table.rows {
                for cell in row {
                    let at = moved(cell, &byte_moved);
                    *cell = at;
                }
            }
        }
        true
    }
}

/// Whether a window of the note may start or end at the line at `index`: where the note can be split
/// without the part before it telling the part after it anything.
///
/// The line must be at the left edge and in no container (`prefix` is empty), and then:
///
/// - a blank line ends every open paragraph, quote and list item;
/// - an ATX heading ends them too and starts again at the top level. CommonMark 0.31.2, "ATX
///   headings": "ATX headings can interrupt a paragraph", so no paragraph above it goes on in it;
///   "Block quotes" and "List items": a line without the marker only continues the container as
///   "lazy continuation text", which must be paragraph text, so a heading there ends the container
///   instead of being read as part of it. It is also the same heading read on its own.
///   This holds only when the line really is an ATX heading: an indent of four spaces makes it code,
///   and then its kind is `Code`, not `Heading`; inside a fenced block, an HTML block, a math block,
///   the front matter or a table it is `Code`, `Html`, `Math`, `FrontMatter*` or a table row, never
///   `Heading`; a `%%comment%%` over several lines is caught by `volatile` before any window is cut,
///   and so is a link reference definition. The one `Heading` that is not self-contained is the
///   text line of a setext heading, which needs its underline: it is refused below.
fn cut_at(lines: &[Line], index: usize) -> bool {
    let Some(line) = lines.get(index) else { return false };
    if !line.prefix.is_empty() {
        return false;
    }
    match line.kind {
        LineKind::Blank => true,
        LineKind::Heading(_) => {
            !matches!(lines.get(index + 1).map(|next| next.kind), Some(LineKind::HeadingUnderline(_)))
        }
        _ => false,
    }
}

/// Whether two lines read the same, the old one moved by `at`.
fn same(
    new_line: &Line,
    new_spans: &[Span],
    old_line: &Line,
    old_spans: &[Span],
    at: &impl Fn(usize) -> usize,
) -> bool {
    if new_line.kind != old_line.kind || new_line.prefix.len() != old_line.prefix.len() {
        return false;
    }
    for (new, old) in new_line.prefix.iter().zip(old_line.prefix.iter()) {
        if *new != moved_prefix(old, at) {
            return false;
        }
    }
    if new_spans.len() != old_spans.len() {
        return false;
    }
    for (new, old) in new_spans.iter().zip(old_spans.iter()) {
        if new.kind != old.kind || new.range != moved(&old.range, at) {
            return false;
        }
    }
    true
}

// ---------------------------------------------------------------- line helpers

/// Every line of `text`: where it starts and where it ends, without its line break.
fn split(text: &str) -> Vec<Range<usize>> {
    let mut lines = Vec::new();
    let mut start = 0;
    for line in text.split('\n') {
        let end = start + line.strip_suffix('\r').map_or(line.len(), str::len);
        lines.push(start..end);
        start += line.len() + 1;
    }
    if let Some(first) = lines.first_mut() {
        first.start = bom_len(text).min(first.end);
    }
    lines
}

fn byte(text: &str, at: usize) -> Option<u8> {
    text.as_bytes().get(at).copied()
}

fn line_at(lines: &[Range<usize>], at: usize) -> Option<usize> {
    lines.partition_point(|line| line.start <= at).checked_sub(1)
}

fn last_line_of(lines: &[Range<usize>], range: &Range<usize>) -> Option<usize> {
    let at = if range.end > range.start { range.end - 1 } else { range.start };
    line_at(lines, at)
}

/// The first and the last line a range covers; most ranges sit on one line, so search once for those.
fn lines_of(lines: &[Range<usize>], range: &Range<usize>) -> Option<(usize, usize)> {
    let first = line_at(lines, range.start)?;
    if lines.get(first).is_some_and(|line| range.end <= line.end) {
        return Some((first, first));
    }
    Some((first, last_line_of(lines, range)?))
}

/// The next byte of a line Obsidian's own syntax could start at, so a scan skips the words in between.
fn next_mark(text: &str, from: usize, end: usize) -> Option<usize> {
    let bytes = text.get(from..end)?.as_bytes();
    let mut at = 0;
    while let Some(byte) = bytes.get(at) {
        match *byte {
            b'%' | b'=' | b'#' | b'^' | b'\\' | b'&' => return Some(from + at),
            // A bare URL is the only thing an `h` starts.
            b'h' if bytes.get(at..).is_some_and(|tail| tail.starts_with(b"http")) => return Some(from + at),
            _ => at += 1,
        }
    }
    None
}

fn find_in(text: &str, from: usize, to: usize, needle: &str) -> Option<usize> {
    text.get(from..to)?.find(needle).map(|at| from + at)
}

fn first_non_space(text: &str, mut pos: usize, end: usize) -> usize {
    while pos < end && matches!(byte(text, pos), Some(b' ' | b'\t')) {
        pos += 1;
    }
    pos
}

fn trim_spaces(text: &str, range: Range<usize>, end: usize) -> Range<usize> {
    let mut start = range.start.min(end);
    let mut stop = range.end.min(end);
    while start < stop && matches!(byte(text, start), Some(b' ' | b'\t')) {
        start += 1;
    }
    while stop > start && matches!(byte(text, stop - 1), Some(b' ' | b'\t')) {
        stop -= 1;
    }
    start..stop
}

// ---------------------------------------------------------------- prefix markers

/// The `> ` of a quote at `pos`, or an empty marker where the line's own text starts.
fn quote_marker(text: &str, pos: usize, end: usize) -> (Range<usize>, usize) {
    let mut at = pos;
    let mut spaces = 0;
    while spaces < 3 && at < end && byte(text, at) == Some(b' ') {
        at += 1;
        spaces += 1;
    }
    if byte(text, at) == Some(b'>') {
        at += 1;
        if byte(text, at) == Some(b' ') {
            at += 1;
        }
        (pos..at, at)
    } else {
        let content = first_non_space(text, pos, end);
        (content..content, content)
    }
}

/// The marker of a list item at `pos`, with the number of an ordered item.
fn item_marker(text: &str, pos: usize, end: usize) -> Option<(usize, Option<u64>)> {
    let first = text.get(pos..end)?.chars().next()?;
    let mut at = pos;
    let number = if matches!(first, '-' | '*' | '+') {
        at += 1;
        None
    } else if first.is_ascii_digit() {
        let mut digits = String::new();
        while let Some(ch) = text.get(at..end).and_then(|rest| rest.chars().next()) {
            if !ch.is_ascii_digit() {
                break;
            }
            digits.push(ch);
            at += 1;
        }
        if !matches!(text.get(at..end)?.chars().next(), Some('.' | ')')) {
            return None;
        }
        at += 1;
        Some(digits.parse::<u64>().ok()?)
    } else {
        return None;
    };
    if byte(text, at) == Some(b' ') {
        at += 1;
    }
    Some((at, number))
}

/// Read the source because pulldown-cmark only reports standard task boxes.
fn task_box(text: &str, from: usize, end: usize) -> Option<Task> {
    let start = first_non_space(text, from, end);
    let mut chars = text.get(start..end)?.strip_prefix('[')?.chars();
    let symbol = chars.next()?;
    if matches!(symbol, ']' | '\r' | '\n') || chars.next()? != ']' || !matches!(chars.next(), None | Some(' ')) {
        return None;
    }
    Some(Task { range: start..start + 2 + symbol.len_utf8(), symbol, done: matches!(symbol, 'x' | 'X') })
}

/// The bytes the marker of the item that starts at `at` takes, with the space after it.
fn item_len(text: &str, lines: &[Range<usize>], at: usize) -> usize {
    let Some(line) = line_at(lines, at) else { return 0 };
    let end = lines.get(line).map_or(at, |range| range.end);
    item_marker(text, at, end).map_or(0, |(end, _)| end.saturating_sub(at))
}

/// The `[^id]: ` of a footnote definition at `pos`.
fn footnote_marker(text: &str, pos: usize, end: usize) -> Option<usize> {
    let rest = text.get(pos..end)?;
    if !rest.starts_with("[^") {
        return None;
    }
    let close = rest.find("]:")?;
    let mut at = pos + close + 2;
    if byte(text, at) == Some(b' ') {
        at += 1;
    }
    Some(at)
}

fn callout_kind(name: &str) -> CalloutKind {
    match name.to_ascii_lowercase().as_str() {
        "abstract" | "summary" | "tldr" => CalloutKind::Abstract,
        "info" => CalloutKind::Info,
        "todo" => CalloutKind::Todo,
        "tip" | "hint" | "important" => CalloutKind::Tip,
        "success" | "check" | "done" => CalloutKind::Success,
        "question" | "help" | "faq" => CalloutKind::Question,
        "warning" | "caution" | "attention" => CalloutKind::Warning,
        "failure" | "fail" | "missing" => CalloutKind::Failure,
        "danger" | "error" => CalloutKind::Danger,
        "bug" => CalloutKind::Bug,
        "example" => CalloutKind::Example,
        "quote" | "cite" => CalloutKind::Quote,
        _ => CalloutKind::Note,
    }
}

fn level_of(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

fn alignment_of(alignment: CmAlignment) -> Alignment {
    match alignment {
        CmAlignment::Left => Alignment::Left,
        CmAlignment::Center => Alignment::Centre,
        CmAlignment::Right => Alignment::Right,
        CmAlignment::None => Alignment::None,
    }
}

/// What a quote, list item or footnote definition is, while it is open.
#[derive(Clone, Debug)]
enum ContainerKind {
    Quote { callout: Option<Callout> },
    Item,
    Footnote,
}

#[derive(Clone, Debug)]
struct Container {
    kind: ContainerKind,
    range: Range<usize>,
}

/// A table while it is being read.
#[derive(Clone, Debug)]
struct TableBuild {
    lines: Range<usize>,
    alignments: Vec<Alignment>,
    rows: Vec<(usize, Vec<Range<usize>>)>,
}

/// A link or image that is open, with the ranges of its first and of its last inner element.
#[derive(Clone, Debug)]
struct LinkFrame {
    range: Range<usize>,
    image: bool,
    link_type: LinkType,
    dest: String,
    first: Option<usize>,
    last: Option<usize>,
}

impl LinkFrame {
    fn see(&mut self, range: &Range<usize>) {
        if range.start >= range.end {
            return;
        }
        self.first = Some(self.first.map_or(range.start, |at| at.min(range.start)));
        self.last = Some(self.last.map_or(range.end, |at| at.max(range.end)));
    }
}

// ---------------------------------------------------------------- the builder

struct Builder<'a> {
    text: &'a str,
    lines: Vec<Range<usize>>,
    kinds: Vec<Option<LineKind>>,
    /// Where the `#`s of an ATX heading start.
    atx: Vec<Option<usize>>,
    /// Where a line's own text starts, after its prefixes.
    content: Vec<usize>,
    claimed: Vec<bool>,
    prefixes: Vec<Vec<Prefix>>,
    quoted_fences: Vec<(usize, usize, usize)>,
    containers: Vec<Container>,
    open: Vec<usize>,
    spans: Vec<Span>,
    tables: Vec<TableBuild>,
    table: Option<usize>,
    cells: Vec<Range<usize>>,
    cell: Option<Range<usize>>,
    in_head: bool,
    row: Option<usize>,
    links: Vec<LinkFrame>,
    comment: Option<usize>,
}

impl<'a> Builder<'a> {
    fn new(text: &'a str) -> Self {
        let lines = split(text);
        let count = lines.len();
        Self {
            text,
            lines,
            kinds: vec![None; count],
            atx: vec![None; count],
            content: vec![0; count],
            claimed: vec![false; count],
            prefixes: Vec::new(),
            quoted_fences: Vec::new(),
            containers: Vec::new(),
            open: Vec::new(),
            spans: Vec::new(),
            tables: Vec::new(),
            table: None,
            cells: Vec::new(),
            cell: None,
            in_head: false,
            row: None,
            links: Vec::new(),
            comment: None,
        }
    }

    fn build(mut self) -> Syntax {
        self.walk();
        self.prefixes();
        for (start, first, last) in std::mem::take(&mut self.quoted_fences) {
            let Some(open) = self.lines.get(first).and_then(|line| self.text.get(start..line.end)) else { continue };
            let Some((ch, count)) = fence_open(open) else { continue };
            if last > first
                && let (Some(&content), Some(line)) = (self.content.get(last), self.lines.get(last))
                && self.text.get(content..line.end).is_some_and(|close| fence_closes(close, ch, count))
            {
                self.set(last, LineKind::Fence);
            }
        }
        self.definitions();
        self.fill_kinds();
        self.scan();
        self.heading_markup();
        self.assemble()
    }

    // ------------------------------------------------------------ helpers

    fn set(&mut self, line: usize, kind: LineKind) {
        if let Some(slot) = self.kinds.get_mut(line) {
            *slot = Some(kind);
        }
    }

    fn kind_lines(&mut self, range: &Range<usize>, kind: LineKind) {
        let Some((first, last)) = lines_of(&self.lines, range) else { return };
        for line in first..=last {
            self.set(line, kind);
        }
    }

    fn span(&mut self, range: Range<usize>, kind: SpanKind) {
        if range.start < range.end {
            self.spans.push(Span { range, kind });
        }
    }

    fn claim(&mut self, range: &Range<usize>) {
        let Some((first, last)) = lines_of(&self.lines, range) else { return };
        for line in first..=last {
            if let Some(slot) = self.claimed.get_mut(line) {
                *slot = true;
            }
        }
    }

    fn line_text(&self, line: usize) -> &'a str {
        self.lines.get(line).and_then(|range| self.text.get(range.clone())).unwrap_or_default()
    }

    fn push_container(&mut self, kind: ContainerKind, range: &Range<usize>) {
        self.containers.push(Container { kind, range: range.clone() });
        self.open.push(self.containers.len().saturating_sub(1));
    }

    // ------------------------------------------------------------ the event walk

    fn walk(&mut self) {
        let front = front_matter_end(self.text);
        // Front matter is not markdown: blank it out for the parser, the offsets stay the same.
        let blanked = Some(front.map_or(bom_len(self.text), |(_, end)| end)).filter(|end| *end > 0).and_then(|end| {
            let mut bytes = self.text.as_bytes().to_vec();
            for byte in bytes.get_mut(..end)? {
                if *byte != b'\n' {
                    *byte = b' ';
                }
            }
            String::from_utf8(bytes).ok()
        });
        if let Some((last, _)) = front {
            self.set(0, LineKind::FrontMatterEdge);
            self.set(last, LineKind::FrontMatterEdge);
            for line in 1..last {
                self.set(line, LineKind::FrontMatter);
            }
        }
        let source = blanked.as_deref().unwrap_or(self.text);
        for (event, range) in parser(source).into_offset_iter() {
            if !matches!(event, Event::End(TagEnd::Link) | Event::End(TagEnd::Image))
                && let Some(frame) = self.links.last_mut()
            {
                frame.see(&range);
            }
            match event {
                Event::Start(tag) => match tag {
                    Tag::Heading { level, .. } => self.heading(level, &range),
                    Tag::BlockQuote(_) => self.quote(&range),
                    Tag::CodeBlock(kind) => self.code_block(kind, &range),
                    Tag::HtmlBlock => self.kind_lines(&range, LineKind::Html),
                    Tag::Item => self.push_container(ContainerKind::Item, &range),
                    Tag::FootnoteDefinition(_) => self.push_container(ContainerKind::Footnote, &range),
                    Tag::Table(alignments) => self.open_table(alignments, &range),
                    Tag::TableHead => self.table_head(&range),
                    Tag::TableRow => self.table_row(&range),
                    Tag::TableCell => self.cell = Some(range.clone()),
                    Tag::MetadataBlock(_) => {}
                    Tag::Link { link_type, ref dest_url, .. } => {
                        self.open_link(false, link_type, dest_url.to_string(), &range);
                    }
                    Tag::Image { link_type, ref dest_url, .. } => {
                        self.open_link(true, link_type, dest_url.to_string(), &range);
                    }
                    _ => {}
                },
                Event::End(tag) => match tag {
                    TagEnd::BlockQuote(_) | TagEnd::Item | TagEnd::FootnoteDefinition => {
                        self.open.pop();
                    }
                    TagEnd::TableHead => self.table_head_end(),
                    TagEnd::TableRow => self.table_row_end(),
                    TagEnd::TableCell => self.cell_end(&range),
                    TagEnd::Table => self.table_end(&range),
                    TagEnd::Emphasis => self.delimited(&range, SpanKind::Emphasis),
                    TagEnd::Strong => self.delimited(&range, SpanKind::Strong),
                    TagEnd::Strikethrough => self.delimited(&range, SpanKind::Strikethrough),
                    TagEnd::Link | TagEnd::Image => self.close_link(),
                    _ => {}
                },
                Event::Text(_) => self.claim(&range),
                Event::Code(_) => {
                    self.delimited(&range, SpanKind::Code);
                    self.claim(&range);
                }
                Event::InlineMath(_) => {
                    self.delimited(&range, SpanKind::Math);
                    self.claim(&range);
                }
                Event::DisplayMath(_) => self.display_math(&range),
                Event::InlineHtml(_) => {
                    self.span(range.clone(), SpanKind::Html);
                    self.claim(&range);
                }
                Event::FootnoteReference(label) => self.footnote_ref(&label, &range),
                Event::SoftBreak => self.claim(&range),
                Event::HardBreak if byte(self.text, range.start) == Some(b'\\') => {
                    self.span(range.start..range.start + 1, SpanKind::Markup);
                }
                Event::Rule => {
                    if let Some(line) = line_at(&self.lines, range.start) {
                        self.set(line, LineKind::Rule);
                    }
                }
                _ => {}
            }
        }
    }

    fn heading(&mut self, level: HeadingLevel, range: &Range<usize>) {
        let level = level_of(level);
        let Some((first, last)) = lines_of(&self.lines, range) else { return };
        if last > first {
            for line in first..last {
                self.set(line, LineKind::Heading(level));
            }
            self.set(last, LineKind::HeadingUnderline(level));
        } else {
            self.set(first, LineKind::Heading(level));
            if let Some(slot) = self.atx.get_mut(first) {
                *slot = Some(range.start);
            }
        }
    }

    fn quote(&mut self, range: &Range<usize>) {
        let callout = self.callout(range);
        self.push_container(ContainerKind::Quote { callout }, range);
    }

    fn callout(&mut self, range: &Range<usize>) -> Option<Callout> {
        let text = self.text;
        let line = line_at(&self.lines, range.start)?;
        let end = self.lines.get(line).map_or(range.start, |line| line.end);
        let (_, pos) = quote_marker(text, range.start, end);
        if byte(text, pos) != Some(b'[') || byte(text, pos + 1) != Some(b'!') {
            return None;
        }
        let mut at = pos + 2;
        let name_start = at;
        while byte(text, at).is_some_and(|byte| byte.is_ascii_alphabetic()) {
            at += 1;
        }
        let name = text.get(name_start..at)?;
        if name.is_empty() || byte(text, at) != Some(b']') {
            return None;
        }
        at += 1;
        let mut fold = None;
        match byte(text, at) {
            Some(b'-') => {
                fold = Some(true);
                at += 1;
            }
            Some(b'+') => {
                fold = Some(false);
                at += 1;
            }
            _ => {}
        }
        if at < end && !matches!(byte(text, at), Some(b' ' | b'\t')) {
            return None;
        }
        if byte(text, at) == Some(b' ') {
            at += 1;
        }
        let kind = callout_kind(name);
        self.span(pos..at, SpanKind::Markup);
        Some(Callout { kind, title: true, fold })
    }

    fn code_block(&mut self, kind: CodeBlockKind<'_>, range: &Range<usize>) {
        let Some((first, last)) = lines_of(&self.lines, range) else { return };
        match kind {
            CodeBlockKind::Indented => {
                for line in first..=last {
                    self.set(line, LineKind::Code);
                }
            }
            CodeBlockKind::Fenced(_) => {
                self.set(first, LineKind::Fence);
                let quoted = self.open.iter().any(|&index| {
                    self.containers
                        .get(index)
                        .is_some_and(|container| matches!(container.kind, ContainerKind::Quote { .. }))
                });
                if quoted {
                    self.quoted_fences.push((range.start, first, last));
                }
                let closes = !quoted && last > first && self.fence_closes_line(first, last);
                if closes {
                    self.set(last, LineKind::Fence);
                }
                let body = if closes { last.saturating_sub(1) } else { last };
                for line in first + 1..=body {
                    self.set(line, LineKind::Code);
                }
                self.info(first, quoted.then_some(range.start));
            }
        }
    }

    fn fence_closes_line(&self, first: usize, last: usize) -> bool {
        let (Some((ch, count)), Some(_)) = (fence_open(self.line_text(first)), fence_open(self.line_text(last))) else {
            return false;
        };
        fence_closes(self.line_text(last), ch, count)
    }

    /// The language word of a fence.
    fn info(&mut self, line: usize, start: Option<usize>) {
        let text = self.text;
        let Some(range) = self.lines.get(line).cloned() else { return };
        let mut at = first_non_space(text, start.unwrap_or(range.start), range.end);
        let ch = match byte(text, at) {
            Some(byte @ (b'`' | b'~')) => byte,
            _ => return,
        };
        while byte(text, at) == Some(ch) {
            at += 1;
        }
        at = first_non_space(text, at, range.end);
        let start = at;
        while at < range.end && !matches!(byte(text, at), Some(b' ' | b'\t')) {
            at += 1;
        }
        if start < at {
            self.span(start..at, SpanKind::Info);
        }
    }

    fn display_math(&mut self, range: &Range<usize>) {
        let Some((first, last)) = lines_of(&self.lines, range) else { return };
        if last > first && self.line_text(first).trim() == "$$" && self.line_text(last).trim() == "$$" {
            self.set(first, LineKind::MathEdge);
            self.set(last, LineKind::MathEdge);
            for line in first + 1..last {
                self.set(line, LineKind::Math);
            }
        } else {
            self.delimited(range, SpanKind::Math);
        }
        self.claim(range);
    }

    fn delimited(&mut self, range: &Range<usize>, kind: SpanKind) {
        let text = self.text;
        self.span(range.clone(), kind);
        if range.end <= range.start {
            return;
        }
        let Some(ch) = text.get(range.start..range.end).and_then(|rest| rest.chars().next()) else {
            return;
        };
        if !ch.is_ascii() {
            return;
        }
        let ch = ch as u8;
        let mut lead = 0;
        while range.start + lead < range.end && byte(text, range.start + lead) == Some(ch) {
            lead += 1;
        }
        let mut trail = 0;
        while range.end - trail > range.start + lead && byte(text, range.end - trail - 1) == Some(ch) {
            trail += 1;
        }
        if lead > 0 {
            self.span(range.start..range.start + lead, SpanKind::Markup);
        }
        if trail > 0 {
            self.span(range.end - trail..range.end, SpanKind::Markup);
        }
    }

    fn footnote_ref(&mut self, label: &str, range: &Range<usize>) {
        self.span(range.clone(), SpanKind::FootnoteRef);
        self.span(range.clone(), SpanKind::Shown(format!("[{label}]")));
        self.claim(range);
    }

    fn open_link(&mut self, image: bool, link_type: LinkType, dest: String, range: &Range<usize>) {
        self.links.push(LinkFrame { range: range.clone(), image, link_type, dest, first: None, last: None });
    }

    fn close_link(&mut self) {
        let Some(frame) = self.links.pop() else { return };
        let text = self.text;
        let range = frame.range;
        let inner = match (frame.first, frame.last) {
            (Some(first), Some(last)) if first < last => Some(first..last),
            _ => None,
        };
        if frame.image {
            let (width, height) = match (frame.link_type, inner.as_ref()) {
                (LinkType::WikiLink { .. }, Some(inner)) => {
                    text.get(inner.start..inner.end).map(dimensions).unwrap_or_default()
                }
                _ => (None, None),
            };
            self.span(range.clone(), SpanKind::Image { target: frame.dest, width, height });
        } else {
            let url = match frame.link_type {
                LinkType::WikiLink { .. } => None,
                LinkType::Autolink | LinkType::Email => Some(frame.dest),
                _ if has_scheme(&frame.dest) => Some(frame.dest),
                _ => None,
            };
            self.span(range.clone(), SpanKind::Link { url });
            if let (Some(inner), LinkType::WikiLink { has_pothole: false }) = (inner.as_ref(), frame.link_type)
                && let Some(label) = text.get(inner.start..inner.end).and_then(wiki_shown)
            {
                self.span(inner.clone(), SpanKind::Shown(label));
            }
        }
        if let Some(inner) = inner {
            if range.start < inner.start {
                self.span(range.start..inner.start, SpanKind::Markup);
            }
            if inner.end < range.end {
                self.span(inner.end..range.end, SpanKind::Markup);
            }
        }
    }

    // ------------------------------------------------------------ tables

    fn open_table(&mut self, alignments: Vec<CmAlignment>, range: &Range<usize>) {
        let line = line_at(&self.lines, range.start).unwrap_or(0);
        self.tables.push(TableBuild {
            lines: line..line,
            alignments: alignments.into_iter().map(alignment_of).collect(),
            rows: Vec::new(),
        });
        self.table = Some(self.tables.len().saturating_sub(1));
    }

    fn table_head(&mut self, range: &Range<usize>) {
        let (Some(index), Some(line)) = (self.table, line_at(&self.lines, range.start)) else { return };
        self.set(line, LineKind::TableHead(index));
        if let Some(table) = self.tables.get_mut(index) {
            table.lines = line..line;
        }
        self.cells.clear();
        self.in_head = true;
    }

    fn table_head_end(&mut self) {
        self.in_head = false;
        let Some(index) = self.table else { return };
        let Some(head) = self.tables.get(index).map(|table| table.lines.start) else { return };
        self.set(head + 1, LineKind::TableDelimiter(index));
        let cells = std::mem::take(&mut self.cells);
        if let Some(table) = self.tables.get_mut(index) {
            table.rows.push((head, cells));
        }
    }

    fn table_row(&mut self, range: &Range<usize>) {
        let (Some(index), Some(line)) = (self.table, line_at(&self.lines, range.start)) else { return };
        self.cells.clear();
        self.row = Some(line);
        if !self.in_head {
            self.set(line, LineKind::TableRow(index));
        }
    }

    fn table_row_end(&mut self) {
        let Some(row) = self.row.take() else { return };
        if self.in_head {
            return;
        }
        let Some(index) = self.table else { return };
        let cells = std::mem::take(&mut self.cells);
        if let Some(table) = self.tables.get_mut(index) {
            table.rows.push((row, cells));
        }
    }

    fn cell_end(&mut self, range: &Range<usize>) {
        let cell = if range.end > range.start { range.clone() } else { self.cell.clone().unwrap_or(range.clone()) };
        let Some(line) = line_at(&self.lines, cell.start) else { return };
        let end = self.lines.get(line).map_or(cell.end, |line| line.end);
        let trimmed = trim_spaces(self.text, cell, end);
        self.cells.push(trimmed);
    }

    fn table_end(&mut self, range: &Range<usize>) {
        let Some(index) = self.table else { return };
        let last = last_line_of(&self.lines, range);
        if let Some(table) = self.tables.get_mut(index)
            && let Some(last) = last
        {
            table.lines.end = last + 1;
        }
        self.table = None;
    }

    // ------------------------------------------------------------ prefixes

    fn prefixes(&mut self) {
        let count = self.lines.len();
        let mut out = Vec::with_capacity(count);
        // Containers come in the order they start, so the walk only moves forwards.
        let mut first = 0;
        for index in 0..count {
            let Some(line) = self.lines.get(index).cloned() else { continue };
            while self.containers.get(first).is_some_and(|container| container.range.end <= line.start) {
                first += 1;
            }
            let mut pos = line.start;
            let mut list = Vec::new();
            for container in
                self.containers.iter().skip(first).take_while(|container| container.range.start <= line.end)
            {
                if container.range.end <= line.start {
                    continue;
                }
                match &container.kind {
                    ContainerKind::Quote { callout } => {
                        let (marker, after) = quote_marker(self.text, pos, line.end);
                        let first = line_at(&self.lines, container.range.start) == Some(index);
                        list.push(Prefix::Quote {
                            marker,
                            callout: callout.map(|callout| Callout { title: first, ..callout }),
                        });
                        pos = after;
                    }
                    ContainerKind::Item => {
                        let (marker, number) = if line.start <= container.range.start {
                            let start = first_non_space(self.text, container.range.start, line.end);
                            match item_marker(self.text, start, line.end) {
                                Some((end, number)) => (start..end, number),
                                None => (pos..pos, None),
                            }
                        } else {
                            let len = item_len(self.text, &self.lines, container.range.start);
                            let spaces = first_non_space(self.text, pos, line.end) - pos;
                            let content = pos + len.min(spaces);
                            (content..content, None)
                        };
                        let task = if marker.is_empty() || self.kinds.get(index) == Some(&Some(LineKind::Code)) {
                            None
                        } else {
                            task_box(self.text, marker.end, line.end)
                        };
                        pos = marker.end;
                        list.push(Prefix::Item { marker, number, task });
                    }
                    ContainerKind::Footnote => {
                        let (marker, after) = if pos == container.range.start {
                            match footnote_marker(self.text, pos, line.end) {
                                Some(end) => (pos..end, end),
                                None => (pos..pos, pos),
                            }
                        } else {
                            let content = first_non_space(self.text, pos, line.end);
                            (content..content, content)
                        };
                        pos = after;
                        list.push(Prefix::Footnote { marker });
                    }
                }
            }
            if let Some(slot) = self.content.get_mut(index) {
                *slot = pos;
            }
            out.push(list);
        }
        self.prefixes = out;
    }

    // ------------------------------------------------------------ definitions, kinds

    fn definitions(&mut self) {
        for index in 0..self.lines.len() {
            if self.kinds.get(index).copied().flatten().is_some() || self.claimed.get(index).copied().unwrap_or(true) {
                continue;
            }
            let Some(line) = self.lines.get(index).cloned() else { continue };
            let start = self.content.get(index).copied().unwrap_or(line.start);
            if self.text.get(start..line.end).is_some_and(is_definition) {
                self.set(index, LineKind::Definition);
            }
        }
    }

    fn fill_kinds(&mut self) {
        for index in 0..self.lines.len() {
            if self.kinds.get(index).copied().flatten().is_some() {
                continue;
            }
            let Some(line) = self.lines.get(index).cloned() else { continue };
            let start = self.content.get(index).copied().unwrap_or(line.start);
            let marked = self.prefixes.get(index).is_some_and(|prefix| {
                prefix.iter().any(|prefix| {
                    let marker = match prefix {
                        Prefix::Quote { marker, .. } | Prefix::Item { marker, .. } | Prefix::Footnote { marker } => {
                            marker
                        }
                    };
                    !marker.is_empty()
                })
            });
            let blank = !marked && self.text.get(start..line.end).is_none_or(|rest| rest.trim().is_empty());
            self.set(index, if blank { LineKind::Blank } else { LineKind::Text });
        }
    }

    // ------------------------------------------------------------ Obsidian's own syntax

    fn scan(&mut self) {
        // What no scan may enter, collected once for every line.
        let mut blocked: Vec<Vec<Range<usize>>> = (0..self.lines.len()).map(|_| Vec::new()).collect();
        for span in self.spans.iter().filter(|span| blocks(&span.kind)) {
            let Some((first, last)) = lines_of(&self.lines, &span.range) else { continue };
            for slot in blocked.iter_mut().take(last + 1).skip(first) {
                slot.push(span.range.clone());
            }
        }
        for list in &mut blocked {
            list.sort_by_key(|range| range.start);
        }
        for (index, list) in blocked.iter().enumerate() {
            self.scan_line(index, list);
        }
        if let Some(open) = self.comment.take()
            && open < self.text.len()
        {
            self.span(open..self.text.len(), SpanKind::Comment);
        }
    }

    fn ends_text(&self, index: usize) -> bool {
        let next = index + 1;
        let (Some(prefix), Some(next_prefix), Some(Some(kind)), Some(range)) =
            (self.prefixes.get(index), self.prefixes.get(next), self.kinds.get(next), self.lines.get(next))
        else {
            return true;
        };
        !continues_text(self.text, prefix, *kind, next_prefix, range)
    }

    fn scan_line(&mut self, index: usize, blocked: &[Range<usize>]) {
        let Some(kind) = self.kinds.get(index).copied().flatten() else { return };
        if matches!(
            kind,
            LineKind::Code
                | LineKind::Fence
                | LineKind::FrontMatter
                | LineKind::FrontMatterEdge
                | LineKind::Math
                | LineKind::MathEdge
                | LineKind::Html
                | LineKind::Rule
                | LineKind::HeadingUnderline(_)
                | LineKind::Definition
                | LineKind::TableDelimiter(_)
        ) {
            if let Some(open) = self.comment.take() {
                let start = self.lines.get(index).map_or(open, |line| line.start);
                if open < start {
                    self.span(open..start, SpanKind::Comment);
                }
            }
            return;
        }
        let text = self.text;
        let Some(line) = self.lines.get(index).cloned() else { return };
        let end = line.end;
        let from = self.content.get(index).copied().unwrap_or(line.start).clamp(line.start, end);
        let mut pos = match self.comment.take() {
            Some(open) => match find_in(text, from, end, "%%") {
                Some(at) => {
                    self.span(open..at + 2, SpanKind::Comment);
                    at + 2
                }
                None => {
                    self.comment = Some(open);
                    return;
                }
            },
            None => from,
        };
        while pos < end {
            let Some(next) = next_mark(text, pos, end) else { break };
            let skip = blocked.partition_point(|range| range.end <= next);
            if let Some(range) = blocked.get(skip)
                && range.start <= next
            {
                pos = range.end.max(next + 1);
                continue;
            }
            let rest = text.get(next..end).unwrap_or_default();
            let Some(ch) = rest.chars().next() else { break };
            pos = next;
            match ch {
                '%' if rest.starts_with("%%") => match find_in(text, pos + 2, end, "%%") {
                    Some(at) => {
                        self.span(pos..at + 2, SpanKind::Comment);
                        pos = at + 2;
                    }
                    None => {
                        self.comment = Some(pos);
                        return;
                    }
                },
                '=' if rest.starts_with("==") => match find_in(text, pos + 2, end, "==") {
                    Some(at) => {
                        self.span(pos..at + 2, SpanKind::Highlight);
                        self.span(pos..pos + 2, SpanKind::Markup);
                        self.span(at..at + 2, SpanKind::Markup);
                        pos = at + 2;
                    }
                    None => pos += 2,
                },
                '#' => match tag_at(text, pos, end) {
                    Some((_, tag_end)) => {
                        self.span(pos..tag_end, SpanKind::Tag);
                        pos = tag_end;
                    }
                    None => pos += 1,
                },
                '^' if rest.starts_with("^[") => {
                    if let Some(body) = inline_footnote(rest) {
                        let after = pos + body.len() + 3;
                        self.span(pos..after, SpanKind::FootnoteRef);
                        self.span(pos..pos + 1, SpanKind::Markup);
                        pos = after;
                    } else {
                        pos += 1;
                    }
                }
                '^' if matches!(kind, LineKind::Heading(_)) || (kind == LineKind::Text && self.ends_text(index)) => {
                    match block_id(text, pos, end, from) {
                        Some(at) => {
                            self.span(pos..at, SpanKind::BlockId);
                            pos = at;
                        }
                        None => pos += 1,
                    }
                }
                '\\' => match rest.chars().nth(1) {
                    Some(next) if next.is_ascii_punctuation() => {
                        self.span(pos..pos + 1, SpanKind::Markup);
                        pos += 1 + next.len_utf8();
                    }
                    _ => pos += 1,
                },
                '&' => match entity(text, pos, end) {
                    Some((at, shown)) => {
                        self.span(pos..at, SpanKind::Shown(shown));
                        pos = at;
                    }
                    None => pos += 1,
                },
                _ => match url_at(text, pos, end, from) {
                    Some((at, url)) => {
                        self.span(pos..at, SpanKind::Link { url: Some(url.to_string()) });
                        pos = at;
                    }
                    None => pos += ch.len_utf8(),
                },
            }
        }
    }

    // ------------------------------------------------------------ markup directly in the line

    fn heading_markup(&mut self) {
        let count = self.lines.len();
        for index in 0..count {
            let Some(line) = self.lines.get(index).cloned() else { continue };
            let start = self.content.get(index).copied().unwrap_or(line.start);
            match self.kinds.get(index).copied().flatten() {
                Some(LineKind::Heading(_)) => {
                    let Some(at) = self.atx.get(index).copied().flatten() else { continue };
                    let mut pos = at;
                    while byte(self.text, pos) == Some(b'#') {
                        pos += 1;
                    }
                    while matches!(byte(self.text, pos), Some(b' ' | b'\t')) && pos < line.end {
                        pos += 1;
                    }
                    self.span(at..pos, SpanKind::Markup);
                    let mut stop = line.end;
                    while stop > at && matches!(byte(self.text, stop - 1), Some(b' ' | b'\t')) {
                        stop -= 1;
                    }
                    let mut hashes = stop;
                    while hashes > at && byte(self.text, hashes - 1) == Some(b'#') {
                        hashes -= 1;
                    }
                    if hashes < stop && hashes > at && matches!(byte(self.text, hashes - 1), Some(b' ' | b'\t')) {
                        self.span(hashes..stop, SpanKind::Markup);
                    }
                }
                Some(LineKind::HeadingUnderline(_) | LineKind::Rule) => {
                    let trimmed = trim_spaces(self.text, start..line.end, line.end);
                    self.span(trimmed, SpanKind::Markup);
                }
                _ => {}
            }
        }
    }

    // ------------------------------------------------------------ assembling

    fn assemble(self) -> Syntax {
        let Builder { lines, content, kinds, prefixes, spans, tables, .. } = self;
        let mut per: Vec<Vec<Span>> = (0..lines.len()).map(|_| Vec::new()).collect();
        for span in spans {
            split_span(&lines, &content, span, &mut per);
        }
        for list in &mut per {
            tidy(list);
        }
        let mut syntax = Syntax::default();
        syntax.lines.reserve(lines.len());
        for ((range, kind), (prefix, list)) in lines.into_iter().zip(kinds).zip(prefixes.into_iter().zip(per)) {
            let start = syntax.spans.len();
            syntax.spans.extend(list);
            syntax.lines.push(Line {
                range,
                kind: kind.unwrap_or(LineKind::Text),
                prefix,
                spans: start..syntax.spans.len(),
            });
        }
        syntax.tables = tables
            .into_iter()
            .map(|table| {
                let width = table.rows.first().map_or(0, |(_, cells)| cells.len());
                let mut rows = Vec::with_capacity(table.rows.len());
                for (line, mut cells) in table.rows {
                    let pad = syntax.lines.get(line).map_or(0, |line| line.range.end);
                    cells.truncate(width);
                    while cells.len() < width {
                        cells.push(pad..pad);
                    }
                    rows.push(cells);
                }
                Table { lines: table.lines, alignments: table.alignments, rows }
            })
            .collect();
        syntax
    }
}

// ---------------------------------------------------------------- spans, one line at a time

/// An adjacent text line belongs to the same block only if it stays in the same containers.
pub(crate) fn continues_text(
    text: &str,
    previous: &[Prefix],
    kind: LineKind,
    prefix: &[Prefix],
    range: &Range<usize>,
) -> bool {
    kind == LineKind::Text
        && previous.len() == prefix.len()
        && previous.iter().zip(prefix).all(|(old, new)| match (old, new) {
            (Prefix::Quote { .. }, Prefix::Quote { .. }) => true,
            (Prefix::Item { .. }, Prefix::Item { marker, .. })
            | (Prefix::Footnote { .. }, Prefix::Footnote { marker }) => marker.is_empty(),
            _ => false,
        })
        && prefix.last().is_none_or(|prefix| {
            let marker = match prefix {
                Prefix::Quote { marker, .. } | Prefix::Item { marker, .. } | Prefix::Footnote { marker } => marker,
            };
            // A line with only a quote marker does not continue a paragraph.
            text.get(marker.end..range.end).is_some_and(|rest| !rest.trim().is_empty())
        })
}

/// The kinds of span a scan of a line may not enter.
fn blocks(kind: &SpanKind) -> bool {
    matches!(
        kind,
        SpanKind::Code
            | SpanKind::Math
            | SpanKind::Link { .. }
            | SpanKind::Image { .. }
            | SpanKind::FootnoteRef
            | SpanKind::Html
            | SpanKind::Comment
    )
}

/// Add one span as one span per line; an element over several lines has one span on each.
fn split_span(lines: &[Range<usize>], content: &[usize], span: Span, per: &mut [Vec<Span>]) {
    if span.range.start >= span.range.end {
        return;
    }
    let Some(first) = line_at(lines, span.range.start) else { return };
    let Some(line) = lines.get(first) else { return };
    if span.range.end <= line.end {
        // The span sits inside one line: it is already in that line's place.
        if let Some(slot) = per.get_mut(first) {
            slot.push(span);
        }
        return;
    }
    let Some(last) = last_line_of(lines, &span.range) else { return };
    for index in first..=last {
        let Some(line) = lines.get(index) else { continue };
        let floor =
            if index == first { line.start } else { content.get(index).copied().unwrap_or(line.start).max(line.start) };
        let start = span.range.start.max(floor).min(line.end);
        let end = if index == last { span.range.end } else { line.end }.min(line.end);
        if start < end
            && let Some(slot) = per.get_mut(index)
        {
            slot.push(Span { range: start..end, kind: span.kind.clone() });
        }
    }
}

/// Put the spans of one line in order, clip the syntax characters that straddle another span, and
/// drop what overlaps partly or repeats.
fn tidy(spans: &mut Vec<Span>) {
    if spans.is_empty() {
        return;
    }
    order(spans);
    let mut candidates: Vec<usize> = Vec::new();
    for _ in 0..8 {
        if !spans.iter().any(|span| span.kind == SpanKind::Markup) {
            break;
        }
        // The ranges as they are at the start of the pass: a pass only ever shrinks what it reaches.
        let ranges: Vec<Range<usize>> = spans.iter().map(|span| span.range.clone()).collect();
        let mut by_start: Vec<usize> = (0..ranges.len()).collect();
        by_start.sort_by_key(|index| ranges.get(*index).map_or(0, |range| range.start));
        // The spans that are open where the sweep has got to: they start before it and end after it.
        let mut open: Vec<usize> = Vec::new();
        let mut changed = false;
        let mut first = 0;
        while first < by_start.len() {
            let Some(start) = by_start.get(first).and_then(|index| ranges.get(*index)).map(|range| range.start) else {
                break;
            };
            open.retain(|other| ranges.get(*other).is_some_and(|range| range.end > start));
            // Spans that start together are not open at each other, so they are one group.
            let mut after = first;
            while by_start.get(after).and_then(|index| ranges.get(*index)).is_some_and(|range| range.start == start) {
                after += 1;
            }
            for at in first..after {
                let Some(index) = by_start.get(at).copied() else { continue };
                let Some(end) = ranges.get(index).map(|range| range.end) else { continue };
                if spans.get(index).is_none_or(|span| span.kind != SpanKind::Markup) {
                    continue;
                }
                // Only a span that crosses an end of this one can clip it: the ones open where it
                // starts, and the ones that start inside it. The rest never meet its two conditions.
                candidates.clear();
                candidates.extend(open.iter().copied());
                let mut scan = first;
                while let Some(other) = by_start.get(scan).copied() {
                    let Some(other_range) = ranges.get(other) else { break };
                    if other_range.start >= end {
                        break;
                    }
                    if other != index && other_range.end > start {
                        candidates.push(other);
                    }
                    scan += 1;
                }
                // The order of the list is the order the range is measured against them in.
                candidates.sort_unstable();
                let Some(mut range) = ranges.get(index).cloned() else { continue };
                for other in &candidates {
                    let Some(other_range) = ranges.get(*other) else { continue };
                    if other_range.start < range.start && range.start < other_range.end && other_range.end < range.end {
                        range.start = other_range.end;
                        changed = true;
                    } else if range.start < other_range.start
                        && other_range.start < range.end
                        && range.end < other_range.end
                    {
                        range.end = other_range.start;
                        changed = true;
                    }
                    if range.start >= range.end {
                        break;
                    }
                }
                if let Some(span) = spans.get_mut(index) {
                    span.range = range;
                }
            }
            open.extend((first..after).filter_map(|at| by_start.get(at).copied()));
            first = after;
        }
        if !changed {
            break;
        }
    }
    let mut kept: Vec<Span> = Vec::with_capacity(spans.len());
    let mut reach = 0;
    for mut span in spans.drain(..) {
        if span.range.start >= span.range.end {
            continue;
        }
        if span.range.start < reach && span.range.end > reach {
            span.range.start = reach;
        }
        if span.range.start >= span.range.end {
            continue;
        }
        // A repeat has the same range and sits right next to it.
        let repeated = kept.iter().rev().take_while(|kept| kept.range == span.range).any(|kept| kept.kind == span.kind);
        if repeated {
            continue;
        }
        reach = reach.max(span.range.end);
        kept.push(span);
    }
    *spans = kept;
    order(spans);
}

/// `tidy` as it was before the spans of a line were put in order in linear time: every `Markup`
/// span against every span. The reference the fast one is held to, test only.
#[cfg(test)]
fn tidy_reference(spans: &mut Vec<Span>) {
    if spans.is_empty() {
        return;
    }
    order(spans);
    for _ in 0..8 {
        if !spans.iter().any(|span| span.kind == SpanKind::Markup) {
            break;
        }
        let others: Vec<Range<usize>> = spans.iter().map(|span| span.range.clone()).collect();
        let mut changed = false;
        for (index, span) in spans.iter_mut().enumerate() {
            if span.kind != SpanKind::Markup {
                continue;
            }
            let mut range = span.range.clone();
            for (other, other_range) in others.iter().enumerate() {
                if other == index {
                    continue;
                }
                if other_range.start < range.start && range.start < other_range.end && other_range.end < range.end {
                    range.start = other_range.end;
                    changed = true;
                } else if range.start < other_range.start
                    && other_range.start < range.end
                    && range.end < other_range.end
                {
                    range.end = other_range.start;
                    changed = true;
                }
                if range.start >= range.end {
                    break;
                }
            }
            span.range = range;
        }
        if !changed {
            break;
        }
    }
    let mut kept: Vec<Span> = Vec::with_capacity(spans.len());
    let mut reach = 0;
    for mut span in spans.drain(..) {
        if span.range.start >= span.range.end {
            continue;
        }
        if span.range.start < reach && span.range.end > reach {
            span.range.start = reach;
        }
        if span.range.start >= span.range.end {
            continue;
        }
        // A repeat has the same range and sits right next to it.
        let repeated = kept.iter().rev().take_while(|kept| kept.range == span.range).any(|kept| kept.kind == span.kind);
        if repeated {
            continue;
        }
        reach = reach.max(span.range.end);
        kept.push(span);
    }
    *spans = kept;
    order(spans);
}

/// Start, then the longer first, so an element of a line comes before what it holds.
fn order(spans: &mut [Span]) {
    spans.sort_by(|left, right| {
        left.range.start.cmp(&right.range.start).then_with(|| right.range.end.cmp(&left.range.end))
    });
}

// ---------------------------------------------------------------- Obsidian's syntax at a position

/// A bare URL at `pos`, with the offset just past it.
fn url_at(text: &str, pos: usize, end: usize, from: usize) -> Option<(usize, &str)> {
    let rest = text.get(pos..end)?;
    if !rest.starts_with("http://") && !rest.starts_with("https://") {
        return None;
    }
    if pos > from && text.get(..pos)?.chars().next_back().is_some_and(char::is_alphanumeric) {
        return None;
    }
    let mut stop = rest.len();
    if let Some(at) = rest.find([' ', '\t', '<', '>', '"', '`', '|', '\n', '\r']) {
        stop = at;
    }
    let url = rest.get(..stop)?;
    let mut take = url.len();
    while take > 0 {
        let Some(last) = url.get(take - 1..take).and_then(|tail| tail.chars().next()) else { break };
        if !matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}') {
            break;
        }
        if last == ')' && url.get(..take).is_some_and(|head| head.matches('(').count() >= head.matches(')').count()) {
            break;
        }
        take -= 1;
    }
    let url = url.get(..take)?;
    let at = pos + url.len();
    (at > pos).then_some((at, url))
}

/// The body of a note written at its reference, retaining nested and escaped brackets.
pub fn inline_footnote(text: &str) -> Option<&str> {
    let tail = text.strip_prefix("^[")?;
    let mut depth = 0usize;
    let mut chars = tail.char_indices();
    while let Some((at, ch)) = chars.next() {
        match ch {
            '\\' => {
                chars.next();
            }
            '[' => depth += 1,
            ']' if depth == 0 => return tail.get(..at).filter(|body| !body.trim().is_empty()),
            ']' => depth -= 1,
            '\r' | '\n' => return None,
            _ => {}
        }
    }
    None
}

/// A block identifier `^id` that ends the line, with the offset just past it.
fn block_id(text: &str, pos: usize, end: usize, from: usize) -> Option<usize> {
    if pos > from && !text.get(..pos)?.chars().next_back().is_some_and(char::is_whitespace) {
        return None;
    }
    let rest = text.get(pos + 1..end)?;
    let len = rest.find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '-')).unwrap_or(rest.len());
    if len == 0 {
        return None;
    }
    let after = rest.get(len..)?;
    if !after.trim().is_empty() {
        return None;
    }
    Some(pos + 1 + len)
}

/// An HTML entity at `pos`, with the offset just past it and the text it stands for.
fn entity(text: &str, pos: usize, end: usize) -> Option<(usize, String)> {
    let rest = text.get(pos + 1..end)?;
    let semicolon = rest.find(';')?;
    let body = rest.get(..semicolon)?;
    if body.is_empty() || body.len() > 32 {
        return None;
    }
    let shown = match body.strip_prefix('#') {
        Some(digits) => {
            let value = match digits.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => digits.parse::<u32>().ok()?,
            };
            char::from_u32(value)?.to_string()
        }
        // Every name of the HTML standard, from the list of the Markdown parser.
        None => {
            if !body.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
                return None;
            }
            let written = text.get(pos..pos + semicolon + 2)?;
            let read: String = pulldown_cmark::Parser::new(written)
                .filter_map(|event| match event {
                    pulldown_cmark::Event::Text(text) => Some(text.into_string()),
                    _ => None,
                })
                .collect();
            if read == written {
                return None;
            }
            read
        }
    };
    Some((pos + 1 + semicolon + 1, shown))
}

/// `Note#Heading` as a wikilink shows it when it has no text of its own.
fn wiki_shown(inner: &str) -> Option<String> {
    let (target, heading) = inner.split_once('#')?;
    let (target, heading) = (target.trim(), heading.trim());
    match (target.is_empty(), heading.is_empty()) {
        (true, true) => None,
        (true, false) => Some(heading.to_string()),
        (false, true) => Some(target.to_string()),
        (false, false) => Some(format!("{target} > {heading}")),
    }
}

/// The size of a wikilink image: `300` or `300x200`.
fn dimensions(inner: &str) -> (Option<u32>, Option<u32>) {
    let inner = inner.trim();
    match inner.split_once(['x', 'X']) {
        Some((width, height)) => (width.trim().parse().ok(), height.trim().parse().ok()),
        None => (inner.parse().ok(), None),
    }
}

/// A link reference definition: `[label]: url`.
fn is_definition(rest: &str) -> bool {
    let Some(rest) = rest.strip_prefix('[') else { return false };
    let Some(close) = rest.find("]:") else { return false };
    let Some(label) = rest.get(..close) else { return false };
    if label.is_empty() || label.contains(['[', ']']) {
        return false;
    }
    rest.get(close + 2..).is_some_and(|tail| !tail.trim().is_empty())
}

#[cfg(test)]
mod tests {
    #[test]
    fn d1fix_every_named_entity_is_shown_as_its_sign() {
        let shown: Vec<String> = super::syntax("a &alpha; &le; &frac12; &amp; &#65; &nosuchname; b")
            .spans
            .into_iter()
            .filter_map(|span| match span.kind {
                super::SpanKind::Shown(shown) => Some(shown),
                _ => None,
            })
            .collect();
        assert_eq!(shown, ["α", "≤", "½", "&", "A"]);
    }

    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn soft_break_ranges_skip_properties_and_hard_breaks() {
        let source = "---\r\nfoo: a\r\nbar: b\r\n---\r\none\r\ntwo  \r\nthree\\\r\nfour\r\n\r\n```\r\na\r\nb\r\n```";
        let start = source.find("\r\ntwo").unwrap();
        assert_eq!(soft_breaks(source).as_slice(), std::slice::from_ref(&(start..start + 2)));
    }

    /// The note `tests/syntax.rs` benchmarks with: no blank line, so a read of it can only be cut at a heading.
    fn editor_note(blocks: usize) -> String {
        (0..blocks)
            .map(|index| match index % 5 {
                0 => format!("# A heading of some considerable length, number {index}\n"),
                1 => format!("- a list item with **strong** text and a #tag numbered {index}\n"),
                2 => format!("> a quote with *emphasis* and ~~struck~~ text, number {index}\n"),
                3 => format!("A paragraph with `code` and a [[Link]] in it, number {index}\n"),
                _ => format!("Just some plain prose of the length that an ordinary note has, number {index}\n"),
            })
            .collect()
    }

    /// How one read of `text` splits between the phases of `Builder::build`. `tidy` is timed on the
    /// spans as `assemble` hands them to it; the last entry is a whole read, which holds the rest of
    /// `assemble` too. Test only, so no clock runs in a normal build.
    fn phases(text: &str, rounds: usize) -> Vec<(&'static str, Duration)> {
        const NAMES: [&str; 9] = [
            "walk",
            "prefixes",
            "definitions",
            "fill_kinds",
            "scan",
            "heading_markup",
            "split into lines",
            "tidy",
            "a whole read",
        ];
        let mut best = [Duration::MAX; NAMES.len()];
        for _ in 0..rounds {
            let mut builder = Builder::new(text);
            let mut clock = Instant::now();
            builder.walk();
            best[0] = best[0].min(clock.elapsed());
            clock = Instant::now();
            builder.prefixes();
            best[1] = best[1].min(clock.elapsed());
            clock = Instant::now();
            builder.definitions();
            best[2] = best[2].min(clock.elapsed());
            clock = Instant::now();
            builder.fill_kinds();
            best[3] = best[3].min(clock.elapsed());
            clock = Instant::now();
            builder.scan();
            best[4] = best[4].min(clock.elapsed());
            clock = Instant::now();
            builder.heading_markup();
            best[5] = best[5].min(clock.elapsed());
            // What `assemble` does before `tidy`: one span per line.
            let mut per: Vec<Vec<Span>> = (0..builder.lines.len()).map(|_| Vec::new()).collect();
            clock = Instant::now();
            for span in std::mem::take(&mut builder.spans) {
                split_span(&builder.lines, &builder.content, span, &mut per);
            }
            best[6] = best[6].min(clock.elapsed());
            clock = Instant::now();
            for list in &mut per {
                tidy(list);
            }
            best[7] = best[7].min(clock.elapsed());
            clock = Instant::now();
            let parsed = syntax(text);
            best[8] = best[8].min(clock.elapsed());
            assert_eq!(parsed.spans.len(), per.iter().map(Vec::len).sum::<usize>());
        }
        NAMES.iter().copied().zip(best).collect()
    }

    #[test]
    #[ignore = "benchmark: one line of 300,000 bytes takes a moment to read"]
    fn the_phases_of_a_read_of_one_long_line() {
        let note = editor_note(5000);
        let line = note.replace('\n', " ");
        let parsed = syntax(&line);
        let markup = parsed.spans.iter().filter(|span| span.kind == SpanKind::Markup).count();
        println!(
            "one line: {} bytes, {} lines, {} spans, {markup} of them Markup",
            line.len(),
            parsed.lines.len(),
            parsed.spans.len()
        );
        for (name, time) in phases(&line, 3) {
            println!("  {name}: {time:?}");
        }
    }

    /// A note of about 300,000 bytes, its blocks on both sides of a blank line, as `tests/syntax.rs`
    /// benchmarks it.
    fn big_note(blocks: usize) -> String {
        let mut text = String::with_capacity(blocks * 180);
        for index in 0..blocks {
            text.push_str(&format!("## Block {index}\n\n"));
            text.push_str("Some **bold**, *emphasis* and `code` with a [[link]] and #tag.\n\n");
            text.push_str("- [x] done\n- an item with ==highlight==\n\n");
            text.push_str("> a quote\n> over two lines\n\n");
            text.push_str("| a | b |\n| - | - |\n| 1 | 2 |\n\n");
        }
        text
    }

    /// How one update of `text`, with a character typed in the middle, splits between the three
    /// phases of a splice. Test only, so no clock runs in a normal build.
    fn splice_phases(text: &str, rounds: usize) -> Vec<(&'static str, Duration)> {
        const NAMES: [&str; 3] = ["find", "read", "apply"];
        let cached = syntax(text);
        let middle = text.len() / 2;
        let at = (0..=middle).rev().find(|at| text.is_char_boundary(*at)).unwrap_or(0);
        let changed = format!("{}x{}", text.get(..at).unwrap_or_default(), text.get(at..).unwrap_or_default());
        let mut best = [Duration::MAX; NAMES.len()];
        for _ in 0..rounds {
            let clock = Instant::now();
            let plan =
                Plan::find(text, &cached, &changed).unwrap_or_else(|| panic!("no window in {} bytes", text.len()));
            best[0] = best[0].min(clock.elapsed());
            let clock = Instant::now();
            let window = plan.read(&cached, &changed).expect("the window reads as it did");
            best[1] = best[1].min(clock.elapsed());
            // The clone is the test's own, so that every round starts from the same note.
            let mut note = cached.clone();
            let clock = Instant::now();
            assert!(plan.apply(&mut note, &window), "the window fits the note");
            best[2] = best[2].min(clock.elapsed());
            assert_eq!(note, syntax(&changed));
        }
        NAMES.iter().copied().zip(best).collect()
    }

    #[test]
    #[ignore = "benchmark: 300,000 bytes take a moment to read"]
    fn the_phases_of_an_update() {
        for (note, text) in [("with blank lines", big_note(1800)), ("without blank lines", editor_note(5000))] {
            println!("{note}: {} bytes", text.len());
            for (phase, time) in splice_phases(&text, 5) {
                println!("  {phase}: {time:?}");
            }
        }
    }

    /// A window that does not fit the note is refused before anything moves, so the cache cannot be
    /// left half changed behind a failed splice.
    #[test]
    fn a_window_that_does_not_fit_the_note_changes_nothing() {
        let text = "| a |\n| - |\n| 1 |\n\npara\n";
        let mut cached = syntax(text);
        let before = cached.clone();
        // A window that starts after the only table, but that also holds a table itself: there is no
        // slot for it, and the old note must stay as it was.
        let plan =
            Plan { change: Change { prefix: 0, old_end: 0, new_end: 0 }, start: 4, end: 4, window: 0..0, tables: 0 };
        let window = syntax("| b |\n| - |\n");
        assert!(!plan.apply(&mut cached, &window), "no slot for a second table");
        assert_eq!(cached, before, "a refused window leaves the note as it was");
    }

    /// A tiny xorshift, so the generated lists of spans are the same on every run.
    struct Rng(u64);

    impl Rng {
        fn below(&mut self, count: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % count as u64) as usize
        }
    }

    /// 0 to 40 spans in the range 0 to 60: about half `Markup`, nested, the same range twice, lying
    /// partly over each other, and some that clipping empties.
    fn generated_spans(rng: &mut Rng) -> Vec<Span> {
        const KINDS: [SpanKind; 5] =
            [SpanKind::Strong, SpanKind::Emphasis, SpanKind::Code, SpanKind::Tag, SpanKind::Link { url: None }];
        let count = rng.below(41);
        let mut spans = Vec::with_capacity(count);
        let mut last: Option<Range<usize>> = None;
        for _ in 0..count {
            let range = match (rng.below(4), last.clone()) {
                (0, Some(last)) => last,
                (1, Some(last)) if last.end > last.start + 1 => last.start + rng.below(last.end - last.start)..last.end,
                _ => {
                    let start = rng.below(60);
                    start..start + 1 + rng.below(60 - start)
                }
            };
            last = Some(range.clone());
            let kind = match rng.below(2) {
                0 => SpanKind::Markup,
                _ => KINDS.get(rng.below(KINDS.len())).cloned().unwrap_or(SpanKind::Markup),
            };
            spans.push(Span { range, kind });
        }
        spans
    }

    /// What `tidy` leaves must be what the reference leaves.
    fn same_as_the_reference(spans: &[Span]) {
        let mut expected = spans.to_vec();
        tidy_reference(&mut expected);
        let mut got = spans.to_vec();
        tidy(&mut got);
        assert_eq!(got, expected, "for {spans:?}");
    }

    #[test]
    fn the_fast_tidy_keeps_what_the_slow_one_keeps() {
        let mut rng = Rng(0x2545_f491_4f6c_dd1d);
        for _ in 0..10_000 {
            same_as_the_reference(&generated_spans(&mut rng));
        }
    }

    #[test]
    fn the_fast_tidy_keeps_what_the_slow_one_keeps_on_notes() {
        // The sample notes of `tests/syntax.rs` are in that file, out of reach here; these hold
        // every kind of span a line can have.
        let notes = [
            "# Title ##\n**b** *i* ~~s~~ ==h== `c` $m$\n",
            "- [x] done with **strong** and a #tag\n> [!tip]- Folded\n> quoted ==here==\n",
            "| a | b |\n| - | - |\n| `c` | [[w|text]] |\n",
            "a %%comment\nover lines%% and &amp; \\* ^id\n",
            "[[a]] [[b|text]] [[c#h]] ![alt](p.png) [in](note.md) <https://x.y> http://bare\n",
        ];
        for text in notes {
            let parsed = syntax(text);
            for line in &parsed.lines {
                same_as_the_reference(parsed.spans.get(line.spans.clone()).unwrap_or_default());
            }
        }
    }
}

#[test]
fn inline_footnote_spans_respect_code_escapes_and_balanced_brackets() {
    let text = "a ^[café [1] and \\]] `^[code]` \\^[escaped] ^[] ^[unclosed\n\n```\n^[block]\n```";
    let syntax = syntax(text);
    let bodies: Vec<_> = syntax
        .spans
        .iter()
        .filter(|span| matches!(span.kind, SpanKind::FootnoteRef))
        .map(|span| &text[span.range.clone()])
        .collect();
    assert_eq!(bodies, ["^[café [1] and \\]]"]);
}
