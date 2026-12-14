//! Source rows and the room taken by a display formula.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use gpui::{
    App, Bounds, ContentMask, Pixels, SharedString, TextAlign, TextRun, Window, WindowTextSystem, WrappedLine, point,
    px, size,
};
use olivin_markdown::syntax::{LineKind, Syntax};
use olivin_ui::{FONT_TEXT, FONT_UI_SMALLER};

use super::{Caret, Drawn, Own, Space};
use crate::layout::Style;
use crate::math::{Cache, Picture, RenderKey, error_face};

const BLOCK_GAP: Pixels = px(8.);

pub(crate) fn is_math(kind: LineKind) -> bool {
    matches!(kind, LineKind::MathEdge | LineKind::Math)
}

#[derive(Clone)]
struct Block {
    first: usize,
    last: usize,
    range: Range<usize>,
    body: Range<usize>,
    last_line: usize,
}

#[derive(Default)]
pub(crate) struct Blocks {
    by_first: BTreeMap<usize, Block>,
    version: u64,
}

impl Blocks {
    fn at(&mut self, syntax: &Syntax, index: usize) -> Option<Block> {
        let kind = syntax.lines.get(index)?.kind;
        if !is_math(kind) {
            return None;
        }
        let mut floor = 0;
        if let Some((_, block)) = self.by_first.range(..=index).next_back() {
            if index <= block.last {
                return Some(block.clone());
            }
            floor = block.last + 1;
        }
        let kind_at = |row: usize| syntax.lines.get(row).map(|line| line.kind);
        let mut first = index;
        // A run of adjacent edges contains closing/opening edges of successive
        // blocks. Its parity tells them apart even when a block has no body.
        while let Some(previous) =
            first.checked_sub(1).filter(|&row| row >= floor && kind_at(row) == Some(LineKind::MathEdge))
        {
            first = previous;
        }
        if kind_at(first) == Some(LineKind::MathEdge)
            && first.checked_sub(1).is_some_and(|row| row >= floor && kind_at(row) == Some(LineKind::Math))
        {
            if first == index {
                first = first.checked_sub(1)?;
            } else {
                first += 1;
            }
        }
        if kind_at(first) == Some(LineKind::Math) {
            while let Some(previous) = first.checked_sub(1) {
                first = previous;
                if kind_at(first) != Some(LineKind::Math) {
                    break;
                }
            }
        } else {
            first += (index - first) / 2 * 2;
        }
        let mut last = first + 1;
        while kind_at(last) == Some(LineKind::Math) {
            last += 1;
        }
        let (open, close) = (syntax.lines.get(first)?, syntax.lines.get(last)?);
        if open.kind != LineKind::MathEdge || close.kind != LineKind::MathEdge || index > last {
            return None;
        }
        let start = syntax.lines.get(first + 1)?.range.start;
        let last_line = syntax.lines.get(last.checked_sub(1)?)?.range.start;
        let block = Block {
            first,
            last,
            range: open.range.start..close.range.end,
            body: start..close.range.start,
            last_line: last_line.max(start),
        };
        self.by_first.insert(first, block.clone());
        Some(block)
    }
}

#[derive(Clone)]
enum Visual {
    Picture(Arc<Picture>),
    Error(Arc<str>),
}

#[derive(Default)]
pub(crate) struct Row {
    visual: Option<Visual>,
    pub own: Option<Own>,
    pub first_line: usize,
    pub last_line: usize,
}

impl Row {
    pub fn hidden(&self) -> bool {
        self.own.is_some_and(|own| own.instead)
    }

    pub fn bounds(&self, own: Bounds<Pixels>) -> Option<Bounds<Pixels>> {
        let Some(Visual::Picture(picture)) = &self.visual else { return None };
        let left = own.origin.x + (own.size.width - picture.width) / 2.;
        let padding = own.size.height - picture.height();
        let top = own.origin.y + if self.hidden() { padding / 2. } else { padding };
        Some(Bounds::new(point(left, top), size(picture.width, picture.height())))
    }

