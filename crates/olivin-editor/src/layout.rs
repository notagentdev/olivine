//! Lazy paragraph layout for the editor.
//!
//! Only the paragraphs on screen are shaped; the rest keep an estimated height.
//! shortcut: paragraphs never shaped are estimated from their character count
//! and the font size, so the document height (and with it the end of the
//! scroll range) is approximate until they have been on screen.
//!
//! The Markdown is read once, by the syntax cache of `olivin-markdown`, and the
//! paragraphs that are on screen ask the blocks of [`crate::blocks`] how they
//! are drawn. An edit rereads only the lines it touched.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    App, Bounds, Font, Hsla, Modifiers, MouseButton, Pixels, Point, SharedString, TextAlign, TextRun,
    TransformationMatrix, Window, WindowTextSystem, WrappedLine, fill, point, px, size,
};
use olivin_core::Link;
use olivin_markdown::syntax::{Line, LineKind, Prefix, SpanKind, Syntax, SyntaxCache};
use olivin_ui::{FONT_UI_SMALLER, Hue, IconName, MarkdownColours, RADIUS_S, css, theme};

use crate::bidi::{self, Carets};
use crate::blocks::{self, Caret, Drawn, Patch, code, list, quote};
use crate::buffer::Buffer;
use crate::display::{Display, Piece};
use crate::inline::{self, Face};
use crate::math::{self, SpanPicture};
use crate::{EditorOptions, Mode, pairs, snippet};

#[path = "fold.rs"]
pub(crate) mod fold;
#[path = "gutter.rs"]
mod gutter;
#[path = "renumber.rs"]
pub(crate) mod renumber;

/// Times the stage `name` of a frame around `body`: the bare body outside a
/// test, where the counters of `timing` are not compiled at all.
macro_rules! timed {
    ($name:expr, $body:expr) => {{
        #[cfg(test)]
        {
            let start = std::time::Instant::now();
            let value = $body;
            crate::timing::add($name, start.elapsed());
            value
        }
        #[cfg(not(test))]
        {
            $body
        }
    }};
}

/// The widest the text column gets.
pub const MAX_TEXT_WIDTH: f32 = 700.0;
/// Space kept free between the window edge and the text column.
pub const PADDING: f32 = 32.0;

/// Rough advance of one character, as a fraction of the font size.
const CHAR_WIDTH_RATIO: f32 = 0.55;
/// Line height of body text, as a multiple of its size.
pub(crate) const LINE_SPACING: f32 = 1.5;
/// Line height of a heading, as a multiple of its size.
const HEADING_SPACING: f32 = 1.2;
/// The size of each heading level, as a multiple of the body size.
pub const HEADING_SCALE: [f32; 6] = [1.618, 1.462, 1.318, 1.188, 1.076, 1.0];
/// The alpha of a tag's background.
const TAG_ALPHA: f32 = 0.15;

/// The monospace family of the platform; an unknown one falls back to gpui's.
pub(crate) const MONOSPACE: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else if cfg!(target_os = "windows") {
    "Consolas"
} else {
    "DejaVu Sans Mono"
};

/// The width of the text column in a view `width` wide: centred, at most
/// `MAX_TEXT_WIDTH`, with `PADDING` free on both sides.
pub fn text_width(view_width: f32) -> f32 {
    scaled_text_width(view_width, 1.)
}

pub(crate) fn scaled_text_width(view_width: f32, scale: f32) -> f32 {
    (view_width - 2. * PADDING).clamp(0., MAX_TEXT_WIDTH * scale)
}

/// The font size and the line height of a paragraph of `body` text: a heading
/// `level` is larger, and every heading is tighter.
pub fn paragraph_metrics(level: Option<u8>, body: Pixels) -> (Pixels, Pixels) {
    let Some(level) = level else {
        return (body, body * LINE_SPACING);
    };
    let scale = HEADING_SCALE.get(usize::from(level).saturating_sub(1)).copied().unwrap_or(1.);
    let size = body * scale;
    (size, size * HEADING_SPACING)
}

/// The text style the document is shaped with.
#[derive(Clone, PartialEq)]
pub struct Style {
    pub font: Font,
    pub(crate) code_font: SharedString,
    pub(crate) tab_width: u8,
    pub(crate) join_soft_breaks: bool,
    pub size: Pixels,
    /// Body text.
    pub color: Hsla,
    pub error: Hsla,
    /// Quotes and front matter.
    pub muted: Hsla,
    /// The markup characters and list markers.
    pub faint: Hsla,
    /// The quote bar and the background of a tag.
    pub accent: Hsla,
    /// Links and tags.
    pub accent_text: Hsla,
    /// The background of inline code and code blocks.
    pub surface: Hsla,
    /// The background of a highlight.
    pub highlight: Hsla,
    /// The line of a rule.
    pub border: Hsla,
    /// The eight colours of the theme's palette, in the order of [`Hue::ALL`].
    pub hues: [Hsla; 8],
    /// Markdown in a note: the roles `md…` of a theme file.
    pub markdown: MarkdownColours,
    /// The CSS snippets of the vault, drawn over the theme.
    pub snippets: snippet::Look,
    /// A one-line input field: no wrapping, no Markdown.
    pub single_line: bool,
    /// `:set nowrap`: the lines keep their length and run past the edge.
    pub nowrap: bool,
}

impl Style {
    /// The colour of `hue` in the theme's palette.
    pub fn hue(&self, hue: Hue) -> Hsla {
        let index = Hue::ALL.iter().position(|other| *other == hue).unwrap_or_default();
        self.hues.get(index).copied().unwrap_or(self.accent_text)
    }
}

/// The part of the editor the text is laid out for.
pub struct Viewport {
    pub width: Pixels,
    pub height: Pixels,
}

#[derive(Clone)]
struct Shaped {
    line: crate::html::TextLine,
    /// The text shaped, and the source it was drawn from.
    display: Display,
    /// Where the wrapped lines start in the drawn text: `0`, the wrap boundaries
    /// and the length of the text, so a row is found without walking the line.
    boundaries: Vec<usize>,
    /// The width it wrapped at, `None` when it is drawn unwrapped: the wrap of a
    /// line is kept only while the width it wrapped at did not change.
    wrap_width: Option<Pixels>,
    /// The faces and the font size it was shaped with: a face bakes a font and a
    /// colour into the runs, so a line whose faces changed is shaped again.
    faces: Vec<(Range<usize>, Face)>,
    /// Where the carets of the line stand, row by row: a line read right to left
    /// finds them in the order it was drawn, not where it was written.
    carets: Carets,
    /// The family the runs were shaped in, when a snippet named one: a family
    /// bakes into every run, so a line whose family changed is shaped again.
    family: Option<String>,
    object_widths: Vec<Pixels>,
    font_size: Pixels,
    /// The colours of the runs it was shaped with, so a test can see that a shape
    /// taken in another style was not kept.
    #[cfg(test)]
    colours: Vec<Hsla>,
    #[cfg(test)]
    families: Vec<SharedString>,
}

impl Shaped {
    fn closest_index(&self, position: Point<Pixels>, height: Pixels) -> usize {
        let (Ok(index) | Err(index)) = self.line.closest_index_for_position(position, height);
        // gpui may return the end of a run for all its trailing blank space.
        if let Some(tab) = index.checked_sub(1)
            && self.display.text().as_bytes().get(tab) == Some(&b'\t')
            && let Some(start) = self.line.object_baseline(tab, height)
            && let Some(end) = self.line.position_for_index(index, height)
            && position.y >= end.y
            && position.y < end.y + height
            && position.x <= (start.x + end.x) / 2.
        {
            return tab;
        }
        index
    }
}

/// One source paragraph: the text between two `\n`s.
struct Paragraph {
    index: usize,
    last_index: usize,
    start: usize,
    /// Index of the `\n` that ends the paragraph, or the text length.
    end: usize,
    /// End of the visible text: `end` without a trailing `\r`.
    text_end: usize,
    /// The size and line height of this paragraph: headings are not body text.
    font_size: Pixels,
    line_height: Pixels,
    /// How far the text is pushed in by a quote or a list level.
    inset: Pixels,
    /// How much of the width is kept free at the right of the text.
    right: Pixels,
    /// How many quote bars stand beside the paragraph.
    bars: usize,
    /// Free space above the paragraph: half a line above a heading.
    above: Pixels,
    /// Whether the paragraph is the edge of a block drawn as an empty strip.
    strip: bool,
    /// Whether the paragraph stands on the surface colour of a code block.
    band: bool,
    /// Whether the paragraph is cut at the edge of the column instead of wrapping.
    unwrapped: bool,
    /// Where the bullets of the paragraph are, from the left of the column.
    dots: Vec<Pixels>,
    /// The font and colour of a range, relative to the start of the paragraph.
    faces: Vec<(Range<usize>, Face)>,
    /// What a range is drawn on, relative to the start of the paragraph.
    patches: Vec<(Range<usize>, Patch)>,
    /// The language of a fence, drawn at the right end of its strip.
    label: Option<String>,
    top: Pixels,
    height: Pixels,
    /// The block that owns the line, and the line itself: what [`blocks::paint`],
    /// the geometry and the clicks are asked for.
    owner: blocks::Owner,
    line: Option<Line>,
    /// What the block draws of its own, below the text or instead of it.
    own: Option<blocks::Own>,
    /// The free room inside the height, above and below the lines of a table: the arrow keys pass it.
    room: (Pixels, Pixels),
    host_view: bool,
    math_row: Option<Box<blocks::math::Row>>,
    formulas: Vec<SpanPicture>,
    shaped: Option<Rc<Shaped>>,
    /// Where the lines of the paragraph stand: `<center>` and `align="center"`
    /// of a block of HTML.
    align: TextAlign,
    /// Whether the paragraph draws the triangle of a `<details>`, and whether it
    /// is open: a click on the line turns it.
    details: Option<Rc<crate::html_block::Details>>,
    /// A block of HTML drawn as a page, on its first line.
    page: Option<Rc<crate::html::Page>>,
    /// What the CSS snippets of the vault say about the line, where they say
    /// anything: the faces, the box and the hiding of it.
    look: Option<snippet::LineLook>,
}

impl Paragraph {
    fn row_y_for_offset(&self, offset: usize) -> Pixels {
        let row = self.shaped.as_ref().map_or(0, |shaped| {
            let index = shaped.display.to_display(offset.saturating_sub(self.start));
            // The final boundary is past the last row, not another row.
            let starts = shaped.boundaries.get(..shaped.boundaries.len().saturating_sub(1)).unwrap_or_default();
            starts.partition_point(|&start| start <= index).saturating_sub(1)
        });
        self.top + self.line_height * row as f32
    }

    fn text_height(&self) -> Pixels {
        match self.own {
            Some(own) if !own.instead => self.height - own.height,
            // The caret passes an embed as one line, however high it is.
            Some(_) if self.owner == blocks::Owner::Embed => self.line_height,
            _ => self.height,
        }
    }

    fn hidden_math(&self) -> bool {
        self.math_row.as_ref().is_some_and(|row| row.hidden())
    }

    fn blocks_rectangle(&self) -> bool {
        self.own.is_some_and(|own| {
            (own.instead && matches!(self.owner, blocks::Owner::Table | blocks::Owner::Code))
                || self.owner == blocks::Owner::Embed
                || self.math_row.as_ref().is_some_and(|row| {
                    row.bounds(Bounds::new(point(px(0.), px(0.)), size(px(0.), own.height))).is_some()
                })
        })
    }
}

/// A visual row or a source line currently replaced by a block.
pub(crate) enum LineTarget {
    Y(Pixels),
    Offset(usize),
}

/// What the paragraphs of a frame are laid out with.
struct Pass<'a> {
    syntax: &'a Syntax,
    soft_breaks: &'a [Range<usize>],
    style: &'a Style,
    width: Pixels,
    font_size: Pixels,
    line_height: Pixels,
    single_line: bool,
    nowrap: bool,
    heading_input: bool,
    mode: Mode,
}

impl Pass<'_> {
    /// Whether the markup is hidden: not in Source mode and not in a one-line field.
    fn live(&self) -> bool {
        crate::reading::formats(self.mode) && !self.single_line
    }
}

pub(crate) enum TypedEdit {
    Block(blocks::Edit),
    Pair(pairs::Edit),
}

fn paired(
    syntax: &Syntax,
    text: &str,
    typed: &str,
    range: &Range<usize>,
    options: Option<EditorOptions>,
) -> Option<TypedEdit> {
    let options = options?;
    if !(typed.len() == 1 && typed.as_bytes().first().is_some_and(u8::is_ascii_punctuation)) {
        return None;
    }
    pairs::typed(text, syntax, range.clone(), typed.chars().next()?, options).map(TypedEdit::Pair)
}

/// The laid out document. Paragraph tops and heights are in document pixels.
pub struct Layout {
    version: u64,
    width: Pixels,
    font_size: Pixels,
    line_height: Pixels,
    style: Option<Style>,
    /// The Markdown of the note, read when its text last changed.
    syntax: SyntaxCache,
    soft_breaks: Option<Vec<Range<usize>>>,
    html: crate::html::Cache,
    single_line: bool,
    mode: Mode,
    paragraphs: Vec<Paragraph>,
    gutter: gutter::Gutter,
    pub(crate) fold: fold::Folds,
    height: Pixels,
    lead_height: Pixels,
    tail_height: Pixels,
    pub(crate) heading_input: bool,
    pub(crate) password: bool,
    hide_caret_markup: bool,
    embed_revision: u64,
    /// What the blocks keep between frames.
    state: Rc<RefCell<blocks::State>>,
    /// The frame drawn: how many times it was laid out, so that one click told
    /// more than once is still one click.
    frame: u64,
}

