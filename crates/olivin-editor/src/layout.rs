//! Lazy paragraph layout for the editor.
//!
//! Only the paragraphs on screen are shaped; the rest keep an estimated height.
//! shortcut: paragraphs never shaped are estimated from their character count
//! and the font size, so the document height (and with it the end of the
//! scroll range) is approximate until they have been on screen.

use std::collections::HashMap;
use std::ops::Range;

use gpui::{
    App, Bounds, Font, Hsla, Pixels, Point, SharedString, TextAlign, TextRun, Window, WindowTextSystem, WrappedLine,
    point, px, size,
};
use olivin_core::Link;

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
    pub color: Hsla,
    pub link: Hsla,
}

/// The part of the editor the text is laid out for.
pub struct Viewport {
    pub width: Pixels,
    pub height: Pixels,
}

struct Shaped {
    text: SharedString,
    line: WrappedLine,
}

/// One source paragraph: the text between two `\n`s.
struct Paragraph {
    start: usize,
    /// Index of the `\n` that ends the paragraph, or the text length.
    end: usize,
    /// End of the visible text: `end` without a trailing `\r`.
    text_end: usize,
    /// Link ranges inside the paragraph, relative to `start`.
    links: Vec<Range<usize>>,
    top: Pixels,
    height: Pixels,
    shaped: Option<Shaped>,
}

