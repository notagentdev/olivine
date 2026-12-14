// Ported from NotTerm (MIT), crates/notterm-view/src/elements/box_drawing.rs.

//! Box-drawing lines (U+2500–U+257F) and block elements (U+2580–U+259F)
//! painted as cell-exact shapes instead of font glyphs, like kitty's
//! `BOX_FONT`. A font's glyph extents never match the cell exactly, so glyph
//! borders and scrollbars show seams between rows; shapes computed from the
//! cell itself tile without gaps.
//!
//! Geometry follows kitty (`kitty/decorations.c`): line thickness from
//! `box_drawing_scale` (light 1pt, heavy 2pt, double gap 1.5pt), block
//! eighths from `eight_range`. All coordinates are whole device pixels.

use gpui::{Bounds, Hsla, PathBuilder, Pixels, Point, Window, fill, point, px, size};

/// Weight of one arm of a box-drawing character.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Arm {
    None,
    Light,
    Heavy,
    Double,
}

use Arm::{Double as D, Heavy as H, Light as L, None as N};

/// Arms of U+2500..=U+257F as [up, right, down, left]. Dashed lines,
/// rounded corners and diagonals are special-cased in `paint_box_char`.
fn arms(c: char) -> Option<[Arm; 4]> {
    Some(match c {
        '─' => [N, L, N, L],
        '━' => [N, H, N, H],
        '│' => [L, N, L, N],
        '┃' => [H, N, H, N],
        '┌' => [N, L, L, N],
        '┍' => [N, H, L, N],
        '┎' => [N, L, H, N],
        '┏' => [N, H, H, N],
        '┐' => [N, N, L, L],
        '┑' => [N, N, L, H],
        '┒' => [N, N, H, L],
        '┓' => [N, N, H, H],
        '└' => [L, L, N, N],
        '┕' => [L, H, N, N],
        '┖' => [H, L, N, N],
        '┗' => [H, H, N, N],
        '┘' => [L, N, N, L],
        '┙' => [L, N, N, H],
        '┚' => [H, N, N, L],
        '┛' => [H, N, N, H],
        '├' => [L, L, L, N],
        '┝' => [L, H, L, N],
        '┞' => [H, L, L, N],
        '┟' => [L, L, H, N],
        '┠' => [H, L, H, N],
        '┡' => [H, H, L, N],
        '┢' => [L, H, H, N],
        '┣' => [H, H, H, N],
        '┤' => [L, N, L, L],
        '┥' => [L, N, L, H],
        '┦' => [H, N, L, L],
        '┧' => [L, N, H, L],
        '┨' => [H, N, H, L],
        '┩' => [H, N, L, H],
        '┪' => [L, N, H, H],
        '┫' => [H, N, H, H],
        '┬' => [N, L, L, L],
        '┭' => [N, L, L, H],
        '┮' => [N, H, L, L],
        '┯' => [N, H, L, H],
        '┰' => [N, L, H, L],
        '┱' => [N, L, H, H],
        '┲' => [N, H, H, L],
        '┳' => [N, H, H, H],
        '┴' => [L, L, N, L],
        '┵' => [L, L, N, H],
        '┶' => [L, H, N, L],
        '┷' => [L, H, N, H],
        '┸' => [H, L, N, L],
        '┹' => [H, L, N, H],
        '┺' => [H, H, N, L],
        '┻' => [H, H, N, H],
        '┼' => [L, L, L, L],
        '┽' => [L, L, L, H],
        '┾' => [L, H, L, L],
        '┿' => [L, H, L, H],
        '╀' => [H, L, L, L],
        '╁' => [L, L, H, L],
        '╂' => [H, L, H, L],
        '╃' => [H, L, L, H],
        '╄' => [H, H, L, L],
        '╅' => [L, L, H, H],
        '╆' => [L, H, H, L],
        '╇' => [H, H, L, H],
        '╈' => [L, H, H, H],
        '╉' => [H, L, H, H],
        '╊' => [H, H, H, L],
        '╋' => [H, H, H, H],
        '═' => [N, D, N, D],
        '║' => [D, N, D, N],
        '╒' => [N, D, L, N],
        '╓' => [N, L, D, N],
        '╔' => [N, D, D, N],
        '╕' => [N, N, L, D],
        '╖' => [N, N, D, L],
        '╗' => [N, N, D, D],
        '╘' => [L, D, N, N],
        '╙' => [D, L, N, N],
        '╚' => [D, D, N, N],
        '╛' => [L, N, N, D],
        '╜' => [D, N, N, L],
        '╝' => [D, N, N, D],
        '╞' => [L, D, L, N],
        '╟' => [D, L, D, N],
        '╠' => [D, D, D, N],
        '╡' => [L, N, L, D],
        '╢' => [D, N, D, L],
        '╣' => [D, N, D, D],
        '╤' => [N, D, L, D],
        '╥' => [N, L, D, L],
        '╦' => [N, D, D, D],
        '╧' => [L, D, N, D],
        '╨' => [D, L, N, L],
        '╩' => [D, D, N, D],
        '╪' => [L, D, L, D],
        '╫' => [D, L, D, L],
        '╬' => [D, D, D, D],
        '╴' => [N, N, N, L],
        '╵' => [L, N, N, N],
        '╶' => [N, L, N, N],
        '╷' => [N, N, L, N],
        '╸' => [N, N, N, H],
        '╹' => [H, N, N, N],
        '╺' => [N, H, N, N],
        '╻' => [N, N, H, N],
        '╼' => [N, H, N, L],
        '╽' => [L, N, H, N],
        '╾' => [N, L, N, H],
        '╿' => [H, N, L, N],
        _ => return None,
    })
}

