//! A column at the left of the text with a word about each line. The app shows who wrote a line there (Git). Contract:
//! `docs/contracts.md`, "Stage 26", "Git: the rest".

use std::ops::Range;

use gpui::{
    App, Bounds, Context, Font, Hsla, MouseButton, MouseDownEvent, Pixels, Point, SharedString, TextRun, Window, fill,
    point, px, size,
};
use olivin_ui::{FONT_UI_SMALLER, theme};

use crate::{Editor, EditorEvent, layout::Layout};

#[cfg(test)]
#[path = "line_notes_tests.rs"]
mod line_notes_tests;

/// The width of the column at scale 1.
const WIDTH: f32 = 168.;
/// The free room between the column and the line numbers or the text.
const GAP: f32 = 8.;

/// What the column says beside some lines.
#[derive(Clone, Debug, PartialEq)]
pub struct LineNote {
    /// Lines of the source, 0-based.
    pub lines: Range<usize>,
    pub label: String,
    /// What the pointer over it shows.
    pub detail: String,
    /// 0 for the oldest line of the text, 1 for the newest: the strength of its colour.
    pub fresh: f32,
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) notes: Vec<LineNote>,
    /// The note under the pointer, and where the pointer is.
    hover: Option<(usize, Point<Pixels>)>,
}

impl Editor {
    /// Shows the column with `notes`; an empty list takes it away. A click on a note sends
    /// [`EditorEvent::LineNoteClicked`](crate::EditorEvent::LineNoteClicked).
    pub fn set_line_notes(&mut self, notes: Vec<LineNote>, cx: &mut Context<Self>) {
        self.line_notes.notes = notes;
        self.line_notes.hover = None;
        cx.notify();
    }

    /// The notes the column shows.
    pub fn line_notes(&self) -> &[LineNote] {
        &self.line_notes.notes
    }

    /// The index of the note under a point in window pixels, if the point is in the column.
    fn line_note_at(&self, position: Point<Pixels>) -> Option<usize> {
        let width = self.line_notes_width();
        if width <= px(0.) {
            return None;
        }
        let right = self.column.get().left() - self.layout.borrow().gutter_width();
        if position.x >= right || position.x < right - width {
            return None;
        }
        let y = position.y - self.text_origin(self.column.get()).y;
        let layout = self.layout.borrow();
        let text = self.text();
        self.line_notes.notes.iter().position(|note| {
            let (top, bottom) = rows(&layout, text, &note.lines);
            y >= top && y < bottom
        })
    }

    fn line_notes_width(&self) -> Pixels {
        if self.line_notes.notes.is_empty() { px(0.) } else { px(WIDTH) * self.scale }
    }

    /// A press in the column: answers whether it was one.
    pub(crate) fn line_note_click(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) -> bool {
        if event.button != MouseButton::Left {
            return false;
        }
        let Some(index) = self.line_note_at(event.position) else { return false };
        if let Some(note) = self.line_notes.notes.get(index) {
            cx.emit(EditorEvent::LineNoteClicked(note.lines.start));
        }
        true
    }

    pub(crate) fn line_note_hover(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let hover = self.line_note_at(position).map(|index| (index, position));
        if hover.map(|(index, _)| index) != self.line_notes.hover.map(|(index, _)| index) {
            cx.notify();
        }
        self.line_notes.hover = hover;
    }

    /// The detail of the note under the pointer, as the column shows it.
    pub fn hovered_line_note(&self) -> Option<&str> {
        let (index, _) = self.line_notes.hover?;
        self.line_notes.notes.get(index).map(|note| note.detail.as_str())
    }
}

/// The top and the bottom of `lines`, from the top of the text.
fn rows(layout: &Layout, text: &str, lines: &Range<usize>) -> (Pixels, Pixels) {
    let start = line_start(text, lines.start);
    let top = layout.caret(start).y;
    let bottom = match lines.end.checked_sub(1).map(|last| line_start(text, last)) {
        Some(last) => layout.caret(last).y + layout.line_height_at(last),
        None => top,
    };
    (top, bottom.max(top + layout.line_height_at(start)))
}

