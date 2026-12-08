//! A block that exists only in tests. It owns the HTML lines of a test note and
//! answers every place a block plugs in, visibly, so that each seam of the
//! editor has a headless test of its own in `src/lib.rs`.

use std::ops::Range;

use gpui::{
    AnyElement, Bounds, Context, InteractiveElement, IntoElement, MouseButton, Pixels, Point, Styled, WindowTextSystem,
    div, fill, point, px, size,
};
use olivin_markdown::syntax::Line;

use super::{Answer, Click, Edit, Keys, Own, Painted, Space, Stage};
use crate::Editor;
use crate::EditorEvent;
use crate::inline::{self, Face};

/// What the probe keeps between frames, and what its tests read back.
#[derive(Default)]
pub struct State {
    /// Draw below the text instead of in place of it.
    pub below: bool,
    /// Its menu is open.
    pub menu: bool,
    /// How many times it was painted, before and after the text of its line.
    pub before: usize,
    pub after: usize,
    pub painted_bounds: Option<Bounds<Pixels>>,
    pub painted_own: Option<Bounds<Pixels>>,
    /// The space it was last asked for in `own`: width, font size, line height.
    pub space: Option<(Pixels, Pixels, Pixels)>,
    /// How many lines the last shaping of `own` returned.
    pub shaped: usize,
}

pub fn keys(_line: &Line, _state: &mut State, _selection: Option<&Range<usize>>) -> Keys {
    Keys {
        enter: Some(Edit::Insert("<enter>".to_owned())),
        shift_enter: Some(Edit::Insert("<shift-enter>".to_owned())),
        tab: Some(Edit::Insert("<tab>".to_owned())),
        shift_tab: Some(Edit::Insert("<shift-tab>".to_owned())),
        backspace: Some(Edit::Insert("<backspace>".to_owned())),
        delete: Some(Edit::Insert("<delete>".to_owned())),
    }
}

pub fn typed(_line: &Line, _state: &mut State, text: &str, _selection: Range<usize>) -> Option<Edit> {
    Some(Edit::Insert(format!("<typed {text}>")))
}

/// A move into the line lands on its start; a move out of it is allowed.
pub fn allowed(line: &Line, _state: &mut State, from: usize, to: usize) -> Option<usize> {
    let inside = to > line.range.start && to < line.range.end;
    (from < to && inside).then_some(line.range.start)
}

pub fn own(line: &Line, state: &mut State, space: &Space<'_>, text_system: &WindowTextSystem) -> Option<Own> {
    state.space = Some((space.width, space.font_size, space.line_height));
    let text = "<test>";
    let run = inline::text_run(space.style, text.len(), Face::mono(inline::Tone::Muted));
    state.shaped =
        text_system.shape_text(text.into(), space.font_size, &[run], None, None).map_or(0, |lines| lines.len());
    Some(Own { height: px(48.), instead: !state.below && line.range.end > line.range.start })
}

pub fn paint(_line: &Line, state: &mut State, stage: Stage, painted: &mut Painted<'_>) {
    match stage {
        Stage::Before => state.before += 1,
        Stage::After => {
            state.after += 1;
            return;
        }
    }
    state.painted_bounds = Some(painted.bounds);
    state.painted_own = painted.own;
    let bounds = painted.own.unwrap_or(painted.bounds);
    painted.window.paint_quad(fill(bounds, painted.style.surface));
}

pub fn caret(line: &Line, _state: &mut State, _space: &Space<'_>, offset: usize) -> Option<Point<Pixels>> {
    let steps = offset.saturating_sub(line.range.start) as f32;
    Some(point(px(10.) * steps, px(4.)))
}

pub fn offset_at(line: &Line, _state: &mut State, _space: &Space<'_>, point: Point<Pixels>) -> Option<usize> {
    let steps = (point.x / px(10.)).max(0.) as usize;
    Some((line.range.start + steps).min(line.range.end))
}

pub fn rects(
    _line: &Line,
    _state: &mut State,
    _space: &Space<'_>,
    range: &Range<usize>,
) -> Option<Vec<Bounds<Pixels>>> {
    let width = range.end.saturating_sub(range.start) as f32;
    Some(vec![Bounds::new(point(px(0.), px(0.)), size(px(10.) * width, px(8.)))])
}

pub fn click(line: &Line, state: &mut State, click: &Click) -> Answer {
    let caret = line.range.start + "<click>".len();
    match click.button {
        // A shifted click is left to the editor.
        MouseButton::Left if click.modifiers.shift => Answer::Pass,
        // A secondary click replaces the text of the line, and says so again the
        // same way should a listener run twice for one click.
        MouseButton::Left if click.modifiers.secondary() => {
            Answer::Edit(Edit::Replace { range: line.range.clone(), text: "<click>".to_owned(), select: caret..caret })
        }
        // A plain left click only opens the menu, and keeps it open.
        MouseButton::Left => {
            state.menu = true;
            Answer::Repaint
        }
        MouseButton::Right => Answer::Event(EditorEvent::OpenUrl("probe://click".to_owned())),
        _ => Answer::Pass,
    }
}

pub fn element(state: &mut State, _cx: &mut Context<Editor>) -> Option<AnyElement> {
    state.menu.then(|| div().debug_selector(|| "probe-menu".to_owned()).size(px(10.)).into_any_element())
}