/// Dashed lines: (horizontal, heavy, dash count).
fn dashes(c: char) -> Option<(bool, bool, i32)> {
    Some(match c {
        '┄' => (true, false, 3),
        '┅' => (true, true, 3),
        '┆' => (false, false, 3),
        '┇' => (false, true, 3),
        '┈' => (true, false, 4),
        '┉' => (true, true, 4),
        '┊' => (false, false, 4),
        '┋' => (false, true, 4),
        '╌' => (true, false, 2),
        '╍' => (true, true, 2),
        '╎' => (false, false, 2),
        '╏' => (false, true, 2),
        _ => return None,
    })
}

/// True if `c` is painted by `paint_box_char` rather than the font.
pub(crate) fn is_box_char(c: char) -> bool {
    matches!(c, '\u{2500}'..='\u{2570}' | '\u{2574}'..='\u{259f}')
}

/// kitty's `eight_range`: the device-pixel span of eighth `which` in `size`,
/// with leftover pixels spread from the middle out so the 8 spans tile.
fn eighth(size: i32, which: i32) -> (i32, i32) {
    let t = (size / 8).max(1);
    let block = t * 8;
    if block == size {
        return (t * which, t * (which + 1));
    }
    if block > size {
        let start = (which * t).min((size - t).max(0));
        return (start, start + t);
    }
    let extra = (size - block) as usize;
    let mut extra_columns = [3, 4, 2, 5, 6, 1, 7, 0].into_iter().take(extra);
    let start = t * which + extra_columns.clone().filter(|&i| i < which).count() as i32;
    (start, start + t + i32::from(extra_columns.any(|i| i == which)))
}

/// Paints into one cell, in device pixels relative to the cell origin.
struct Cell<'a> {
    origin: Point<Pixels>,
    scale: f32,
    w: i32,
    h: i32,
    color: Hsla,
    window: &'a mut Window,
}

impl Cell<'_> {
    fn to_px(&self, v: f32) -> Pixels {
        px(v / self.scale)
    }

    /// Fill the device-pixel rect [x1, x2) × [y1, y2), clipped to the cell.
    fn rect(&mut self, x1: i32, y1: i32, x2: i32, y2: i32, alpha: f32) {
        let (x1, x2) = (x1.clamp(0, self.w), x2.clamp(0, self.w));
        let (y1, y2) = (y1.clamp(0, self.h), y2.clamp(0, self.h));
        if x2 <= x1 || y2 <= y1 {
            return;
        }
        let bounds = Bounds::new(
            point(self.origin.x + self.to_px(x1 as f32), self.origin.y + self.to_px(y1 as f32)),
            size(self.to_px((x2 - x1) as f32), self.to_px((y2 - y1) as f32)),
        );
        let mut color = self.color;
        color.a *= alpha;
        self.window.paint_quad(fill(bounds, color));
    }

    /// Eighths of the cell: rows (horizontal bars) or columns.
    fn eighths(&mut self, horizontal: bool, which: &[i32]) {
        for &i in which {
            if horizontal {
                let (y1, y2) = eighth(self.h, i);
                self.rect(0, y1, self.w, y2, 1.0);
            } else {
                let (x1, x2) = eighth(self.w, i);
                self.rect(x1, 0, x2, self.h, 1.0);
            }
        }
    }

    /// Line thickness in device pixels for kitty's `box_drawing_scale` points.
    fn thickness(&self, pts: f32) -> i32 {
        ((pts * self.scale).ceil() as i32).max(1)
    }
}