    pub fn error_line(&self, style: &Style, text_system: &WindowTextSystem) -> Option<WrappedLine> {
        let Some(Visual::Error(error)) = &self.visual else { return None };
        let message = SharedString::new(error.split(['\r', '\n']).next().unwrap_or_default());
        let run = TextRun {
            len: message.len(),
            font: style.font.clone(),
            color: style.error,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        text_system.shape_text(message, FONT_UI_SMALLER, &[run], None, None).ok()?.into_iter().next()
    }

    pub fn paint(&self, own: Bounds<Pixels>, style: &Style, window: &mut Window, cx: &mut App) {
        match &self.visual {
            Some(Visual::Picture(picture)) => {
                if let Some(bounds) = self.bounds(own) {
                    picture.paint(bounds.origin, window);
                }
            }
            Some(Visual::Error(_)) => {
                if let Some(line) = self.error_line(style, window.text_system()) {
                    window.with_content_mask(Some(ContentMask { bounds: own }), |window| {
                        let _ = line.paint(own.origin, own.size.height, TextAlign::Left, Some(own), window, cx);
                    });
                }
            }
            None => {}
        }
    }

    #[cfg(test)]
    pub fn error(&self) -> Option<&str> {
        match &self.visual {
            Some(Visual::Error(error)) => Some(error),
            _ => None,
        }
    }
}

#[derive(Default)]
pub(crate) struct Frame {
    at_top: Option<Block>,
    at_cursor: Option<Block>,
    active: Option<(Block, Option<Visual>)>,
}

impl Frame {
    pub fn begin(cache: &mut Cache, version: u64, syntax: &Syntax, top: Option<usize>, cursor: usize) -> Self {
        cache.begin(version);
        let blocks = &mut cache.blocks;
        if blocks.version != version {
            blocks.version = version;
            blocks.by_first.clear();
        }
        let at_top = top.and_then(|index| blocks.at(syntax, index));
        let cursor = syntax.lines.partition_point(|line| line.range.end < cursor);
        let at_cursor = blocks.at(syntax, cursor);
        Self { at_top, at_cursor, active: None }
    }

    /// Include the opener if the view starts inside the block, and update rows
    /// that must change height even though they are not currently on screen.
    pub fn needs_row(&self, index: usize, row: Option<&Row>, caret: &Caret<'_>) -> bool {
        let contains = |block: &Block| (block.first..=block.last).contains(&index);
        if let Some((block, visual)) = &self.active
            && contains(block)
        {
            let collapsed = matches!(visual, Some(Visual::Picture(_))) && !caret.touches(&block.range);
            return index == block.last || row.is_some_and(Row::hidden) != collapsed;
        }
        [self.at_top.as_ref(), self.at_cursor.as_ref()]
            .into_iter()
            .flatten()
            .any(|block| contains(block) && index == block.first)
    }

    pub fn row(
        &mut self,
        cache: &mut Cache,
        syntax: &Syntax,
        index: usize,
        text: &str,
        space: &Space<'_>,
        drawn: &mut Drawn,
    ) -> Row {
        if !self.active.as_ref().is_some_and(|(block, _)| (block.first..=block.last).contains(&index)) {
            self.active = cache.blocks.at(syntax, index).map(|block| {
                let key = RenderKey::new(space, (space.width, px(f32::INFINITY), px(f32::INFINITY)), cache.scale);
                let visual =
                    text.get(block.body.clone()).and_then(|source| cache.picture(source, true, key)).map(|result| {
                        match result {
                            Ok(picture) => Visual::Picture(picture),
                            Err(error) => Visual::Error(error),
                        }
                    });
                (block, visual)
            });
        }
        let Some((block, visual)) = &self.active else { return Row::default() };
        let mut row = Row { first_line: block.body.start, last_line: block.last_line, ..Row::default() };
        let show_source = space.caret.touches(&block.range);
        if let Some(Visual::Picture(picture)) = visual {
            if !show_source || index == block.last {
                let show_picture = show_source || index == block.first;
                let gap = BLOCK_GAP * (f32::from(space.style.size) / f32::from(FONT_TEXT));
                let padding = if show_source { gap } else { gap * 2. };
                row.own = Some(Own {
                    height: if show_picture { picture.height() + padding } else { px(0.) },
                    instead: !show_source,
                });
                if show_picture {
                    row.visual = visual.clone();
                }
            }
        } else if matches!(visual, Some(Visual::Error(_))) {
            if let Some(line) = syntax.lines.get(index) {
                error_face(drawn, &line.range);
            }
            if index == block.last {
                row.own = Some(Own { height: space.line_height, instead: false });
                row.visual = visual.clone();
            }
        }
        if row.hidden() {
            drawn.band = false;
        }
        row
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_keeps_offscreen_openers_and_the_active_closer() {
        let source = "$$\na\n$$\n$$\nb\n$$";
        let syntax = olivin_markdown::syntax(source);
        let caret = Caret { cursor: source.find('b').unwrap(), selection: None, extra: &[] };
        let mut frame = Frame::begin(&mut Cache::default(), 1, &syntax, Some(1), caret.cursor);
        assert!(frame.needs_row(0, None, &caret));
        assert!(frame.needs_row(3, None, &caret));
        assert!(!frame.needs_row(4, None, &caret));
        frame.active = Some((frame.at_top.clone().unwrap(), None));
        assert!(!frame.needs_row(1, None, &caret));
        assert!(frame.needs_row(2, None, &caret));
        assert_eq!(Row::default().error(), None);
    }

    #[test]
    fn adjacent_blocks_are_not_one_block() {
        let syntax = olivin_markdown::syntax("$$\na\n$$\n$$\nb\n$$");
        let mut blocks = Blocks::default();
        assert_eq!(blocks.at(&syntax, 3).unwrap().first, 3);
        assert_eq!(blocks.at(&syntax, 2).unwrap().first, 0);
        assert_eq!(blocks.at(&syntax, 1).unwrap().last, 2);
    }
}