impl Default for Layout {
    fn default() -> Self {
        Self::new()
    }
}

impl Layout {
    pub fn new() -> Self {
        Self {
            version: 0,
            width: px(MAX_TEXT_WIDTH),
            font_size: px(16.),
            line_height: px(24.),
            style: None,
            syntax: SyntaxCache::new(),
            soft_breaks: None,
            html: crate::html::Cache::default(),
            single_line: false,
            mode: Mode::default(),
            paragraphs: Vec::new(),
            gutter: gutter::Gutter::default(),
            fold: fold::Folds::default(),
            height: px(0.),
            lead_height: px(0.),
            tail_height: px(0.),
            heading_input: false,
            password: false,
            hide_caret_markup: false,
            embed_revision: 0,
            state: Rc::new(RefCell::new(blocks::State::default())),
            frame: 0,
        }
    }

    /// What the blocks keep between frames: the editor holds it too, to reset it
    /// and to draw the element of a block.
    pub(crate) fn state(&self) -> Rc<RefCell<blocks::State>> {
        self.state.clone()
    }

    pub(crate) fn html_links(&mut self, text: &str, starts: &[usize], links: &mut Vec<Link>) {
        if !starts.is_empty() {
            crate::html::add_links(self.syntax.update(text), text, starts, links);
        }
    }

    pub(crate) fn web_picture_sources(&mut self, text: &str, markdown: &[usize], html: &[usize]) -> Vec<String> {
        if markdown.is_empty() && html.is_empty() {
            return Vec::new();
        }
        blocks::embed::web_sources(self.syntax.update(text), text, markdown, html)
    }

    #[cfg(test)]
    pub(crate) fn html_repairs(&self) -> usize {
        self.html.repairs
    }

    /// Shapes what is on screen. Returns the scroll offset, clamped to the document.
    pub fn prepare(
        &mut self,
        buffer: &Buffer,
        text_system: &WindowTextSystem,
        style: &Style,
        viewport: &Viewport,
        scroll: Pixels,
        mode: Mode,
    ) -> Pixels {
        self.frame = self.frame.wrapping_add(1);
        let hidden = self.hide_caret_markup || crate::reading::on(mode);
        let cursor = if hidden { usize::MAX } else { buffer.cursor() };
        let selection = if hidden { None } else { buffer.selection() };
        let selection = selection.as_ref();
        let extra = if hidden { &[] } else { buffer.extra_carets() };
        let caret = Caret { cursor, selection, extra };
        let width = if viewport.width > px(0.) { viewport.width } else { px(MAX_TEXT_WIDTH) };
        // A switch of mode or of style draws every line differently: none of the
        // shaped ones is kept. A face bakes a font and a colour into the runs of a
        // line, so every field of the style counts, not just its size.
        let restyled = self.style.as_ref() != Some(style);
        let switched = restyled || mode != self.mode;
        let rewrap = switched || width != self.width;
        let anchor = self.style.as_ref().is_some_and(|old| old.join_soft_breaks != style.join_soft_breaks).then(|| {
            let offset = self.index_for_point(point(px(0.), scroll));
            let y = self.paragraph_at(offset).map_or(px(0.), |p| p.row_y_for_offset(offset));
            (offset, scroll - y)
        });

        self.width = width;
        (self.font_size, self.line_height) = paragraph_metrics(self.heading_input.then_some(1), style.size);
        self.style = Some(style.clone());
        self.single_line = style.single_line;
        self.mode = mode;

        let text = buffer.text();
        let paragraphs = &mut self.paragraphs;
        let state = self.state.clone();
        // The syntax is read once per change of the text, and only the lines that
        // changed are read again.
        let syntax = timed!("syntax", self.syntax.update(text));
        self.fold.update_properties(syntax, buffer, mode);
        let edited = self.version != buffer.version();
        let stale = std::mem::take(&mut self.fold.dirty) || edited;
        self.version = buffer.version();
        if !style.join_soft_breaks {
            self.soft_breaks = None;
        } else if edited || self.soft_breaks.is_none() {
            self.soft_breaks = Some(olivin_markdown::syntax::soft_breaks(text));
        }
        let pass = Pass {
            syntax,
            soft_breaks: self.soft_breaks.as_deref().unwrap_or_default(),
            style,
            width: self.width,
            font_size: self.font_size,
            line_height: self.line_height,
            single_line: self.single_line,
            nowrap: style.nowrap,
            heading_input: self.heading_input,
            mode: self.mode,
        };
        let code_ready = state.borrow_mut().code.became_ready();
        if rewrap || stale || code_ready {
            // The paragraphs keep their shaped lines when the text around them did
            // not change, so a keystroke reshapes only the line it was typed on.
            let mut survivors: Vec<(usize, Rc<Shaped>)> = Vec::new();
            if !rewrap {
                for paragraph in paragraphs.iter_mut() {
                    if let Some(shaped) = paragraph.shaped.take() {
                        survivors.push((paragraph.index, shaped));
                    }
                }
            }
            let mut state = state.borrow_mut();
            state.code.advance(buffer);
            state.diagram.advance(buffer);
            rebuild(paragraphs, &pass, text, &survivors, self.fold.hidden(), &mut state);
            self.gutter.refresh_guides(paragraphs);
        }
        let (refresh_embeds, focused_embed) = {
            let state = state.borrow();
            let embed = &state.embed;
            let refresh = embed.revision() != self.embed_revision
                || ((rewrap || stale) && (embed.has_passages() || embed.has_views()));
            if refresh {
                self.embed_revision = embed.revision();
                // The height of an embed that has never been shown still contributes to scroll.
                for paragraph in paragraphs.iter_mut().filter(|p| p.owner == blocks::Owner::Embed) {
                    if let Some(line) = &paragraph.line {
                        let base = match paragraph.own.take() {
                            Some(own) if own.instead => {
                                let text = text.get(paragraph.start..paragraph.text_end).unwrap_or_default();
                                estimated_height(text, paragraph.font_size, paragraph.line_height, &pass)
                            }
                            Some(own) => paragraph.height - own.height,
                            None => paragraph.height,
                        };
                        paragraph.own = embed.estimate(pass.syntax, line, &caret, mode);
                        paragraph.height = match paragraph.own {
                            Some(own) if own.instead => own.height,
                            Some(own) => base + own.height,
                            None => base,
                        };
                    }
                }
            }
            (refresh, embed.focused())
        };
        if rewrap || stale || code_ready || refresh_embeds {
            top_up(paragraphs, self.lead_height);
        }

        let scroll = anchored_scroll(paragraphs, anchor).unwrap_or(scroll);
        let from = scroll - self.line_height;
        let to = scroll + viewport.height + self.line_height;
        let live = pass.live();
        if !pass.single_line {
            self.html.update(buffer);
        }
        let drawn_mode = if pass.single_line { Mode::Source } else { pass.mode };
        let mut math_frame = if live {
            let top = paragraphs.get(paragraphs.partition_point(|p| p.top + p.height <= from)).map(|p| p.index);
            blocks::math::Frame::begin(&mut state.borrow_mut().math, buffer.version(), syntax, top, cursor)
        } else {
            state.borrow_mut().math.begin(buffer.version());
            blocks::math::Frame::default()
        };
        let mut diagrams = state.borrow().diagram.frame(drawn_mode);
        state.borrow_mut().callout.begin(buffer);
        let mut height_shift = px(0.);
        for paragraph in paragraphs.iter_mut() {
            let index = paragraph.index;
            let top = paragraph.top + height_shift;
            let container = paragraph.line.as_ref().filter(|line| live && !line.prefix.is_empty());
            let height = if container.is_some() && paragraph.height == px(0.) {
                paragraph.line_height
            } else {
                paragraph.height
            };
            let mut on_screen = top + height > from && top < to;
            paragraph.host_view = false;
            if let Some(line) = container
                && blocks::callout::hides(syntax, index, line, &mut state.borrow_mut().callout, &caret)
            {
                height_shift -= paragraph.height;
                paragraph.height = px(0.);
                paragraph.own = None;
                paragraph.band = false;
                paragraph.shaped = None;
                continue;
            }
            let is_code = paragraph.owner == blocks::Owner::Code;
            let math_kind = live
                && paragraph.line.as_ref().is_some_and(|line| {
                    (is_code && blocks::math::is_math(line.kind))
                        || (paragraph.last_index == index && blocks::math::lone(syntax, line, text).is_some())
                });
            let fenced_code = is_code && !math_kind;
            let code_own = if fenced_code {
                let host = state.borrow().host.own(paragraph.start, drawn_mode, &caret);
                match host {
                    Some(own) => {
                        paragraph.host_view = own.is_some();
                        own
                    }
                    None => {
                        paragraph.line.as_ref().and_then(|line| diagrams.own(&state, line, text, &caret, on_screen))
                    }
                }
            } else {
                None
            };
            if let Some(own) = code_own.filter(|own| own.instead) {
                height_shift += own.height - paragraph.height;
                paragraph.own = Some(own);
                paragraph.height = own.height;
                paragraph.band = false;
                paragraph.shaped = None;
                continue;
            }
            if fenced_code && let Some(previous) = paragraph.own.take() {
                let base = if previous.instead { paragraph.line_height } else { paragraph.height - previous.height };
                let height = base + code_own.map_or(px(0.), |own| own.height);
                height_shift += height - paragraph.height;
                paragraph.height = height;
                paragraph.band = true;
                paragraph.own = code_own;
                on_screen = top + height > from && top < to;
            }
            let at_cursor = cursor >= paragraph.start && cursor <= paragraph.end;
            let needed = on_screen
                || at_cursor
                || anchor.is_some_and(|(offset, _)| paragraph.start <= offset && offset <= paragraph.end)
                || code_own.is_some()
                || focused_embed == Some(paragraph.start)
                || (math_kind && math_frame.needs_row(index, paragraph.math_row.as_deref(), &caret));
            if !needed {
                // A shaped line pays for itself only while it is shown: the text
                // system holds the whole shape of it. The height stays.
                paragraph.shaped = None;
                continue;
            }
            if let Some(line) = container {
                blocks::callout::prepare(syntax, index, line, &mut state.borrow_mut().callout);
            }
            let source = text.get(paragraph.start..paragraph.text_end).unwrap_or_default();
            let line = if paragraph.last_index == index {
                source
            } else {
                paragraph.line.as_ref().and_then(|line| text.get(line.range.clone())).unwrap_or(source)
            };
            let html = (!pass.single_line).then(|| self.html.line(pass.syntax, index, text, line)).flatten();
            let mut drawn = if pass.heading_input {
                blocks::Drawn::default()
            } else {
                timed!("draw", {
                    let state = state.borrow();
                    blocks::draw_with_code(
                        pass.syntax,
                        index,
                        line,
                        &caret,
                        drawn_mode,
                        Some(&state.code),
                        html.map(|html| (html, &state.embed)),
                    )
                })
            };
            // A heading of a block of HTML has the look of a heading, and is no
            // heading of the note: only its size and line height change.
            if let Some(kind) = drawn
                .grade
                .map_or_else(|| paragraph.line.as_ref().map(|line| line.kind), |grade| Some(LineKind::Heading(grade)))
            {
                (paragraph.font_size, paragraph.line_height) = blocks::metrics(kind, pass.font_size);
            }
            // What the CSS snippets of the vault say about this line, over the look
            // the theme gives it: the size and the family of the text, the side it
            // stands on, its colours, and whether it is drawn at all. The size is
            // set before the space of the line is worked out, so the pictures and
            // the formulas of the line are laid out at it too.
            let look = if pass.single_line || pass.heading_input {
                None
            } else {
                paragraph.line.as_ref().and_then(|line| pass.style.snippets.line(line))
            };
            paragraph.look = look.clone();
            if let Some(size) = look.as_ref().and_then(|look| look.size) {
                // The line height keeps its share of the size of the text.
                let spacing = if paragraph.font_size > px(0.) {
                    paragraph.line_height / paragraph.font_size
                } else {
                    LINE_SPACING
                };
                paragraph.font_size = px(size);
                paragraph.line_height = px(size * spacing);
            }
            if let Some(spacing) = look.as_ref().and_then(|look| look.spacing) {
                paragraph.line_height = px(spacing);
            }
            let space = blocks::Space {
                style: pass.style,
                width: pass.width,
                font_size: paragraph.font_size,
                line_height: paragraph.line_height,
                mode: pass.mode,
                caret,
            };
            let old_height = paragraph.height;
            let had_formulas = !paragraph.formulas.is_empty();
            paragraph.math_row = math_kind.then(|| {
                Box::new(math_frame.row(&mut state.borrow_mut().math, syntax, index, text, &space, &mut drawn))
            });
            paragraph.formulas = if live
                && !math_kind
                && let Some(syntax_line) = &paragraph.line
            {
                math::spans(&mut state.borrow_mut().math, syntax, syntax_line, text, &space, &mut drawn, text_system)
            } else {
                Vec::new()
            };
            paragraph.dots = std::mem::take(&mut drawn.dots);
            paragraph.label = drawn.label.take();
            paragraph.strip = drawn.strip;
            paragraph.align = drawn.align;
            if let Some(align) = look.as_ref().and_then(|look| look.align) {
                match align {
                    css::Align::Left => paragraph.align = TextAlign::Left,
                    css::Align::Center => paragraph.align = TextAlign::Center,
                    css::Align::Right => paragraph.align = TextAlign::Right,
                    // gpui cannot stretch a line to both sides: it stays where it is.
                    css::Align::Justify => {}
                }
            }
            // A paragraph of a script read from the right stands at the right,
            // unless the note or a snippet says where it stands.
            if matches!(paragraph.align, TextAlign::Left)
                && matches!(drawn.align, TextAlign::Left)
                && look.as_ref().and_then(|look| look.align).is_none()
                && bidi::Direction::of(source).is_right_to_left()
            {
                paragraph.align = TextAlign::Right;
            }
            paragraph.details = html.and_then(|html| html.details(drawn_mode, &caret));
            paragraph.page = html.and_then(|html| html.page(drawn_mode, &caret));
            if live {
                paragraph.inset = drawn.inset;
                paragraph.right = drawn.right;
                paragraph.bars = drawn.bars;
                paragraph.unwrapped = drawn.unwrapped;
                paragraph.band = drawn.band && !container.is_some_and(blocks::code::has_container_band);
            }
            // Math rows own their space even when showing only source. Otherwise
            // ask the code renderer, HTML and the remaining block painters, in order.
            paragraph.own = if pass.heading_input {
                None
            } else if let Some(row) = &paragraph.math_row {
                row.own
            } else {
                code_own.or_else(|| {
                    timed!("own", {
                        let mut state = state.borrow_mut();
                        let own = html
                            .and_then(|html| html.own(paragraph.line.as_ref()?, &mut state.embed, &space, text_system));
                        if let Some(line) = paragraph.line.as_ref().filter(|_| html.is_some()) {
                            paragraph.owner = if own.is_some_and(|(_, image)| image) {
                                blocks::Owner::Embed
                            } else {
                                blocks::owner_of(pass.syntax, line)
                            };
                        }
                        own.map(|(own, _)| own)
                            .or_else(|| blocks::own(pass.syntax, text, &caret, &mut state, index, &space, text_system))
                    })
                })
            };
            paragraph.room = paragraph
                .line
                .as_ref()
                .filter(|_| paragraph.owner == blocks::Owner::Table && paragraph.own.is_some())
                .map_or((px(0.), px(0.)), |line| blocks::table::room(line, &state.borrow().table));
            if paragraph.last_index > index {
                let mut after = paragraph.start + line.len();
                for next in index + 1..=paragraph.last_index {
                    let Some(next_line) = syntax.lines.get(next) else { break };
                    let next_source = text.get(next_line.range.clone()).unwrap_or_default();
                    let mut state = state.borrow_mut();
                    let html = self.html.line(syntax, next, text, next_source);
                    let mut continuation = blocks::draw_with_code(
                        syntax,
                        next,
                        next_source,
                        &caret,
                        drawn_mode,
                        Some(&state.code),
                        html.map(|html| (html, &state.embed)),
                    );
                    let base = next_line.range.start - paragraph.start;
                    paragraph.formulas.extend(
                        math::spans(&mut state.math, syntax, next_line, text, &space, &mut continuation, text_system)
                            .into_iter()
                            .map(|span| SpanPicture { range: base + span.range.start..base + span.range.end, ..span }),
                    );
                    append_continuation(text, after, next_line, &mut drawn, continuation);
                    after = next_line.range.end;
                }
            }
            // The colours of the text, and whether the line is drawn, over the look
            // the theme gives the block it is in.
            if let Some(look) = &look {
                // A line of plain text draws no face of its own, and would keep the
                // colour of the theme: it gets the one of the snippet as its base.
                if look.touches_text() {
                    drawn.faces.insert(0, (paragraph.start..paragraph.text_end, Face::default()));
                }
                for (_, face) in &mut drawn.faces {
                    *face = look.face(*face);
                }
                if look.hidden {
                    // `display: none`: nothing of the line is drawn, and only the
                    // height of the line is kept. Every byte of it is drawn as no
                    // text at all, so the line still shapes the row it stands in.
                    drawn.pieces.clear();
                    drawn.pieces.push(Piece { range: paragraph.start..paragraph.text_end, shown: Some(String::new()) });
                    drawn.faces.clear();
                    drawn.patches.clear();
                    paragraph.dots.clear();
                    paragraph.bars = 0;
                    paragraph.band = false;
                    paragraph.strip = false;
                    paragraph.own = None;
                }
            }
            // The elements the line draws itself, each with what a snippet says
            // about that element: the colour of a link, of code, of strong and
            // emphasis, over the face the theme gives the element.
            if !look.as_ref().is_some_and(|look| look.hidden)
                && !pass.single_line
                && let Some(syntax_line) = &paragraph.line
            {
                let spans = pass.syntax.spans.get(syntax_line.spans.clone()).unwrap_or_default();
                for (at, span) in spans.iter().enumerate() {
                    let Some(own) = pass.style.snippets.inline(syntax_line, &span.kind) else { continue };
                    let face = own.own_face(inline::face(pass.syntax, syntax_line, at));
                    drawn.faces.push((span.range.clone(), face));
                }
            }
            let pieces = if self.password {
                source
                    .char_indices()
                    .map(|(i, ch)| Piece { range: i..i + ch.len_utf8(), shown: Some("•".to_owned()) })
                    .collect()
            } else {
                pieces_of(&drawn, paragraph.start)
            };
            // Where a `<br>` is in the drawn text: a row starts there, at the same inset.
            let breaks: Vec<usize> = drawn.breaks.iter().map(|range| relative(range, paragraph.start).start).collect();
            if !pass.single_line {
                // A field draws its text plain: no colour and no background of the Markdown.
                paragraph.faces = ranges_of(&drawn.faces, paragraph.start);
                paragraph.patches = ranges_of(&drawn.patches, paragraph.start);
            }
            let own = paragraph.own;
            let shape_width = pass.width - paragraph.inset - paragraph.right;
            let wrap = wrap_width(&pass, shape_width, paragraph.unwrapped);
            // A line drawn as it was keeps its shape: a caret move reshapes only
            // the lines it reveals or hides syntax on.
            let keeps = !paragraph.strip
                && paragraph.shaped.as_ref().is_some_and(|shaped| {
                    shaped.wrap_width == wrap
                        && shaped.font_size == paragraph.font_size
                        && shaped.family.as_deref() == paragraph.look.as_ref().and_then(|look| look.family.as_deref())
                        && shaped.faces == paragraph.faces
                        && shaped
                            .object_widths
                            .iter()
                            .copied()
                            .eq(paragraph.formulas.iter().map(|span| span.picture.width))
                        && shaped.display.drawn_from(source, &pieces)
                });
            if let Some(own) = own
                && own.instead
            {
                paragraph.shaped = None;
                paragraph.height = own.height;
                if math_kind || container.is_some() {
                    height_shift += paragraph.height - old_height;
                }
                continue;
            }
            if !keeps {
                if paragraph.strip {
                    // An empty strip draws nothing: there is nothing to shape, and it
                    // takes half a line.
                    paragraph.shaped = None;
                } else {
                    let display = timed!("display", Display::new(source, pieces));
                    let breaks: Vec<usize> = breaks.iter().map(|&at| display.to_display(at)).collect();
                    paragraph.shaped = timed!(
                        "shape",
                        shape(
                            &pass,
                            display,
                            &paragraph.faces,
                            paragraph.font_size,
                            wrap,
                            Content {
                                formulas: &paragraph.formulas,
                                breaks: &breaks,
                                family: paragraph.look.as_ref().and_then(|look| look.family.as_deref()),
                                // Only the lines of a block of code keep the family of code.
                                family_of_code: paragraph
                                    .line
                                    .as_ref()
                                    .is_some_and(|line| matches!(line.kind, LineKind::Code | LineKind::Fence)),
                            },
                            text_system,
                        )
                    )
                    .map(Rc::new);
                }
            }
            // The height of a line is its shape's, kept or not: what the block
            // draws below it is added once.
            paragraph.height = match &paragraph.shaped {
                Some(shaped) => shaped.line.size(paragraph.line_height).height,
                None if paragraph.strip => paragraph.line_height * 0.5,
                None => estimated_height(source, paragraph.font_size, paragraph.line_height, &pass),
            };
            if let Some(own) = own {
                // The space of the block goes below its text.
                paragraph.height += own.height;
            }
            if math_kind
                || had_formulas
                || !paragraph.formulas.is_empty()
                || code_own.is_some()
                || container.is_some()
                || paragraph.last_index > index
            {
                height_shift += paragraph.height - old_height;
            }
        }

        self.height = top_up(paragraphs, self.lead_height);
        anchored_scroll(paragraphs, anchor)
            .unwrap_or(scroll)
            .clamp(px(0.), (self.height + self.tail_height - viewport.height).max(px(0.)))
    }