/// Paint `c` filling the cell at `origin` (`cell_width` × `line_height`,
/// whole device pixels). Returns false when `c` is left to the font.
pub(crate) fn paint_box_char(
    c: char,
    origin: Point<Pixels>,
    cell_width: Pixels,
    line_height: Pixels,
    color: Hsla,
    window: &mut Window,
) -> bool {
    let scale = window.scale_factor();
    let mut cell = Cell {
        origin,
        scale,
        w: (f32::from(cell_width) * scale).round() as i32,
        h: (f32::from(line_height) * scale).round() as i32,
        color,
        window,
    };
    let (w, h) = (cell.w, cell.h);

    // Block elements.
    match c {
        '▀' => cell.eighths(true, &[0, 1, 2, 3]),
        '▁'..='▇' => {
            let n = c as i32 - '▀' as i32; // 1..=7 eighths from the bottom
            let from = 8 - n;
            cell.eighths(true, &(from..8).collect::<Vec<_>>());
        }
        '█' => cell.rect(0, 0, w, h, 1.0),
        '▉'..='▏' => {
            let n = '█' as i32 + 8 - c as i32; // 7..=1 eighths from the left
            cell.eighths(false, &(0..n).collect::<Vec<_>>());
        }
        '▐' => cell.eighths(false, &[4, 5, 6, 7]),
        '░' => cell.rect(0, 0, w, h, 0.25),
        '▒' => cell.rect(0, 0, w, h, 0.5),
        '▓' => cell.rect(0, 0, w, h, 0.75),
        '▔' => cell.eighths(true, &[0]),
        '▕' => cell.eighths(false, &[7]),
        '▖'..='▟' => {
            let (hw, hh) = (w / 2, h / 2);
            // Quadrants as upper-left, upper-right, lower-left, lower-right.
            let [ul, ur, ll, lr] = match c {
                '▖' => [false, false, true, false],
                '▗' => [false, false, false, true],
                '▘' => [true, false, false, false],
                '▙' => [true, false, true, true],
                '▚' => [true, false, false, true],
                '▛' => [true, true, true, false],
                '▜' => [true, true, false, true],
                '▝' => [false, true, false, false],
                '▞' => [false, true, true, false],
                _ => [false, true, true, true], // '▟'
            };
            if ul {
                cell.rect(0, 0, hw, hh, 1.0);
            }
            if ur {
                cell.rect(hw, 0, w, hh, 1.0);
            }
            if ll {
                cell.rect(0, hh, hw, h, 1.0);
            }
            if lr {
                cell.rect(hw, hh, w, h, 1.0);
            }
        }
        _ => return paint_lines(c, &mut cell),
    }
    true
}

