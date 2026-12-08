//! Lazy paragraph layout for the editor.
//!
//! Only the paragraphs on screen are shaped; the rest keep an estimated height.
//! shortcut: paragraphs never shaped are estimated from their character count
//! and the font size, so the document height (and with it the end of the
//! scroll range) is approximate until they have been on screen.

use std::cmp::Reverse;

use std::ops::Range;

use gpui::{
    App, Bounds, Font, Hsla, Pixels, Point, SharedString, StrikethroughStyle, TextAlign, TextRun, UnderlineStyle,
    Window, WindowTextSystem, WrappedLine, fill, point, px, size,
};
use olivin_core::Link;
use olivin_markdown::{Style as MarkdownStyle, StyleRun};
use olivin_ui::RADIUS_S;

use crate::Mode;
use crate::buffer::Buffer;
use crate::display::{Display, Piece};

/// The widest the text column gets.
pub const MAX_TEXT_WIDTH: f32 = 700.0;
/// Space kept free between the window edge and the text column.
pub const PADDING: f32 = 32.0;

/// Rough advance of one character, as a fraction of the font size.
const CHAR_WIDTH_RATIO: f32 = 0.55;
/// Line height of body text, as a multiple of its size.
const LINE_SPACING: f32 = 1.5;
/// Line height of a heading, as a multiple of its size.
const HEADING_SPACING: f32 = 1.2;
/// The size of each heading level, as a multiple of the body size.
pub const HEADING_SCALE: [f32; 6] = [1.618, 1.462, 1.318, 1.188, 1.076, 1.0];
/// The alpha of a tag's background.
const TAG_ALPHA: f32 = 0.15;
/// The width of a quote's bar.
const QUOTE_BAR: f32 = 2.0;

/// The monospace family of the platform; an unknown one falls back to gpui's.
const MONOSPACE: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else if cfg!(target_os = "windows") {
    "Consolas"
} else {
    "DejaVu Sans Mono"
};

