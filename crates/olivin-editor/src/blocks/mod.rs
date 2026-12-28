//! How a line of Markdown is drawn in Live Preview, and how it is styled in
//! both modes.
//!
//! # The contract of a block
//!
//! One call of [`draw`] describes the line at `index` of a [`Syntax`], which is
//! also the paragraph of the editor with that index: both split the text on
//! `\n`. Every range it returns is a byte range of the whole note, the same
//! space as [`Line::range`]; the layout subtracts the start of the line. What it
//! returns is a [`Drawn`]:
//!
//! - `pieces`: what Live Preview draws differently from the source. A hidden
//!   character is a piece with `shown: None`, a character drawn as other text
//!   (a wiki link heading, an image, a footnote reference) one with a `String`.
//!   Never hide a character the caret can be in (rule 6): a caret inside hidden
//!   text cannot be seen and cannot be clicked.
//! - `faces`: the font and the colour of a range. They are needed in both
//!   modes, so a block that draws its source keeps its look.
//! - `patches`: the ranges drawn on a background (code, a tag, a highlight, the
//!   line of a rule).
//! - `dots`: the x of a bullet drawn as a dot, in pixels from the left edge of
//!   the column.
//! - `inset`: how far the text of the line is pushed in, `bars`: how many quote
//!   bars stand beside it.
//! - `strip`: the line is the edge of a block (a fence, the `---` of front
//!   matter, `$$`, the underline of a setext heading) and the caret is not in
//!   the block, so it is drawn as an empty strip of half a line (rule 3).
//! - `band`: the line stands on the surface colour of a code block, `unwrapped`:
//!   it does not wrap but is cut at the edge of the column.
//! - `label`: the language of a fence, drawn at the right end of its strip.
//!
//! Source mode draws every character: it gets the `faces` and the `patches` and
//! none of the geometry — no pieces, no inset, no bars, no dots, no strip, no
//! band, no label.
//!
//! Only `pieces` and `strip` depend on the caret; `faces`, `patches`, `inset`,
//! `bars`, `band`, `unwrapped` and `label` follow from the text, so a line that
//! did not change keeps them between frames.
//!
//! # The places a block plugs in
//!
//! Drawing is not all a block does. Every file of this module also answers the
//! eight places below, for the lines it owns, and every answer has a default
//! there: the behaviour of the editor today, so a block that does not care says
//! nothing. The editor asks the file of the line under the caret, and the file
//! of every line it lays out.
//!
//! 1. [`State`]: what a block keeps between frames, one field per kind of block.
//!    It is passed `&mut` to every function below, and reset when the text is
//!    replaced. Default: nothing yet.
//! 2. [`Edit`]: how a place changes the text. An edit replaces one range and
//!    says where the selection is afterwards (an empty range is a caret), or
//!    moves the selection and changes no text. One edit is one undo step, and
//!    only an edit that changes the text emits `Changed`.
//! 3. [`keys`] and [`typed`]: what `enter`, `shift-enter`, `tab`, `shift-tab`,
//!    `backspace` and `delete` do while the caret is on the line, and what
//!    typed or pasted text does. Both get the selection. Default: the editor's
//!    own behaviour, on every key and on every character.
//! 4. [`allowed`]: where the caret may be after a move that changes no text (an
//!    arrow, home or end, a word or document move, a click, a drag). It gets
//!    the offset the caret came from and the offset it aims for, and answers
//!    the offset it ends at. Default: the offset it aimed for.
//! 5. [`own`]: what a line draws of its own, below its text or instead of it.
//!    It gets the [`Space`] of the line (style, column width, font size, line
//!    height) and the text system, so a block can shape its own text and
//!    keep it in [`State`]. Asked for the lines on screen and the line of the
//!    caret only; a line drawn `instead` is neither shaped nor painted by the
//!    layout. Default: no space, the text alone.
//! 6. [`paint`]: what a block paints there, twice per line on screen, before the
//!    text of the line (a background, a grid, a box) and after it (a picture, a
//!    checkbox, an icon). It gets the bounds of the line, the bounds of its own
//!    space, the style, the window and the app. Default: nothing.
//! 7. [`caret_at`], [`offset_at`] and [`rects`]: the geometry of a line drawn
//!    instead of its text — where the caret for a source offset is, the source
//!    offset at a point, and the rectangles of a selected range. Points and
//!    rectangles are from the left of the column and the top of the line; the
//!    layout adds the origin. Default: the layout's own answer, which is what a
//!    line drawn as its text wants.
//! 8. [`click`] and [`element`]: what a left or right click on the line does
//!    (it gets the point, the bounds of the line and of `own`, the button and
//!    the modifiers), and an element the block draws. Inline elements are
//!    laid out in the spaces from `own`, after the editor's canvas is laid out;
//!    they can coexist with the single floating menu, painted above them.
//!    A click answers [`Answer::Pass`] (the editor handles it as today),
//!    [`Answer::Repaint`] (the block changed its state), an [`Edit`] or an
//!    `EditorEvent`; the element gets the editor's own context, so its
//!    listeners reach the editor. Default: pass, and no element.
//!
//! A file that answers one of them keeps the answer next to the code of the
//! feature: no handler in `src/lib.rs` has to learn about it.

pub mod callout;
pub mod code;
pub(crate) mod diagram;
pub mod embed;
pub(crate) mod host_block;
pub mod list;
pub(crate) mod math;
#[cfg(test)]
pub mod probe;
pub mod quote;
pub mod rule;
pub mod table;
pub mod table_source;

use std::ops::Range;