fn paint_lines(c: char, cell: &mut Cell) -> bool {
    let (w, h) = (cell.w, cell.h);
    let (cx, cy) = (w / 2, h / 2);
    let light = cell.thickness(1.0);
    let heavy = cell.thickness(2.0);
    let gap = cell.thickness(1.5);
    let weight = |arm: Arm| if arm == H { heavy } else { light };

    if let Some((horizontal, is_heavy, count)) = dashes(c) {
        let t = if is_heavy { heavy } else { light };
        let len = if horizontal { w } else { h };
        for i in 0..count {
            let (start, end) = (len * i / count, len * (i + 1) / count);
            let dash_gap = ((end - start) / 4).max(1);
            let (a, b) = (start + dash_gap / 2, end - (dash_gap - dash_gap / 2));
            if horizontal {
                cell.rect(a, cy - t / 2, b, cy - t / 2 + t, 1.0);
            } else {
                cell.rect(cx - t / 2, a, cx - t / 2 + t, b, 1.0);
            }
        }
        return true;
    }

    if let Some(corner) = match c {
        '╭' => Some((false, false)),
        '╮' => Some((true, false)),
        '╯' => Some((true, true)),
        '╰' => Some((false, true)),
        _ => None,
    } {
        paint_rounded_corner(cell, corner, light);
        return true;
    }

    let Some([up, right, down, left]) = arms(c) else {
        return false;
    };

    // Half extent of a single line, measured from the cell centre.
    let half = |t: i32| t - t / 2;
    let single_ext = |a: Arm, b: Arm| {
        [a, b].into_iter().filter(|&arm| arm == L || arm == H).map(|arm| half(weight(arm))).max().unwrap_or(0)
    };
    let horiz_double = left == D || right == D;
    let vert_double = up == D || down == D;
    let (top_line, bottom_line) = (cy - gap - light / 2, cy + gap - light / 2);
    let (left_line, right_line) = (cx - gap - light / 2, cx + gap - light / 2);

    // Single (light or heavy) arms reach into the centre far enough to join
    // their perpendicular neighbours. Meeting a double line without an
    // opposite arm, they stop at its nearer line where it runs through (╤)
    // and at its farther line in a corner (╒).
    let horiz_through = left != N && right != N;
    let vert_through = up != N && down != N;
    if matches!(up, L | H) {
        let t = weight(up);
        let end = match (horiz_double && down == N, horiz_through) {
            (true, true) => top_line + light,
            (true, false) => bottom_line + light,
            (false, _) => cy + single_ext(left, right),
        };
        cell.rect(cx - t / 2, 0, cx - t / 2 + t, end, 1.0);
    }
    if matches!(down, L | H) {
        let t = weight(down);
        let start = match (horiz_double && up == N, horiz_through) {
            (true, true) => bottom_line,
            (true, false) => top_line,
            (false, _) => cy - single_ext(left, right),
        };
        cell.rect(cx - t / 2, start, cx - t / 2 + t, h, 1.0);
    }
    if matches!(left, L | H) {
        let t = weight(left);
        let end = match (vert_double && right == N, vert_through) {
            (true, true) => left_line + light,
            (true, false) => right_line + light,
            (false, _) => cx + single_ext(up, down),
        };
        cell.rect(0, cy - t / 2, end, cy - t / 2 + t, 1.0);
    }
    if matches!(right, L | H) {
        let t = weight(right);
        let start = match (vert_double && left == N, vert_through) {
            (true, true) => right_line,
            (true, false) => left_line,
            (false, _) => cx - single_ext(up, down),
        };
        cell.rect(start, cy - t / 2, w, cy - t / 2 + t, 1.0);
    }

    // Where a double arm's line starts (towards the centre) given the arm on
    // its own side (`near`) and on the opposite side (`far`) of the
    // perpendicular axis, plus whether the arm continues straight through.
    // `inner`/`outer` are the perpendicular double lines nearer/farther.
    let double_reach = |near: Arm, far: Arm, through: bool, inner: i32, outer: i32, single: i32| match near {
        D => inner,
        L | H => single,
        N => match far {
            D => outer,
            L | H => single,
            N if through => outer,
            N => -1,
        },
    };

    if right == D {
        // Lines start at an x; -1 means "at the centre".
        for (line_y, near, far) in [(top_line, up, down), (bottom_line, down, up)] {
            let single = cx - weight(if near != N { near } else { far }) / 2;
            let x = double_reach(near, far, left != N, right_line, left_line, single);
            let x = if x < 0 { cx } else { x };
            cell.rect(x, line_y, w, line_y + light, 1.0);
        }
    }
    if left == D {
        for (line_y, near, far) in [(top_line, up, down), (bottom_line, down, up)] {
            let t = weight(if near != N { near } else { far });
            let single = cx - t / 2 + t;
            let x = double_reach(near, far, right != N, left_line + light, right_line + light, single);
            let x = if x < 0 { cx } else { x };
            cell.rect(0, line_y, x, line_y + light, 1.0);
        }
    }
    if down == D {
        for (line_x, near, far) in [(left_line, left, right), (right_line, right, left)] {
            let single = cy - weight(if near != N { near } else { far }) / 2;
            let y = double_reach(near, far, up != N, bottom_line, top_line, single);
            let y = if y < 0 { cy } else { y };
            cell.rect(line_x, y, line_x + light, h, 1.0);
        }
    }
    if up == D {
        for (line_x, near, far) in [(left_line, left, right), (right_line, right, left)] {
            let t = weight(if near != N { near } else { far });
            let single = cy - t / 2 + t;
            let y = double_reach(near, far, down != N, top_line + light, bottom_line + light, single);
            let y = if y < 0 { cy } else { y };
            cell.rect(line_x, 0, line_x + light, y, 1.0);
        }
    }
    true
}

