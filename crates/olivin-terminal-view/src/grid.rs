// Ported from NotTerm (MIT), crates/notterm-view/src/elements/terminal_element.rs.

use gpui::{
    App, Bounds, Font, FontStyle, FontWeight, Hsla, Pixels, Point, Rgba, Size, StrikethroughStyle, TextRun,
    UnderlineStyle, Window, fill, point, px, rgb, size,
};
use olivin_terminal::alacritty_terminal::index::Side;
use olivin_terminal::alacritty_terminal::term::cell::Flags;
use olivin_terminal::alacritty_terminal::term::color::Colors;
use olivin_terminal::alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Rgb};
use olivin_terminal::osc_colors::{OscPalette, xterm_palette_color};
use olivin_terminal::{RESTORED_MARK, SearchMatch, Terminal, TerminalSize};
use olivin_ui::{Hue, Theme};

use crate::box_drawing::{is_box_char, paint_box_char};

#[derive(Clone, Copy)]
pub(crate) struct Grid {
    pub(crate) bounds: Bounds<Pixels>,
    origin: Point<Pixels>,
    pub(crate) cell: Size<Pixels>,
    font_size: Pixels,
    cols: u16,
    rows: u16,
}

impl Grid {
    pub(crate) fn new(bounds: Bounds<Pixels>, font: &Font, font_size: Pixels, window: &Window) -> Self {
        let text = window.text_system();
        let id = text.resolve_font(font);
        let scale = window.scale_factor();
        let snap_size = |value: Pixels| px((f32::from(value) * scale).ceil().max(1.0) / scale);
        let width = snap_size(text.advance(id, font_size, 'M').map_or(font_size * 0.6, |s| s.width));
        let height = snap_size((text.ascent(id, font_size) + text.descent(id, font_size)).max(font_size));
        let ceil = |value: Pixels| px((f32::from(value) * scale).ceil() / scale);
        let origin = bounds.origin.map(ceil);
        let cols = ((bounds.right() - origin.x) / width) as u16;
        let rows = ((bounds.bottom() - origin.y) / height) as u16;
        Self {
            bounds,
            origin,
            cell: size(width, height),
            font_size,
            cols: cols.clamp(2, i16::MAX as u16),
            rows: rows.clamp(1, i16::MAX as u16),
        }
    }

    pub(crate) fn resize(self, terminal: &Terminal, scale: f32) {
        if self.bounds.size.width > px(0.) && self.bounds.size.height > px(0.) {
            terminal.set_pixel_scale(scale);
            terminal.resize(TerminalSize {
                cols: self.cols,
                rows: self.rows,
                cell_width: self.cell.width.into(),
                cell_height: self.cell.height.into(),
            });
        }
    }

    pub(crate) fn cell_at(self, position: Point<Pixels>) -> (usize, usize, Side) {
        let offset = position - self.origin;
        let x = (offset.x / self.cell.width).clamp(0.0, f32::from(self.cols) - 0.01);
        let col = x as usize;
        let row = ((offset.y / self.cell.height) as usize).min(usize::from(self.rows - 1));
        let side = if x.fract() < 0.5 { Side::Left } else { Side::Right };
        (col, row, side)
    }

    fn origin_at(self, col: usize, row: i32) -> Point<Pixels> {
        self.origin + point(self.cell.width * col as f32, self.cell.height * row as f32)
    }

    fn rect(self, col: usize, row: i32, width: f32) -> Bounds<Pixels> {
        Bounds::new(self.origin_at(col, row), size(self.cell.width * width, self.cell.height))
    }

    pub(crate) fn cursor_bounds(self, terminal: &Terminal) -> Bounds<Pixels> {
        terminal.with_content(|term| {
            let content = term.renderable_content();
            let p = content.cursor.point;
            let row = (p.line.0 + content.display_offset as i32).clamp(0, i32::from(self.rows) - 1);
            self.rect(p.column.0, row, 1.)
        })
    }
}

pub(crate) struct Palette {
    pub(crate) osc: OscPalette,
    selection: Hsla,
    on_cursor: Hsla,
    highlight: Hsla,
    current: Hsla,
    faint: Hsla,
}

