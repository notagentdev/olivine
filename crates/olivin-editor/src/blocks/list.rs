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
use crate::display::Piece;
use crate::inline::{Face, Tone};
use crate::reading::{formats, on};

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

/// `to`, or where the text of the task begins when `to` is before it: the box is drawn in place of these characters,
/// so a caret between them cannot be seen, and typing there would break the task.
pub(crate) fn past_box(line: &Line, to: usize) -> usize {
    let Some((_, task)) = task_of(line) else { return to };
    let text = (task.range.end + 1).min(line.range.end);
    if line.range.start <= to && to < text { text } else { to }
}

/// Where the task box of a line is, from the left of the text, and its task:
/// the first task of the line.
pub(crate) fn task_of(line: &Line) -> Option<(Pixels, &Task)> {
    let mut left = px(0.);
    for prefix in &line.prefix {
        if let Prefix::Item { task: Some(task), .. } = prefix {
            return Some((left, task));
        }
        left += super::prefix_inset(prefix);
    }
    None
}

/// The bounds of the box of a line, inside the bounds of the line.
pub(crate) fn box_bounds(line: &Line, bounds: Bounds<Pixels>, own: Option<Bounds<Pixels>>) -> Option<Bounds<Pixels>> {
    let (left, _) = task_of(line)?;
    let text_height = own.map_or(bounds.size.height, |own| own.top() - bounds.top());
    let top = bounds.top() + (text_height.max(BOX) - BOX) / 2.;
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
    /// The box of the task of the line, as the last click left it.
    clicked: Ticked,
    /// Per line on screen, each footnote reference on it and where the text of
    /// the definition it stands for starts.
    refs: HashMap<usize, Vec<(Range<usize>, usize)>>,
}

/// The box of a task as a click left it. A click can be delivered twice, and
/// the second delivery sees the line as it was before the first: the tick is
/// remembered, so that one click is one undo step wherever the task is.
#[derive(Default)]
pub struct Ticked {
    last: Option<(usize, bool)>,
}

impl Ticked {
    /// The line is drawn as the click left it, so no second delivery of that click comes: the next click on the box is
    /// a new one, also after an undo.
    pub fn settle(&mut self, line: &Line) {
        if let Some((start, done)) = self.last
            && start == line.range.start
            && task_of(line).is_some_and(|(_, task)| task.done == done)
        {
            self.last = None;
        }
    }

    /// What a click on the box of the task of `line` does: ticks it, one edit
    /// and so one undo step. `None` when the click is for something else.
    pub fn click(&mut self, line: &Line, click: &Click) -> Option<Answer> {
        if click.button != MouseButton::Left || click.modifiers.shift || !formats(click.mode) {
            return None;
        }
        let bounds = box_bounds(line, click.bounds, click.own)?;
        let (_, task) = task_of(line)?;
        if !bounds.contains(&click.point) {
            return None;
        }
        let done = !task.done;
        if self.last == Some((line.range.start, done)) {
            return Some(Answer::Repaint);
        }
        self.last = Some((line.range.start, done));
        let text = if done { "[x]" } else { "[ ]" };
        Some(Answer::Edit(Edit::Replace {
            range: task.range.clone(),
            text: text.to_owned(),
            select: task.range.end..task.range.end,
        }))
    }
}

/// What `enter`, `shift-enter`, `tab`, `shift-tab`, `backspace` and `delete` do
/// on a line of this kind: `enter` starts the next item, `tab` pushes the items
/// the caret or the selection touches one level in and `shift-tab` one level
/// out. Every key that changes the note is one edit, so one undo step.
pub fn keys(
    syntax: &Syntax,
    text: &str,
    line: &Line,
    _state: &mut State,
    offset: usize,
    selection: Option<&Range<usize>>,
) -> Keys {
    let Some(item) = item_of(line) else {
        return Keys::default();
    };
    let mut keys = Keys { enter: Some(enter(text, line, item, offset, selection)), ..Keys::default() };
    let touched = selection.cloned().unwrap_or(offset..offset);
    let affected: Vec<&Line> = syntax
        .lines
        .iter()
        .filter(|line| item_of(line).is_some())
        .filter(|line| line.range.start <= touched.end && touched.start <= line.range.end)
        .collect();
    let Some(level) = level(syntax, affected.first().copied().unwrap_or(line)) else {
        return keys;
    };
    let indented: Vec<&Line> = affected.iter().copied().filter(|line| may_indent(syntax, line, level)).collect();
    let outdented: Vec<&Line> =
        affected.iter().copied().filter(|line| indent(line).is_some_and(|inset| inset > 0)).collect();
    // An item that cannot go deeper still claims `tab`, so no tab character
    // lands in it: the key does nothing at all.
    let nothing = Edit::Replace { range: offset..offset, text: String::new(), select: offset..offset };
    keys.tab = Some(shift(text, &indented, offset, level, Stage::Before).unwrap_or(nothing));
    keys.shift_tab = shift(text, &outdented, offset, level, Stage::After);
    keys
}

