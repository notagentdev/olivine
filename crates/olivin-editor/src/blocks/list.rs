//! A list: the marker of an item is never hidden (rule 4). A bullet is drawn as
//! a dot, a number and a task box as the characters typed, and each level is
//! pushed in further so that the text of an item wraps under its own text.

use std::collections::HashMap;
use std::ops::Range;

use gpui::{
    AnyElement, Bounds, Context, MouseButton, Pixels, Point, TransformationMatrix, WindowTextSystem, fill, point, px,
    size,
};
use olivin_markdown::syntax::{Line, Prefix, Span, SpanKind, Syntax, Task};
use olivin_ui::{IconName, RADIUS_S, theme};

use super::{Answer, Caret, Click, Drawn, Edit, Keys, Own, Painted, Space, Stage};
use crate::Editor;
use crate::Mode;
use crate::display::Piece;
use crate::inline::{Face, Tone};

/// How far the text of a level is pushed in.
pub const INDENT: Pixels = px(24.);
/// The diameter of a bullet.
pub const DOT: f32 = 5.0;
/// The side of a task box.
pub const BOX: Pixels = px(16.);

/// Draws one level of a list item: a bullet as a dot, a number as typed, a task
/// as a box painted in its place.
pub fn item(drawn: &mut Drawn, line: &Line, prefix: &Prefix, left: Pixels, caret: &Caret<'_>, live: bool) {
    let Prefix::Item { marker, number, task } = prefix else {
        return;
    };
    if marker.is_empty() {
        // A continuation line has no marker of its own: the level is counted by the block.
        return;
    }
    drawn.faces.push((marker.clone(), Face::tone(Tone::Faint)));
    if !live {
        return;
    }
    if let Some(task) = task.as_ref() {
        // The box sits in the margin, where a bullet goes: the characters go and
        // a done item is muttered and struck through.
        drawn.pieces.push(Piece { range: marker.clone(), shown: None });
        drawn.pieces.push(Piece { range: task.range.clone(), shown: None });
        if task.range.end < line.range.end {
            // The space after the box goes with it, so the text starts at the box.
            drawn.pieces.push(Piece { range: task.range.end..task.range.end + 1, shown: None });
        }
        if task.done {
            drawn.faces.push((task.range.end..line.range.end, Face { struck: true, ..Face::tone(Tone::Muted) }));
        }
        return;
    }
    // A number stays as typed, and the source shows while the caret is in the marker.
    if number.is_some() || caret.touches(marker) {
        return;
    }
    drawn.pieces.push(Piece { range: marker.clone(), shown: None });
    drawn.dots.push(left + px(4.));
}

/// Where the task box of a line is, from the left of the text, and its task:
/// the first task of the line.
fn task_of(line: &Line) -> Option<(Pixels, &Task)> {
    let (mut quotes, mut items) = (0, 0);
    for prefix in &line.prefix {
        match prefix {
            olivin_markdown::syntax::Prefix::Quote { .. } => quotes += 1,
            olivin_markdown::syntax::Prefix::Item { task, .. } => {
                if let Some(task) = task {
                    return Some((px(16. * quotes as f32 + 24. * items as f32), task));
                }
                items += 1;
            }
            _ => {}
        }
    }
    None
}

/// The bounds of the box of a line, inside the bounds of the line.
fn box_bounds(line: &Line, bounds: Bounds<Pixels>) -> Option<Bounds<Pixels>> {
    let (left, _) = task_of(line)?;
    let top = bounds.top() + (bounds.size.height - BOX) / 2.;
    Some(Bounds::new(point(bounds.left() + left, top), size(BOX, BOX)))
}