    pub(crate) fn set_lead_height(&mut self, height: Pixels) {
        if self.lead_height != height {
            self.lead_height = height;
            self.height = top_up(&mut self.paragraphs, height);
        }
    }

    pub(crate) fn set_passage_layout(&mut self, tail_height: Pixels, hide_caret_markup: bool) {
        self.tail_height = tail_height;
        self.hide_caret_markup = hide_caret_markup;
    }

    pub(crate) fn scan_host_blocks(&mut self, text: &str, languages: &[String]) -> Vec<blocks::host_block::Block> {
        blocks::host_block::scan(self.syntax.update(text), text, languages)
    }

    /// Box slots for the embed layer, in window pixels, after the text was laid out.
    pub(crate) fn embed_slots(
        &self,
        origin: Point<Pixels>,
        viewport: Bounds<Pixels>,
        focused: Option<usize>,
    ) -> Vec<(usize, Bounds<Pixels>)> {
        self.block_slots(origin, viewport, focused, |p| p.owner == blocks::Owner::Embed)
    }

    pub(crate) fn host_slots(&self, origin: Point<Pixels>, viewport: Bounds<Pixels>) -> Vec<(usize, Bounds<Pixels>)> {
        self.block_slots(origin, viewport, None, |p| p.host_view)
    }

    fn block_slots(
        &self,
        origin: Point<Pixels>,
        viewport: Bounds<Pixels>,
        focused: Option<usize>,
        placed: impl Fn(&Paragraph) -> bool,
    ) -> Vec<(usize, Bounds<Pixels>)> {
        let slot = |p: &Paragraph| {
            let own = p.own?;
            placed(p).then(|| {
                let top = origin.y + p.top + p.height - own.height;
                (p.start, Bounds::new(point(origin.x, top), size(self.width, own.height)))
            })
        };
        let start = self.paragraphs.partition_point(|p| origin.y + p.top + p.height <= viewport.top());
        let mut slots: Vec<_> = self
            .paragraphs
            .iter()
            .skip(start)
            .take_while(|p| origin.y + p.top < viewport.bottom())
            .filter_map(slot)
            .collect();
        if let Some(offset) = focused
            && !slots.iter().any(|(start, _)| *start == offset)
            && let Ok(index) = self.paragraphs.binary_search_by_key(&offset, |p| p.start)
            && let Some(offscreen) = self.paragraphs.get(index).and_then(slot)
        {
            slots.push(offscreen);
        }
        slots
    }

    pub(crate) fn suggestion(
        &mut self,
        text: &str,
        caret: usize,
        tasks: bool,
    ) -> Option<(crate::suggest::SuggestRequest, Range<usize>)> {
        let syntax = self.syntax.update(text);
        crate::suggest::query_at(text, caret, syntax)
            .or_else(|| if tasks { crate::tasks::query(text, caret, syntax) } else { None })
    }

    pub(crate) fn list_item_at(&mut self, text: &str, offset: usize) -> bool {
        blocks::list_item_at(self.syntax.update(text), offset)
    }

    /// What the block of the line under `offset` does with a key, if it owns
    /// one (see `blocks`, place 3).
    pub fn keys(&mut self, text: &str, offset: usize, selection: Option<&Range<usize>>) -> blocks::Keys {
        let state = self.state.clone();
        let mode = self.drawn_mode();
        let syntax = self.syntax.update(text);
        blocks::keys(syntax, text, &mut state.borrow_mut(), offset, selection, mode)
    }

    /// What the block of the line under the selection does with `typed` text, if
    /// it claims it (see `blocks`, place 3).
    pub fn typed(&mut self, text: &str, typed: &str, selection: Range<usize>) -> Option<blocks::Edit> {
        let state = self.state.clone();
        let mode = self.drawn_mode();
        let syntax = self.syntax.update(text);
        blocks::typed(syntax, text, &mut state.borrow_mut(), typed, selection, mode)
    }

    pub(crate) fn typed_key(
        &mut self,
        text: &str,
        typed: &str,
        selection: Range<usize>,
        options: Option<EditorOptions>,
    ) -> Option<TypedEdit> {
        let mode = self.drawn_mode();
        let syntax = self.syntax.update(text);
        paired(syntax, text, typed, &selection, options).or_else(|| {
            blocks::typed(syntax, text, &mut self.state.borrow_mut(), typed, selection, mode).map(TypedEdit::Block)
        })
    }

