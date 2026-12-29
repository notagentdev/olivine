//! Text companion characters absent from STIX Two Math. The base letters
//! come from the formula font at its current script size. The extra strokes
//! use the same coordinates for display and SVG export.

use std::borrow::Cow;

use latex_rust::{BoxContent, Dim, MathBox};

use super::boxes::em;

pub(super) const MARK: u8 = 6;

fn base(ch: char) -> Option<(u8, char)> {
    Some(match ch {
        '฿' => (1, 'B'),
        '₡' => (2, 'C'),
        '₲' => (3, 'G'),
        '₦' => (4, 'N'),
        '₱' => (5, 'P'),
        '₩' => (6, 'W'),
        '‽' => (7, '?'),
        '⸘' => (8, '¿'),
        '⁅' => (9, 'I'),
        '⁆' => (10, 'I'),
        '🄯' => (11, '©'),
        '\u{2060}' => (12, 'I'),
        _ => return None,
    })
}

/// A text run in the backend is literal. Close and resume it around a
/// composite symbol so that the marker itself is parsed as a math command.
pub(super) fn marked(source: &str) -> Cow<'_, str> {
    if !source.chars().any(|ch| base(ch).is_some()) {
        return Cow::Borrowed(source);
    }
    let mut out = String::new();
    let mut text = None;
    let mut depth = 0usize;
    let mut escaped = false;
    for (index, ch) in source.char_indices() {
        if let Some((id, letter)) = base(ch) {
            let in_text = text.is_some_and(|(level, _)| level == depth);
            if in_text {
                out.push('}');
            }
            out.push_str(&format!(r"\textcolor[RGB]{{1,{MARK},{id}}}{{\text{{{letter}}}}}"));
            if let Some((_, command)) = text.filter(|_| in_text) {
                out.push_str(command);
                out.push('{');
            }
        } else {
            if !escaped && ch == '{' {
                depth += 1;
                let prefix = source.get(..index).unwrap_or_default();
                if let Some(command) =
                    [r"\text", r"\mbox", r"\textrm", r"\textnormal"].into_iter().find(|c| prefix.ends_with(c))
                {
                    text = Some((depth, command));
                }
            } else if !escaped && ch == '}' {
                if text.is_some_and(|(level, _)| level == depth) {
                    text = None;
                }
                depth = depth.saturating_sub(1);
            }
            out.push(ch);
        }
        escaped = !escaped && ch == '\\';
    }
    Cow::Owned(out)
}

/// A line segment in em. A character is a single overlap box, so extra
/// strokes leave the base letter's advance and its neighbours unchanged.
pub(super) fn draw(id: u8, letter: MathBox) -> MathBox {
    if id == 12 {
        return MathBox::empty();
    }
    let width = em(&letter.width);
    let above = em(&letter.height);
    let below = em(&letter.depth);
    let height = above + below;
    let dim = |v: f32| Dim::from_ieee32_bits(v.to_bits());
    let mut parts = if matches!(id, 9..=11) { Vec::new() } else { vec![letter] };
    let mut line = |x1: f32, y1: f32, x2: f32, y2: f32| {
        let mut stroke = MathBox::empty();
        stroke.content = BoxContent::Line {
            x1: dim(width * x1),
            y1: dim(height * y1 - below),
            x2: dim(width * x2),
            y2: dim(height * y2 - below),
            thickness: dim(height * 0.058),
        };
        parts.push(stroke);
    };
    match id {
        1 | 3 => line(0.47, -0.12, 0.47, 1.12),
        2 => {
            line(0.28, -0.10, 0.56, 1.1);
            line(0.44, -0.10, 0.72, 1.1);
        }
        4..=6 => {
            let center = if id == 5 { 0.72 } else { 0.51 };
            for y in [center - 0.085, center + 0.085] {
                line(0., y, 1., y);
            }
        }
        7 => line(0.49, 0.24, 0.49, 0.95),
        8 => line(0.51, 0.05, 0.51, 0.76),
        9 | 10 => {
            let (edge, arm, bar) = if id == 9 { (0.18, 0.8, 0.95) } else { (0.82, 0.2, 0.05) };
            line(edge, 0., edge, 1.);
            line(edge, 0., arm, 0.);
            line(edge, 1., arm, 1.);
            line(edge, 0.5, bar, 0.5);
        }
        11 => {
            // Copyleft: a reversed C inside a circle.
            for (radius, start, end) in [(0.46, 0, 36), (0.27, -13, 13)] {
                let point = |n: i32| {
                    let angle = n as f32 * std::f32::consts::TAU / 36.;
                    (0.5 + radius * angle.cos(), 0.5 + radius * angle.sin())
                };
                for step in start..end {
                    let (x, y) = point(step);
                    let (u, v) = point(step + 1);
                    line(x, y, u, v);
                }
            }
        }
        _ => {}
    }
    let extra = if id <= 3 { height * 0.15 } else { 0. };
    MathBox {
        width: dim(width),
        height: dim(above + extra),
        depth: dim(below + extra),
        content: BoxContent::Overlap(parts),
        ..MathBox::empty()
    }
}