/// Draws the marker of a footnote definition: its label as a number, `1.`.
pub fn footnote(drawn: &mut Drawn, marker: &Range<usize>, text: &str, line: &Line, caret: &Caret<'_>, live: bool) {
    drawn.faces.push((marker.clone(), Face::tone(Tone::Faint)));
    if !live || caret.touches(&line.range) {
        return;
    }
    let Some(label) = label(marker, text, line.range.start) else {
        return;
    };
    let shown = format!("{label}. ");
    drawn.pieces.push(Piece { range: marker.clone(), shown: Some(shown) });
}

/// The label of a `[^label]: ` marker, without its brackets and colon.
fn label<'a>(marker: &Range<usize>, text: &'a str, base: usize) -> Option<&'a str> {
    let start = marker.start.checked_sub(base)?;
    let end = marker.end.checked_sub(base)?;
    let marker = text.get(start..end)?.strip_prefix("[^")?;
    let (label, _) = marker.split_once("]:")?;
    Some(label)
}

// The ten places a later task plugs in: see the comment at the top of this
// module. Today a list item or a footnote takes nothing and answers the default everywhere.

/// What a line of this kind keeps between frames.
#[derive(Default)]
pub struct State {
    /// The line of the last task ticked, and how it was ticked: a click can be
    /// delivered twice, and the second delivery sees the line as it was.
    toggled: Option<(usize, bool)>,
    /// Per line on screen, each footnote reference on it and where the text of
    /// the definition it stands for starts.
    refs: HashMap<usize, Vec<(Range<usize>, usize)>>,
}

/// What `enter`, `shift-enter`, `tab`, `shift-tab`, `backspace` and `delete` do
/// on a line of this kind: the editor's own, on every key.
pub fn keys(_line: &Line, _state: &mut State, _selection: Option<&Range<usize>>) -> Keys {
    Keys::default()
}

/// What typed or pasted text does in place of the selection: the editor's own,
/// on every character.
pub fn typed(_line: &Line, _state: &mut State, _text: &str, _selection: Range<usize>) -> Option<Edit> {
    None
}

/// Where the caret may go, from `from` to `to`, after a move that changes no
/// text: `to`, every move allowed.
pub fn allowed(_line: &Line, _state: &mut State, _from: usize, _to: usize) -> Option<usize> {
    None
}

/// What a line of this kind draws of its own, below its text or instead of it:
/// nothing, the text is the line. It does remember where each footnote
/// reference on the line leads, for a `secondary`-click on it.
pub fn own(
    syntax: &Syntax,
    text: &str,
    line: &Line,
    state: &mut State,
    _space: &Space<'_>,
    _text_system: &WindowTextSystem,
) -> Option<Own> {
    // The last line drawn is not the only one a click can land on.
    state.refs.remove(&line.range.start);
    let mut refs = Vec::new();
    let spans = syntax.spans.get(line.spans.clone())?;
    for reference in spans.iter().filter(|span| matches!(span.kind, SpanKind::FootnoteRef)) {
        let Some(label) = shown(spans, reference) else { continue };
        let Some(target) = definition(syntax, text, &label) else { continue };
        refs.push((reference.range.clone(), target));
    }
    if !refs.is_empty() {
        state.refs.insert(line.range.start, refs);
    }
    None
}

/// The label a footnote reference stands for, as it is drawn: `[^id]` reads
/// `[id]`, and the syntax keeps that text in a span of its own.
fn shown(spans: &[Span], reference: &Span) -> Option<String> {
    let same = |span: &&Span| span.range == reference.range;
    let span = spans.iter().filter(same).find(|span| matches!(span.kind, SpanKind::Shown(_)))?;
    let SpanKind::Shown(shown) = &span.kind else {
        return None;
    };
    Some(shown.trim_start_matches('[').trim_end_matches(']').to_lowercase())
}

/// Where the text of the definition of `label` starts, in the note.
fn definition(syntax: &Syntax, text: &str, label: &str) -> Option<usize> {
    let lines = syntax.lines.iter();
    for line in lines {
        for prefix in &line.prefix {
            let Prefix::Footnote { marker } = prefix else { continue };
            let source = text.get(marker.start..marker.end)?;
            let name = source.strip_prefix("[^")?.split_once("]:")?.0;
            if name.to_lowercase() == label {
                return Some(marker.end);
            }
        }
    }
    None
}