    pub(crate) fn typed_many<'a>(
        &mut self,
        text: &str,
        inputs: impl Iterator<Item = (std::borrow::Cow<'a, str>, Range<usize>)>,
        options: Option<EditorOptions>,
    ) -> Vec<Option<TypedEdit>> {
        let mode = self.drawn_mode();
        let syntax = self.syntax.update(text);
        let mut state = self.state.borrow_mut();
        inputs
            .map(|(typed, range)| {
                paired(syntax, text, &typed, &range, options)
                    .or_else(|| blocks::typed(syntax, text, &mut state, &typed, range, mode).map(TypedEdit::Block))
            })
            .collect()
    }

    pub(crate) fn pair_backspace_allowed(&mut self, text: &str, caret: usize) -> bool {
        pairs::backspace_allowed(self.syntax.update(text), caret)
    }

    /// Whether a paste at these selections may put HTML in as Markdown.
    pub(crate) fn paste_converts(&mut self, text: &str, selections: &[Range<usize>]) -> bool {
        crate::html_paste::converts(self.syntax.update(text), selections)
    }

    /// `to`, or the start of the text of a task when `to` is before it and its box is drawn there.
    pub(crate) fn past_box(&mut self, text: &str, to: usize) -> usize {
        if !crate::reading::formats(self.mode) {
            return to;
        }
        let syntax = self.syntax.update(text);
        syntax.lines.iter().find(|line| to <= line.range.end).map_or(to, |line| blocks::list::past_box(line, to))
    }

    /// Where the caret may go, from `from` to `to`, if a block claims the move
    /// (see `blocks`, place 4).
    pub fn allowed(&mut self, text: &str, from: usize, to: usize) -> usize {
        let state = self.state.clone();
        let mode = self.drawn_mode();
        let syntax = self.syntax.update(text);
        blocks::allowed(syntax, &mut state.borrow_mut(), from, to, mode)
    }

    /// What a click at `position` does, in document pixels (see `blocks`, place 8).
    pub fn click(&self, position: Point<Pixels>, button: MouseButton, modifiers: Modifiers) -> blocks::Answer {
        self.click_with_tasks(position, button, modifiers, None)
    }

    pub(crate) fn click_with_tasks(
        &self,
        position: Point<Pixels>,
        button: MouseButton,
        modifiers: Modifiers,
        tasks: Option<&mut crate::tasks::State>,
    ) -> blocks::Answer {
        let Some(paragraph) = self.paragraphs.iter().find(|paragraph| position.y < paragraph.top + paragraph.height)
        else {
            return blocks::Answer::Pass;
        };
        // A click on the line of a `<details>` opens or closes it, in every mode
        // that draws it.
        if let Some(details) = &paragraph.details
            && button == MouseButton::Left
        {
            // A click is told to the editor more than once, and turns the details
            // once: only the first of a frame counts.
            if details.toggled.get() != self.frame {
                details.toggled.set(self.frame);
                details.open.set(!details.open.get());
            }
            return blocks::Answer::Repaint;
        }
        if let Some(page) = &paragraph.page
            && let Some(own) = paragraph.own
            && let Some(answer) = page.click(
                Bounds::new(point(px(0.), paragraph.top + paragraph.height - own.height), size(self.width, own.height)),
                position,
                button,
                self.frame,
            )
        {
            return answer;
        }
        if button == MouseButton::Left
            && !modifiers.shift
            && self.drawn_mode() != Mode::Reading
            && let Some(offset) = self.formula_at(position)
        {
            return blocks::Answer::Edit(blocks::Edit::Select(offset..offset));
        }
        let Some(line) = &paragraph.line else {
            return blocks::Answer::Pass;
        };
        let bounds = Bounds::new(point(px(0.), paragraph.top), size(self.width, paragraph.height));
        let own = paragraph.own.map(|own| {
            Bounds::new(point(px(0.), paragraph.top + paragraph.height - own.height), size(self.width, own.height))
        });
        let state = self.state.clone();
        let click = blocks::Click {
            point: position,
            bounds,
            own,
            button,
            modifiers,
            mode: self.drawn_mode(),
            offset: self.index_for_point(position),
        };
        if tasks.is_some_and(|tasks| tasks.open(line, &click, self.syntax())) {
            return blocks::Answer::Repaint;
        }
        blocks::click(paragraph.owner, line, &mut state.borrow_mut(), &click)
    }

    /// The offset of the formula whose picture is under `position`: of a block, the start of its first line.
    pub(crate) fn formula_at(&self, position: Point<Pixels>) -> Option<usize> {
        let paragraph = self.paragraphs.iter().find(|paragraph| position.y < paragraph.top + paragraph.height)?;
        if let Some(row) = &paragraph.math_row
            && let Some(own) = paragraph.own
            && row
                .bounds(Bounds::new(
                    point(px(0.), paragraph.top + paragraph.height - own.height),
                    size(self.width, own.height),
                ))
                .is_some_and(|bounds| bounds.contains(&position))
        {
            return Some(row.first_line);
        }
        let shaped = paragraph.shaped.as_ref()?;
        let span = math::hit_span(
            &paragraph.formulas,
            &shaped.line,
            &shaped.display,
            paragraph.line_height,
            point(paragraph.inset, paragraph.top),
            position,
        )?;
        Some(paragraph.start + span.range.start)
    }

    /// The mode a block paints a line in: a one-line field draws its source.
    fn drawn_mode(&self) -> Mode {
        if self.single_line { Mode::Source } else { self.mode }
    }