/// A shaped paragraph is only valid for the text and the links it was made from.
type Key = (String, Vec<Range<usize>>);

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
        let rewrap = self.style.is_none() || width != self.width || style.size != self.font_size;

        // Shapes can be kept for paragraphs whose text and links did not change.
        // The links stay on the paragraph: only a rebuild replaces them.
        let mut kept = HashMap::new();
        if !rewrap {
            for paragraph in &mut self.paragraphs {
                if let Some(shaped) = paragraph.shaped.take() {
                    kept.insert((shaped.text.to_string(), paragraph.links.clone()), shaped.line);
                }
            }
        }

        self.width = width;
        self.font_size = style.size;
        self.line_height = style.size * LINE_SPACING;
        self.char_width = f32::from(style.size) * CHAR_WIDTH_RATIO;
        self.style = Some(Style { font: style.font.clone(), size: style.size, color: style.color, link: style.link });

        let stale = self.version != buffer.version();
        if stale {
            self.version = buffer.version();
            self.links = olivin_markdown::parse(buffer.text()).links;
        }
        if rewrap || stale {
            self.paragraphs = self.build(buffer.text(), &kept);
        }

        self.top_up();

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
            let Some(shaped) = self.shape(text, &paragraph.links, text_system) else {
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

    pub fn line_height(&self) -> Pixels {
        self.line_height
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

    fn build(&self, text: &str, kept: &HashMap<Key, WrappedLine>) -> Vec<Paragraph> {
        let mut paragraphs = Vec::new();
        let mut start = 0;
        for (index, byte) in text.bytes().enumerate() {
            if byte == b'\n' {
                paragraphs.push(self.paragraph(text, start, index, kept));
                start = index + 1;
            }
        }
        paragraphs.push(self.paragraph(text, start, text.len(), kept));
        paragraphs
    }

    fn paragraph(&self, text: &str, start: usize, end: usize, kept: &HashMap<Key, WrappedLine>) -> Paragraph {
        let text_end = match text.get(start..end) {
            Some(line) if line.ends_with('\r') => end - 1,
            _ => end,
        };
        let line = text.get(start..text_end).unwrap_or_default();
        // Links never span lines; a link that runs past the paragraph is clipped.
        let links: Vec<Range<usize>> = self
            .links
            .iter()
            .filter_map(|link| {
                let from = link.range.start.max(start);
                let to = link.range.end.min(text_end);
                (from < to).then(|| from - start..to - start)
            })
            .collect();
        let shaped = kept
            .get(&(line.to_string(), links.clone()))
            .map(|shaped| Shaped { text: SharedString::new(line), line: shaped.clone() });
        let height = match &shaped {
            Some(shaped) => shaped.line.size(self.line_height).height,
            None => px(self.estimated_height(line)),
        };
        Paragraph { start, end, text_end, links, top: px(0.), height, shaped }
    }

    fn estimated_height(&self, line: &str) -> f32 {
        let width = f32::from(self.width).max(1.);
        let chars = line.chars().count() as f32;
        let lines = (chars * self.char_width / width).ceil().max(1.);
        lines * f32::from(self.line_height)
    }

    fn shape(&self, text: &str, links: &[Range<usize>], text_system: &WindowTextSystem) -> Option<Shaped> {
        let style = self.style.as_ref()?;
        let text: SharedString = SharedString::new(text);
        let runs: Vec<TextRun> = runs(text.len(), links)
            .into_iter()
            .map(|(range, is_link)| TextRun {
                len: range.len(),
                font: style.font.clone(),
                color: if is_link { style.link } else { style.color },
                background_color: None,
                underline: None,
                strikethrough: None,
            })
            .collect();
        let wrap_width = (self.width > px(0.)).then_some(self.width);
        let lines = match text_system.shape_text(text.clone(), self.font_size, &runs, wrap_width, None) {
            Ok(lines) => lines,
            Err(error) => {
                eprintln!("olivin-editor: cannot shape a paragraph: {error}");
                return None;
            }
        };
        let line = lines.into_iter().next()?;
        Some(Shaped { text, line })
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

/// Splits `len` bytes into contiguous runs, marking the parts covered by `links`.
///
/// Link ranges are clipped to `len`, sorted and merged where they touch, so the
/// runs never overlap and their lengths add up to `len`.
fn runs(len: usize, links: &[Range<usize>]) -> Vec<(Range<usize>, bool)> {
    let mut spans: Vec<Range<usize>> = links
        .iter()
        .filter_map(|link| {
            let start = link.start.min(len);
            let end = link.end.min(len);
            (start < end).then_some(start..end)
        })
        .collect();
    spans.sort_by_key(|span| span.start);
    // Links may overlap or touch: one run per continuous link, so no run is empty.
    let mut merged: Vec<Range<usize>> = Vec::new();
    for span in spans {
        match merged.last_mut() {
            Some(last) if span.start <= last.end => last.end = last.end.max(span.end),
            _ => merged.push(span),
        }
    }

    let mut runs = Vec::new();
    let mut at = 0;
    for span in merged {
        if span.start > at {
            runs.push((at..span.start, false));
        }
        runs.push((span.start..span.end, true));
        at = span.end;
    }
    if at < len {
        runs.push((at..len, false));
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;
    use olivin_core::LinkKind;

    fn link(range: Range<usize>) -> Link {
        Link { kind: LinkKind::Wiki, target: "Note".to_string(), heading: None, alias: None, embed: false, range }
    }

    fn lengths(runs: &[(Range<usize>, bool)]) -> usize {
        runs.iter().map(|(range, _)| range.len()).sum()
    }

    /// One link range, without writing a one-element array of ranges.
    fn one(range: Range<usize>) -> Vec<Range<usize>> {
        vec![range]
    }

    #[test]
    fn a_paragraph_without_links_is_one_run() {
        let runs = runs(10, &[]);
        assert_eq!(runs, vec![(0..10, false)]);
    }

    #[test]
    fn a_link_at_the_start_splits_the_text() {
        let runs = runs(10, &one(0..4));
        assert_eq!(runs, vec![(0..4, true), (4..10, false)]);
        assert_eq!(lengths(&runs), 10);
    }

    #[test]
    fn a_link_at_the_end_leaves_no_empty_run() {
        let runs = runs(10, &one(6..10));
        assert_eq!(runs, vec![(0..6, false), (6..10, true)]);
        assert_eq!(lengths(&runs), 10);
    }

    #[test]
    fn two_links_keep_the_text_between_them() {
        let runs = runs(12, &[0..4, 8..12]);
        assert_eq!(runs, vec![(0..4, true), (4..8, false), (8..12, true)]);
        assert_eq!(lengths(&runs), 12);
    }

    #[test]
    fn a_link_past_the_end_is_clipped_and_a_link_outside_is_dropped() {
        // `[[Note]]` cut off by the paragraph's end, and a link on the next line.
        let runs = runs(10, &[6..20, 10..14]);
        assert_eq!(runs, vec![(0..6, false), (6..10, true)]);
        assert_eq!(lengths(&runs), 10);
    }

    #[test]
    fn overlapping_and_unsorted_links_still_add_up() {
        let runs = runs(10, &[6..9, 2..5, 4..7]);
        assert_eq!(runs, vec![(0..2, false), (2..9, true), (9..10, false)]);
        assert_eq!(lengths(&runs), 10);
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
    fn a_link_is_clipped_to_its_paragraph() {
        let mut layout = Layout::new();
        // A link that runs past the end of the first paragraph.
        layout.links = vec![link(8..14)];
        let text = "abcdefghij\nklmnopqrst";
        let paragraph = layout.paragraph(text, 0, 10, &HashMap::new());
        assert_eq!(paragraph.links, vec![8..10]);
        // A link that begins before the paragraph it is clipped to.
        let paragraph = layout.paragraph(text, 11, text.len(), &HashMap::new());
        assert_eq!(paragraph.links, vec![0..3]);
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