/// The innermost item of a line that has a marker of its own: `None` on a
/// continuation line, and on a line that is no item at all.
fn item_of(line: &Line) -> Option<&Prefix> {
    line.prefix.iter().rev().find(|prefix| matches!(prefix, Prefix::Item { marker, .. } if !marker.is_empty()))
}

/// The text of a new item after `enter` on `line`: the next number, an empty
/// task box, and the same markers and inset before it.
fn enter(text: &str, line: &Line, item: &Prefix, offset: usize, selection: Option<&Range<usize>>) -> Edit {
    let Prefix::Item { marker, number, task } = item else {
        return Edit::Insert("\n".to_owned());
    };
    let content = content_start(text, marker, task.as_ref());
    if text.get(content..line.range.end).is_none_or(|content| content.trim().is_empty()) {
        // An empty item: `enter` takes its marker away and leaves an empty line.
        return Edit::Replace {
            range: line.range.clone(),
            text: String::new(),
            select: line.range.start..line.range.start,
        };
    }
    let source = text.get(line.range.start..marker.start).unwrap_or_default();
    if selection.is_none() && offset < content {
        return line_above(line, source, offset);
    }
    let marker = text.get(marker.start..marker.end).unwrap_or_default();
    let next = next_marker(marker, *number, task.is_some());
    Edit::Insert(format!("\n{source}{next}"))
}

/// `enter` with the caret before the text of a line, in or before its markers: the line goes down as it is, below an
/// empty one. `source` is what the markers of a quote around it begin with.
pub(crate) fn line_above(line: &Line, source: &str, offset: usize) -> Edit {
    let empty = format!("{}\n", if source.trim().is_empty() { "" } else { source });
    let caret = offset + empty.len();
    Edit::Replace { range: line.range.start..line.range.start, text: empty, select: caret..caret }
}

/// Where the text of an item starts: after its marker, its task box and the
/// space that follows either.
fn content_start(text: &str, marker: &Range<usize>, task: Option<&Task>) -> usize {
    let mut start = task.map_or(marker.end, |task| task.range.end);
    if text.as_bytes().get(start) == Some(&b' ') {
        start += 1;
    }
    start
}

/// The marker of the item after `marker`: a number one higher, an empty task
/// box in place of a done one.
fn next_marker(marker: &str, number: Option<u64>, task: bool) -> String {
    let mut next = marker.to_owned();
    if let Some(number) = number
        && let Some(rest) = marker.strip_prefix(&number.to_string())
    {
        next = format!("{}{rest}", number + 1);
    }
    if task {
        next.push_str("[ ] ");
    }
    next
}

/// How many spaces an item is pushed in by: what lies before its marker.
fn indent(line: &Line) -> Option<usize> {
    let Prefix::Item { marker, .. } = item_of(line)? else {
        return None;
    };
    marker.start.checked_sub(line.range.start)
}

/// Whether `tab` may push `line` one level in: no deeper than one level below
/// the item above it.
fn may_indent(syntax: &Syntax, line: &Line, level: usize) -> bool {
    let Some(index) = syntax.lines.iter().position(|candidate| candidate.range == line.range) else {
        return false;
    };
    let above = syntax.lines.get(..index).and_then(|lines| lines.iter().rev().find_map(indent));
    let Some(above) = above else {
        return false;
    };
    indent(line).is_some_and(|indent| indent < above + level)
}

/// How many spaces one level of the list in front of `line` is: the width of
/// the marker of the item above it.
fn level(syntax: &Syntax, line: &Line) -> Option<usize> {
    let index = syntax.lines.iter().position(|candidate| candidate.range == line.range)?;
    let above = syntax.lines.get(..index)?.iter().rev().find_map(item_of)?;
    let Prefix::Item { marker, .. } = above else {
        return None;
    };
    marker.end.checked_sub(marker.start)
}