    /// What a block shapes its own text with, for a line it drew instead of its
    /// text (see `blocks`, place 7).
    fn space(&self, paragraph: &Paragraph) -> Option<blocks::Space<'_>> {
        let style = self.style.as_ref()?;
        Some(blocks::Space {
            style,
            width: self.width,
            font_size: paragraph.font_size,
            line_height: paragraph.line_height,
            mode: self.mode,
            caret: blocks::Caret { cursor: usize::MAX, selection: None, extra: &[] },
        })
    }

    /// The link at byte `offset` of `text`, if there is one.
    ///
    /// The note is read again here, on a click only: the syntax of a link is not
    /// the link a click opens, so the parse of `olivin-markdown` is what counts.
    pub fn link_at(&self, text: &str, offset: usize) -> Option<Link> {
        olivin_markdown::parse(text)
            .links
            .into_iter()
            .find(|link| link.range.contains(&offset))
            .or_else(|| crate::html::link_at(text, offset))
    }

    /// The URL of the link at byte `offset` of `text`, if it opens one.
    pub fn url_at(&self, text: &str, offset: usize) -> Option<String> {
        olivin_markdown::syntax(text)
            .spans
            .iter()
            .find_map(|span| match &span.kind {
                SpanKind::Link { url: Some(url) } if span.range.contains(&offset) => Some(url.clone()),
                _ => None,
            })
            .or_else(|| crate::html::url_at(text, offset))
    }

    /// The Markdown of the note as it was last read.
    pub(crate) fn syntax(&self) -> &Syntax {
        self.syntax.syntax()
    }

    /// Where the caret for `offset` is, in document pixels.
    pub fn caret(&self, offset: usize) -> Point<Pixels> {
        let Some(paragraph) = self.paragraph_at(offset) else {
            return point(px(0.), self.lead_height);
        };
        if let Some(own) = paragraph.own
            && own.instead
            && let Some(line) = &paragraph.line
            && let Some(space) = self.space(paragraph)
        {
            let state = self.state.clone();
            if let Some(caret) = blocks::caret_at(paragraph.owner, line, &mut state.borrow_mut(), &space, offset) {
                return point(caret.x, paragraph.top + caret.y);
            }
        }
        let Some(shaped) = &paragraph.shaped else {
            return point(paragraph.inset, paragraph.top);
        };
        let local = offset.clamp(paragraph.start, paragraph.text_end) - paragraph.start;
        // Positions are positions of the text drawn, which is not the source line.
        let local = shaped.display.to_display(local);
        let column = paragraph.inset + self.caret_column(paragraph, shaped, local);
        shaped
            .line
            .position_for_index(local, paragraph.line_height)
            .map_or(point(column, paragraph.top), |position| point(column, paragraph.top + position.y))
    }

    pub(crate) fn block_caret(&self, start: usize, end: usize) -> (Point<Pixels>, Pixels) {
        let from = self.caret(start);
        let to = self.caret(end);
        let (position, width) = if from.y == to.y {
            (from, (to.x - from.x).abs())
        } else if let Some(paragraph) = self.paragraph_at(start)
            && end <= paragraph.text_end
        {
            // At a wrap the ordinary caret sits after the preceding glyph.
            // The block belongs on the new row, over its first glyph.
            (point(paragraph.inset, to.y), (to.x - paragraph.inset).abs())
        } else {
            (from, px(0.))
        };
        (position, if width > px(0.) { width } else { px(8.) })
    }

    pub(crate) fn blocks_extra_caret(&self, position: Point<Pixels>) -> bool {
        let Some(paragraph) = self.paragraphs.iter().find(|p| position.y < p.top + p.height) else {
            return false;
        };
        paragraph.blocks_rectangle()
            || paragraph.shaped.as_ref().is_some_and(|shaped| {
                math::hit_span(
                    &paragraph.formulas,
                    &shaped.line,
                    &shaped.display,
                    paragraph.line_height,
                    point(paragraph.inset, paragraph.top),
                    position,
                )
                .is_some()
            })
    }

    pub(crate) fn rectangle(&self, from: Point<Pixels>, to: Point<Pixels>) -> Vec<crate::carets::Caret> {
        let mut carets = Vec::new();
        let height = self.height();
        let top = from.y.min(to.y).clamp(px(0.), (height - px(1.)).max(px(0.)));
        let bottom = from.y.max(to.y).clamp(top, (height - px(1.)).max(top));
        for paragraph in &self.paragraphs {
            if paragraph.top > bottom {
                break;
            }
            if paragraph.top + paragraph.height <= top || paragraph.blocks_rectangle() {
                continue;
            }
            let rows = paragraph.shaped.as_ref().map_or(1, |shaped| {
                (shaped.line.size(paragraph.line_height).height / paragraph.line_height).round() as usize
            });
            for row in 0..rows {
                let y = paragraph.line_height * row as f32;
                let end = if row + 1 == rows { paragraph.height } else { y + paragraph.line_height };
                if paragraph.top + y > bottom || paragraph.top + end <= top {
                    continue;
                }
                if paragraph.shaped.as_ref().is_some_and(|shaped| {
                    paragraph.formulas.iter().any(|span| {
                        shaped
                            .line
                            .object_baseline(shaped.display.to_display(span.range.start), paragraph.line_height)
                            .is_some_and(|origin| y <= origin.y && origin.y < y + paragraph.line_height)
                    })
                }) {
                    continue;
                }
                let offset = |x| {
                    let Some(shaped) = &paragraph.shaped else { return paragraph.start };
                    let index =
                        self.index_at(paragraph, shaped, point(x - paragraph.inset, y + paragraph.line_height / 2.));
                    paragraph.start + shaped.display.to_source(index)
                };
                carets.push(crate::carets::Caret::new(offset(from.x), offset(to.x)));
            }
        }
        if to.y < from.y {
            carets.reverse();
        }
        carets
    }

    /// The text offset closest to `position`, in document pixels.
    pub fn index_for_point(&self, position: Point<Pixels>) -> usize {
        let paragraph = self
            .paragraphs
            .iter()
            .find(|paragraph| position.y < paragraph.top + paragraph.height)
            .or(self.paragraphs.last());
        let Some(paragraph) = paragraph else {
            return self.fold.visible_offset(0);
        };
        if let Some(row) = &paragraph.math_row
            && row.hidden()
        {
            return row.first_line;
        }
        if let Some(own) = paragraph.own
            && own.instead
            && let Some(line) = &paragraph.line
            && let Some(space) = self.space(paragraph)
        {
            let state = self.state.clone();
            let inside = point(position.x, position.y - paragraph.top);
            if let Some(offset) = blocks::offset_at(paragraph.owner, line, &mut state.borrow_mut(), &space, inside) {
                return offset;
            }
        }
        let Some(shaped) = &paragraph.shaped else {
            return paragraph.start;
        };
        // Keep the point on the paragraph: below it, gpui reports the start of the paragraph.
        let y = (position.y - paragraph.top).clamp(px(0.), (paragraph.text_height() - px(1.)).max(px(0.)));
        let x = position.x - paragraph.inset;
        let local = self.index_at(paragraph, shaped, point(x, y));
        let len = shaped.display.text().len();
        // Hidden syntax collapses to its start: a click on the first glyph of an
        // element lands at the element's left edge, which reveals its marks.
        paragraph.start + shaped.display.to_source(local.min(len))
    }

    /// The highlight rectangles for `range`, in pixels from `origin` (already scrolled).
    pub fn selection_rects(&self, range: Range<usize>, origin: Point<Pixels>) -> Vec<Bounds<Pixels>> {
        let mut rects = Vec::new();
        if range.start >= range.end {
            return rects;
        }
        for paragraph in &self.paragraphs {
            if paragraph.end <= range.start || paragraph.start >= range.end {
                continue;
            }
            if let Some(own) = paragraph.own
                && own.instead
                && let Some(line) = &paragraph.line
                && let Some(space) = self.space(paragraph)
            {
                let state = self.state.clone();
                let state = &mut state.borrow_mut();
                if let Some(asked) = blocks::rects(paragraph.owner, line, state, &space, &range) {
                    let top = origin.y + paragraph.top;
                    rects.extend(
                        asked
                            .into_iter()
                            .map(|rect| Bounds::new(point(origin.x + rect.origin.x, top + rect.origin.y), rect.size)),
                    );
                    continue;
                }
            }
            let start = range.start.saturating_sub(paragraph.start);
            let end = range.end.saturating_sub(paragraph.start);
            rects.extend(self.paragraph_rects(paragraph, start, end, origin, range.end > paragraph.end, 0..usize::MAX));
        }
        rects
    }

    /// The rectangles `start..end` of one paragraph covers, one per wrapped line,
    /// in pixels from `origin`. The offsets are relative to the paragraph, and
    /// `to_line_end` extends the last one to the end of its line, for a selection
    /// running past the paragraph.
    fn paragraph_rects(
        &self,
        paragraph: &Paragraph,
        start: usize,
        end: usize,
        origin: Point<Pixels>,
        to_line_end: bool,
        rows: Range<usize>,
    ) -> Vec<Bounds<Pixels>> {
        let mut rects = Vec::new();
        let source_len = paragraph.text_end - paragraph.start;
        let top = origin.y + paragraph.top;
        let left_edge = origin.x + paragraph.inset;
        // A blank line shows the caret column when the range covers it.
        if source_len == 0 {
            rects.push(Bounds::new(point(left_edge, top), size(px(4.), paragraph.line_height)));
            return rects;
        }
        let Some(shaped) = &paragraph.shaped else {
            return rects;
        };
        let (start, end) = (start.min(source_len), end.min(source_len));
        // `start` and `end` are offsets of the source line; the rectangles are
        // measured on the text drawn for it.
        let (start, end) = (shaped.display.to_display(start), shaped.display.to_display(end));
        if start >= end {
            return rects;
        }
        let boundaries = &shaped.boundaries;
        // Every pair of neighbours is one wrapped line; only the rows asked for
        // are measured, which is the visible ones when a frame paints.
        let last = boundaries.len().saturating_sub(1);
        for index in rows.start.min(last)..rows.end.min(last) {
            let (Some(begin), Some(finish)) = (boundaries.get(index), boundaries.get(index + 1)) else {
                continue;
            };
            let (begin, finish) = (*begin, *finish);
            if end <= begin || start >= finish {
                continue;
            }
            let line_height = paragraph.line_height;
            let row_top = top + line_height * index as f32;
            let available = (self.width - paragraph.inset - paragraph.right).max(px(0.));
            let shift = self.align_shift(paragraph, shaped, index);
            // A row drawn in the order it is written covers one rectangle; a row
            // of two scripts covers one for each run of one direction.
            if !shaped.carets.is_left_to_right() {
                let before = rects.len();
                for (left, right) in shaped.carets.rects(index, start.max(begin), end.min(finish)) {
                    rects.push(Bounds::new(
                        point(left_edge + shift + left, row_top),
                        size((right - left).max(px(1.)), line_height),
                    ));
                }
                if to_line_end
                    && index + 1 == last
                    && rects.len() > before
                    && let Some(rect) = rects.last_mut()
                {
                    let right = left_edge + available;
                    rect.size.width = (right - rect.origin.x).max(px(1.));
                }
                continue;
            }
            let left = if start <= begin { px(0.) } else { self.x_for(shaped, line_height, start) };
            let right = if end < finish {
                self.x_for(shaped, line_height, end)
            } else if index + 1 == last && to_line_end {
                available
            } else {
                self.x_for(shaped, line_height, finish)
            };
            rects.push(Bounds::new(
                point(left_edge + shift + left, row_top),
                size((right - left).max(px(1.)), line_height),
            ));
        }
        rects
    }

    /// [`paragraph_rects`] as it was before the boundaries were kept in the shaped
    /// line and only the visible rows were measured; kept to check it against.
    #[cfg(test)]
    fn paragraph_rects_reference(
        &self,
        paragraph: &Paragraph,
        start: usize,
        end: usize,
        origin: Point<Pixels>,
        to_line_end: bool,
    ) -> Vec<Bounds<Pixels>> {
        let mut rects = Vec::new();
        let source_len = paragraph.text_end - paragraph.start;
        let top = origin.y + paragraph.top;
        let left_edge = origin.x + paragraph.inset;
        if source_len == 0 {
            rects.push(Bounds::new(point(left_edge, top), size(px(4.), paragraph.line_height)));
            return rects;
        }
        let Some(shaped) = &paragraph.shaped else {
            return rects;
        };
        let (start, end) = (start.min(source_len), end.min(source_len));
        let (start, end) = (shaped.display.to_display(start), shaped.display.to_display(end));
        let len = shaped.display.text().len();
        if start >= end {
            return rects;
        }
        let boundaries = match &shaped.line {
            crate::html::TextLine::Plain(line) => wrap_boundaries(line, len),
            crate::html::TextLine::Mixed(line) => line.boundaries(len),
        };

        let last = boundaries.len() - 1;
        for (index, pair) in boundaries.windows(2).enumerate() {
            let &[begin, finish] = pair else {
                continue;
            };
            if end <= begin || start >= finish {
                continue;
            }
            let left = if start <= begin { px(0.) } else { self.x_for(shaped, paragraph.line_height, start) };
            let right = if end < finish {
                self.x_for(shaped, paragraph.line_height, end)
            } else if index + 1 == last && to_line_end {
                self.width - paragraph.inset - paragraph.right
            } else {
                self.x_for(shaped, paragraph.line_height, finish)
            };
            rects.push(Bounds::new(
                point(left_edge + left, top + paragraph.line_height * index as f32),
                size((right - left).max(px(1.)), paragraph.line_height),
            ));
        }
        rects
    }

    /// The rectangles a frame paints for the code, tags and highlights of the
    /// rows it shows; the background of a paragraph's text.
    #[cfg(test)]
    pub fn patch_rects(&self, origin: Point<Pixels>, viewport_height: Pixels) -> Vec<Bounds<Pixels>> {
        self.patch_rects_with(origin, viewport_height, false)
    }

    /// What [`patch_rects`] returns with the rects of today kept as they were:
    /// every row measured, then the rows off screen dropped. The two must agree.
    #[cfg(test)]
    pub fn patch_rects_reference(&self, origin: Point<Pixels>, viewport_height: Pixels) -> Vec<Bounds<Pixels>> {
        self.patch_rects_with(origin, viewport_height, true)
    }

    #[cfg(test)]
    fn patch_rects_with(&self, origin: Point<Pixels>, viewport_height: Pixels, every_row: bool) -> Vec<Bounds<Pixels>> {
        let from = origin.y;
        let to = origin.y + viewport_height;
        let mut rects = Vec::new();
        for paragraph in &self.paragraphs {
            let top = origin.y + paragraph.top;
            if top + paragraph.height < from || top > to || paragraph.shaped.is_none() {
                continue;
            }
            let rows = if every_row { 0..usize::MAX } else { visible_rows(paragraph, from, to) };
            for (range, patch) in &paragraph.patches {
                if !matches!(patch, Patch::Code | Patch::Tag | Patch::Highlight) {
                    continue;
                }
                if every_row {
                    let drawn = self.paragraph_rects_reference(paragraph, range.start, range.end, origin, false);
                    rects.extend(
                        drawn.into_iter().filter(|rect| rect.origin.y + rect.size.height > from && rect.origin.y < to),
                    );
                } else {
                    rects.extend(self.paragraph_rects(paragraph, range.start, range.end, origin, false, rows.clone()));
                }
            }
        }
        rects
    }

    /// Paints the shaped paragraphs from `origin` (already scrolled).
    pub fn paint_text(&self, origin: Point<Pixels>, viewport: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let Some(style) = &self.style else {
            return;
        };
        #[cfg(test)]
        let frame_start = std::time::Instant::now();
        let from = viewport.top();
        let to = viewport.bottom();
        let start = self.paragraphs.partition_point(|p| origin.y + p.top + p.height < from);
        let end = self.paragraphs.partition_point(|p| origin.y + p.top <= to);
        let Some(visible) = self.paragraphs.get(start..end).filter(|visible| !visible.is_empty()) else {
            return;
        };
        // Paint a code band as one rectangle even when its first or last line is clipped.
        timed!("bands", {
            let mut index = start;
            if visible.first().is_some_and(|p| p.band) {
                while let Some(previous) =
                    index.checked_sub(1).filter(|&i| self.paragraphs.get(i).is_some_and(|p| p.band && p.own.is_none()))
                {
                    index = previous;
                }
            }
            while index < end {
                if !self.paragraphs.get(index).is_some_and(|paragraph| paragraph.band) {
                    index += 1;
                    continue;
                }
                let first = index;
                while let Some(paragraph) = self.paragraphs.get(index).filter(|paragraph| paragraph.band) {
                    index += 1;
                    if paragraph.own.is_some() {
                        break;
                    }
                }
                let last = index.saturating_sub(1);
                let (Some(first), Some(last)) = (self.paragraphs.get(first), self.paragraphs.get(last)) else {
                    continue;
                };
                let top = origin.y + first.top;
                let below = last.own.filter(|own| !own.instead).map_or(px(0.), |own| own.height);
                let height = last.top + last.height - first.top - below;
                if top + height >= from && top <= to {
                    let band = Bounds::new(point(origin.x, top), size(self.width, height));
                    let mut quad = fill(band, style.surface).corner_radii(RADIUS_S);
                    // A theme file may frame a code block; by default it has none.
                    let border = style.markdown.code_block_border;
                    if border.a > 0. {
                        quad = quad.border_widths(px(1.)).border_color(border);
                    }
                    window.paint_quad(quad);
                }
            }
        });

        for paragraph in visible {
            if paragraph.height == px(0.) || paragraph.host_view {
                continue;
            }
            let top = origin.y + paragraph.top;
            // The block of the line paints of its own twice: under its text, and
            // over it. A line it draws instead of its text has no text to paint.
            let bounds = Bounds::new(point(origin.x, top), size(self.width, paragraph.height));
            // The box a CSS snippet asks for, under the text of the line.
            if let Some(look) = paragraph.look.as_ref().filter(|look| look.has_box() && !look.hidden) {
                snippet::paint(look, bounds, window);
            }
            let own = paragraph.own.map(|own| {
                Bounds::new(point(origin.x, top + paragraph.height - own.height), size(self.width, own.height))
            });
            if let Some(line) = &paragraph.line {
                let state = self.state.clone();
                let painted = &mut blocks::Painted { bounds, own, style, window, cx, mode: self.drawn_mode() };
                timed!(
                    "blocks",
                    blocks::paint(paragraph.owner, line, &mut state.borrow_mut(), blocks::Stage::Before, painted)
                );
                list::paint_dots(&paragraph.dots, paragraph.line_height, painted);
            }
            // A fence strip has no shaped text of its own. Its label would lie over what is drawn instead of the block.
            if paragraph.strip
                && !paragraph.own.is_some_and(|own| own.instead)
                && let Some(label) = &paragraph.label
            {
                timed!("label", self.paint_label(label, point(origin.x, top), window, cx));
            }
            let rows = visible_rows(paragraph, from - origin.y, to - origin.y);
            if let Some(shaped) = &paragraph.shaped {
                timed!("patches", {
                    for (range, patch) in &paragraph.patches {
                        match patch {
                            // A rule is a line across the column, at the middle of its own.
                            Patch::Rule => {
                                let y = top + (paragraph.height - px(quote::BAR)) / 2.;
                                let rect = Bounds::new(point(origin.x, y), size(self.width, px(quote::BAR)));
                                window.paint_quad(fill(rect, style.markdown.hr));
                            }
                            Patch::Math => {
                                if let Some(span) = paragraph.formulas.iter().find(|span| span.range == *range)
                                    && let Some(bounds) = math::span_bounds(
                                        span,
                                        &shaped.line,
                                        &shaped.display,
                                        paragraph.line_height,
                                        point(origin.x + paragraph.inset, top),
                                    )
                                {
                                    span.picture.paint(bounds.origin, window);
                                }
                            }
                            Patch::Code | Patch::Tag | Patch::Highlight => {
                                let (colour, radius) = match patch {
                                    Patch::Tag => (style.accent.opacity(TAG_ALPHA), paragraph.line_height / 2.),
                                    Patch::Highlight => (style.highlight, RADIUS_S),
                                    _ => (style.surface, RADIUS_S),
                                };
                                for rect in timed!(
                                    "rects",
                                    self.paragraph_rects(
                                        paragraph,
                                        range.start,
                                        range.end,
                                        origin,
                                        false,
                                        rows.clone()
                                    )
                                ) {
                                    window.paint_quad(fill(rect, colour).corner_radii(radius));
                                }
                            }
                        }
                    }
                });
                let text = Bounds::new(
                    point(origin.x + paragraph.inset, top),
                    size((self.width - paragraph.inset - paragraph.right).max(px(0.)), paragraph.height),
                );
                let start = text.origin;
                let painted = timed!(
                    "text",
                    shaped.line.paint(start, paragraph.line_height, paragraph.align, Some(text), window, cx)
                );
                if let Err(error) = painted {
                    eprintln!("olivin-editor: cannot paint a paragraph: {error}");
                }
            }
            if let Some(line) = &paragraph.line {
                let state = self.state.clone();
                let painted = &mut blocks::Painted { bounds, own, style, window, cx, mode: self.drawn_mode() };
                timed!(
                    "blocks",
                    blocks::paint(paragraph.owner, line, &mut state.borrow_mut(), blocks::Stage::After, painted)
                );
            }
            if let Some(row) = &paragraph.math_row
                && let Some(own) = own
            {
                row.paint(own, style, window, cx);
            }
            self.paint_fold(paragraph, origin, window, cx);
            if let (Some(page), Some(own)) = (&paragraph.page, own) {
                page.paint(own, style, window, cx);
            }
            self.paint_details(paragraph, origin, window, cx);
        }
        #[cfg(test)]
        crate::timing::span("paint_text", &frame_start);
    }

    /// Paints the triangle of a `<details>`, in the gutter where a fold mark is.
    fn paint_details(&self, paragraph: &Paragraph, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let Some(details) = &paragraph.details else { return };
        let colors = theme(cx);
        let icon = if details.open.get() { IconName::ChevronDown } else { IconName::ChevronRight };
        let bounds = Bounds::new(
            point(
                origin.x + paragraph.inset - px(20.),
                origin.y + paragraph.top + (paragraph.line_height - px(14.)) / 2.,
            ),
            size(px(14.), px(14.)),
        );
        if let Err(error) =
            window.paint_svg(bounds, icon.path().into(), TransformationMatrix::unit(), colors.text_faint, cx)
        {
            eprintln!("olivin-editor: cannot paint the mark of a details: {error}");
        }
    }

    /// Paints the language of a fence at the right end of its strip.
    fn paint_label(&self, label: &str, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let Some(style) = &self.style else {
            return;
        };
        let text: SharedString = SharedString::new(label);
        let runs = [TextRun {
            len: text.len(),
            font: style.font.clone(),
            color: style.faint,
            background_color: None,
            underline: None,
            strikethrough: None,
        }];
        let lines = match window.text_system().shape_text(text, FONT_UI_SMALLER, &runs, None, None) {
            Ok(lines) => lines,
            Err(error) => {
                eprintln!("olivin-editor: cannot shape a label: {error}");
                return;
            }
        };
        let Some(line) = lines.into_iter().next() else {
            return;
        };
        let bounds = Bounds::new(origin, size((self.width - code::INSET).max(px(0.)), self.line_height));
        if let Err(error) = line.paint(origin, self.line_height, TextAlign::Right, Some(bounds), window, cx) {
            eprintln!("olivin-editor: cannot paint a label: {error}");
        }
    }

    /// Paints `text` where an empty single-line editor has nothing to show.
    pub fn paint_placeholder(&self, text: &str, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let Some(style) = &self.style else {
            return;
        };
        let text: SharedString = SharedString::new(text);
        let runs = [TextRun {
            len: text.len(),
            font: style.font.clone(),
            color: style.muted,
            background_color: None,
            underline: None,
            strikethrough: None,
        }];
        let lines = match window.text_system().shape_text(text, self.font_size, &runs, None, None) {
            Ok(lines) => lines,
            Err(error) => {
                eprintln!("olivin-editor: cannot shape a placeholder: {error}");
                return;
            }
        };
        let Some(line) = lines.into_iter().next() else {
            return;
        };
        if let Err(error) = line.paint(origin, self.line_height, TextAlign::Left, None, window, cx) {
            eprintln!("olivin-editor: cannot paint a placeholder: {error}");
        }
    }

    /// Paints a suggested suffix at `at`, in the muted colour, over the text
    /// that follows the caret: see `crate::completion` for what it leaves out.
    pub fn paint_completion(&self, text: &str, at: Point<Pixels>, height: Pixels, window: &mut Window, cx: &mut App) {
        let Some(style) = &self.style else {
            return;
        };
        let text = text.split('\n').next().unwrap_or_default();
        if text.is_empty() {
            return;
        }
        let text: SharedString = SharedString::new(text);
        let runs = [TextRun {
            len: text.len(),
            font: style.font.clone(),
            color: style.muted,
            background_color: None,
            underline: None,
            strikethrough: None,
        }];
        let lines = match window.text_system().shape_text(text, self.font_size, &runs, None, None) {
            Ok(lines) => lines,
            Err(error) => {
                eprintln!("olivin-editor: cannot shape a completion: {error}");
                return;
            }
        };
        let Some(line) = lines.into_iter().next() else {
            return;
        };
        if let Err(error) = line.paint(at, height, TextAlign::Left, None, window, cx) {
            eprintln!("olivin-editor: cannot paint a completion: {error}");
        }
    }

    pub fn line_height(&self) -> Pixels {
        self.line_height
    }

    /// The line height of the paragraph at `offset`: a heading's line is not a body line.
    pub fn line_height_at(&self, offset: usize) -> Pixels {
        self.paragraph_at(offset).map_or(self.line_height, |paragraph| paragraph.line_height)
    }

    /// The target one line `direction` (-1 up, 1 down) from `offset`.
    /// `None` when the move leaves the paragraph and there is
    /// no other: off the first line of the note, or off the last.
    pub(crate) fn line_target(&self, offset: usize, direction: f32) -> Option<LineTarget> {
        let index = self.paragraphs.iter().position(|paragraph| offset <= paragraph.end)?;
        let paragraph = self.paragraphs.get(index)?;
        let caret = self.caret(offset).y;
        // A shaped line height is rounded, so a line is `caret` tall only about:
        // half of it decides whether there is another line in the paragraph.
        let half = paragraph.line_height * 0.5;
        if direction < 0. {
            if caret > paragraph.top + paragraph.room.0 + half {
                return Some(LineTarget::Y(caret - paragraph.line_height));
            }
            // The line above is the last line of the paragraph before.
            let previous =
                self.paragraphs.get(..index)?.iter().rev().find(|p| !p.hidden_math() || p.height > px(0.))?;
            if previous.hidden_math() {
                return Some(LineTarget::Y(previous.top));
            }
            if previous.owner == blocks::Owner::Code && previous.own.is_some_and(|own| own.instead) {
                return Some(LineTarget::Offset(previous.start));
            }
            let bottom = previous.top + previous.text_height() - previous.room.1;
            return Some(LineTarget::Y((bottom - previous.line_height).max(px(0.))));
        }
        if caret + paragraph.line_height < paragraph.top + paragraph.text_height() - paragraph.room.1 - half {
            return Some(LineTarget::Y(caret + paragraph.line_height));
        }
        let next =
            self.paragraphs.get(index.checked_add(1)?..)?.iter().find(|p| !p.hidden_math() || p.height > px(0.))?;
        if !next.hidden_math() && next.owner == blocks::Owner::Code && next.own.is_some_and(|own| own.instead) {
            return Some(LineTarget::Offset(next.start));
        }
        Some(LineTarget::Y(next.top + next.room.0))
    }

    pub(crate) fn vertical_index(&self, position: Point<Pixels>, direction: f32) -> usize {
        let index = self.paragraphs.partition_point(|p| p.top + p.height <= position.y);
        if let Some(paragraph) = self.paragraphs.get(index)
            && let Some(row) = &paragraph.math_row
            && row.hidden()
        {
            return if direction < 0. { row.last_line } else { row.first_line };
        }
        self.index_for_point(position)
    }

    /// Whether the document is a one-line input field.
    pub fn single_line(&self) -> bool {
        self.single_line
    }

    /// Whether the lines are drawn unwrapped, from `:set nowrap`.
    pub fn nowrap(&self) -> bool {
        self.style.as_ref().is_some_and(|style| style.nowrap)
    }

    /// The colour body text is drawn with.
    #[cfg(test)]
    pub fn text_colour(&self) -> Option<Hsla> {
        self.style.as_ref().map(|style| style.color)
    }

    /// The font size of body text.
    #[cfg(test)]
    pub fn font_size(&self) -> Pixels {
        self.font_size
    }

    /// The height of every paragraph, in order.
    #[cfg(test)]
    pub fn paragraph_heights(&self) -> Vec<Pixels> {
        self.paragraphs.iter().map(|paragraph| paragraph.height).collect()
    }

    /// The text drawn for the paragraph at `index`, as last shaped.
    #[cfg(test)]
    pub fn paragraph_text(&self, index: usize) -> Option<&str> {
        let paragraph = self.paragraphs.get(index)?;
        Some(paragraph.shaped.as_ref()?.display.text())
    }

    #[cfg(test)]
    pub fn math_block_bounds(&self, index: usize) -> Option<Bounds<Pixels>> {
        let paragraph = self.paragraphs.get(index)?;
        let own = paragraph.own?;
        paragraph.math_row.as_ref()?.bounds(Bounds::new(
            point(px(0.), paragraph.top + paragraph.height - own.height),
            size(self.width, own.height),
        ))
    }

    #[cfg(test)]
    pub fn math_span_bounds(&self, index: usize) -> Option<Bounds<Pixels>> {
        let paragraph = self.paragraphs.get(index)?;
        let shaped = paragraph.shaped.as_ref()?;
        math::span_bounds(
            paragraph.formulas.first()?,
            &shaped.line,
            &shaped.display,
            paragraph.line_height,
            point(paragraph.inset, paragraph.top),
        )
    }

    #[cfg(test)]
    pub fn math_error(&self, index: usize) -> Option<&str> {
        self.paragraphs.get(index)?.math_row.as_ref()?.error()
    }

    #[cfg(test)]
    pub fn math_error_font_size(&self, index: usize, window: &Window) -> Option<Pixels> {
        let row = self.paragraphs.get(index)?.math_row.as_ref()?;
        let line = row.error_line(self.style.as_ref()?, window.text_system())?;
        Some(line.unwrapped_layout.font_size)
    }

    pub(crate) fn text_family(&self) -> Option<SharedString> {
        self.style.as_ref().map(|style| style.font.family.clone())
    }

    /// How many paragraphs keep a shape between frames.
    #[cfg(test)]
    pub fn shaped_paragraphs(&self) -> usize {
        self.paragraphs.iter().filter(|paragraph| paragraph.shaped.is_some()).count()
    }

    /// The colours of the runs the paragraph at `index` was shaped with, if it
    /// still has a shape.
    #[cfg(test)]
    pub fn run_colours(&self, index: usize) -> Option<&[Hsla]> {
        self.paragraphs.get(index)?.shaped.as_ref().map(|shaped| shaped.colours.as_slice())
    }

    #[cfg(test)]
    pub(crate) fn run_families(&self, index: usize) -> Option<&[SharedString]> {
        self.paragraphs.get(index)?.shaped.as_ref().map(|shaped| shaped.families.as_slice())
    }

    #[cfg(test)]
    pub(crate) fn html_font_sizes(&self, index: usize) -> Option<Vec<Pixels>> {
        Some(self.paragraphs.get(index)?.shaped.as_ref()?.line.font_sizes())
    }

    #[cfg(test)]
    pub(crate) fn html_page(&self, index: usize) -> Option<Rc<crate::html::Page>> {
        self.paragraphs.get(index)?.page.clone()
    }

    #[cfg(test)]
    pub(crate) fn html_patches(&self, index: usize) -> &[(Range<usize>, Patch)] {
        self.paragraphs.get(index).map_or(&[], |paragraph| paragraph.patches.as_slice())
    }

    /// Whether the CSS snippets of the vault put a box around the paragraph at
    /// `index`, a background or a border.
    #[cfg(test)]
    pub fn line_boxed(&self, index: usize) -> bool {
        self.paragraphs
            .get(index)
            .and_then(|paragraph| paragraph.look.as_ref())
            .is_some_and(|look| look.has_box() && !look.hidden)
    }

    /// The font size the paragraph at `index` was shaped with.
    #[cfg(test)]
    pub fn shaped_font_size(&self, index: usize) -> Option<Pixels> {
        self.paragraphs.get(index)?.shaped.as_ref().map(|shaped| shaped.font_size)
    }

    /// The font size the paragraph at `index` is drawn at now.
    #[cfg(test)]
    pub fn paragraph_font_size(&self, index: usize) -> Option<Pixels> {
        self.paragraphs.get(index).map(|paragraph| paragraph.font_size)
    }

    /// Whether the paragraph at `index` draws the triangle of a `<details>`, and
    /// whether the details is open.
    #[cfg(test)]
    pub fn paragraph_details(&self, index: usize) -> Option<bool> {
        self.paragraphs.get(index).and_then(|paragraph| paragraph.details.as_ref()).map(|details| details.open.get())
    }

    /// Where the lines of the paragraph at `index` stand.
    #[cfg(test)]
    pub fn paragraph_align(&self, index: usize) -> Option<TextAlign> {
        self.paragraphs.get(index).map(|paragraph| paragraph.align)
    }

    /// The faces of the paragraph at `index`, relative to its start.
    #[cfg(test)]
    pub fn faces(&self, index: usize) -> &[(Range<usize>, Face)] {
        self.paragraphs.get(index).map_or(&[], |paragraph| paragraph.faces.as_slice())
    }

    /// How many quote bars stand beside the paragraph at `index`.
    #[cfg(test)]
    pub fn bars(&self, index: usize) -> usize {
        self.paragraphs.get(index).map_or(0, |paragraph| paragraph.bars)
    }

    /// How far the text of the paragraph at `index` is pushed in.
    #[cfg(test)]
    pub fn inset(&self, index: usize) -> Pixels {
        self.paragraphs.get(index).map_or(px(0.), |paragraph| paragraph.inset)
    }

    pub fn right(&self, index: usize) -> Pixels {
        self.paragraphs.get(index).map_or(px(0.), |paragraph| paragraph.right)
    }

    pub fn height(&self) -> Pixels {
        self.height
    }

    fn paragraph_at(&self, offset: usize) -> Option<&Paragraph> {
        let index = self.paragraphs.partition_point(|paragraph| paragraph.end < offset);
        self.paragraphs.get(index).or(self.paragraphs.last())
    }

    fn x_for(&self, shaped: &Shaped, line_height: Pixels, index: usize) -> Pixels {
        shaped.line.position_for_index(index, line_height).map_or(px(0.), |position| position.x)
    }

    /// How far a row of `paragraph` is pushed right to stand where its alignment
    /// asks, the way the text is painted.
    fn align_shift(&self, paragraph: &Paragraph, shaped: &Shaped, row: usize) -> Pixels {
        let available = (self.width - paragraph.inset - paragraph.right).max(px(0.));
        let width = shaped.carets.row_width(row);
        match paragraph.align {
            TextAlign::Left => px(0.),
            TextAlign::Center => ((available - width) / 2.).max(px(0.)),
            TextAlign::Right => (available - width).max(px(0.)),
        }
    }

    /// The offset one column right (or left) of `offset` on the row it is drawn
    /// on, as the eye finds it: `None` when the text system's own step across
    /// the bytes is the step across the screen.
    pub(crate) fn visual_neighbour(&self, offset: usize, right: bool) -> Option<usize> {
        let paragraph = self.paragraph_at(offset)?;
        let shaped = paragraph.shaped.as_ref()?;
        if shaped.carets.is_left_to_right() {
            return None;
        }
        let local = offset.clamp(paragraph.start, paragraph.text_end) - paragraph.start;
        let local = shaped.display.to_display(local);
        let row = shaped.carets.row_of(local);
        // No column that way: the caret stays where it is, at the edge of the row.
        let Some(to) = shaped.carets.neighbour(row, local, right) else {
            return Some(offset);
        };
        Some(paragraph.start + shaped.display.to_source(to))
    }

    /// Where the caret in front of `index` of the drawn text of `paragraph`
    /// stands, from the left of the text.
    fn caret_column(&self, paragraph: &Paragraph, shaped: &Shaped, index: usize) -> Pixels {
        let line_height = paragraph.line_height;
        if matches!(paragraph.align, TextAlign::Left) && shaped.carets.is_left_to_right() {
            return self.x_for(shaped, line_height, index);
        }
        let row = shaped.carets.row_of(index);
        let shift = self.align_shift(paragraph, shaped, row);
        if shaped.carets.is_left_to_right() {
            shift + self.x_for(shaped, line_height, index)
        } else {
            shift + shaped.carets.x(index).unwrap_or(px(0.))
        }
    }

    /// The index of the drawn text of `paragraph` closest to `position`, which
    /// is relative to its text.
    fn index_at(&self, paragraph: &Paragraph, shaped: &Shaped, position: Point<Pixels>) -> usize {
        let line_height = paragraph.line_height;
        let rows = shaped.carets.rows().max(1);
        let row = ((position.y / line_height).max(0.) as usize).min(rows - 1);
        // A row that stands away from the left has moved the text under the point.
        let x = position.x - self.align_shift(paragraph, shaped, row);
        if shaped.carets.is_left_to_right() {
            return shaped.closest_index(point(x, position.y), line_height);
        }
        shaped.carets.index(row, x)
    }
}

