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
//! # What the later tasks plug in
//!
//! Three things beyond drawing are not built here, but each has its place. Every
//! file of this module answers them for the lines it owns with the behaviour of
//! today as its default, and [`keys`], [`right_click`] and [`own`] ask the file
//! of the line first and fall back to the default:
//!
//! - [`keys`]: what `enter`, `tab` and `shift-tab` do while the caret is on a
//!   line of this kind. The default is the editor's own: `enter` breaks the
//!   line, `tab` inserts a tab, `shift-tab` does what it does today (no key is
//!   bound to it yet). A block that owns a container answers with the [`Edit`]
//!   it wants instead, and the editor makes it.
//! - [`right_click`]: what a click with the right mouse button on a line of
//!   this kind does, again as an [`Edit`]. The default is nothing, and the
//!   editor handles the click as it always does.
//! - [`own`]: whether a line of this kind draws something of its own, below its
//!   text or instead of it, and how high that is. The default is no: the text
//!   alone, at the height the layout gives it. The space is reserved here and
//!   the file of the block paints it.
//!
//! A file that answers one of them keeps the answer next to the code of the
//! feature: no handler in `src/lib.rs` has to learn about it.

pub mod callout;
pub mod code;
pub mod embed;
pub mod list;
pub mod quote;
pub mod rule;
pub mod table;

use std::ops::Range;

use gpui::{Pixels, px};
use olivin_markdown::syntax::{Line, LineKind, Prefix, SpanKind, Syntax};

use crate::Mode;
use crate::display::Piece;
use crate::inline::{self, Face};

/// The size of the text of a code block, as a multiple of the body size.
pub const CODE_SCALE: f32 = 0.875;

/// What a range of a line is drawn on, under its characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Patch {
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
    pub bars: usize,
    pub strip: bool,
    pub band: bool,
    pub label: Option<String>,
    pub unwrapped: bool,
}

/// Where the caret is, and what is selected, when a line is drawn.
pub struct Caret<'a> {
    pub cursor: usize,
    pub selection: Option<&'a Range<usize>>,
}

impl Caret<'_> {
    /// Whether the caret is in `range` or at one of its edges, or the selection
    /// touches it: then the syntax of that range shows (rules 1, 2 and 3).
    pub fn touches(&self, range: &Range<usize>) -> bool {
        (range.start <= self.cursor && self.cursor <= range.end)
            || self.selection.is_some_and(|selection| selection.start < range.end && selection.end > range.start)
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

/// How far the text of a line is pushed in in Live Preview, the free space
/// inside a code block included.
pub fn live_inset(line: &Line) -> Pixels {
    let code = if is_code(line.kind) { code::INSET } else { px(0.) };
    inset(line) + code
}

/// How many quote bars stand beside a line, one per level.
pub fn bars(line: &Line) -> usize {
    line.prefix.iter().filter(|prefix| matches!(prefix, Prefix::Quote { .. })).count()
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
    let edge = matches!(
        line.kind,
        LineKind::Fence | LineKind::FrontMatterEdge | LineKind::MathEdge | LineKind::HeadingUnderline(_)
    );
    edge && !caret.touches(&block(syntax, index))
}

/// What the line at `index` of `syntax` draws, in its own `text`.
pub fn draw(syntax: &Syntax, index: usize, text: &str, caret: &Caret<'_>, mode: Mode) -> Drawn {
    let Some(line) = syntax.lines.get(index) else {
        return Drawn::default();
    };
    let live = mode == Mode::LivePreview;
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
        LineKind::Heading(_) | LineKind::HeadingUnderline(_) => drawn.faces.push((line.range.clone(), Face::bold())),
        LineKind::Html => drawn.faces.push((line.range.clone(), Face::mono(inline::Tone::Faint))),
        // In Source mode the characters of a rule are drawn like any other.
        LineKind::Rule if live => rule::draw(&mut drawn, line, caret),
        kind if is_code(kind) => code::draw(&mut drawn, syntax, line, text),
        LineKind::TableHead(_) | LineKind::TableDelimiter(_) | LineKind::TableRow(_) => table::draw(&mut drawn),
        _ => {}
    }

    // The prefixes, outermost first: a quote around a list is a bar beside a dot.
    let (mut quotes, mut items) = (0usize, 0usize);
    for prefix in &line.prefix {
        match prefix {
            Prefix::Quote { marker, .. } => {
                quotes += 1;
                quote::draw(&mut drawn, marker, line, caret, live);
            }
            Prefix::Item { marker, number, task } => {
                let left = px(16. * quotes as f32 + 24. * items as f32);
                items += 1;
                list::item(&mut drawn, marker, *number, task.as_ref(), left, caret, live);
            }
            Prefix::Footnote { marker } => list::footnote(&mut drawn, marker, text, line, caret, live),
        }
    }

    drawn.faces.extend(inline::faces(syntax, line));
    drawn.patches.extend(inline::patches(syntax, line));
    if live {
        // Last, so that a hidden piece wins over the piece of a block.
        drawn.pieces.extend(inline::pieces(syntax, line, caret));
    }
    drawn
}