/// What a line of this kind paints of its own, before or after its text: the
/// box of a task, in place of the source it hides.
pub fn paint(line: &Line, _state: &mut State, stage: Stage, painted: &mut Painted<'_>) {
    if stage != Stage::Before || painted.mode != Mode::LivePreview {
        return;
    }
    let Some(bounds) = box_bounds(line, painted.bounds) else {
        return;
    };
    let Some((_, task)) = task_of(line) else {
        return;
    };
    if task.done {
        painted.window.paint_quad(fill(bounds, painted.style.accent).corner_radii(RADIUS_S));
        let check = px(12.);
        let icon = Bounds::new(
            point(bounds.left() + (BOX - check) / 2., bounds.top() + (BOX - check) / 2.),
            size(check, check),
        );
        let colour = theme(painted.cx).on_accent;
        // Headless tests have no assets, where painting an icon draws nothing.
        if let Err(error) = painted.window.paint_svg(
            icon,
            IconName::Check.path().into(),
            TransformationMatrix::unit(),
            colour,
            painted.cx,
        ) {
            eprintln!("olivin-editor: cannot paint a task box: {error}");
        }
    } else {
        painted.window.paint_quad(
            fill(bounds, gpui::transparent_black())
                .corner_radii(RADIUS_S)
                .border_widths(px(1.))
                .border_color(painted.style.faint),
        );
    }
}

/// Where the caret for `offset` is on a line of this kind: the layout's own
/// answer, since the line is drawn as its text.
pub fn caret(_line: &Line, _state: &mut State, _space: &Space<'_>, _offset: usize) -> Option<Point<Pixels>> {
    None
}

/// The offset at `point` on a line of this kind: the layout's own answer.
pub fn offset_at(_line: &Line, _state: &mut State, _space: &Space<'_>, _point: Point<Pixels>) -> Option<usize> {
    None
}

/// The rectangles of a selected range of a line of this kind: the layout's own
/// answer.
pub fn rects(
    _line: &Line,
    _state: &mut State,
    _space: &Space<'_>,
    _range: &Range<usize>,
) -> Option<Vec<Bounds<Pixels>>> {
    None
}

/// What a click on a line of this kind does: a click on the box of a task ticks
/// it, one undo step; a `secondary`-click on a footnote reference puts the
/// caret at the start of the text of its definition.
pub fn click(line: &Line, state: &mut State, click: &Click) -> Answer {
    if click.button != MouseButton::Left || click.modifiers.shift || click.mode != Mode::LivePreview {
        return Answer::Pass;
    }
    if click.modifiers.secondary() {
        let refs = state.refs.get(&line.range.start);
        let reference = refs.and_then(|refs| refs.iter().find(|(range, _)| range.contains(&click.offset)));
        let Some((_, target)) = reference else {
            return Answer::Pass;
        };
        return Answer::Edit(Edit::Select(*target..*target));
    }
    let Some(bounds) = box_bounds(line, click.bounds) else {
        return Answer::Pass;
    };
    let Some((_, task)) = task_of(line) else {
        return Answer::Pass;
    };
    if !bounds.contains(&click.point) {
        return Answer::Pass;
    }
    let done = !task.done;
    if state.toggled == Some((line.range.start, done)) {
        return Answer::Repaint;
    }
    state.toggled = Some((line.range.start, done));
    let text = if done { "[x]" } else { "[ ]" };
    Answer::Edit(Edit::Replace {
        range: task.range.clone(),
        text: text.to_owned(),
        select: task.range.end..task.range.end,
    })
}

/// The element a line of this kind draws over the editor, a menu: none.
pub fn element(_state: &mut State, _cx: &mut Context<Editor>) -> Option<AnyElement> {
    None
}