/// Rebuilds the paragraphs of `text`, keeping the shaped lines of the
/// paragraphs that did not change. `survivors` is sorted by paragraph index, and
/// paragraphs left out of it (the ones off screen, which keep no shape) are
/// skipped, so a survivor is found by its index and not by its place.
fn rebuild(
    paragraphs: &mut Vec<Paragraph>,
    pass: &Pass<'_>,
    text: &str,
    survivors: &[(usize, Rc<Shaped>)],
    hidden: &[Range<usize>],
    state: &mut blocks::State,
) {
    let lines = paragraphs.len();
    let kept =
        |index: usize| survivors.binary_search_by_key(&index, |(at, _)| *at).ok().and_then(|at| survivors.get(at));
    // The paragraphs are reused, not dropped: a note is rebuilt on every keystroke.
    paragraphs.clear();
    state.code.begin();
    state.diagram.begin();
    fold::each_visible_line(pass.syntax, text, hidden, |index, range| {
        if !pass.soft_breaks.is_empty()
            && let Some(previous) = paragraphs.last_mut()
            && previous.end + 1 == range.start
            && pass.soft_breaks.binary_search_by_key(&range.start, |range| range.end).is_ok()
            && can_join(pass.syntax, previous.last_index)
            && can_join(pass.syntax, index)
        {
            previous.last_index = index;
            previous.end = range.end;
            previous.text_end = text_end(text, &range);
            previous.shaped = None;
            return;
        }
        let paragraph = paragraph(pass, text, index, range, kept(index));
        if !pass.single_line
            && let Some(line) = paragraph.line.as_ref().filter(|line| line.kind == LineKind::Fence)
        {
            state.code.fence(pass.syntax, text, index, line);
            if blocks::code::offers_diagram(line) {
                state.diagram.fence(pass.syntax, text, index, line);
            }
        }
        paragraphs.push(paragraph);
    });
    for paragraph in paragraphs.iter_mut().filter(|p| p.last_index > p.index) {
        let source = text.get(paragraph.start..paragraph.text_end).unwrap_or_default();
        paragraph.shaped =
            kept(paragraph.index).and_then(|(_, shaped)| (shaped.display.line() == source).then(|| shaped.clone()));
        paragraph.height = paragraph.shaped.as_ref().map_or_else(
            || estimated_height(source, paragraph.font_size, paragraph.line_height, pass),
            |shaped| shaped.line.size(paragraph.line_height).height,
        );
    }
    state.code.end(hidden);
    state.diagram.end(hidden);
    // Matching shaped lines by position only holds while no line was added or removed.
    if paragraphs.len() != lines {
        for paragraph in paragraphs.iter_mut() {
            paragraph.shaped = None;
        }
    }
}