use gpui::{
    AnyElement, App, Bounds, Context, IntoElement, Modifiers, MouseButton, Pixels, Point, TextAlign, Window,
    WindowTextSystem, px,
};
use olivin_markdown::syntax::{Line, LineKind, Prefix, SpanKind, Syntax};

use crate::Mode;
use crate::display::Piece;
use crate::inline::{self, Face, MarkdownRole, Tone};
use crate::layout::Style;
use crate::{Editor, EditorEvent};

/// The size of the text of a code block, as a multiple of the body size.
pub const CODE_SCALE: f32 = 0.875;

/// What a range of a line is drawn on, under its characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Patch {
    Math,
    /// Code: the surface colour inside a small radius.
    Code,
    /// A tag: the accent colour at 15%, rounded round the line.
    Tag,
    /// A highlight: the highlight colour of the theme.
    Highlight,
    /// A rule: a thin line across the column, at the middle of the line.
    Rule,
}

/// Everything one line of Live Preview draws, in bytes of the whole note.
#[derive(Default)]
pub struct Drawn {
    pub pieces: Vec<Piece>,
    pub faces: Vec<(Range<usize>, Face)>,
    pub patches: Vec<(Range<usize>, Patch)>,
    pub dots: Vec<Pixels>,
    pub inset: Pixels,
    /// How much of the width the block keeps free at the right, where its text
    /// wraps: the free inside of a callout.
    pub right: Pixels,
    pub bars: usize,
    pub strip: bool,
    pub band: bool,
    pub label: Option<String>,
    pub unwrapped: bool,
    /// Where a `<br>` is, in source bytes: the text behind it starts a new row.
    pub breaks: Vec<Range<usize>>,
    /// Where the lines of the line stand: `<center>` and `align="center"`.
    pub align: TextAlign,
    /// The level of the heading the line is drawn with the look of, when a line
    /// of a block of HTML is one: its look, not a heading of the note.
    pub grade: Option<u8>,
}

/// Where the caret is, and what is selected, when a line is drawn.
#[derive(Clone, Copy)]
pub struct Caret<'a> {
    pub cursor: usize,
    pub selection: Option<&'a Range<usize>>,
    pub(crate) extra: &'a [crate::carets::Caret],
}

impl Caret<'_> {
    /// Whether the caret is in `range` or at one of its edges, or the selection
    /// touches it: then the syntax of that range shows (rules 1, 2 and 3).
    pub fn touches(&self, range: &Range<usize>) -> bool {
        (range.start <= self.cursor && self.cursor <= range.end)
            || self.selection.is_some_and(|selection| selection.start < range.end && selection.end > range.start)
            || self.extra.iter().any(|caret| {
                let selection = caret.range();
                range.contains(&caret.head)
                    || caret.head == range.end
                    || (selection.start < range.end && selection.end > range.start)
            })
    }
}

/// The lines of the block the line at `index` belongs to: a code block, front
/// matter, a math block, or a setext heading with its underline.
pub fn block(syntax: &Syntax, index: usize) -> Range<usize> {
    let Some(line) = syntax.lines.get(index) else {
        return 0..0;
    };
    if matches!(line.kind, LineKind::HeadingUnderline(_)) {
        // The strip under a heading is part of the heading: it shows while the
        // caret is anywhere in the two lines.
        let start = index
            .checked_sub(1)
            .and_then(|index| syntax.lines.get(index))
            .map_or(line.range.start, |line| line.range.start);
        return start..line.range.end;
    }
    if !is_code(line.kind) {
        return line.range.clone();
    }
    let mut first = index;
    while first > 0
        && let Some(above) = first.checked_sub(1).and_then(|index| syntax.lines.get(index))
    {
        if !is_code(above.kind) {
            break;
        }
        first = above_index(first);
    }
    let mut last = index;
    while let Some(below) = syntax.lines.get(last + 1) {
        if !is_code(below.kind) {
            break;
        }
        last += 1;
    }
    match (syntax.lines.get(first), syntax.lines.get(last)) {
        (Some(first), Some(last)) => first.range.start..last.range.end,
        _ => line.range.clone(),
    }
}

/// The index before `index`; `index` is not zero where this is called.
fn above_index(index: usize) -> usize {
    index.saturating_sub(1)
}

/// Whether the line is drawn as code: a fence, its lines, front matter or a
/// math block.
pub fn is_code(kind: LineKind) -> bool {
    matches!(
        kind,
        LineKind::Fence
            | LineKind::Code
            | LineKind::FrontMatter
            | LineKind::FrontMatterEdge
            | LineKind::MathEdge
            | LineKind::Math
    )
}

/// The font size and line height of a line: a heading is larger and tighter,
/// code is smaller, and everything else is body text.
pub fn metrics(kind: LineKind, body: Pixels) -> (Pixels, Pixels) {
    match kind {
        LineKind::Heading(level) => crate::layout::paragraph_metrics(Some(level), body),
        kind if is_code(kind) => {
            let size = body * CODE_SCALE;
            (size, size * crate::layout::LINE_SPACING)
        }
        _ => (body, body * crate::layout::LINE_SPACING),
    }
}

/// How far the text of a line is pushed in by its prefixes: 16 for a quote,
/// 24 for a list level.
pub fn inset(line: &Line) -> Pixels {
    let mut inset = px(0.);
    for prefix in &line.prefix {
        match prefix {
            Prefix::Quote { .. } => inset += quote::INDENT,
            Prefix::Item { .. } => inset += list::INDENT,
            Prefix::Footnote { .. } => {}
        }
    }
    inset
}

/// The first byte after the syntax prefixes, including continuation indentation.
pub(crate) fn content_start(line: &Line) -> usize {
    match line.prefix.last() {
        Some(Prefix::Quote { marker, .. } | Prefix::Item { marker, .. } | Prefix::Footnote { marker }) => marker.end,
        None => line.range.start,
    }
}