#[cfg(test)]
#[path = "list_tests.rs"]
mod list_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use olivin_markdown::syntax::syntax;

    fn first(text: &str) -> Line {
        let syntax = syntax(text);
        syntax.lines.first().cloned().expect("a line")
    }

    fn item_at(text: &str, cursor: usize, live: bool) -> Drawn {
        let line = first(text);
        let mut drawn = Drawn::default();
        for prefix in &line.prefix {
            item(&mut drawn, &line, prefix, px(0.), &Caret { cursor, selection: None }, live);
        }
        drawn
    }

    #[test]
    fn a_bullet_is_a_dot_in_place_of_the_marker() {
        let drawn = item_at("- item", 3, true);
        assert_eq!(drawn.dots, vec![px(4.)]);
        assert_eq!(drawn.pieces.len(), 1, "the `- ` is not drawn");
    }

    #[test]
    fn a_number_is_drawn_as_typed() {
        let drawn = item_at("10. item", 6, true);
        assert!(drawn.dots.is_empty());
        assert!(drawn.pieces.is_empty());
        assert!(drawn.faces.iter().any(|(_, face)| face.tone == Tone::Faint));
    }

    #[test]
    fn a_task_box_hides_its_characters_and_makes_room_for_the_box() {
        let drawn = item_at("- [ ] open", 6, true);
        assert!(drawn.dots.is_empty());
        assert_eq!(drawn.pieces.len(), 3, "the `- `, the `[ ]` and the space after it are hidden");
        assert!(drawn.faces.iter().all(|(_, face)| !face.struck), "an open task is not struck");
    }

    #[test]
    fn a_done_task_strikes_its_text_through() {
        let drawn = item_at("- [x] done", 6, true);
        let (range, face) = drawn.faces.iter().find(|(_, face)| face.struck).expect("a struck face");
        assert_eq!(range, &(5..10), "from the box to the end of the line");
        assert_eq!(face.tone, Tone::Muted);
    }

    #[test]
    fn source_mode_draws_a_task_as_typed() {
        let drawn = item_at("- [ ] open", 6, false);
        assert!(drawn.pieces.is_empty());
    }

    #[test]
    fn the_caret_in_the_marker_shows_the_source() {
        let drawn = item_at("- item", 1, true);
        assert!(drawn.pieces.is_empty());
        assert!(drawn.dots.is_empty(), "no dot beside the source either");
    }

    #[test]
    fn a_continuation_line_draws_no_marker() {
        let mut drawn = Drawn::default();
        // The marker of a continuation line is empty: nothing is drawn for it.
        let line = first("  continued");
        let prefix = Prefix::Item { marker: 6..6, number: None, task: None };
        item(&mut drawn, &line, &prefix, px(0.), &Caret { cursor: 7, selection: None }, true);
        assert!(drawn.pieces.is_empty());
        assert!(drawn.dots.is_empty());
        assert!(drawn.faces.is_empty());
    }

    #[test]
    fn a_footnote_marker_becomes_its_number() {
        let line = first("[^note]: the text");
        let mut drawn = Drawn::default();
        for prefix in &line.prefix {
            if let olivin_markdown::syntax::Prefix::Footnote { marker } = prefix {
                footnote(&mut drawn, marker, "[^note]: the text", &line, &Caret { cursor: 20, selection: None }, true);
            }
        }
        let piece = drawn.pieces.first().expect("a piece");
        assert_eq!(piece.shown.as_deref(), Some("note. "));
    }

    #[test]
    fn the_caret_on_the_definition_line_shows_its_source() {
        let line = first("[^note]: the text");
        let mut drawn = Drawn::default();
        for prefix in &line.prefix {
            if let olivin_markdown::syntax::Prefix::Footnote { marker } = prefix {
                footnote(&mut drawn, marker, "[^note]: the text", &line, &Caret { cursor: 2, selection: None }, true);
            }
        }
        assert!(drawn.pieces.is_empty());
    }
}