/// One paragraph of `text`, with the look of the line at `index` of the syntax.
fn paragraph(
    pass: &Pass<'_>,
    text: &str,
    index: usize,
    range: Range<usize>,
    survivor: Option<&(usize, Rc<Shaped>)>,
) -> Paragraph {
    let start = range.start;
    let end = range.end;
    let text_end = text_end(text, &range);
    let line = text.get(start..text_end).unwrap_or_default();
    let syntax = if pass.heading_input { None } else { pass.syntax.lines.get(index) };
    let kind = syntax.map_or(LineKind::Text, |line| line.kind);
    let (font_size, line_height) =
        if pass.heading_input { (pass.font_size, pass.line_height) } else { blocks::metrics(kind, pass.font_size) };
    let (inset, bars) = match syntax {
        Some(line) if pass.live() => (blocks::live_inset(line), blocks::bars(line)),
        _ => (px(0.), 0),
    };
    // A heading keeps half a body line free above it.
    let above = match kind {
        LineKind::Heading(_) => pass.line_height * 0.5,
        _ => px(0.),
    };
    let known = survivor.and_then(|(_, shaped)| (shaped.display.line() == line).then(|| shaped.clone()));
    let height = match &known {
        Some(shaped) => shaped.line.size(line_height).height,
        None => estimated_height(line, font_size, line_height, pass),
    };
    Paragraph {
        index,
        last_index: index,
        start,
        end,
        text_end,
        font_size,
        line_height,
        inset,
        right: px(0.),
        bars,
        above,
        strip: false,
        band: blocks::band(kind),
        unwrapped: blocks::unwrapped(kind),
        dots: Vec::new(),
        faces: Vec::new(),
        patches: Vec::new(),
        label: None,
        top: px(0.),
        height,
        owner: syntax.map_or(blocks::Owner::Nothing, |line| blocks::owner_of(pass.syntax, line)),
        line: syntax.cloned(),
        own: None,
        room: (px(0.), px(0.)),
        host_view: false,
        math_row: None,
        formulas: Vec::new(),
        shaped: known,
        align: TextAlign::Left,
        details: None,
        page: None,
        look: None,
    }
}

fn text_end(text: &str, range: &Range<usize>) -> usize {
    match text.get(range.clone()) {
        Some(line) if line.ends_with('\r') => range.end - 1,
        _ => range.end,
    }
}

fn can_join(syntax: &Syntax, index: usize) -> bool {
    syntax.lines.get(index).is_some_and(|line| {
        line.kind == LineKind::Text
            && blocks::owner_of(syntax, line) != blocks::Owner::Embed
            && !line
                .prefix
                .iter()
                .any(|prefix| matches!(prefix, Prefix::Quote { callout: Some(callout), .. } if callout.title))
    })
}

fn append_continuation(text: &str, after: usize, line: &Line, drawn: &mut Drawn, mut next: Drawn) {
    let trailing = text.get(..after).unwrap_or_default();
    let start = trailing.trim_end_matches([' ', '\t']).len();
    let prefix = blocks::content_start(line);
    let rest = text.get(prefix..line.range.end).unwrap_or_default();
    let end = prefix + rest.len() - rest.trim_start_matches([' ', '\t']).len();
    // If the previous source row ends with `<br>`, keep that break but do not
    // draw a leading space on the new row. The range still maps back to source.
    let hard = drawn.breaks.last().is_some_and(|range| range.end == start);
    drawn.pieces.push(Piece { range: start..end, shown: (!hard).then(|| " ".to_owned()) });
    next.pieces.retain(|piece| piece.range.end > end);
    drawn.pieces.append(&mut next.pieces);
    drawn.faces.append(&mut next.faces);
    drawn.patches.append(&mut next.patches);
    drawn.breaks.append(&mut next.breaks);
}

fn anchored_scroll(paragraphs: &[Paragraph], anchor: Option<(usize, Pixels)>) -> Option<Pixels> {
    let (offset, delta) = anchor?;
    let paragraph = paragraphs.get(paragraphs.partition_point(|paragraph| paragraph.end < offset))?;
    Some(paragraph.row_y_for_offset(offset) + delta)
}

/// The height of a paragraph never shaped, from its character count.
fn estimated_height(line: &str, font_size: Pixels, line_height: Pixels, pass: &Pass<'_>) -> Pixels {
    if pass.single_line {
        return line_height;
    }
    let width = f32::from(pass.width).max(1.);
    let char_width = f32::from(font_size) * CHAR_WIDTH_RATIO;
    // A line that cannot wrap is one line; only a longer one is counted.
    let fits = line.len() as f32 * char_width <= width;
    let lines = if fits { 1. } else { (line.len() as f32 * char_width / width).ceil().max(1.) };
    px(lines * f32::from(line_height))
}

/// What a paragraph holds besides the text drawn: its pictures, and where a row
/// of it starts whatever the width.
#[derive(Clone, Copy)]
struct Content<'a> {
    formulas: &'a [SpanPicture],
    breaks: &'a [usize],
    /// The family the whole line is drawn in, when a snippet names one.
    family: Option<&'a str>,
    /// Whether the line is drawn in the family of code, or in the family asked for.
    family_of_code: bool,
}

/// Shapes one paragraph: the faces of its source, mapped onto the text drawn,
/// at `width`.
fn shape(
    pass: &Pass<'_>,
    display: Display,
    faces: &[(Range<usize>, Face)],
    font_size: Pixels,
    wrap_width: Option<Pixels>,
    content: Content<'_>,
    text_system: &WindowTextSystem,
) -> Option<Shaped> {
    let Content { formulas, breaks, family, family_of_code } = content;
    let text: SharedString = SharedString::new(display.text());
    let drawn: Vec<(Range<usize>, Face)> =
        faces.iter().filter_map(|(range, face)| Some((display.range(range.clone())?, *face))).collect();
    let faces_of_runs = timed!("runs", inline::runs(&drawn, text.len()));
    let runs: Vec<TextRun> = faces_of_runs
        .iter()
        .map(|(range, face)| {
            let mut run = inline::text_run(pass.style, range.len(), *face);
            // Code keeps the family of code unless a snippet names the family of
            // the line itself: a snippet cannot name the family of one span.
            if let Some(family) = family
                && (family_of_code || !face.mono)
            {
                run.font.family = SharedString::new(family);
            }
            run
        })
        .collect();
    let len = text.len();
    let objects: Vec<_> =
        formulas.iter().map(|span| (display.to_display(span.range.start), span.picture.width)).collect();
    let tabs = text.contains('\t');
    let (line, boundaries) = if tabs || !breaks.is_empty() || faces_of_runs.iter().any(|(_, face)| face.small) {
        let small: Vec<_> = faces_of_runs.iter().map(|(_, face)| face.small).collect();
        let shaping = crate::html::Shaping {
            runs: &runs,
            small: &small,
            objects: &objects,
            breaks,
            font_size,
            wrap: wrap_width,
            tab_width: tabs.then_some(pass.style.tab_width),
        };
        let line = crate::html::Mixed::new(&text, &shaping, text_system);
        let boundaries = line.boundaries(len);
        (crate::html::TextLine::Mixed(line), boundaries)
    } else {
        let initial_wrap = if formulas.is_empty() { wrap_width } else { None };
        let lines = match text_system.shape_text(text, font_size, &runs, initial_wrap, None) {
            Ok(lines) => lines,
            Err(error) => {
                eprintln!("olivin-editor: cannot shape a paragraph: {error}");
                return None;
            }
        };
        let mut line = lines.into_iter().next()?;
        if !objects.is_empty() {
            math::fit_objects(&mut line, display.text(), &objects, wrap_width);
        }
        let boundaries = wrap_boundaries(&line, len);
        (crate::html::TextLine::Plain(Box::new(line)), boundaries)
    };
    #[cfg(test)]
    let colours = runs.iter().map(|run| run.color).collect();
    #[cfg(test)]
    let families = runs.iter().map(|run| run.font.family.clone()).collect();
    let carets = line.carets(&boundaries);
    Some(Shaped {
        line,
        display,
        boundaries,
        carets,
        wrap_width,
        faces: faces.to_vec(),
        family: family.map(str::to_owned),
        object_widths: objects.into_iter().map(|(_, width)| width).collect(),
        font_size,
        #[cfg(test)]
        colours,
        #[cfg(test)]
        families,
    })
}