/// The width of the text column in a view `width` wide: centred, at most
/// `MAX_TEXT_WIDTH`, with `PADDING` free on both sides.
pub fn text_width(view_width: f32) -> f32 {
    (view_width - 2. * PADDING).clamp(0., MAX_TEXT_WIDTH)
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
pub struct Style {
    pub font: Font,
    pub size: Pixels,
    /// Body text.
    pub color: Hsla,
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
    /// A one-line input field: no wrapping, no Markdown styles.
    pub single_line: bool,
}

/// The part of the editor the text is laid out for.
pub struct Viewport {
    pub width: Pixels,
    pub height: Pixels,
}

#[derive(Clone)]
struct Shaped {
    line: WrappedLine,
    /// The text shaped, and the source it was drawn from.
    display: Display,
}

/// One source paragraph: the text between two `\n`s.
struct Paragraph {
    start: usize,
    /// Index of the `\n` that ends the paragraph, or the text length.
    end: usize,
    /// End of the visible text: `end` without a trailing `\r`.
    text_end: usize,
    /// Indices of the styles of this paragraph in `Layout::runs`.
    runs: Range<usize>,
    /// The size and line height of this paragraph: headings are not body text.
    font_size: Pixels,
    line_height: Pixels,
    /// Whether the paragraph is a quote, which gets a bar beside it.
    quote: bool,
    top: Pixels,
    height: Pixels,
    shaped: Option<Shaped>,
}

/// The laid out document. Paragraph tops and heights are in document pixels.
pub struct Layout {
    version: u64,
    width: Pixels,
    font_size: Pixels,
    line_height: Pixels,
    style: Option<Style>,
    /// The links of the note, parsed when its text last changed.
    links: Vec<Link>,
    /// The styles of the note, collected when its text last changed.
    runs: Vec<StyleRun>,
    single_line: bool,
    mode: Mode,
    paragraphs: Vec<Paragraph>,
    height: Pixels,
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
            links: Vec::new(),
            runs: Vec::new(),
            single_line: false,
            mode: Mode::default(),
            paragraphs: Vec::new(),
            height: px(0.),
        }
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
        let cursor = buffer.cursor();
        let selection = buffer.selection();
        let width = if viewport.width > px(0.) { viewport.width } else { px(MAX_TEXT_WIDTH) };
        // A switch of mode draws every line differently: none of the shaped ones is kept.
        let switched = self.style.is_none() || style.single_line != self.single_line || mode != self.mode;
        let rewrap = switched || width != self.width || style.size != self.font_size;

        // The paragraphs on screen keep their shaped lines when the text around
        // them did not change. Only a few are shaped, so this stays cheap.
        let mut survivors = Vec::new();
        if !rewrap {
            for (index, paragraph) in self.paragraphs.iter_mut().enumerate() {
                if let Some(shaped) = paragraph.shaped.take() {
                    let runs = self.runs.get(paragraph.runs.clone()).unwrap_or_default().to_vec();
                    survivors.push((index, paragraph.start, runs, shaped));
                }
            }
        }

        self.width = width;
        self.font_size = style.size;
        self.line_height = style.size * LINE_SPACING;
        self.style = Some(Style {
            font: style.font.clone(),
            size: style.size,
            color: style.color,
            muted: style.muted,
            faint: style.faint,
            accent: style.accent,
            accent_text: style.accent_text,
            surface: style.surface,
            single_line: style.single_line,
        });
        self.single_line = style.single_line;
        self.mode = mode;

        // The note is read again only when its text changed, or when a switch
        // between a note and an input field changed what is wanted.
        let stale = self.version != buffer.version();
        if stale {
            self.version = buffer.version();
        }
        if stale || switched {
            self.links.clear();
            self.runs.clear();
            if !self.single_line {
                let (note, runs) = olivin_markdown::parse_and_styles(buffer.text());
                self.links = note.links;
                self.runs = runs;
            }
        }
        if rewrap || stale {
            self.rebuild(buffer.text(), &survivors);
        }
        if !rewrap && !stale {
            self.top_up();
        }

        let from = scroll - self.line_height;
        let to = scroll + viewport.height + self.line_height;
        for index in 0..self.paragraphs.len() {
            let Some(paragraph) = self.paragraphs.get(index) else {
                continue;
            };
            let on_screen = paragraph.top + paragraph.height > from && paragraph.top < to;
            let at_cursor = cursor >= paragraph.start && cursor <= paragraph.end;
            if !on_screen && !at_cursor {
                continue;
            }
            let text = buffer.text().get(paragraph.start..paragraph.text_end).unwrap_or_default();
            let runs = self.runs.get(paragraph.runs.clone()).unwrap_or_default();
            let on_line = at_cursor
                || selection.as_ref().is_some_and(|range| range.start < paragraph.end && range.end > paragraph.start);
            // Source mode and a one-line field draw the line as it is.
            let pieces = match self.mode {
                Mode::LivePreview => hidden(text, paragraph.start, runs, cursor, selection.as_ref(), on_line),
                Mode::Source => Vec::new(),
            };
            // The lines that are drawn as they are kept their shape: a caret
            // move reshapes only the lines it reveals or hides syntax on.
            if paragraph.shaped.as_ref().is_some_and(|shaped| shaped.display.drawn_from(text, &pieces)) {
                continue;
            }
            let display = Display::new(text, pieces);
            let Some(shaped) = self.shape(display, runs, paragraph.start, paragraph.font_size, text_system) else {
                continue;
            };
            let height = shaped.line.size(paragraph.line_height).height;
            let Some(paragraph) = self.paragraphs.get_mut(index) else {
                continue;
            };
            paragraph.height = height;
            paragraph.shaped = Some(shaped);
        }
        self.top_up();

        scroll.clamp(px(0.), (self.height - viewport.height).max(px(0.)))
    }

    /// The link the caret at byte `offset` sits in, if any.
    pub fn link_at(&self, offset: usize) -> Option<&Link> {
        self.links.iter().find(|link| link.range.contains(&offset))
    }

    /// Where the caret for `offset` is, in document pixels.
    pub fn caret(&self, offset: usize) -> Point<Pixels> {
        let Some(paragraph) = self.paragraph_at(offset) else {
            return point(px(0.), px(0.));
        };
        let Some(shaped) = &paragraph.shaped else {
            return point(px(0.), paragraph.top);
        };
        let local = offset.clamp(paragraph.start, paragraph.text_end) - paragraph.start;
        // Positions are positions of the text drawn, which is not the source line.
        let local = shaped.display.to_display(local);
        shaped
            .line
            .position_for_index(local, paragraph.line_height)
            .map_or(point(px(0.), paragraph.top), |position| point(position.x, paragraph.top + position.y))
    }

    /// The text offset closest to `position`, in document pixels.
    pub fn index_for_point(&self, position: Point<Pixels>) -> usize {
        let paragraph = self
            .paragraphs
            .iter()
            .find(|paragraph| position.y < paragraph.top + paragraph.height)
            .or(self.paragraphs.last());
        let Some(paragraph) = paragraph else {
            return 0;
        };
        let Some(shaped) = &paragraph.shaped else {
            return paragraph.start;
        };
        // Keep the point on the paragraph: below it, gpui reports the start of the paragraph.
        let y = (position.y - paragraph.top).clamp(px(0.), (paragraph.height - px(1.)).max(px(0.)));
        let local = match shaped.line.closest_index_for_position(point(position.x, y), paragraph.line_height) {
            Ok(index) | Err(index) => index,
        };
        let len = shaped.display.text().len();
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
            let start = range.start.saturating_sub(paragraph.start);
            let end = range.end.saturating_sub(paragraph.start);
            rects.extend(self.paragraph_rects(paragraph, start, end, origin, range.end > paragraph.end));
        }
        rects
    }

    /// The rectangles `start..end` of one paragraph covers, one per wrapped line,
    /// in pixels from `origin`. `to_line_end` extends the last one to the end of
    /// its line, for a selection running past the paragraph.
    fn paragraph_rects(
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
        // A blank line shows the caret column when the range covers it.
        if source_len == 0 {
            rects.push(Bounds::new(point(origin.x, top), size(px(4.), paragraph.line_height)));
            return rects;
        }
        let Some(shaped) = &paragraph.shaped else {
            return rects;
        };
        let (start, end) = (start.min(source_len), end.min(source_len));
        // `start` and `end` are offsets of the source line; the rectangles are
        // measured on the text drawn for it.
        let (start, end) = (shaped.display.to_display(start), shaped.display.to_display(end));
        let len = shaped.display.text().len();
        if start >= end {
            return rects;
        }
        let mut boundaries = vec![0];
        let runs = shaped.line.runs();
        for boundary in shaped.line.wrap_boundaries() {
            let index = runs
                .get(boundary.run_ix)
                .and_then(|run| run.glyphs.get(boundary.glyph_ix))
                .map_or(len, |glyph| glyph.index.min(len));
            if boundaries.last().is_some_and(|last| index > *last) {
                boundaries.push(index);
            }
        }
        boundaries.push(len);

        let last = boundaries.len() - 1;
        for (index, pair) in boundaries.windows(2).enumerate() {
            // `windows(2)` never yields a shorter pair.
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
                self.width
            } else {
                self.x_for(shaped, paragraph.line_height, finish)
            };
            rects.push(Bounds::new(
                point(origin.x + left, top + paragraph.line_height * index as f32),
                size((right - left).max(px(1.)), paragraph.line_height),
            ));
        }
        rects
    }

    /// The backgrounds of a paragraph: code and tags, one rectangle per wrapped
    /// line with its colour and corner radius, in pixels from `origin`.
    fn backgrounds(&self, paragraph: &Paragraph, origin: Point<Pixels>) -> Vec<(Bounds<Pixels>, Hsla, Pixels)> {
        let Some(style) = &self.style else {
            return Vec::new();
        };
        let runs = self.runs.get(paragraph.runs.clone()).unwrap_or_default();
        let mut backgrounds = Vec::new();
        for (range, markdown) in spans(paragraph.start, paragraph.text_end - paragraph.start, runs) {
            let (colour, radius) = match markdown {
                Some(MarkdownStyle::Code | MarkdownStyle::CodeBlock) => (style.surface, RADIUS_S),
                Some(MarkdownStyle::Tag) => (style.accent.opacity(TAG_ALPHA), paragraph.line_height / 2.),
                _ => continue,
            };
            for rect in self.paragraph_rects(paragraph, range.start, range.end, origin, false) {
                backgrounds.push((rect, colour, radius));
            }
        }
        backgrounds
    }

    /// Paints the shaped paragraphs from `origin` (already scrolled).
    pub fn paint_text(&self, origin: Point<Pixels>, viewport_height: Pixels, window: &mut Window, cx: &mut App) {
        let accent = self.style.as_ref().map(|style| style.accent);
        for paragraph in &self.paragraphs {
            let Some(shaped) = &paragraph.shaped else {
                continue;
            };
            let top = origin.y + paragraph.top;
            if top + paragraph.height < origin.y || top > origin.y + viewport_height {
                continue;
            }
            let start = point(origin.x, top);
            // The quote bar sits on the left edge of the column.
            if paragraph.quote
                && let Some(accent) = accent
            {
                window.paint_quad(fill(Bounds::new(start, size(px(QUOTE_BAR), paragraph.height)), accent));
            }
            for (rect, colour, radius) in self.backgrounds(paragraph, origin) {
                window.paint_quad(fill(rect, colour).corner_radii(radius));
            }
            let bounds = Bounds::new(start, size(self.width, paragraph.height));
            let painted = shaped.line.paint(start, paragraph.line_height, TextAlign::Left, Some(bounds), window, cx);
            if let Err(error) = painted {
                eprintln!("olivin-editor: cannot paint a paragraph: {error}");
            }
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

    pub fn line_height(&self) -> Pixels {
        self.line_height
    }

    /// The line height of the paragraph at `offset`: a heading's line is not a body line.
    pub fn line_height_at(&self, offset: usize) -> Pixels {
        self.paragraph_at(offset).map_or(self.line_height, |paragraph| paragraph.line_height)
    }

    /// The top of the line `direction` (-1 up, 1 down) from `offset`, in
    /// document pixels. `None` when the move leaves the paragraph and there is
    /// no other: off the first line of the note, or off the last.
    pub fn line_target(&self, offset: usize, direction: f32) -> Option<Pixels> {
        let index = self.paragraphs.iter().position(|paragraph| offset <= paragraph.end)?;
        let paragraph = self.paragraphs.get(index)?;
        let caret = self.caret(offset).y;
        // A shaped line height is rounded, so a line is `caret` tall only about:
        // half of it decides whether there is another line in the paragraph.
        let half = paragraph.line_height * 0.5;
        if direction < 0. {
            if caret > paragraph.top + half {
                return Some(caret - paragraph.line_height);
            }
            // The line above is the last line of the paragraph before.
            let previous = self.paragraphs.get(index.checked_sub(1)?)?;
            return Some((previous.top + previous.height - previous.line_height).max(px(0.)));
        }
        if caret + paragraph.line_height < paragraph.top + paragraph.height - half {
            return Some(caret + paragraph.line_height);
        }
        Some(self.paragraphs.get(index.checked_add(1)?)?.top)
    }

    /// Whether the document is a one-line input field.
    pub fn single_line(&self) -> bool {
        self.single_line
    }

    /// The styles of the note, as last read from its text.
    #[cfg(test)]
    pub fn styles(&self) -> &[StyleRun] {
        &self.runs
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

    pub fn height(&self) -> Pixels {
        self.height
    }

    fn paragraph_at(&self, offset: usize) -> Option<&Paragraph> {
        self.paragraphs.iter().find(|paragraph| offset <= paragraph.end).or(self.paragraphs.last())
    }

    fn x_for(&self, shaped: &Shaped, line_height: Pixels, index: usize) -> Pixels {
        shaped.line.position_for_index(index, line_height).map_or(px(0.), |position| position.x)
    }

    /// Rebuilds the paragraphs of `text`, keeping the shaped lines of the
    /// paragraphs that did not change. `survivors` is indexed by paragraph.
    fn rebuild(&mut self, text: &str, survivors: &[(usize, usize, Vec<StyleRun>, Shaped)]) {
        let lines = self.paragraphs.len();
        // The paragraphs are reused, not dropped: a note is rebuilt on every keystroke.
        let mut paragraphs = std::mem::take(&mut self.paragraphs);
        paragraphs.clear();
        let mut start = 0;
        let mut index = 0;
        let mut next = 0;
        for (offset, byte) in text.bytes().enumerate() {
            if byte == b'\n' {
                paragraphs.push(self.paragraph(text, start..offset, &mut next, survivors.get(index)));
                start = offset + 1;
                index += 1;
            }
        }
        paragraphs.push(self.paragraph(text, start..text.len(), &mut next, survivors.get(index)));
        // Matching shaped lines by position only holds while no line was added or removed.
        if paragraphs.len() != lines {
            for paragraph in &mut paragraphs {
                paragraph.shaped = None;
            }
        }
        self.paragraphs = paragraphs;
    }

    fn paragraph(
        &self,
        text: &str,
        range: Range<usize>,
        next: &mut usize,
        survivor: Option<&(usize, usize, Vec<StyleRun>, Shaped)>,
    ) -> Paragraph {
        let start = range.start;
        let end = range.end;
        let text_end = match text.get(start..end) {
            Some(line) if line.ends_with('\r') => end - 1,
            _ => end,
        };
        let line = text.get(start..text_end).unwrap_or_default();
        let runs = self.runs_in(start, text_end, next);
        let styles = self.runs.get(runs.clone()).unwrap_or_default();
        // Headings are one paragraph: the level is the run the whole line carries.
        let level = styles.iter().find_map(|run| match run.style {
            MarkdownStyle::Heading(level) => Some(level),
            _ => None,
        });
        let quote = styles.iter().any(|run| run.style == MarkdownStyle::Quote);
        let (font_size, line_height) = paragraph_metrics(level, self.font_size);
        let known = survivor.and_then(|(_, old_start, styles, shaped)| {
            // A shaped line is kept only for the source it was drawn from.
            let same =
                shaped.display.line() == line && same_styles(styles, *old_start, self.runs.get(runs.clone())?, start);
            same.then(|| shaped.clone())
        });
        let height = match &known {
            Some(shaped) => shaped.line.size(line_height).height,
            None => px(self.estimated_height(line, font_size, line_height)),
        };
        Paragraph { start, end, text_end, runs, font_size, line_height, quote, top: px(0.), height, shaped: known }
    }

    /// The styles of `start..text_end` in `self.runs`: `next` is where the first
    /// run of this paragraph is, and is left at the paragraph after it.
    fn runs_in(&self, start: usize, text_end: usize, next: &mut usize) -> Range<usize> {
        while self.runs.get(*next).is_some_and(|run| run.range.end <= start) {
            *next += 1;
        }
        let mut end = *next;
        while let Some(run) = self.runs.get(end) {
            if run.range.start >= text_end {
                break;
            }
            end += 1;
        }
        *next..end
    }

    fn estimated_height(&self, line: &str, font_size: Pixels, line_height: Pixels) -> f32 {
        if self.single_line {
            return f32::from(line_height);
        }
        let width = f32::from(self.width).max(1.);
        let char_width = f32::from(font_size) * CHAR_WIDTH_RATIO;
        // A line that cannot wrap is one line; only a longer one is counted.
        let fits = line.len() as f32 * char_width <= width;
        let lines = if fits { 1. } else { (line.len() as f32 * char_width / width).ceil().max(1.) };
        lines * f32::from(line_height)
    }

    fn shape(
        &self,
        display: Display,
        runs: &[StyleRun],
        base: usize,
        font_size: Pixels,
        text_system: &WindowTextSystem,
    ) -> Option<Shaped> {
        let style = self.style.as_ref()?;
        let text: SharedString = SharedString::new(display.text());
        // The styles are runs of the source line: they go through the same map.
        let drawn: Vec<StyleRun> = runs
            .iter()
            .filter_map(|run| {
                let range = display.range(run.range.start.saturating_sub(base)..run.range.end.saturating_sub(base))?;
                Some(StyleRun { range, style: run.style })
            })
            .collect();
        let runs: Vec<TextRun> = spans(0, text.len(), &drawn)
            .into_iter()
            .map(|(range, markdown)| TextRun {
                len: range.len(),
                font: font(style, markdown),
                color: colour(style, markdown),
                // The backgrounds of code and tags are painted as quads, under the glyphs.
                background_color: None,
                underline: underline(style, markdown),
                strikethrough: is_struck(markdown).then_some(StrikethroughStyle { thickness: px(1.), color: None }),
            })
            .collect();
        let wrap_width = (!self.single_line && self.width > px(0.)).then_some(self.width);
        let lines = match text_system.shape_text(text.clone(), font_size, &runs, wrap_width, None) {
            Ok(lines) => lines,
            Err(error) => {
                eprintln!("olivin-editor: cannot shape a paragraph: {error}");
                return None;
            }
        };
        let line = lines.into_iter().next()?;
        Some(Shaped { line, display })
    }

    fn top_up(&mut self) {
        let mut top = px(0.);
        for paragraph in &mut self.paragraphs {
            paragraph.top = top;
            top += paragraph.height;
        }
        self.height = top;
    }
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

/// Whether the styles `old` of the line at `old_base` are those `new` of the
/// line at `new_base`, compared relative to each line.
fn same_styles(old: &[StyleRun], old_base: usize, new: &[StyleRun], new_base: usize) -> bool {
    old.len() == new.len()
        && old.iter().zip(new).all(|(old, new)| {
            let offset =
                |range: &Range<usize>, base: usize| (range.start as i64 - base as i64, range.end as i64 - base as i64);
            old.style == new.style && offset(&old.range, old_base) == offset(&new.range, new_base)
        })
}

/// The syntax of `text`, the paragraph at `base`, that Live Preview leaves out:
/// the markup of an element away from the caret, and the markers of a heading
/// or a quote while the caret and the selection are off its line. Ranges are
/// relative to the paragraph.
fn hidden(
    text: &str,
    base: usize,
    runs: &[StyleRun],
    cursor: usize,
    selection: Option<&Range<usize>>,
    on_line: bool,
) -> Vec<Piece> {
    let mut pieces = Vec::new();
    for run in runs.iter().filter(|run| run.style == MarkdownStyle::Markup) {
        // The element the markup belongs to is the innermost style around it.
        let Some(element) = runs
            .iter()
            .filter(|element| {
                element.style != MarkdownStyle::Markup
                    && element.range.start <= run.range.start
                    && element.range.end >= run.range.end
            })
            .min_by_key(|element| (Reverse(element.range.start), element.range.end))
        else {
            continue;
        };
        let shown = match element.style {
            // A marker shows while the caret or the selection is on its line.
            MarkdownStyle::Heading(_) | MarkdownStyle::Quote => on_line,
            // Syntax inside a line shows while the caret is in the element or at
            // one of its edges, and while the selection touches it.
            MarkdownStyle::Strong | MarkdownStyle::Emphasis | MarkdownStyle::Strikethrough | MarkdownStyle::Code => {
                let inside = element.range.start <= cursor && cursor <= element.range.end;
                let touching =
                    selection.is_some_and(|range| range.start < element.range.end && range.end > element.range.start);
                inside || touching
            }
            _ => true,
        };
        if shown {
            continue;
        }
        let start = run.range.start.saturating_sub(base).min(text.len());
        let mut end = run.range.end.saturating_sub(base).min(text.len());
        // The space after a `#` or a `>` goes with the marker it follows.
        if matches!(element.style, MarkdownStyle::Heading(_) | MarkdownStyle::Quote) {
            while matches!(text.as_bytes().get(end), Some(b' ' | b'\t')) {
                end += 1;
            }
        }
        if start < end {
            pieces.push(Piece { range: start..end, shown: None });
        }
    }
    pieces
}

/// Cuts the `len` bytes at `base` into spans of one style each: the cuts are the
/// ends of the style runs, the innermost run wins where they nest, and
/// neighbours of the same style are merged, so the span lengths add up to `len`.
fn spans(base: usize, len: usize, runs: &[StyleRun]) -> Vec<(Range<usize>, Option<MarkdownStyle>)> {
    let mut cuts = vec![0, len];
    let line_end = base.saturating_add(len);
    let clipped: Vec<(Range<usize>, MarkdownStyle)> = runs
        .iter()
        .filter_map(|run| {
            let start = run.range.start.max(base).min(line_end).saturating_sub(base);
            let end = run.range.end.min(line_end).saturating_sub(base);
            cuts.push(start);
            cuts.push(end);
            (start < end).then_some((start..end, run.style))
        })
        .collect();
    cuts.sort_unstable();
    cuts.dedup();

    let mut spans: Vec<(Range<usize>, Option<MarkdownStyle>)> = Vec::new();
    for pair in cuts.windows(2) {
        let &[start, end] = pair else {
            continue;
        };
        if start >= end {
            continue;
        }
        // The innermost run starts latest and ends soonest.
        let style = clipped
            .iter()
            .filter(|(range, _)| range.start <= start && range.end >= end)
            .max_by_key(|(range, _)| (range.start, Reverse(range.end)))
            .map(|(_, style)| *style);
        match spans.last_mut() {
            Some((last, previous)) if *previous == style && last.end == start => last.end = end,
            _ => spans.push((start..end, style)),
        }
    }
    spans
}

fn is_struck(style: Option<MarkdownStyle>) -> bool {
    style == Some(MarkdownStyle::Strikethrough)
}

/// Links are drawn underlined.
fn underline(style: &Style, markdown: Option<MarkdownStyle>) -> Option<UnderlineStyle> {
    (markdown == Some(MarkdownStyle::Link)).then_some(UnderlineStyle {
        thickness: px(1.),
        color: Some(style.accent_text),
        wavy: false,
    })
}

/// The font of a span: code is monospace, headings and strong text are bold,
/// emphasis is italic.
fn font(style: &Style, markdown: Option<MarkdownStyle>) -> Font {
    let font = style.font.clone();
    match markdown {
        Some(MarkdownStyle::Code | MarkdownStyle::CodeBlock) => Font { family: SharedString::new(MONOSPACE), ..font },
        Some(MarkdownStyle::Heading(_) | MarkdownStyle::Strong) => font.bold(),
        Some(MarkdownStyle::Emphasis) => font.italic(),
        _ => font,
    }
}

/// The colour of a span: accent for links and tags, faint for the syntax of the
/// note, muted for quotes and front matter.
fn colour(style: &Style, markdown: Option<MarkdownStyle>) -> Hsla {
    match markdown {
        Some(MarkdownStyle::Link | MarkdownStyle::Tag) => style.accent_text,
        Some(MarkdownStyle::Quote | MarkdownStyle::FrontMatter) => style.muted,
        Some(MarkdownStyle::Markup | MarkdownStyle::ListMarker) => style.faint,
        _ => style.color,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;
    use olivin_core::LinkKind;

    fn link(range: Range<usize>) -> Link {
        Link { kind: LinkKind::Wiki, target: "Note".to_string(), heading: None, alias: None, embed: false, range }
    }

    fn style(range: Range<usize>, style: MarkdownStyle) -> StyleRun {
        StyleRun { range, style }
    }

    fn lengths(spans: &[(Range<usize>, Option<MarkdownStyle>)]) -> usize {
        spans.iter().map(|(range, _)| range.len()).sum()
    }

    #[test]
    fn text_without_styles_is_one_span() {
        let spans = spans(0, 10, &[]);
        assert_eq!(spans, vec![(0..10, None)]);
    }

    #[test]
    fn a_style_splits_the_text() {
        let spans = spans(0, 10, &[style(0..4, MarkdownStyle::Strong)]);
        assert_eq!(spans, vec![(0..4, Some(MarkdownStyle::Strong)), (4..10, None)]);
        assert_eq!(lengths(&spans), 10);
    }

    #[test]
    fn two_styles_keep_the_text_between_them() {
        let spans = spans(0, 12, &[style(0..4, MarkdownStyle::Tag), style(8..12, MarkdownStyle::Link)]);
        assert_eq!(spans, vec![(0..4, Some(MarkdownStyle::Tag)), (4..8, None), (8..12, Some(MarkdownStyle::Link))]);
        assert_eq!(lengths(&spans), 12);
    }

    #[test]
    fn the_innermost_style_wins_and_neighbours_merge() {
        // A tag inside strong text: the tag paints, the rest around it is strong.
        let spans = spans(0, 10, &[style(0..10, MarkdownStyle::Strong), style(2..5, MarkdownStyle::Tag)]);
        assert_eq!(
            spans,
            vec![
                (0..2, Some(MarkdownStyle::Strong)),
                (2..5, Some(MarkdownStyle::Tag)),
                (5..10, Some(MarkdownStyle::Strong)),
            ]
        );
        assert_eq!(lengths(&spans), 10);
    }

    #[test]
    fn a_style_past_the_end_is_clipped_and_one_outside_is_dropped() {
        let spans = spans(0, 10, &[style(6..20, MarkdownStyle::Emphasis), style(10..14, MarkdownStyle::Code)]);
        assert_eq!(spans, vec![(0..6, None), (6..10, Some(MarkdownStyle::Emphasis))]);
        assert_eq!(lengths(&spans), 10);
    }

    #[test]
    fn an_unsorted_nest_still_adds_up() {
        let spans = spans(0, 10, &[style(4..7, MarkdownStyle::Code), style(2..9, MarkdownStyle::Quote)]);
        assert_eq!(
            spans,
            vec![
                (0..2, None),
                (2..4, Some(MarkdownStyle::Quote)),
                (4..7, Some(MarkdownStyle::Code)),
                (7..9, Some(MarkdownStyle::Quote)),
                (9..10, None),
            ]
        );
        assert_eq!(lengths(&spans), 10);
    }

    #[test]
    fn an_empty_text_has_no_span() {
        assert_eq!(spans(0, 0, &[]), Vec::new());
    }

    #[test]
    fn the_link_at_an_offset() {
        let mut layout = Layout::new();
        layout.links = vec![link(2..8), link(20..24)];
        assert_eq!(layout.link_at(1), None);
        assert_eq!(layout.link_at(2).map(|link| link.range.clone()), Some(2..8));
        assert_eq!(layout.link_at(5).map(|link| link.range.clone()), Some(2..8));
        // The end of a link is the first byte after it: no longer inside.
        assert_eq!(layout.link_at(8), None);
        assert_eq!(layout.link_at(21).map(|link| link.range.clone()), Some(20..24));
        assert_eq!(layout.link_at(24), None);
        assert_eq!(layout.link_at(100), None);
    }

    #[test]
    fn a_style_is_clipped_to_its_paragraph() {
        let mut layout = Layout::new();
        // A link that runs past the end of the first paragraph.
        layout.runs = vec![style(8..14, MarkdownStyle::Link)];
        let text = "abcdefghij\nklmnopqrst";
        let paragraph = layout.paragraph(text, 0..10, &mut 0, None);
        assert_eq!(paragraph.runs, 0..1);
        let runs = layout.runs.get(paragraph.runs).unwrap_or_default();
        assert_eq!(spans(0, 10, runs), [(0..8, None), (8..10, Some(MarkdownStyle::Link))]);
        // A style that begins before the paragraph it is clipped to.
        let paragraph = layout.paragraph(text, 11..text.len(), &mut 0, None);
        let runs = layout.runs.get(paragraph.runs).unwrap_or_default();
        assert_eq!(spans(11, 10, runs), [(0..3, Some(MarkdownStyle::Link)), (3..10, None)]);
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