pub(crate) fn prefix_inset(prefix: &Prefix) -> Pixels {
    match prefix {
        Prefix::Quote { callout: Some(callout), .. } => {
            callout::PAD + if callout.title { olivin_ui::ICON_SIZE + callout::GAP } else { px(0.) }
        }
        Prefix::Quote { .. } => quote::INDENT,
        Prefix::Item { .. } => list::INDENT,
        Prefix::Footnote { .. } => px(0.),
    }
}

pub(crate) fn container_inset(line: &Line) -> Pixels {
    line.prefix.iter().map(prefix_inset).fold(px(0.), |left, width| left + width)
}

pub(crate) fn room(line: &Line, width: Pixels) -> Pixels {
    let right = line.prefix.iter().filter(|prefix| matches!(prefix, Prefix::Quote { callout: Some(_), .. })).count();
    (width - container_inset(line) - callout::PAD * right as f32).max(px(0.))
}

/// How far the text of a line is pushed in in Live Preview, the free space
/// inside a code block included.
pub fn live_inset(line: &Line) -> Pixels {
    let code = if is_code(line.kind) { code::INSET } else { px(0.) };
    inset(line) + code
}

/// How many quote bars stand beside a line, one per level: the box of a callout
/// stands where its bar would be.
pub fn bars(line: &Line) -> usize {
    line.prefix.iter().filter(|prefix| matches!(prefix, Prefix::Quote { callout: None, .. })).count()
}

/// Whether the line stands on the surface of a code block.
pub fn band(kind: LineKind) -> bool {
    is_code(kind)
}

/// Whether the line is cut at the edge of the column instead of wrapping.
pub fn unwrapped(kind: LineKind) -> bool {
    is_code(kind)
}

/// Whether the line is the edge of a block drawn as an empty strip (rule 3).
pub fn strip(syntax: &Syntax, index: usize, caret: &Caret<'_>) -> bool {
    let Some(line) = syntax.lines.get(index) else {
        return false;
    };
    let edge = matches!(line.kind, LineKind::Fence | LineKind::FrontMatterEdge | LineKind::HeadingUnderline(_));
    edge && !caret.touches(&block(syntax, index))
}

/// What the line at `index` of `syntax` draws, in its own `text`.
pub fn draw(syntax: &Syntax, index: usize, text: &str, caret: &Caret<'_>, mode: Mode) -> Drawn {
    draw_with_code(syntax, index, text, caret, mode, None, None)
}

pub(crate) fn draw_with_code(
    syntax: &Syntax,
    index: usize,
    text: &str,
    caret: &Caret<'_>,
    mode: Mode,
    code: Option<&code::State>,
    html: Option<(&crate::html::Parsed, &embed::State)>,
) -> Drawn {
    let Some(line) = syntax.lines.get(index) else {
        return Drawn::default();
    };
    let live = crate::reading::formats(mode);
    // A block of HTML drawn without its tags draws its own text: neither the faint
    // colour of the source of the block nor the looks of its tags are the ones it
    // has, so both are left to the block.
    let block = html.is_some_and(|(parsed, _)| parsed.block_drawn(mode, caret));
    let mut drawn = Drawn::default();
    if live {
        drawn.inset = live_inset(line);
        drawn.bars = bars(line);
        drawn.band = band(line.kind);
        drawn.unwrapped = unwrapped(line.kind);
        drawn.strip = strip(syntax, index, caret);
        if drawn.strip {
            // The whole line is the edge of the block: nothing of it is drawn.
            drawn.pieces.push(Piece { range: line.range.clone(), shown: None });
        }
    }
    match line.kind {
        LineKind::Heading(_) | LineKind::HeadingUnderline(_) => drawn.faces.push((
            line.range.clone(),
            Face { bold: true, tone: Tone::Markdown(MarkdownRole::Heading), ..Face::default() },
        )),
        LineKind::Html if !block => drawn.faces.push((line.range.clone(), Face::mono(inline::Tone::Faint))),
        // In Source mode the characters of a rule are drawn like any other.
        LineKind::Rule if live => rule::draw(&mut drawn, line, caret),
        kind if is_code(kind) => code::draw_with_colours(&mut drawn, syntax, line, text, code),
        LineKind::TableHead(_) | LineKind::TableDelimiter(_) | LineKind::TableRow(_) => table::draw(&mut drawn),
        _ => {}
    }

    // The prefixes, outermost first: a quote around a list is a bar beside a dot.
    let mut left = px(0.);
    for prefix in &line.prefix {
        match prefix {
            Prefix::Quote { marker, callout: Some(_) } => callout::draw(syntax, &mut drawn, marker, line, caret, live),
            Prefix::Quote { marker, callout: None } => quote::draw(&mut drawn, marker, line, caret, live),
            Prefix::Item { .. } => list::item(&mut drawn, line, prefix, left, caret, live),
            Prefix::Footnote { marker } => list::footnote(&mut drawn, marker, text, line, caret, live),
        }
        left += prefix_inset(prefix);
    }

    if let Some((html, embeds)) = html {
        html.draw(&mut drawn, line, mode, caret, embeds);
    }
    if !block {
        drawn.faces.extend(inline::faces(syntax, line));
    }
    if live {
        // Last, so that the colour of a callout's title wins over the faint
        // colour of the markup it is written in.
        callout::title(&mut drawn, line);
    }
    drawn.patches.extend(inline::patches(syntax, line));
    if live {
        // Last, so that a hidden piece wins over the piece of a block.
        drawn.pieces.extend(inline::pieces(syntax, line, caret));
    }
    drawn
}