// ------------------------------------------------ the keys, the mouse, the space

/// An edit a block makes in place of the editor's own, on a key or a right
/// click (contracts (a) and (b)).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    /// Insert this text at the caret.
    Insert(String),
    /// Delete this many bytes before the caret: the indent of a level.
    DeleteBefore(usize),
    /// Replace these bytes of the note with this text.
    Replace(Range<usize>, String),
}

/// What the keys do on a line of a block. `None` is the editor's own
/// behaviour: `enter` breaks the line, `tab` inserts a tab, `shift-tab` does
/// what it does today.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keys {
    pub enter: Option<Edit>,
    pub tab: Option<Edit>,
    /// Asked in the same way as `tab`; no key is bound to it today.
    pub shift_tab: Option<Edit>,
}

/// Something a line draws of its own (contract, point (c)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Own {
    /// How high it is, in pixels.
    pub height: Pixels,
    /// `true`: instead of the text of the line, `false`: below it.
    pub instead: bool,
}

/// What the keys do while the caret is in `offset` (contract, point (a)).
pub fn keys(syntax: &Syntax, offset: usize) -> Keys {
    match owner(syntax, offset) {
        Owner::Code(line) => code::keys(line),
        Owner::Table(line) => table::keys(line),
        Owner::Rule(line) => rule::keys(line),
        Owner::Callout(line) => callout::keys(line),
        Owner::List(line) => list::keys(line),
        Owner::Quote(line) => quote::keys(line),
        Owner::Embed(line) => embed::keys(line),
        Owner::Nothing => Keys::default(),
    }
}

/// The edit a right click in `offset` makes (contract, point (b)); `None`
/// leaves the click to the editor.
pub fn right_click(syntax: &Syntax, offset: usize) -> Option<Edit> {
    match owner(syntax, offset) {
        Owner::Code(line) => code::right_click(line, offset),
        Owner::Table(line) => table::right_click(line, offset),
        Owner::Rule(line) => rule::right_click(line, offset),
        Owner::Callout(line) => callout::right_click(line, offset),
        Owner::List(line) => list::right_click(line, offset),
        Owner::Quote(line) => quote::right_click(line, offset),
        Owner::Embed(line) => embed::right_click(line, offset),
        Owner::Nothing => None,
    }
}

/// What the line at `index` draws of its own, above or instead of its text
/// (contract, point (c)).
pub fn own(syntax: &Syntax, index: usize) -> Option<Own> {
    let line = syntax.lines.get(index)?;
    let owner = owner_of(syntax, line);
    match owner {
        Owner::Code(line) => code::own(line),
        Owner::Table(line) => table::own(line),
        Owner::Rule(line) => rule::own(line),
        Owner::Callout(line) => callout::own(line),
        Owner::List(line) => list::own(line),
        Owner::Quote(line) => quote::own(line),
        Owner::Embed(line) => embed::own(line),
        Owner::Nothing => None,
    }
}