/// ╭ ╮ ╯ ╰: a quarter arc joining the vertical and horizontal centre lines.
/// `(to_left, to_top)` say which edges the corner opens towards.
fn paint_rounded_corner(cell: &mut Cell, (to_left, to_top): (bool, bool), t: i32) {
    let (w, h) = (cell.w as f32, cell.h as f32);
    // Centre lines match the rect lines: [c - t/2, c - t/2 + t).
    let cx = (cell.w / 2 - t / 2) as f32 + t as f32 / 2.0;
    let cy = (cell.h / 2 - t / 2) as f32 + t as f32 / 2.0;
    let r = cx.min(cy).min(w - cx).min(h - cy);
    let edge_x = if to_left { 0.0 } else { w };
    let edge_y = if to_top { 0.0 } else { h };
    let dir_x = if to_left { -1.0 } else { 1.0 };
    let dir_y = if to_top { -1.0 } else { 1.0 };

    let at = |x: f32, y: f32| point(cell.origin.x + px(x / cell.scale), cell.origin.y + px(y / cell.scale));
    let mut path = PathBuilder::stroke(px(t as f32 / cell.scale));
    path.move_to(at(cx, edge_y));
    path.line_to(at(cx, cy + dir_y * r));
    path.curve_to(at(cx + dir_x * r, cy), at(cx, cy));
    path.line_to(at(edge_x, cy));
    if let Ok(path) = path.build() {
        cell.window.paint_path(path, cell.color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn paint_handles_lines_and_blocks_but_leaves_diagonals_to_the_font(cx: &mut gpui::TestAppContext) {
        use gpui::Styled;
        let cx = cx.add_empty_window();
        cx.draw(Point::default(), size(px(400.), px(300.)), |_, _| {
            gpui::canvas(
                |_, _, _| (),
                |bounds, (), window, _| {
                    for (i, ch) in ('─'..='▟').chain(['A']).enumerate() {
                        let origin = bounds.origin + point(px((i % 16) as f32 * 20.), px((i / 16) as f32 * 24.));
                        for (w, h) in [(11., 19.), (1., 1.)] {
                            let handled = paint_box_char(ch, origin, px(w), px(h), gpui::white(), window);
                            assert_eq!(handled, !matches!(ch, '╱' | '╲' | '╳' | 'A'), "{ch}");
                            assert_eq!(handled, is_box_char(ch));
                        }
                    }
                },
            )
            .size_full()
        });
    }

    #[test]
    fn eighths_tile_the_cell() {
        for size in [7, 8, 15, 16, 17, 34, 35] {
            let mut pos = 0;
            for i in 0..8 {
                let (a, b) = eighth(size, i);
                if size >= 8 {
                    assert_eq!(a, pos, "size {size} eighth {i}");
                }
                assert!(b > a);
                pos = b;
            }
            if size >= 8 {
                assert_eq!(pos, size);
            }
        }
    }

    #[test]
    fn every_line_char_is_handled() {
        for c in '\u{2500}'..='\u{2570}' {
            assert!(
                arms(c).is_some() || dashes(c).is_some() || matches!(c, '╭' | '╮' | '╯' | '╰'),
                "{c:?} U+{:04X}",
                c as u32
            );
        }
        for c in '\u{2574}'..='\u{257f}' {
            assert!(arms(c).is_some(), "{c:?}");
        }
    }
}