// ------------------------------------------------- the places a block plugs in

/// The state every kind of block keeps between frames, one field per kind.
/// Nothing in it today: a block that shapes its own text or holds a menu keeps
/// it here, and every function below gets it, `&mut`.
#[derive(Default)]
pub struct State {
    pub callout: callout::State,
    pub code: code::State,
    pub(crate) diagram: diagram::State,
    pub(crate) host: host_block::State,
    pub embed: embed::State,
    pub list: list::State,
    pub(crate) math: crate::math::Cache,
    pub quote: quote::State,
    pub rule: rule::State,
    pub table: table::State,
    pub(crate) pointed: Option<crate::drawn::Pointed>,
    #[cfg(test)]
    pub probe: probe::State,
}

/// An edit a block makes in place of the editor's own: on a key, on typed text,
/// on a click. One edit is one undo step, and only an edit that changes the
/// text is a change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    /// Insert this text at the caret.
    Insert(String),
    /// Delete this many bytes before the caret: the indent of a level.
    DeleteBefore(usize),
    /// Replace these bytes of the note with this text, and leave the selection
    /// in `select` afterwards: an empty range is a caret.
    Replace { range: Range<usize>, text: String, select: Range<usize> },
    /// Change no text, only where the selection is.
    Select(Range<usize>),
}

/// What the keys do on a line of a block. `None` is the editor's own
/// behaviour: `enter` and `shift-enter` break the line, `tab` inserts a tab,
/// `shift-tab` does what it does today, `backspace` and `delete` delete one
/// character or the selection.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keys {
    pub enter: Option<Edit>,
    pub shift_enter: Option<Edit>,
    pub tab: Option<Edit>,
    pub shift_tab: Option<Edit>,
    pub backspace: Option<Edit>,
    pub delete: Option<Edit>,
}

/// What a line draws of its own (place 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Own {
    /// How high it is, in pixels.
    pub height: Pixels,
    /// `true`: instead of the text of the line, `false`: below it.
    pub instead: bool,
}

/// What a block draws its own text with (places 5 and 7): the style of the
/// note, the width of the column, the size and line height of the line. Points
/// and rectangles the block answers are from the left of the column and the top
/// of the line; the layout adds where the line is.
#[derive(Clone, Copy)]
pub struct Space<'a> {
    pub style: &'a Style,
    pub width: Pixels,
    pub font_size: Pixels,
    pub line_height: Pixels,
    /// How the note is drawn: a block that draws something the text stands for
    /// draws nothing in Source mode.
    pub mode: Mode,
    /// Where the caret is: a block that hides its text draws it while the caret
    /// is on the line.
    pub caret: Caret<'a>,
}

/// When a line is painted (place 6): before its text and after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Before,
    After,
}

/// What a block gets when a line is painted (place 6).
pub struct Painted<'a> {
    /// The bounds of the whole line, in window pixels.
    pub bounds: Bounds<Pixels>,
    /// The bounds of the space [`own`] asked for, in window pixels.
    pub own: Option<Bounds<Pixels>>,
    pub style: &'a Style,
    pub window: &'a mut Window,
    pub cx: &'a mut App,
    /// The mode the line is drawn in: a block that hides source paints nothing
    /// in source mode.
    pub mode: Mode,
}

/// What a block answers a click with (place 8).
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Answer {
    /// The editor handles the click as it always does.
    #[default]
    Pass,
    /// Nothing but a repaint: the block changed its own state.
    Repaint,
    Edit(Edit),
    Event(EditorEvent),
}

/// What a block gets when the editor is clicked (place 8).
pub struct Click {
    /// The point clicked, in document pixels.
    pub point: Point<Pixels>,
    /// The bounds of the line clicked, in document pixels.
    pub bounds: Bounds<Pixels>,
    /// The bounds of the space [`own`] asked for, in document pixels.
    pub own: Option<Bounds<Pixels>>,
    pub button: MouseButton,
    pub modifiers: Modifiers,
    /// The mode the line is drawn in: a block that hides source answers no
    /// click in source mode.
    pub mode: Mode,
    /// The offset of the note under the point: a block that stands for text
    /// somewhere else finds it by the word it clicked.
    pub offset: usize,
}

pub(crate) fn list_item_at(syntax: &Syntax, offset: usize) -> bool {
    line_at(syntax, offset).is_some_and(|line| {
        let owner = owner_of(syntax, line);
        let owner = if owner == Owner::Embed && !line.prefix.is_empty() { container_owner(line) } else { owner };
        owner == Owner::List
            && line.prefix.iter().any(|prefix| matches!(prefix, Prefix::Item { marker, .. } if !marker.is_empty()))
    })
}

/// What the keys do while the caret is in `offset` (place 3). `text` is the
/// note, for the block that writes a whole line back after a key.
pub fn keys(
    syntax: &Syntax,
    text: &str,
    state: &mut State,
    offset: usize,
    selection: Option<&Range<usize>>,
    mode: Mode,
) -> Keys {
    let Some(line) = line_at(syntax, offset) else {
        return Keys::default();
    };
    let owner = owner_of(syntax, line);
    let owner = if owner == Owner::Embed && !line.prefix.is_empty() { container_owner(line) } else { owner };
    match owner {
        Owner::Callout => callout::keys(text, line, &mut state.callout, offset, selection),
        Owner::Code => code::keys(line, &mut state.code, selection),
        Owner::Embed => embed::keys(line, &mut state.embed, selection),
        Owner::List => list::keys(syntax, text, line, &mut state.list, offset, selection),
        Owner::Quote => quote::keys(text, line, &mut state.quote, offset, selection),
        Owner::Rule => rule::keys(line, &mut state.rule, selection),
        Owner::Table if crate::reading::formats(mode) => {
            table::keys(syntax, text, line, &mut state.table, offset, selection)
        }
        Owner::Table => Keys::default(),
        #[cfg(test)]
        Owner::Probe => probe::keys(line, &mut state.probe, selection),
        Owner::Nothing => Keys::default(),
    }
}