/// The file that owns the line the caret of `offset` is on.
enum Owner<'a> {
    Code(&'a Line),
    Table(&'a Line),
    Rule(&'a Line),
    Callout(&'a Line),
    List(&'a Line),
    Quote(&'a Line),
    Embed(&'a Line),
    Nothing,
}

fn owner(syntax: &Syntax, offset: usize) -> Owner<'_> {
    let Some(line) = line_at(syntax, offset) else {
        return Owner::Nothing;
    };
    owner_of(syntax, line)
}

/// The line that holds `offset`; a linear walk, on the few clicks and keys that
/// need it.
fn line_at(syntax: &Syntax, offset: usize) -> Option<&Line> {
    syntax.lines.iter().find(|line| offset <= line.range.end)
}

fn owner_of<'a>(syntax: &'a Syntax, line: &'a Line) -> Owner<'a> {
    match line.kind {
        kind if is_code(kind) => Owner::Code(line),
        LineKind::TableHead(_) | LineKind::TableDelimiter(_) | LineKind::TableRow(_) => Owner::Table(line),
        LineKind::Rule => Owner::Rule(line),
        _ => owner_of_prefix(syntax, line),
    }
}

fn owner_of_prefix<'a>(syntax: &'a Syntax, line: &'a Line) -> Owner<'a> {
    let mut in_list = false;
    let mut in_quote = false;
    for prefix in &line.prefix {
        match prefix {
            Prefix::Quote { callout: Some(_), .. } => return Owner::Callout(line),
            Prefix::Item { .. } | Prefix::Footnote { .. } => in_list = true,
            Prefix::Quote { .. } => in_quote = true,
        }
    }
    if in_list {
        return Owner::List(line);
    }
    if in_quote {
        return Owner::Quote(line);
    }
    let image = syntax
        .spans
        .get(line.spans.clone())
        .is_some_and(|spans| spans.iter().any(|span| matches!(span.kind, SpanKind::Image { .. })));
    if image { Owner::Embed(line) } else { Owner::Nothing }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;
    use olivin_markdown::syntax;

    fn caret(offset: usize) -> Caret<'static> {
        Caret { cursor: offset, selection: None }
    }

    fn drawn(text: &str, index: usize, caret: &Caret<'_>) -> Drawn {
        let syntax = syntax(text);
        draw(&syntax, index, line_text(text, index), caret, Mode::LivePreview)
    }

    fn line_text(text: &str, index: usize) -> &str {
        text.split('\n').nth(index).unwrap_or_default()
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
    fn a_task_box_is_drawn_as_its_characters() {
        let drawn = drawn("- [ ] open", 0, &caret(6));
        assert!(drawn.dots.is_empty());
        assert!(drawn.pieces.is_empty(), "{:?}", drawn.pieces);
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
        let caret = Caret { cursor: 10, selection: Some(&selection) };
        assert!(caret.touches(&(4..6)), "the selection touches the range");
        assert!(!caret.touches(&(12..14)), "and does not reach this one");
        assert!(Caret { cursor: 4, selection: None }.touches(&(4..6)), "the start edge");
        assert!(Caret { cursor: 6, selection: None }.touches(&(4..6)), "the end edge");
        assert!(!Caret { cursor: 7, selection: None }.touches(&(4..6)));
    }

    #[test]
    fn no_block_claims_a_key_or_a_click_of_its_own_yet() {
        let text = "# h\n\n- a\n\n> b\n\n```\nx\n```\n\n| a | b |\n| - | - |\n\n![[p.png]]";
        let parsed = syntax::syntax(text);
        assert_eq!(keys(&parsed, 0), Keys::default(), "the default takes no key");
        assert_eq!(right_click(&parsed, 0), None, "and no click");
        for index in 0..parsed.lines.len() {
            assert_eq!(own(&parsed, index), None, "line {index} draws its text alone");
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
