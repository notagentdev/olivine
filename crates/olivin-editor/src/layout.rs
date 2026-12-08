//! Lazy paragraph layout for the editor.
//!
//! Only the paragraphs on screen are shaped; the rest keep an estimated height.
//! shortcut: paragraphs never shaped are estimated from their character count
//! and the font size, so the document height (and with it the end of the
//! scroll range) is approximate until they have been on screen.

use std::cmp::Reverse;

use std::ops::Range;

use gpui::{
    App, Bounds, Font, Hsla, Pixels, Point, SharedString, StrikethroughStyle, TextAlign, TextRun, Window,
    WindowTextSystem, WrappedLine, point, px, size,
};
use olivin_core::Link;
use olivin_markdown::{Style as MarkdownStyle, StyleRun};

use crate::buffer::Buffer;

/// The widest the text column gets.
pub const MAX_TEXT_WIDTH: f32 = 720.0;
/// Space between the window edge and the text column.
pub const PADDING: f32 = 24.0;

/// Rough advance of one character, as a fraction of the font size.
const CHAR_WIDTH_RATIO: f32 = 0.55;
const LINE_SPACING: f32 = 1.5;

/// The text style the document is shaped with.
pub struct Style {
    pub font: Font,
    pub size: Pixels,
    /// Body text.
    pub color: Hsla,
    /// Code, quotes, front matter and the markup characters.
    pub muted: Hsla,
    /// Links, tags and list markers.
    pub accent: Hsla,
    /// A one-line input field: no wrapping, no Markdown styles.
    pub single_line: bool,
}

/// The part of the editor the text is laid out for.
pub struct Viewport {
    pub width: Pixels,
    pub height: Pixels,
}