/// What typed or pasted `typed` does, in place of the selection (place 3).
/// `text` is the note, for the block that writes a whole line back.
pub fn typed(
    syntax: &Syntax,
    text: &str,
    state: &mut State,
    typed: &str,
    selection: Range<usize>,
    mode: Mode,
) -> Option<Edit> {
    let line = line_at(syntax, selection.end)?;
    match owner_of(syntax, line) {
        Owner::Callout => callout::typed(line, &mut state.callout, typed, selection),
        Owner::Code => code::typed(line, &mut state.code, typed, selection),
        Owner::Embed => embed::typed(line, &mut state.embed, typed, selection),
        Owner::List => list::typed(line, &mut state.list, typed, selection),
        Owner::Quote => quote::typed(line, &mut state.quote, typed, selection),
        Owner::Rule => rule::typed(line, &mut state.rule, typed, selection),
        Owner::Table if crate::reading::formats(mode) => {
            table::typed(syntax, text, line, &mut state.table, typed, selection)
        }
        Owner::Table => None,
        #[cfg(test)]
        Owner::Probe => probe::typed(line, &mut state.probe, typed, selection),
        Owner::Nothing => None,
    }
}

/// Where the caret may go, from `from` to `to` (place 4). The default is `to`.
pub fn allowed(syntax: &Syntax, state: &mut State, from: usize, to: usize, mode: Mode) -> usize {
    let Some(index) = syntax.lines.iter().position(|line| to <= line.range.end) else {
        return to;
    };
    let Some(line) = syntax.lines.get(index) else {
        return to;
    };
    let formats = crate::reading::formats(mode);
    if formats
        && !line.prefix.is_empty()
        && let Some(allowed) = callout::allowed(syntax, index, line, &mut state.callout, from, to)
    {
        return allowed;
    }
    let allowed = match owner_of(syntax, line) {
        Owner::Callout => None,
        Owner::Code => code::allowed(line, &mut state.code, from, to),
        Owner::Embed => embed::allowed(line, &mut state.embed, from, to),
        Owner::List => list::allowed(line, &mut state.list, from, to),
        Owner::Quote => quote::allowed(line, &mut state.quote, from, to),
        Owner::Rule => rule::allowed(line, &mut state.rule, from, to),
        Owner::Table if formats => table::allowed(line, &mut state.table, from, to),
        Owner::Table => None,
        #[cfg(test)]
        Owner::Probe => probe::allowed(line, &mut state.probe, from, to),
        Owner::Nothing => None,
    };
    allowed.unwrap_or(to)
}

/// What the line at `index` draws of its own, below its text or instead of it
/// (place 5).
pub fn own(
    syntax: &Syntax,
    text: &str,
    caret: &Caret<'_>,
    state: &mut State,
    index: usize,
    space: &Space<'_>,
    text_system: &WindowTextSystem,
) -> Option<Own> {
    let line = syntax.lines.get(index)?;
    match owner_of(syntax, line) {
        Owner::Callout => None,
        Owner::Code => code::own(line, &mut state.code, space, text_system),
        Owner::Embed => embed::own(syntax, line, &mut state.embed, space, text_system),
        Owner::List => list::own(syntax, text, line, &mut state.list, space, text_system),
        Owner::Quote => quote::own(line, &mut state.quote, space, text_system),
        Owner::Rule => rule::own(line, &mut state.rule, space, text_system),
        Owner::Table => table::own(syntax, text, caret, line, state, space, text_system),
        #[cfg(test)]
        Owner::Probe => probe::own(line, &mut state.probe, space, text_system),
        Owner::Nothing => None,
    }
}

/// Paints what the line draws of its own, before or after its text (place 6).
pub(crate) fn paint(owner: Owner, line: &Line, state: &mut State, stage: Stage, painted: &mut Painted<'_>) {
    if !line.prefix.is_empty() && stage == Stage::Before && crate::reading::formats(painted.mode) {
        callout::paint(line, &mut state.callout, stage, painted);
        code::paint_container_band(line, painted);
        quote::paint_bars(line, painted);
        if !matches!(owner, Owner::List | Owner::Quote) {
            list::paint_task(line, stage, painted);
        }
    }
    match owner {
        Owner::Callout => {}
        Owner::Code => {
            code::paint(line, &mut state.code, stage, painted);
            diagram::paint(line, &state.diagram, stage, painted);
        }
        Owner::Embed => embed::paint(line, &mut state.embed, stage, painted),
        Owner::List => list::paint(line, &mut state.list, stage, painted),
        Owner::Quote => quote::paint(line, &mut state.quote, stage, painted),
        Owner::Rule => rule::paint(line, &mut state.rule, stage, painted),
        Owner::Table => table::paint(line, &mut state.table, stage, painted),
        #[cfg(test)]
        Owner::Probe => probe::paint(line, &mut state.probe, stage, painted),
        Owner::Nothing => {}
    }
}

