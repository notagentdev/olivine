//! Source line labels and vertical list guides use the same laid-out rows as text.

use gpui::{ShapedLine, font};
use olivin_markdown::syntax::Prefix;

use super::*;

const GAP: Pixels = px(12.);

#[derive(Default)]
pub(super) struct Gutter {
    metrics: Option<(usize, Pixels, SharedString, Pixels)>,
    width: Pixels,
    guides: Option<Vec<Guide>>,
}

struct Guide {
    first: usize,
    last: usize,
    prefix: usize,
}

impl Layout {
    pub(crate) fn configure_gutter(
        &mut self,
        text: &str,
        numbers: bool,
        guides: bool,
        font_style: (f32, &SharedString),
        available: Pixels,
        system: &WindowTextSystem,
    ) -> Pixels {
        self.gutter.width = if numbers {
            let digits = self.syntax.update(text).lines.len().max(1).ilog10() as usize + 1;
            let (scale, family) = font_style;
            let font_size = FONT_UI_SMALLER * scale;
            let width = match &self.gutter.metrics {
                Some((count, size, cached, width)) if (*count, *size, cached) == (digits, font_size, family) => *width,
                _ => {
                    let line = shape("0".repeat(digits), font_size, font(family.clone()), Hsla::default(), system);
                    let width = line.width + GAP;
                    self.gutter.metrics = Some((digits, font_size, family.clone(), width));
                    width
                }
            };
            width.min(available)
        } else {
            px(0.)
        };
        if guides {
            self.gutter.guides.get_or_insert_with(|| guides_for(&self.paragraphs));
        } else {
            self.gutter.guides = None;
        }
        self.gutter.width
    }

    pub(crate) fn gutter_width(&self) -> Pixels {
        self.gutter.width
    }

    pub(crate) fn paint_numbers(
        &self,
        cursor: usize,
        origin: Point<Pixels>,
        viewport: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let from = viewport.top() - origin.y;
        let to = viewport.bottom() - origin.y;
        if self.gutter.width > px(0.)
            && let Some((_, font_size, family, _)) = &self.gutter.metrics
        {
            for (number, top, height, colour) in self.number_rows(cursor, from, to) {
                let line = shape(number.to_string(), *font_size, font(family.clone()), colour, window.text_system());
                let point = point(origin.x - GAP - line.width, origin.y + top);
                let _ = line.paint(point, height, window, cx);
            }
        }
    }

    pub(crate) fn paint_guides(
        &self,
        text: &str,
        origin: Point<Pixels>,
        viewport: Bounds<Pixels>,
        window: &mut Window,
    ) {
        let (Some(style), Some(guides)) = (&self.style, &self.gutter.guides) else { return };
        if guides.is_empty() {
            return;
        }
        let system = window.text_system().clone();
        for rect in self.guide_rects(text, viewport.top() - origin.y, viewport.bottom() - origin.y, &system) {
            let rect = Bounds::new(origin + rect.origin, rect.size);
            window.paint_quad(fill(rect, style.border));
        }
    }