impl Palette {
    pub(crate) fn new(theme: &Theme) -> Self {
        fn packed(color: Hsla) -> u32 {
            let Rgba { r, g, b, .. } = color.into();
            let bytes = [0.0, r, g, b].map(|c| (c * 255.0).round() as u8);
            u32::from_be_bytes(bytes)
        }
        let normal = [
            theme.surface,
            theme.hue(Hue::Red),
            theme.hue(Hue::Green),
            theme.hue(Hue::Yellow),
            theme.hue(Hue::Blue),
            theme.hue(Hue::Pink),
            theme.hue(Hue::Cyan),
            theme.text,
        ]
        .map(packed);
        Self {
            osc: OscPalette {
                ansi: std::array::from_fn(|i| normal.get(i % 8).copied().unwrap_or_default()),
                foreground: packed(theme.text),
                background: packed(theme.background),
                cursor: packed(theme.accent),
            },
            selection: theme.selection,
            on_cursor: theme.on_accent,
            highlight: theme.highlight,
            current: theme.accent.opacity(0.6),
            faint: theme.text_faint,
        }
    }

    fn resolve(&self, colors: &Colors, color: Color) -> Hsla {
        let idx = match color {
            Color::Spec(c) => return rgb(u32::from_be_bytes([0, c.r, c.g, c.b])).into(),
            Color::Named(n) => n as usize,
            Color::Indexed(i) => usize::from(i),
        };
        if let Some(c) = colors[idx] {
            return rgb(u32::from_be_bytes([0, c.r, c.g, c.b])).into();
        }
        let packed = match color {
            Color::Named(NamedColor::Background) => self.osc.background,
            Color::Named(NamedColor::Cursor) => self.osc.cursor,
            Color::Named(n) if (NamedColor::DimBlack..=NamedColor::DimWhite).contains(&n) => {
                return self.resolve(colors, Color::Named(n.to_bright()));
            }
            _ if idx < 256 => self.osc.ansi.get(idx).copied().unwrap_or_else(|| xterm_palette_color(idx)),
            _ => self.osc.foreground,
        };
        rgb(packed).into()
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Face {
    fg: Hsla,
    flags: Flags,
    underline: Option<Hsla>,
}

struct Text {
    col: usize,
    row: i32,
    value: String,
    face: Face,
    ascii: bool,
}

impl Text {
    fn paint(self, grid: Grid, font: &Font, window: &mut Window, cx: &mut App) {
        let Face { fg, flags, underline } = self.face;
        let mut font = font.clone();
        if flags.contains(Flags::BOLD) {
            font.weight = FontWeight::BOLD;
        }
        if flags.contains(Flags::ITALIC) {
            font.style = FontStyle::Italic;
        }
        let run = TextRun {
            len: self.value.len(),
            font,
            color: fg,
            background_color: None,
            underline: underline.map(|color| UnderlineStyle {
                color: Some(color),
                thickness: px(1.),
                wavy: flags.contains(Flags::UNDERCURL),
            }),
            strikethrough: flags
                .contains(Flags::STRIKEOUT)
                .then_some(StrikethroughStyle { color: Some(fg), thickness: px(1.) }),
        };
        let force_width = self.ascii.then_some(grid.cell.width);
        let line = window.text_system().shape_line(self.value.into(), grid.font_size, &[run], force_width);
        let _ = line.paint(grid.origin_at(self.col, self.row), grid.cell.height, window, cx);
    }
}

enum Glyph {
    Text(Text),
    Box { col: usize, row: i32, ch: char, fg: Hsla },
}

struct Frame {
    background: Hsla,
    fills: Vec<(Bounds<Pixels>, Hsla)>,
    glyphs: Vec<Glyph>,
    cursor: Option<(Bounds<Pixels>, Hsla)>,
}

impl Frame {
    fn read(
        grid: Grid,
        terminal: &Terminal,
        palette: &Palette,
        focused: bool,
        (matches, current): (&[SearchMatch], usize),
        scale: f32,
    ) -> Self {
        terminal.with_content(|term| {
            let content = term.renderable_content();
            let color = |c| palette.resolve(content.colors, c);
            let background = color(Color::Named(NamedColor::Background));
            let mut frame = Self { background, fills: Vec::new(), glyphs: Vec::new(), cursor: None };
            let cursor = content.cursor;
            for indexed in content.display_iter {
                let cell = indexed.cell;
                let col = indexed.point.column.0;
                let row = indexed.point.line.0 + content.display_offset as i32;
                let flags = cell.flags;
                let width = if flags.contains(Flags::WIDE_CHAR) { 2. } else { 1. };
                let mut fg = color(cell.fg);
                let mut bg = color(cell.bg);
                if flags.contains(Flags::INVERSE) {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if flags.contains(Flags::DIM) {
                    fg = bg.blend(fg.opacity(0.5));
                }
                // Matches do not overlap and are in order: the first that ends here or later is the one.
                let at = matches.partition_point(|found| found.end < indexed.point);
                if matches.get(at).is_some_and(|found| found.start <= indexed.point) {
                    bg = bg.blend(palette.highlight);
                    if at == current {
                        bg = bg.blend(palette.current);
                    }
                }
                let (r, g, b) = RESTORED_MARK;
                if cell.underline_color() == Some(Color::Spec(Rgb { r, g, b })) {
                    fg = palette.faint;
                }
                if content.selection.is_some_and(|s| s.contains(indexed.point)) {
                    bg = bg.blend(palette.selection);
                }
                if bg != background {
                    frame.push_fill(grid.rect(col, row, 1.), bg);
                }

                if flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                    continue;
                }
                if cursor.shape != CursorShape::Hidden && indexed.point == cursor.point {
                    let mut bounds = grid.rect(col, row, width);
                    if focused {
                        fg = palette.on_cursor;
                    } else {
                        bounds.size.width = px(2. / scale);
                    }
                    frame.cursor = Some((bounds, color(Color::Named(NamedColor::Cursor))));
                }

                let underline =
                    flags.intersects(Flags::ALL_UNDERLINES).then(|| cell.underline_color().map_or(fg, color));
                if flags.contains(Flags::HIDDEN)
                    || (cell.c == ' ' && underline.is_none() && !flags.contains(Flags::STRIKEOUT))
                    || cell.c.is_control()
                {
                    continue;
                }
                if width == 1. && is_box_char(cell.c) {
                    frame.glyphs.push(Glyph::Box { col, row, ch: cell.c, fg });
                    continue;
                }

                let zero_width = cell.zerowidth();
                let ascii = width == 1. && cell.c.is_ascii() && zero_width.is_none();
                let style = Flags::BOLD | Flags::ITALIC | Flags::STRIKEOUT | Flags::UNDERCURL;
                let face = Face { fg, flags: flags & style, underline };
                if ascii
                    && let Some(Glyph::Text(last)) = frame.glyphs.last_mut()
                    && last.ascii
                    && last.face == face
                    && last.row == row
                    && last.col + last.value.len() == col
                {
                    last.value.push(cell.c);
                    continue;
                }
                let mut value = String::new();
                value.push(cell.c);
                if let Some(marks) = zero_width {
                    value.extend(marks.iter().copied().filter(|ch| !ch.is_control()));
                }
                frame.glyphs.push(Glyph::Text(Text { col, row, value, face, ascii }));
            }
            frame
        })
    }

    fn push_fill(&mut self, bounds: Bounds<Pixels>, color: Hsla) {
        if let Some((last, previous)) = self.fills.last_mut()
            && *previous == color
            && last.origin.y == bounds.origin.y
            && last.right() == bounds.origin.x
        {
            last.size.width += bounds.size.width;
        } else {
            self.fills.push((bounds, color));
        }
    }
}

impl Grid {
    pub(crate) fn paint(
        self,
        terminal: &Terminal,
        palette: &Palette,
        font: &Font,
        focused: bool,
        marks: (&[SearchMatch], usize),
        window: &mut Window,
        cx: &mut App,
    ) {
        let frame = Frame::read(self, terminal, palette, focused, marks, window.scale_factor());
        window.paint_quad(fill(self.bounds, frame.background));
        for (bounds, color) in frame.fills.into_iter().chain(frame.cursor) {
            window.paint_quad(fill(bounds, color));
        }
        for glyph in frame.glyphs {
            match glyph {
                Glyph::Text(text) => text.paint(self, font, window, cx),
                Glyph::Box { col, row, ch, fg } => {
                    paint_box_char(ch, self.origin_at(col, row), self.cell.width, self.cell.height, fg, window);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dim_colors_follow_ansi_overrides_but_not_truecolor() {
        let palette = Palette::new(&Theme::dark());
        let mut colors = Colors::default();
        let dim = Color::Named(NamedColor::DimRed);
        assert_eq!(palette.resolve(&colors, dim), palette.resolve(&colors, Color::Indexed(1)));
        colors[NamedColor::Red] = Some(Rgb { r: 12, g: 34, b: 56 });
        assert_eq!(palette.resolve(&colors, dim), Hsla::from(rgb(0x0c2238)));
        assert_eq!(palette.resolve(&colors, Color::Indexed(1)), Hsla::from(rgb(0x0c2238)));
        assert_eq!(palette.resolve(&colors, Color::Spec(Rgb { r: 255, g: 0, b: 0 })), Hsla::from(rgb(0xff0000)));
    }
}