/// Where the caret for `offset` is on a line drawn as something else, in
/// document pixels (place 7). `None` is the layout's own answer.
pub(crate) fn caret_at(
    owner: Owner,
    line: &Line,
    state: &mut State,
    space: &Space<'_>,
    offset: usize,
) -> Option<Point<Pixels>> {
    match owner {
        Owner::Callout => callout::caret(line, &mut state.callout, space, offset),
        Owner::Code => code::caret(line, &mut state.code, space, offset),
        Owner::Embed => embed::caret(line, &mut state.embed, space, offset),
        Owner::List => list::caret(line, &mut state.list, space, offset),
        Owner::Quote => quote::caret(line, &mut state.quote, space, offset),
        Owner::Rule => rule::caret(line, &mut state.rule, space, offset),
        Owner::Table => table::caret(line, &mut state.table, space, offset),
        #[cfg(test)]
        Owner::Probe => probe::caret(line, &mut state.probe, space, offset),
        Owner::Nothing => None,
    }
}

/// The offset at `point` on a line drawn as something else (place 7). `None` is
/// the layout's own answer.
pub(crate) fn offset_at(
    owner: Owner,
    line: &Line,
    state: &mut State,
    space: &Space<'_>,
    point: Point<Pixels>,
) -> Option<usize> {
    match owner {
        Owner::Callout => callout::offset_at(line, &mut state.callout, space, point),
        Owner::Code => diagram::offset_at(line, &state.diagram, space.width, point)
            .or_else(|| code::offset_at(line, &mut state.code, space, point)),
        Owner::Embed => embed::offset_at(line, &mut state.embed, space, point),
        Owner::List => list::offset_at(line, &mut state.list, space, point),
        Owner::Quote => quote::offset_at(line, &mut state.quote, space, point),
        Owner::Rule => rule::offset_at(line, &mut state.rule, space, point),
        Owner::Table => table::offset_at(line, &mut state.table, space, point),
        #[cfg(test)]
        Owner::Probe => probe::offset_at(line, &mut state.probe, space, point),
        Owner::Nothing => None,
    }
}

/// The rectangles of a selected range of a line drawn as something else (place
/// 7). `None` is the layout's own answer.
pub(crate) fn rects(
    owner: Owner,
    line: &Line,
    state: &mut State,
    space: &Space<'_>,
    range: &Range<usize>,
) -> Option<Vec<Bounds<Pixels>>> {
    match owner {
        Owner::Callout => callout::rects(line, &mut state.callout, space, range),
        Owner::Code => code::rects(line, &mut state.code, space, range),
        Owner::Embed => embed::rects(line, &mut state.embed, space, range),
        Owner::List => list::rects(line, &mut state.list, space, range),
        Owner::Quote => quote::rects(line, &mut state.quote, space, range),
        Owner::Rule => rule::rects(line, &mut state.rule, space, range),
        Owner::Table => table::rects(line, &mut state.table, space, range),
        #[cfg(test)]
        Owner::Probe => probe::rects(line, &mut state.probe, space, range),
        Owner::Nothing => None,
    }
}

/// What a click on the line does (place 8). The default is `Answer::Pass`: the
/// editor handles the click.
pub(crate) fn click(owner: Owner, line: &Line, state: &mut State, click: &Click) -> Answer {
    if !line.prefix.is_empty() && owner != Owner::List {
        let answer = match container_owner(line) {
            Owner::Callout => callout::click(line, &mut state.callout, click),
            Owner::List => list::click(line, &mut state.list, click),
            Owner::Quote => quote::click(line, &mut state.quote, click),
            _ => Answer::Pass,
        };
        if answer != Answer::Pass {
            return answer;
        }
    }
    match owner {
        Owner::Callout | Owner::Quote => Answer::Pass,
        Owner::Code => code::click(line, &mut state.code, click),
        Owner::Embed => embed::click(line, &mut state.embed, click),
        Owner::List => list::click(line, &mut state.list, click),
        Owner::Rule => rule::click(line, &mut state.rule, click),
        Owner::Table => table::click(line, &mut state.table, click),
        #[cfg(test)]
        Owner::Probe => probe::click(line, &mut state.probe, click),
        Owner::Nothing => Answer::Pass,
    }
}

/// The inline layer and the first floating menu a block supplies (place 8).
pub fn element(state: &mut State, cx: &mut Context<Editor>, has_host_views: bool) -> impl Iterator<Item = AnyElement> {
    let inline = embed::element(&mut state.embed, cx);
    let menu = menu(state, cx).map(|menu| if has_host_views { gpui::deferred(menu).into_any_element() } else { menu });
    inline.into_iter().chain(menu)
}

fn menu(state: &mut State, cx: &mut Context<Editor>) -> Option<AnyElement> {
    const BLOCKS: usize = 6;
    for index in 0..=BLOCKS {
        let element = match index {
            0 => callout::element(&mut state.callout, cx),
            1 => code::element(&mut state.code, cx),
            2 => list::element(&mut state.list, cx),
            3 => quote::element(&mut state.quote, cx),
            4 => rule::element(&mut state.rule, cx),
            5 => table::element(&mut state.table, cx),
            #[cfg(test)]
            6 => probe::element(&mut state.probe, cx),
            _ => None,
        };
        if let Some(element) = element {
            return Some(element);
        }
    }
    None
}

/// The file that owns a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Owner {
    Callout,
    Code,
    Embed,
    List,
    Quote,
    Rule,
    Table,
    #[cfg(test)]
    Probe,
    Nothing,
}

/// The source lines are ordered by their byte ranges.
fn line_at(syntax: &Syntax, offset: usize) -> Option<&Line> {
    syntax.lines.get(syntax.lines.partition_point(|line| line.range.end < offset))
}