/// The offset where line `line` (0-based) starts; the end of the text past the last line.
fn line_start(text: &str, line: usize) -> usize {
    if line == 0 {
        return 0;
    }
    text.match_indices('\n').nth(line - 1).map_or(text.len(), |(at, _)| at + 1)
}

/// The room the column takes, left of the line numbers.
pub(crate) fn width(editor: &Editor, _window: &Window) -> Pixels {
    editor.line_notes_width()
}

pub(crate) fn paint(
    editor: &Editor,
    layout: &Layout,
    origin: Point<Pixels>,
    viewport: Bounds<Pixels>,
    window: &mut Window,
    cx: &App,
) {
    let width = editor.line_notes_width();
    if width <= px(0.) {
        return;
    }
    let colors = theme(cx);
    let font_size = FONT_UI_SMALLER * editor.scale;
    let family = window.text_style().font();
    let right = origin.x - layout.gutter_width();
    let left = right - width;
    let text = editor.text();
    let clip = Bounds::new(point(left, viewport.top()), size(width - px(GAP), viewport.size.height));
    window.with_content_mask(Some(gpui::ContentMask { bounds: clip }), |window| {
        for note in &editor.line_notes.notes {
            let (top, bottom) = rows(layout, text, &note.lines);
            let (top, bottom) = (origin.y + top, origin.y + bottom);
            if bottom < viewport.top() || top > viewport.bottom() {
                continue;
            }
            let band = Bounds::new(point(left, top), size(px(3.), (bottom - top - px(1.)).max(px(1.))));
            window.paint_quad(fill(band, colors.accent.opacity(0.15 + 0.85 * note.fresh.clamp(0., 1.))));
            let colour = if note.fresh >= 0.5 { colors.text_muted } else { colors.text_faint };
            let line = shape(&note.label, font_size, family.clone(), colour, window);
            draw(&line, point(left + px(8.), top), layout.line_height_at(0), colour, window);
        }
    });
    let Some((index, at)) = editor.line_notes.hover else { return };
    let Some(note) = editor.line_notes.notes.get(index) else { return };
    let lines: Vec<_> =
        note.detail.lines().map(|line| shape(line, font_size, family.clone(), colors.text, window)).collect();
    let line_height = font_size * 1.5;
    let box_width = lines.iter().map(|line| line.width).fold(px(0.), |widest, width| widest.max(width)) + px(16.);
    let corner = point(at.x + px(12.), at.y + px(12.));
    let frame = Bounds::new(corner, size(box_width, line_height * lines.len() as f32 + px(12.)));
    window.paint_quad(fill(frame, colors.border));
    window.paint_quad(fill(frame.dilate(px(-1.)), colors.surface));
    for (row, line) in lines.iter().enumerate() {
        let at = point(corner.x + px(8.), corner.y + px(6.) + line_height * row as f32);
        draw(line, at, line_height, colors.text, window);
    }
}

/// Paints a shaped line glyph by glyph: the column paints with a shared `App`, which `ShapedLine::paint` cannot take.
fn draw(line: &gpui::ShapedLine, origin: Point<Pixels>, line_height: Pixels, color: Hsla, window: &mut Window) {
    let baseline = origin.y + (line_height - line.ascent - line.descent) / 2. + line.ascent;
    for run in &line.runs {
        for glyph in &run.glyphs {
            let at = point(origin.x + glyph.position.x, baseline);
            let _ = if glyph.is_emoji {
                window.paint_emoji(at, run.font_id, glyph.id, line.font_size)
            } else {
                window.paint_glyph(at, run.font_id, glyph.id, line.font_size, color)
            };
        }
    }
}

fn shape(text: &str, size: Pixels, font: Font, color: Hsla, window: &Window) -> gpui::ShapedLine {
    let text = SharedString::from(text.to_owned());
    let run = TextRun { len: text.len(), font, color, background_color: None, underline: None, strikethrough: None };
    window.text_system().shape_line(text, size, &[run], None)
}