/// The lines whose text the note gives back, one level of inset added
/// (`Stage::Before`) or taken away (`Stage::After`) — as one edit, so as one
/// undo step. `None` when nothing changes.
fn shift(text: &str, lines: &[&Line], offset: usize, level: usize, stage: Stage) -> Option<Edit> {
    let first = lines.first()?;
    let last = lines.last()?;
    let range = first.range.start..last.range.end;
    let mut rebuilt = String::with_capacity(range.len());
    let mut delta: isize = 0;
    let mut changed = false;
    let mut cursor = range.start;
    for line in lines {
        rebuilt.push_str(text.get(cursor..line.range.start)?);
        cursor = line.range.end;
        let Prefix::Item { marker, .. } = item_of(line)? else {
            return None;
        };
        let source = text.get(line.range.start..line.range.end)?;
        let cut = marker.start.checked_sub(line.range.start)?;
        let before = source.get(..cut)?;
        match stage {
            Stage::Before => {
                rebuilt.push_str(before);
                rebuilt.push_str(&" ".repeat(level));
                if marker.start <= offset {
                    delta += level as isize;
                }
                changed = true;
            }
            Stage::After => {
                let trimmed = before.trim_end_matches(' ');
                let removed = (before.len() - trimmed.len()).min(level);
                rebuilt.push_str(before.get(..before.len() - removed)?);
                if removed > 0 && marker.start.saturating_sub(removed) <= offset && offset <= marker.start {
                    delta -= removed as isize;
                }
                changed |= removed > 0;
            }
        }
        rebuilt.push_str(source.get(cut..)?);
    }
    rebuilt.push_str(text.get(cursor..range.end)?);
    if !changed {
        return None;
    }
    let start = range.start as isize;
    let end = start + rebuilt.len() as isize;
    let caret = ((offset as isize + delta).clamp(start, end)) as usize;
    Some(Edit::Replace { range, text: rebuilt, select: caret..caret })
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
pub fn paint(line: &Line, state: &mut State, stage: Stage, painted: &mut Painted<'_>) {
    state.clicked.settle(line);
    paint_task(line, stage, painted);
}

pub(crate) fn paint_dots(dots: &[Pixels], line_height: Pixels, painted: &mut Painted<'_>) {
    let dot = px(DOT);
    for left in dots {
        let y = painted.bounds.top() + (line_height - dot) / 2.;
        let rect = Bounds::new(point(painted.bounds.left() + *left, y), size(dot, dot));
        painted.window.paint_quad(fill(rect, painted.style.markdown.list_bullet).corner_radii(dot / 2.));
    }
}

/// Paints the box of the task of `line` in place of the characters it hides.
pub fn paint_task(line: &Line, stage: Stage, painted: &mut Painted<'_>) {
    if stage != Stage::Before || !formats(painted.mode) {
        return;
    }
    let Some(bounds) = box_bounds(line, painted.bounds, painted.own) else {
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
        if task.symbol != ' ' {
            let symbol = task.symbol.to_string();
            let run = gpui::TextRun {
                len: symbol.len(),
                font: painted.style.font.clone(),
                color: painted.style.color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shape =
                painted.window.text_system().shape_line(symbol.into(), olivin_ui::FONT_UI_SMALLER, &[run], None);
            let origin = point(bounds.left() + (BOX - shape.width) / 2., bounds.top());
            let _ = shape.paint(origin, BOX, painted.window, painted.cx);
        }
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
    if click.button != MouseButton::Left || click.modifiers.shift || !formats(click.mode) {
        return Answer::Pass;
    }
    // A plain click follows in the reading view.
    if click.modifiers.secondary() || on(click.mode) {
        let refs = state.refs.get(&line.range.start);
        let reference = refs.and_then(|refs| refs.iter().find(|(range, _)| range.contains(&click.offset)));
        if let Some((_, target)) = reference {
            return Answer::Edit(Edit::Select(*target..*target));
        }
        if click.modifiers.secondary() {
            return Answer::Pass;
        }
    }
    state.clicked.click(line, click).unwrap_or_default()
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

    #[test]
    fn outdent_moves_the_marker_and_caret_together_and_stops_at_the_margin() {
        let source = "  - item";
        let line = first(source);
        assert_eq!(
            shift(source, &[&line], 2, 2, Stage::After),
            Some(Edit::Replace { range: 0..8, text: "- item".into(), select: 0..0 })
        );
        let plain = first("- item");
        assert_eq!(shift("- item", &[&plain], 0, 2, Stage::After), None);
        let syntax = olivin_markdown::syntax("- item");
        assert!(!may_indent(&syntax, &line, 2));
        assert!(!may_indent(&syntax, &plain, 2));
        assert_eq!(definition(&syntax, "- item", "missing"), None);
    }

    fn item_at(text: &str, cursor: usize, live: bool) -> Drawn {
        let line = first(text);
        let mut drawn = Drawn::default();
        for prefix in &line.prefix {
            item(&mut drawn, &line, prefix, px(0.), &Caret { cursor, selection: None, extra: &[] }, live);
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
        let source = "  continued";
        let line = first(source);
        let syntax = olivin_markdown::syntax(source);
        let actions = keys(&syntax, source, &line, &mut State::default(), 2, None);
        assert!(actions.enter.is_none() && actions.tab.is_none());
        let prefix = Prefix::Item { marker: 6..6, number: None, task: None };
        item(&mut drawn, &line, &prefix, px(0.), &Caret { cursor: 7, selection: None, extra: &[] }, true);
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
                footnote(
                    &mut drawn,
                    marker,
                    "[^note]: the text",
                    &line,
                    &Caret { cursor: 20, selection: None, extra: &[] },
                    true,
                );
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
                footnote(
                    &mut drawn,
                    marker,
                    "[^note]: the text",
                    &line,
                    &Caret { cursor: 2, selection: None, extra: &[] },
                    true,
                );
            }
        }
        assert!(drawn.pieces.is_empty());
    }
}