/// The file that owns `line`.
pub(crate) fn owner_of(syntax: &Syntax, line: &Line) -> Owner {
    // Only in tests: the probe block owns the HTML lines of a test note.
    #[cfg(test)]
    if line.prefix.is_empty() && matches!(line.kind, LineKind::Html) {
        return Owner::Probe;
    }
    match line.kind {
        kind if is_code(kind) => return Owner::Code,
        LineKind::TableHead(_) | LineKind::TableDelimiter(_) | LineKind::TableRow(_) => return Owner::Table,
        LineKind::Rule => return Owner::Rule,
        _ => {}
    }
    let container = container_owner(line);
    let image = syntax
        .spans
        .get(line.spans.clone())
        .is_some_and(|spans| spans.iter().any(|span| matches!(span.kind, SpanKind::Image { .. })));
    if image {
        return Owner::Embed;
    }
    if container != Owner::Nothing {
        return container;
    }
    // A footnote reference can sit in a plain line, and a block answers for it.
    let reference = syntax
        .spans
        .get(line.spans.clone())
        .is_some_and(|spans| spans.iter().any(|span| matches!(span.kind, SpanKind::FootnoteRef)));
    if reference { Owner::List } else { Owner::Nothing }
}

fn container_owner(line: &Line) -> Owner {
    let mut in_list = false;
    let mut in_quote = false;
    for prefix in &line.prefix {
        match prefix {
            Prefix::Quote { callout: Some(_), .. } => return Owner::Callout,
            Prefix::Item { .. } | Prefix::Footnote { .. } => in_list = true,
            Prefix::Quote { .. } => in_quote = true,
        }
    }
    if in_list {
        return Owner::List;
    }
    if in_quote {
        return Owner::Quote;
    }
    Owner::Nothing
}