/// The width a paragraph wraps at, `None` when it is drawn unwrapped.
fn wrap_width(pass: &Pass<'_>, width: Pixels, unwrapped: bool) -> Option<Pixels> {
    (!pass.single_line && !pass.nowrap && !unwrapped && width > px(0.)).then_some(width)
}

/// Where the wrapped lines of `line` start in the `len` bytes drawn for it: the
/// boundaries the text system found, without a repeat and never past the end.
fn wrap_boundaries(line: &WrappedLine, len: usize) -> Vec<usize> {
    let mut boundaries = vec![0];
    let runs = line.runs();
    for boundary in line.wrap_boundaries() {
        let index = runs
            .get(boundary.run_ix)
            .and_then(|run| run.glyphs.get(boundary.glyph_ix))
            .map_or(len, |glyph| glyph.index.min(len));
        if boundaries.last().is_some_and(|last| index > *last) {
            boundaries.push(index);
        }
    }
    boundaries.push(len);
    boundaries
}

/// The wrapped lines of `paragraph` that the rows between `from` and `to` show.
fn visible_rows(paragraph: &Paragraph, from: Pixels, to: Pixels) -> Range<usize> {
    let line_height = f32::from(paragraph.line_height).max(1.);
    let first = (f32::from(from - paragraph.top) / line_height).floor().max(0.);
    let last = (f32::from(to - paragraph.top) / line_height).ceil().max(0.);
    first as usize..last as usize
}

/// The pieces of a drawn line, relative to the start of its paragraph.
fn pieces_of(drawn: &Drawn, base: usize) -> Vec<Piece> {
    drawn.pieces.iter().map(|piece| Piece { range: relative(&piece.range, base), shown: piece.shown.clone() }).collect()
}

/// Ranges of a drawn line, relative to the start of its paragraph.
fn ranges_of<T: Copy>(ranges: &[(Range<usize>, T)], base: usize) -> Vec<(Range<usize>, T)> {
    ranges.iter().map(|(range, value)| (relative(range, base), *value)).collect()
}

fn relative(range: &Range<usize>, base: usize) -> Range<usize> {
    range.start.saturating_sub(base)..range.end.saturating_sub(base)
}

fn top_up(paragraphs: &mut [Paragraph], mut top: Pixels) -> Pixels {
    for paragraph in paragraphs {
        top += paragraph.above;
        paragraph.top = top;
        top += paragraph.height;
    }
    top
}

/// The column a run of vertical moves keeps: the x of the first move of the
/// run, until the caret moves another way.
#[derive(Default)]
pub struct Column(Option<Pixels>);

impl Column {
    /// The x to aim for now that the caret is at `x`.
    pub fn x(&mut self, x: Pixels) -> Pixels {
        *self.0.get_or_insert(x)
    }

    /// The caret moved another way: the next vertical move starts a new run.
    pub fn reset(&mut self) {
        self.0 = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;

    #[gpui::test]
    fn the_language_is_painted_only_on_the_collapsed_fence(cx: &mut gpui::TestAppContext) {
        use crate::ui_tests::{move_caret, open, paint};
        let (view, cx) = open("before\n```rust\nlet a;\n```", cx);
        crate::timing::take();
        paint(&view, cx);
        assert!(crate::timing::count("label") > 0);
        move_caret(&view, cx, 16);
        crate::timing::take();
        paint(&view, cx);
        assert_eq!(crate::timing::count("label"), 0);
    }

    #[gpui::test]
    fn the_language_is_not_painted_over_a_diagram(cx: &mut gpui::TestAppContext) {
        use crate::ui_tests::{open, paint};
        let (view, cx) = open("before\n```mermaid\nflowchart LR\n  A --> B\n```\nafter", cx);
        paint(&view, cx);
        cx.run_until_parked();
        paint(&view, cx);
        let drawn = view.read_with(cx, |view, _| {
            let layout = view.layout.borrow();
            layout.paragraphs.iter().any(|paragraph| paragraph.strip && paragraph.own.is_some_and(|own| own.instead))
        });
        assert!(drawn, "the diagram stands in place of its fence");
        crate::timing::take();
        paint(&view, cx);
        assert_eq!(crate::timing::count("label"), 0);
    }

    #[gpui::test]
    fn ordinary_blocks_leave_geometry_and_right_clicks_to_the_text(cx: &mut gpui::TestAppContext) {
        let (view, cx) = crate::ui_tests::open("plain", cx);
        view.update(cx, |editor, _| {
            let layout = editor.layout.borrow();
            let space = blocks::Space {
                style: layout.style.as_ref().unwrap(),
                width: layout.width,
                font_size: layout.font_size(),
                line_height: layout.line_height(),
                mode: Mode::LivePreview,
                caret: blocks::Caret { cursor: 0, selection: None, extra: &[] },
            };
            let click = blocks::Click {
                point: Point::default(),
                bounds: Bounds::default(),
                own: None,
                button: MouseButton::Right,
                modifiers: Modifiers::default(),
                mode: space.mode,
                offset: 0,
            };
            let mut state = blocks::State::default();
            for source in ["plain", "- list", "> quote", "> [!success] title", "***", "```rs\ncode\n```", "![[note]]"] {
                let syntax = olivin_markdown::syntax(source);
                let line = &syntax.lines[0];
                let owner = blocks::owner_of(&syntax, line);
                assert!(blocks::typed(&syntax, source, &mut state, "x", 0..0, space.mode).is_none());
                assert_eq!(blocks::caret_at(owner, line, &mut state, &space, 0), None, "{source}");
                assert_eq!(blocks::offset_at(owner, line, &mut state, &space, click.point), None);
                assert_eq!(blocks::rects(owner, line, &mut state, &space, &line.range), None);
                assert_eq!(blocks::click(owner, line, &mut state, &click), blocks::Answer::Pass);
            }
        });
    }

    #[gpui::test]
    fn mixed_size_wraps_keep_their_hit_limits_and_visible_patch_geometry(cx: &mut gpui::TestAppContext) {
        let source = format!("intro\n\n`code` <small>{}</small> tail\n\n```\na\n```", "word ".repeat(90));
        let (view, cx) = crate::ui_tests::open(&source, cx);
        view.read_with(cx, |editor, _| {
            let layout = editor.layout.borrow();
            let paragraph = &layout.paragraphs[2];
            let line = &paragraph.shaped.as_ref().unwrap().line;
            let height = paragraph.line_height;
            assert!(matches!(line, crate::html::TextLine::Mixed(_)));
            assert!(paragraph.height > height);
            assert_eq!(line.position_for_index(usize::MAX, height), None);
            assert_eq!(line.object_baseline(usize::MAX, height), None);
            assert!(line.closest_index_for_position(point(px(900.), px(0.)), height).is_err());
            let origin = Point::default();
            assert!(layout.selection_rects(2..2, origin).is_empty());
            for p in &layout.paragraphs {
                let len = p.text_end - p.start;
                for (start, end) in [(0, len), (1, len.saturating_sub(1)), (0, 0)] {
                    assert_eq!(
                        layout.paragraph_rects(p, start, end, origin, true, 0..usize::MAX),
                        layout.paragraph_rects_reference(p, start, end, origin, true)
                    );
                }
            }
            let viewport = paragraph.top + height;
            let patches = layout.patch_rects(origin, viewport);
            assert!(!patches.is_empty());
            assert_eq!(patches, layout.patch_rects_reference(origin, viewport));
        });
    }

    #[gpui::test]
    fn a_block_caret_crosses_wraps_but_not_hard_breaks(cx: &mut gpui::TestAppContext) {
        let text = format!("{}\nnext", "body ".repeat(80));
        let (view, cx) = crate::ui_tests::open(&text, cx);
        view.update(cx, |editor, _| {
            let layout = editor.layout.borrow();
            let newline = text.find('\n').unwrap();
            let wrap = (0..newline).find(|&at| layout.caret(at).y < layout.caret(at + 1).y).unwrap();
            let (origin, width) = layout.block_caret(wrap, wrap + 1);
            assert_eq!(origin.y, layout.caret(wrap + 1).y);
            assert!(width > px(0.));
            assert_eq!(layout.block_caret(newline, newline + 1), (layout.caret(newline), px(8.)));
            assert!(!layout.blocks_extra_caret(point(px(0.), layout.height() + px(1.))));
            let from = layout.caret(0);
            let to = layout.caret(text.len());
            let mut backwards = layout.rectangle(to, from);
            backwards.reverse();
            assert_eq!(backwards.len(), layout.rectangle(from, to).len());
            assert!(backwards.len() > 2);
        });
    }

    #[test]
    fn an_unpainted_layout_leaves_regular_typing_and_clicks_to_the_editor() {
        let mut layout = Layout::default();
        assert!(layout.typed("> [!success] Title", "a", 14..14).is_none());
        assert_eq!(layout.click(Point::default(), MouseButton::Left, Modifiers::default()), blocks::Answer::Pass);
        assert!(layout.selection_rects(0..1, Point::default()).is_empty());
    }

    #[test]
    fn the_link_at_an_offset() {
        let layout = Layout::new();
        let text = "see [a](a.md) and [[b]]";
        assert_eq!(layout.link_at(text, 1), None);
        assert_eq!(layout.link_at(text, 5).map(|link| link.target), Some("a.md".to_string()));
        assert_eq!(layout.link_at(text, 20).map(|link| link.target), Some("b".to_string()));
        assert_eq!(layout.link_at(text, 24), None);
        assert_eq!(layout.url_at(text, 6), None, "an internal link opens no URL");

        let text = "see [t](https://e.org)";
        assert_eq!(layout.url_at(text, 6), Some("https://e.org".to_string()));
        assert_eq!(layout.url_at(text, 1), None);
    }

    #[test]
    fn the_column_is_centred_and_at_most_seven_hundred_wide() {
        // A wide window leaves the column at its maximum, with space beside it.
        assert_eq!(text_width(2000.), 700.);
        // A middling window keeps PADDING free on both sides.
        assert_eq!(text_width(500.), 436.);
        assert_eq!(text_width(500.) + 2. * PADDING, 500.);
        // A narrow window has no column width to give, and never a negative one.
        assert_eq!(text_width(64.), 0.);
        assert_eq!(text_width(40.), 0.);
        assert_eq!(text_width(0.), 0.);
    }

    #[test]
    fn a_heading_is_bigger_and_tighter_than_body_text() {
        let body = px(16.);
        let (size, line) = paragraph_metrics(None, body);
        assert_eq!((size, line), (px(16.), px(24.)), "body text is 16 at 1.5");

        for (index, scale) in HEADING_SCALE.iter().enumerate() {
            let level = index as u8 + 1;
            let (size, line) = paragraph_metrics(Some(level), body);
            assert_eq!(size, px(16. * scale), "the size of level {level}");
            assert_eq!(line, size * 1.2, "the line height of level {level}");
        }
        // Every level above the sixth is the size of the sixth.
        assert_eq!(paragraph_metrics(Some(7), body), paragraph_metrics(Some(6), body));
        // The body text the level 6 heading matches.
        assert_eq!(paragraph_metrics(Some(6), body).0, paragraph_metrics(None, body).0);
    }

    #[test]
    fn a_code_block_is_smaller_and_keeps_the_body_line_spacing() {
        let body = px(16.);
        let (size, line) = blocks::metrics(LineKind::Code, body);
        assert_eq!(size, px(14.), "at 0.875 of the body size");
        assert_eq!(line, px(21.));
        assert_eq!(blocks::metrics(LineKind::Text, body), (body, body * LINE_SPACING));
    }

    #[test]
    fn a_run_of_vertical_moves_keeps_its_column() {
        let mut column = Column::default();
        // Long line: the run starts here, at x = 200.
        assert!(column.x(px(200.)) == px(200.));
        // The next line is short, so the caret is clamped to x = 30; the goal stays.
        assert!(column.x(px(30.)) == px(200.));
        assert!(column.x(px(30.)) == px(200.));
        // Any other move of the caret starts a new run.
        column.reset();
        assert!(column.x(px(30.)) == px(30.));
    }
}