    pub(crate) fn number_rows(
        &self,
        cursor: usize,
        from: Pixels,
        to: Pixels,
    ) -> impl Iterator<Item = (usize, Pixels, Pixels, Hsla)> + '_ {
        let active = self.paragraph_at(cursor).map(|paragraph| {
            if collapsed_table(paragraph)
                && let Some(LineKind::TableRow(table) | LineKind::TableDelimiter(table)) =
                    paragraph.line.as_ref().map(|line| line.kind)
                && let Some(table) = self.syntax.syntax().tables.get(table)
            {
                return table.lines.start;
            }
            paragraph.index
        });
        let first = self.paragraphs.partition_point(|p| p.top + p.height <= from);
        self.paragraphs.iter().skip(first).take_while(move |p| p.top < to).filter_map(move |p| {
            let style = self.style.as_ref()?;
            if self.gutter.width <= px(0.)
                || p.height <= px(0.)
                || p.top + p.line_height <= from
                || collapsed_table(p)
                    && p.line.as_ref().is_some_and(|line| !matches!(line.kind, LineKind::TableHead(_)))
            {
                return None;
            }
            let colour = if active == Some(p.index) { style.muted } else { style.faint };
            Some((p.index + 1, p.top, p.line_height, colour))
        })
    }

    pub(crate) fn guide_rects<'a>(
        &'a self,
        text: &'a str,
        from: Pixels,
        to: Pixels,
        system: &'a WindowTextSystem,
    ) -> impl Iterator<Item = Bounds<Pixels>> + 'a {
        self.gutter.guides.iter().flatten().filter_map(move |guide| {
            let parent = self.paragraphs.get(guide.first)?;
            let child = self.paragraphs.get(guide.last)?;
            let bottom = child.top + child.height;
            if parent.height <= px(0.) || bottom <= from || parent.top >= to {
                return None;
            }
            let prefix = &parent.line.as_ref()?.prefix;
            let (before, after) = prefix.split_at_checked(guide.prefix)?;
            let Prefix::Item { marker, task, number } = after.first()? else { return None };
            let inset = before.iter().map(blocks::prefix_inset).fold(px(0.), |left, width| left + width);
            let (x, y) = if task.is_some() {
                (inset + list::BOX / 2., (parent.text_height().max(list::BOX) + list::BOX) / 2.)
            } else if number.is_some() || !parent.dots.contains(&(inset + px(4.))) && parent.shaped.is_some() {
                let style = self.style.as_ref()?;
                let mark = text.get(marker.clone())?.trim_end();
                let start = parent.shaped.as_ref().and_then(|shaped| {
                    let local = shaped.display.to_display(marker.start - parent.start);
                    shaped.line.position_for_index(local, parent.line_height)
                });
                let start = start.map_or(inset, |pos| parent.inset + pos.x);
                let width = shape(mark.to_owned(), parent.font_size, style.font.clone(), style.faint, system).width;
                (start + width / 2., parent.line_height)
            } else {
                (inset + px(4. + list::DOT / 2.), (parent.line_height + px(list::DOT)) / 2.)
            };
            let top = (parent.top + y).max(from);
            let height = bottom.min(to) - top;
            (height > px(0.)).then(|| Bounds::new(point(x - px(0.5), top), size(px(1.), height)))
        })
    }
}

fn shape(text: String, size: Pixels, font: Font, color: Hsla, system: &WindowTextSystem) -> ShapedLine {
    let run = TextRun { len: text.len(), font, color, background_color: None, underline: None, strikethrough: None };
    system.shape_line(text.into(), size, &[run], None)
}

fn collapsed_table(paragraph: &Paragraph) -> bool {
    paragraph.owner == blocks::Owner::Table && paragraph.own.is_some_and(|own| own.instead)
}

impl Gutter {
    pub(super) fn refresh_guides(&mut self, paragraphs: &[Paragraph]) {
        if let Some(guides) = &mut self.guides {
            *guides = guides_for(paragraphs);
        }
    }
}

fn guides_for(paragraphs: &[Paragraph]) -> Vec<Guide> {
    if !paragraphs.iter().any(|p| p.line.as_ref().is_some_and(|line| line.prefix.len() > 1)) {
        return Vec::new();
    }
    let mut active: Vec<Option<(usize, Option<usize>)>> = Vec::new();
    let mut guides: Vec<Guide> = Vec::new();
    for (row, paragraph) in paragraphs.iter().enumerate() {
        let Some(line) = &paragraph.line else { continue };
        if line.prefix.is_empty() && line.kind == LineKind::Blank {
            continue;
        }
        active.resize(line.prefix.len(), None);
        for (index, prefix) in line.prefix.iter().enumerate() {
            let Some((ancestors, tail)) = active.split_at_mut_checked(index) else { continue };
            let Some(slot) = tail.first_mut() else { continue };
            match prefix {
                Prefix::Item { marker, .. } if !marker.is_empty() => {
                    for (prefix, parent) in ancestors.iter_mut().enumerate() {
                        if let Some((first, guide)) = parent
                            && *first != row
                        {
                            if let Some(existing) = guide.and_then(|index| guides.get_mut(index)) {
                                existing.last = row;
                            } else {
                                *guide = Some(guides.len());
                                guides.push(Guide { first: *first, last: row, prefix });
                            }
                        }
                    }
                    *slot = Some((row, None));
                }
                Prefix::Item { .. } => {}
                _ => *slot = None,
            }
        }
    }
    guides
}

#[cfg(test)]
#[path = "gutter_tests.rs"]
mod gutter_tests;