#[cfg(test)]
mod container_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px, size};
    use olivin_markdown::syntax;

    fn caret(offset: usize) -> Caret<'static> {
        Caret { cursor: offset, selection: None, extra: &[] }
    }

    fn drawn(text: &str, index: usize, caret: &Caret<'_>) -> Drawn {
        let syntax = syntax(text);
        draw(&syntax, index, line_text(text, index), caret, Mode::LivePreview)
    }

    fn line_text(text: &str, index: usize) -> &str {
        text.split('\n').nth(index).unwrap_or_default()
    }

    #[test]
    fn missing_lines_have_no_extent_or_caret_restrictions() {
        let syntax = syntax("word");
        assert_eq!(block(&syntax, 0), 0..4);
        assert_eq!(block(&syntax, 1), 0..0);
        assert!(!strip(&syntax, 1, &caret(0)));
        assert_eq!(allowed(&syntax, &mut State::default(), 0, 9, Mode::LivePreview), 9);
    }

    #[test]
    fn a_plain_line_is_drawn_as_it_is() {
        let drawn = drawn("plain text", 0, &caret(0));
        assert!(drawn.pieces.is_empty());
        assert!(drawn.patches.is_empty());
        assert_eq!(drawn.inset, px(0.));
        assert_eq!(drawn.bars, 0);
        assert!(!drawn.strip);
        assert!(!drawn.band);
    }

    #[test]
    fn source_mode_draws_every_character() {
        let text = "> - a **bold** line";
        let syntax = syntax(text);
        let line = line_text(text, 0);
        let drawn = draw(&syntax, 0, line, &caret(0), Mode::Source);
        assert!(drawn.pieces.is_empty(), "nothing is left out: {:?}", drawn.pieces);
        assert_eq!(drawn.inset, px(0.), "and nothing is pushed in");
        assert_eq!(drawn.bars, 0);
        assert!(!drawn.band);
        assert!(drawn.faces.iter().any(|(_, face)| face.bold), "the style stays: {:?}", drawn.faces);
    }

    #[test]
    fn a_code_block_stands_on_a_band_and_its_fences_are_strips() {
        let text = "```rust\nlet x = 1;\n```\nbody";
        let syntax = syntax(text);
        let fence = draw(&syntax, 0, line_text(text, 0), &caret(20), Mode::LivePreview);
        assert!(fence.band, "the fence stands on the band");
        assert!(!fence.strip, "the caret is in the block: the fence shows");
        assert_eq!(fence.label.as_deref(), Some("rust"));

        let away = draw(&syntax, 0, line_text(text, 0), &caret(24), Mode::LivePreview);
        assert!(away.strip, "away from the block the fence is a strip");
        assert!(away.pieces.iter().any(|piece| piece.range == (0..7)), "and is not drawn");

        let code = draw(&syntax, 1, line_text(text, 1), &caret(0), Mode::LivePreview);
        assert!(code.band && code.unwrapped);
        assert!(code.pieces.is_empty(), "the line of code is drawn as it is");
        assert!(code.faces.iter().any(|(_, face)| face.mono), "in monospace");
        assert_eq!(code.inset, code::INSET);
    }

    #[test]
    fn front_matter_is_muted_code_with_the_two_dashes_hidden() {
        let text = "---\ntitle: A\n---\nbody";
        let syntax = syntax(text);
        let edge = draw(&syntax, 0, line_text(text, 0), &caret(20), Mode::LivePreview);
        assert!(edge.band);
        assert!(edge.strip, "the caret is outside the block, so the dashes are a strip");
        let body = draw(&syntax, 1, line_text(text, 1), &caret(12), Mode::LivePreview);
        assert!(body.pieces.is_empty());
        assert_eq!(body.faces.first().map(|(_, face)| face.tone), Some(inline::Tone::Muted));
    }

    #[test]
    fn a_quote_bar_is_counted_and_nested_and_its_marker_hidden() {
        let one = drawn("> quoted\nnext", 0, &caret(10));
        assert_eq!(one.bars, 1);
        assert_eq!(one.inset, quote::INDENT);
        assert!(one.pieces.iter().any(|piece| piece.range == (0..2)), "the `> ` is left out");

        let two = drawn("> > nested", 0, &caret(6));
        assert_eq!(two.bars, 2);
        assert_eq!(two.inset, quote::INDENT * 2.);

        let on_line = drawn("> quoted\nnext", 0, &caret(0));
        assert!(on_line.pieces.is_empty(), "the caret on the line shows the `> `");
    }

    #[test]
    fn a_bullet_becomes_a_dot_and_its_number_stays_as_typed() {
        let bullet = drawn("- item", 0, &caret(3));
        assert_eq!(bullet.dots, vec![px(4.)]);
        assert_eq!(bullet.inset, list::INDENT);
        assert!(bullet.pieces.iter().any(|piece| piece.range == (0..2)));

        let nested = drawn("- a\n  - b", 1, &caret(9));
        assert_eq!(nested.dots, vec![px(28.)], "a dot beside the text of the second level");
        assert_eq!(nested.inset, list::INDENT * 2., "one level deeper");

        let number = drawn("1. one", 0, &caret(4));
        assert!(number.dots.is_empty(), "a number is drawn as typed");
        assert!(number.pieces.is_empty());
        assert!(number.faces.iter().any(|(_, face)| face.tone == inline::Tone::Faint));

        let on_marker = drawn("- item", 0, &caret(1));
        assert!(on_marker.pieces.is_empty(), "the `- ` shows while the caret is in it");
        assert!(on_marker.dots.is_empty(), "and no dot is drawn beside it");
    }

    #[test]
    fn a_task_box_hides_its_characters() {
        let drawn = drawn("- [ ] open", 0, &caret(6));
        assert!(drawn.dots.is_empty());
        assert_eq!(drawn.pieces.len(), 3, "the marker, the box and the space after it are hidden: {:?}", drawn.pieces);
    }

    #[test]
    fn a_rule_hides_its_characters_away_from_the_caret() {
        let away = drawn("a\n\n---\nb", 2, &caret(0));
        assert!(away.pieces.iter().any(|piece| piece.range == (3..6)), "{:?}", away.pieces);
        assert!(away.patches.iter().any(|(_, patch)| *patch == Patch::Rule));

        let on = drawn("a\n\n---\nb", 2, &caret(3));
        assert!(on.pieces.is_empty());
        assert!(on.patches.is_empty());
    }

    #[test]
    fn the_underline_of_a_setext_heading_is_a_strip() {
        let text = "Title\n=====\nbody";
        let away = drawn(text, 1, &caret(14));
        assert!(away.strip, "away from the heading the underline is a strip");
        assert!(away.pieces.iter().any(|piece| piece.range == (6..11)), "{:?}", away.pieces);

        let on = drawn(text, 1, &caret(2));
        assert!(!on.strip, "the caret in the heading shows the underline");
        assert!(on.pieces.is_empty(), "{:?}", on.pieces);
    }

    #[test]
    fn a_list_level_is_twenty_four_in_and_a_quote_sixteen() {
        let three = drawn("> - > deep", 0, &caret(5));
        assert_eq!(three.bars, 2);
        assert_eq!(three.inset, quote::INDENT * 2. + list::INDENT);
    }

    #[test]
    fn the_caret_touches_an_element_at_its_edges_and_through_a_selection() {
        let selection = 2..5;
        let caret = Caret { cursor: 10, selection: Some(&selection), extra: &[] };
        assert!(caret.touches(&(4..6)), "the selection touches the range");
        assert!(!caret.touches(&(12..14)), "and does not reach this one");
        assert!(Caret { cursor: 4, selection: None, extra: &[] }.touches(&(4..6)), "the start edge");
        assert!(Caret { cursor: 6, selection: None, extra: &[] }.touches(&(4..6)), "the end edge");
        assert!(!Caret { cursor: 7, selection: None, extra: &[] }.touches(&(4..6)));
    }

    #[test]
    fn a_line_of_no_kind_of_its_own_claims_no_key() {
        // A table is not in the note: it claims its keys, its text and its
        // moves of its own, which `table` tests. A list item and a quote do
        // claim `enter`, which their own tests cover.
        let text = "# h\n\nparagraph\n\n```\nx\n```\n\n![[p.png]]";
        let parsed = syntax::syntax(text);
        let mut state = State::default();
        for (index, line) in parsed.lines.iter().enumerate() {
            assert_eq!(
                keys(&parsed, text, &mut state, line.range.start, None, Mode::LivePreview),
                Keys::default(),
                "line {index} takes no key"
            );
            assert_eq!(
                typed(&parsed, text, &mut state, "x", line.range.clone(), Mode::LivePreview),
                None,
                "line {index} takes no text"
            );
            assert_eq!(
                allowed(&parsed, &mut state, line.range.start, line.range.end, Mode::LivePreview),
                line.range.end
            );
            let asked = Click {
                point: point(px(0.), px(0.)),
                bounds: Bounds::new(point(px(0.), px(0.)), size(px(1.), px(1.))),
                own: None,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                mode: Mode::LivePreview,
                offset: 0,
            };
            assert_eq!(click(Owner::Nothing, line, &mut state, &asked), Answer::Pass, "line {index} passes the click");
        }
    }

    #[test]
    fn a_table_is_drawn_as_its_source_lines() {
        let text = "| a | b |\n| - | - |\n| 1 | 2 |";
        for index in 0..3 {
            let drawn = drawn(text, index, &caret(0));
            assert!(drawn.pieces.is_empty(), "line {index} is drawn as it is");
            assert!(!drawn.band);
        }
    }
}