struct Shaped {
    line: WrappedLine,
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
    char_width: f32,
    style: Option<Style>,
    /// The links of the note, parsed when its text last changed.
    links: Vec<Link>,
    /// The styles of the note, collected when its text last changed.
    runs: Vec<StyleRun>,
    single_line: bool,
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
            char_width: 16.0 * CHAR_WIDTH_RATIO,
            style: None,
            links: Vec::new(),
            runs: Vec::new(),
            single_line: false,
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
        cursor: usize,
    ) -> Pixels {
        let width = if viewport.width > px(0.) { viewport.width } else { px(MAX_TEXT_WIDTH) };
        let switched = self.style.is_none() || style.single_line != self.single_line;
        let rewrap = switched || width != self.width || style.size != self.font_size;

        // The paragraphs on screen keep their shaped lines when the text around
        // them did not change. Only a few are shaped, so this stays cheap.
        let mut survivors = Vec::new();
        if !rewrap {
            for (index, paragraph) in self.paragraphs.iter_mut().enumerate() {
                if let Some(shaped) = paragraph.shaped.take() {
                    let runs = self.runs.get(paragraph.runs.clone()).unwrap_or_default().to_vec();
                    survivors.push((index, paragraph.start, runs, shaped.line));
                }
            }
        }

        self.width = width;
        self.font_size = style.size;
        self.line_height = style.size * LINE_SPACING;
        self.char_width = f32::from(style.size) * CHAR_WIDTH_RATIO;
        self.style = Some(Style {
            font: style.font.clone(),
            size: style.size,
            color: style.color,
            muted: style.muted,
            accent: style.accent,
            single_line: style.single_line,
        });
        self.single_line = style.single_line;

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
            if (!on_screen && !at_cursor) || paragraph.shaped.is_some() {
                continue;
            }
            let text = buffer.text().get(paragraph.start..paragraph.text_end).unwrap_or_default();
            let runs = self.runs.get(paragraph.runs.clone()).unwrap_or_default();
            let Some(shaped) = self.shape(text, runs, paragraph.start, text_system) else {
                continue;
            };
            let height = shaped.line.size(self.line_height).height;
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
        shaped
            .line
            .position_for_index(local, self.line_height)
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
        let local = match shaped.line.closest_index_for_position(point(position.x, y), self.line_height) {
            Ok(index) | Err(index) => index,
        };
        paragraph.start + local.min(paragraph.text_end - paragraph.start)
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
            let Some(shaped) = &paragraph.shaped else {
                continue;
            };
            let len = paragraph.text_end - paragraph.start;
            // A blank line shows the caret column when the selection covers it.
            if len == 0 {
                rects.push(Bounds::new(point(origin.x, origin.y + paragraph.top), size(px(4.), self.line_height)));
                continue;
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

            let start = range.start.saturating_sub(paragraph.start).min(len);
            let end = range.end.saturating_sub(paragraph.start).min(len);
            if start >= end {
                continue;
            }
            let newline_selected = range.end > paragraph.end;
            let last = boundaries.len() - 1;
            for (index, pair) in boundaries.windows(2).enumerate() {
                // `windows(2)` never yields a shorter pair.
                let &[begin, finish] = pair else {
                    continue;
                };
                if end <= begin || start >= finish {
                    continue;
                }
                let left = if start <= begin { px(0.) } else { self.x_for(shaped, start) };
                let right = if end < finish {
                    self.x_for(shaped, end)
                } else if index + 1 == last && newline_selected {
                    self.width
                } else {
                    self.x_for(shaped, finish)
                };
                let top = origin.y + paragraph.top + self.line_height * index as f32;
                rects
                    .push(Bounds::new(point(origin.x + left, top), size((right - left).max(px(1.)), self.line_height)));
            }
        }
        rects
    }

    /// Paints the shaped paragraphs from `origin` (already scrolled).
    pub fn paint_text(&self, origin: Point<Pixels>, viewport_height: Pixels, window: &mut Window, cx: &mut App) {
        for paragraph in &self.paragraphs {
            let Some(shaped) = &paragraph.shaped else {
                continue;
            };
            let top = origin.y + paragraph.top;
            if top + paragraph.height < origin.y || top > origin.y + viewport_height {
                continue;
            }
            let start = point(origin.x, top);
            let bounds = Bounds::new(start, size(self.width, paragraph.height));
            if let Err(error) = shaped.line.paint(start, self.line_height, TextAlign::Left, Some(bounds), window, cx) {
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

    /// Whether the document is a one-line input field.
    pub fn single_line(&self) -> bool {
        self.single_line
    }

    /// The styles of the note, as last read from its text.
    #[cfg(test)]
    pub fn styles(&self) -> &[StyleRun] {
        &self.runs
    }

    pub fn height(&self) -> Pixels {
        self.height
    }

    fn paragraph_at(&self, offset: usize) -> Option<&Paragraph> {
        self.paragraphs.iter().find(|paragraph| offset <= paragraph.end).or(self.paragraphs.last())
    }

    fn x_for(&self, shaped: &Shaped, index: usize) -> Pixels {
        shaped.line.position_for_index(index, self.line_height).map_or(px(0.), |position| position.x)
    }

    /// Rebuilds the paragraphs of `text`, keeping the shaped lines of the
    /// paragraphs that did not change. `survivors` is indexed by paragraph.
    fn rebuild(&mut self, text: &str, survivors: &[(usize, usize, Vec<StyleRun>, WrappedLine)]) {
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
        survivor: Option<&(usize, usize, Vec<StyleRun>, WrappedLine)>,
    ) -> Paragraph {
        let start = range.start;
        let end = range.end;
        let text_end = match text.get(start..end) {
            Some(line) if line.ends_with('\r') => end - 1,
            _ => end,
        };
        let line = text.get(start..text_end).unwrap_or_default();
        let runs = self.runs_in(start, text_end, next);
        let known = survivor.and_then(|(_, old_start, styles, shaped)| {
            let same =
                shaped.text.as_ref() == line && same_styles(styles, *old_start, self.runs.get(runs.clone())?, start);
            same.then(|| Shaped { line: shaped.clone() })
        });
        let height = match &known {
            Some(shaped) => shaped.line.size(self.line_height).height,
            None => px(self.estimated_height(line)),
        };
        Paragraph { start, end, text_end, runs, top: px(0.), height, shaped: known }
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

    fn estimated_height(&self, line: &str) -> f32 {
        if self.single_line {
            return f32::from(self.line_height);
        }
        let width = f32::from(self.width).max(1.);
        // A line that cannot wrap is one line; only a longer one is counted.
        let fits = line.len() as f32 * self.char_width <= width;
        let lines = if fits { 1. } else { (line.len() as f32 * self.char_width / width).ceil().max(1.) };
        lines * f32::from(self.line_height)
    }

    fn shape(&self, text: &str, runs: &[StyleRun], base: usize, text_system: &WindowTextSystem) -> Option<Shaped> {
        let style = self.style.as_ref()?;
        let text: SharedString = SharedString::new(text);
        let runs: Vec<TextRun> = spans(base, text.len(), runs)
            .into_iter()
            .map(|(range, markdown)| TextRun {
                len: range.len(),
                font: font(style, markdown),
                color: colour(style, markdown),
                background_color: None,
                underline: None,
                strikethrough: is_struck(markdown).then_some(StrikethroughStyle { thickness: px(1.), color: None }),
            })
            .collect();
        let wrap_width = (!self.single_line && self.width > px(0.)).then_some(self.width);
        let lines = match text_system.shape_text(text.clone(), self.font_size, &runs, wrap_width, None) {
            Ok(lines) => lines,
            Err(error) => {
                eprintln!("olivin-editor: cannot shape a paragraph: {error}");
                return None;
            }
        };
        let line = lines.into_iter().next()?;
        Some(Shaped { line })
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

/// The font of a span: headings and strong text are bold, emphasis is italic.
fn font(style: &Style, markdown: Option<MarkdownStyle>) -> Font {
    let font = style.font.clone();
    match markdown {
        Some(MarkdownStyle::Heading(_) | MarkdownStyle::Strong) => font.bold(),
        Some(MarkdownStyle::Emphasis) => font.italic(),
        _ => font,
    }
}

/// The colour of a span: accent for links, tags and list markers, muted for the rest of the syntax.
fn colour(style: &Style, markdown: Option<MarkdownStyle>) -> Hsla {
    match markdown {
        Some(MarkdownStyle::Link | MarkdownStyle::Tag | MarkdownStyle::ListMarker) => style.accent,
        Some(MarkdownStyle::Code | MarkdownStyle::CodeBlock | MarkdownStyle::Quote | MarkdownStyle::FrontMatter) => {
            style.muted
        }
        Some(MarkdownStyle::Markup) => style.muted,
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
