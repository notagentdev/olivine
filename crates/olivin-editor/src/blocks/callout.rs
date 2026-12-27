//! A callout: a box of its own colour over all of its lines, the icon of its
//! type and its title in that colour, and its type drawn in place of the markup
//! when it carries no title.

use std::collections::HashMap;
use std::ops::Range;

use gpui::{
    AnyElement, Bounds, Context, Corners, MouseButton, Pixels, Point, TransformationMatrix, fill, point, px, size,
};
use olivin_markdown::syntax::{Callout, CalloutKind, Line, Prefix, Span, SpanKind, Syntax};
use olivin_ui::{Hue, ICON_SIZE, IconName, RADIUS_S};

use super::list;
use super::quote;
use super::{Answer, Caret, Click, Drawn, Edit, Keys, Painted, Space, Stage, prefix_inset};
use crate::Editor;
use crate::buffer::Buffer;
use crate::display::Piece;
use crate::inline::{Face, Tone};

/// The free space between the edge of the box and its text.
pub const PAD: Pixels = px(12.);
/// The space between the icon of the type and the title.
pub const GAP: Pixels = px(8.);
/// The alpha of the background of the box.
const BOX_ALPHA: f32 = 0.1;
/// The width of the area at the right end of a title line that a click folds
/// with, around the chevron.
const CHEVRON: Pixels = px(24.);

/// Whether `span` is the `[!type]- ` of the callout a line starts.
pub fn marker(line: &Line, span: &Span) -> bool {
    line.prefix.iter().any(|prefix| match prefix {
        Prefix::Quote { marker, callout } => {
            callout.as_ref().is_some_and(|callout| callout.title) && marker.end == span.range.start
        }
        _ => false,
    })
}

/// The callout a line belongs to, with the marker of its quote.
fn callout(prefix: &Prefix) -> Option<(&Range<usize>, &Callout)> {
    match prefix {
        Prefix::Quote { marker, callout: Some(callout) } => Some((marker, callout)),
        _ => None,
    }
}

/// The hue of a kind of callout; the kind that is a quote has none of its own.
fn hue(kind: CalloutKind) -> Option<Hue> {
    match kind {
        CalloutKind::Note | CalloutKind::Info | CalloutKind::Todo => Some(Hue::Blue),
        CalloutKind::Abstract | CalloutKind::Tip => Some(Hue::Cyan),
        CalloutKind::Success => Some(Hue::Green),
        CalloutKind::Question | CalloutKind::Warning => Some(Hue::Orange),
        CalloutKind::Failure | CalloutKind::Danger | CalloutKind::Bug => Some(Hue::Red),
        CalloutKind::Example => Some(Hue::Purple),
        CalloutKind::Quote => None,
    }
}

/// The colour of the title, the icon and the box of a kind of callout.
fn tone(kind: CalloutKind) -> Tone {
    hue(kind).map_or(Tone::Muted, Tone::Hue)
}

/// The icon of a kind of callout.
fn icon(kind: CalloutKind) -> IconName {
    match kind {
        CalloutKind::Note => IconName::Edit,
        CalloutKind::Abstract => IconName::ListUnordered,
        CalloutKind::Info => IconName::Info,
        CalloutKind::Todo => IconName::Checklist,
        CalloutKind::Tip => IconName::Lightbulb,
        CalloutKind::Success => IconName::Check,
        CalloutKind::Question => IconName::Question,
        CalloutKind::Warning => IconName::Warning,
        CalloutKind::Failure => IconName::Close,
        CalloutKind::Danger => IconName::Flame,
        CalloutKind::Bug => IconName::Bug,
        CalloutKind::Example => IconName::ListOrdered,
        CalloutKind::Quote => IconName::Quote,
    }
}

/// The name of a kind of callout, drawn in place of the type of a callout that
/// has no title of its own.
fn name(kind: CalloutKind) -> &'static str {
    match kind {
        CalloutKind::Note => "Note",
        CalloutKind::Abstract => "Abstract",
        CalloutKind::Info => "Info",
        CalloutKind::Todo => "Todo",
        CalloutKind::Tip => "Tip",
        CalloutKind::Success => "Success",
        CalloutKind::Question => "Question",
        CalloutKind::Warning => "Warning",
        CalloutKind::Failure => "Failure",
        CalloutKind::Danger => "Danger",
        CalloutKind::Bug => "Bug",
        CalloutKind::Example => "Example",
        CalloutKind::Quote => "Quote",
    }
}

/// Draws one line of a callout: the box stands where a quote's bar would be, and
/// the text sits 12 inside it, a step further on the line of the title, which
/// keeps room for its icon.
pub fn draw(syntax: &Syntax, drawn: &mut Drawn, marker: &Range<usize>, line: &Line, caret: &Caret<'_>, live: bool) {
    let Some((_, callout)) = line.prefix.iter().filter_map(callout).find(|(range, _)| *range == marker) else {
        return;
    };
    drawn.faces.push((marker.clone(), Face::tone(Tone::Faint)));
    if !live {
        return;
    }
    drawn.inset = drawn.inset - quote::INDENT + PAD;
    drawn.right += PAD;
    if callout.title {
        drawn.inset += ICON_SIZE + GAP;
    }
    if caret.touches(&line.range) {
        // The type of the callout shows while the caret is on its line.
        return;
    }
    drawn.pieces.push(Piece { range: marker.clone(), shown: None });
    let Some(markup) = callout.title.then(|| markup(syntax, line, marker.end)).flatten() else {
        return;
    };
    if markup.end < line.range.end {
        // The words after the type are the title, drawn as they are.
        return;
    }
    // A callout with no title draws its type instead: `[!tip]` reads `Tip`.
    drawn.pieces.push(Piece { range: markup, shown: Some(name(callout.kind).to_owned()) });
}

/// The `[!type]- ` of a callout, where the syntax found it.
fn markup(syntax: &Syntax, line: &Line, start: usize) -> Option<Range<usize>> {
    let spans = syntax.spans.get(line.spans.clone())?;
    spans
        .iter()
        .find(|span| matches!(span.kind, SpanKind::Markup) && span.range.start == start)
        .map(|span| span.range.clone())
}

/// Draws the title of a callout in the colour of its kind. The faces of the
/// syntax are all pushed before this one, so that the colour of the callout wins
/// over the faint colour of its markup.
pub fn title(drawn: &mut Drawn, line: &Line) {
    for (marker, callout) in line.prefix.iter().filter_map(callout).filter(|(_, callout)| callout.title) {
        let face = Face { bold: true, tone: tone(callout.kind), ..Face::default() };
        drawn.faces.push((marker.end..line.range.end, face));
    }
}

// The ten places a later task plugs in: see the comment at the top of this
// module. A callout keeps the box of its lines between frames and answers the
// default everywhere else.

/// What a line of this kind keeps between frames.
#[derive(Default)]
pub struct State {
    /// The box drawn for the line, by the start of the line on screen.
    boxes: HashMap<usize, Vec<Boxed>>,
    version: u64,
    scopes: HashMap<usize, Range<usize>>,
    /// Whether a callout is folded, by what makes it that callout: how a
    /// callout is drawn, not what the note says.
    folded: HashMap<Key, bool>,
    /// Whether a click on a title was answered with no frame drawn since: a
    /// click can be delivered twice, and the second one must not fold it back.
    pending: bool,
    /// The box of a task on a line of the callout, as a click left it.
    ticked: list::Ticked,
}

/// What a line of a callout paints of its own.
#[derive(Clone, Copy)]
struct Boxed {
    /// The callout this line belongs to, which a click on its title asks for.
    key: Option<Key>,
    callout: Callout,
    left: Pixels,
    right: Pixels,
    /// Whether the line is the first of its callout: the box rounds its top.
    top: bool,
    /// Whether the line is the last of its callout: the box rounds its bottom.
    bottom: bool,
    /// Whether the callout was folded when the line was drawn.
    folded: bool,
}

/// What `enter`, `shift-enter`, `tab`, `shift-tab`, `backspace` and `delete` do
/// on a line of this kind: `enter` starts the next line of the quote.
pub fn keys(text: &str, line: &Line, _state: &mut State, offset: usize, selection: Option<&Range<usize>>) -> Keys {
    quote::next_line(text, line, offset, selection)
}

/// What typed or pasted text does in place of the selection: the editor's own,
/// on every character.
pub fn typed(_line: &Line, _state: &mut State, _text: &str, _selection: Range<usize>) -> Option<Edit> {
    None
}

/// Where the caret may go, from `from` to `to`, after a move that changes no
/// text. The caret is never in a folded body: a move into one stops at the end
/// of the title line, so that the arrows step over it.
pub fn allowed(
    syntax: &Syntax,
    index: usize,
    line: &Line,
    state: &mut State,
    _from: usize,
    _to: usize,
) -> Option<usize> {
    let depth = hidden(syntax, index, line, state)?;
    syntax.lines.get(first(syntax, index, depth, state)?).map(|title| title.range.end)
}

impl State {
    #[cfg(test)]
    pub(super) fn box_insets(&self, start: usize) -> Vec<(Pixels, Pixels)> {
        self.boxes.get(&start).into_iter().flatten().map(|boxed| (boxed.left, boxed.right)).collect()
    }

    pub(crate) fn begin(&mut self, buffer: &Buffer) {
        self.pending = false;
        let version = buffer.version();
        if self.version == version {
            return;
        }
        let previous = std::mem::replace(&mut self.version, version);
        self.scopes.clear();
        self.boxes.clear();
        if self.folded.is_empty() {
            return;
        }
        let Some(splice) = buffer.last_splice.as_ref().filter(|_| previous + 1 == version) else {
            self.folded.clear();
            return;
        };
        let (old, new_len) = splice.change();
        self.folded = std::mem::take(&mut self.folded)
            .into_iter()
            .filter_map(|(mut key, folded)| {
                if old.contains(&key.anchor) {
                    return None;
                }
                if old.end <= key.anchor {
                    key.anchor = key.anchor - old.len() + new_len;
                }
                Some((key, folded))
            })
            .collect();
    }
}

fn hidden(syntax: &Syntax, index: usize, line: &Line, state: &mut State) -> Option<usize> {
    line.prefix.iter().enumerate().find_map(|(depth, prefix)| {
        let (_, kind) = callout(prefix)?;
        let default = kind.fold?;
        if kind.title {
            return None;
        }
        let folded = if state.folded.is_empty() {
            default
        } else {
            let title = first(syntax, index, depth, state)?;
            let key = key(syntax.lines.get(title)?.prefix.get(depth)?, depth)?;
            state.folded.get(&key).copied().unwrap_or(default)
        };
        folded.then_some(depth)
    })
}

/// A folded ancestor takes no height, even for rows which own a separate block.
pub(crate) fn hides(syntax: &Syntax, index: usize, line: &Line, state: &mut State, caret: &Caret<'_>) -> bool {
    while let Some(depth) = hidden(syntax, index, line, state) {
        if !caret.touches(&line.range) {
            return true;
        }
        let Some(title) = first(syntax, index, depth, state) else { break };
        let Some(key) =
            syntax.lines.get(title).and_then(|line| line.prefix.get(depth)).and_then(|prefix| key(prefix, depth))
        else {
            break;
        };
        state.folded.insert(key, false);
    }
    false
}

/// Remember the local run at this depth instead of walking back to its title for every row.
fn first(syntax: &Syntax, index: usize, depth: usize, state: &mut State) -> Option<usize> {
    if let Some(scope) = state.scopes.get(&depth).filter(|scope| scope.contains(&index)) {
        return Some(scope.start);
    }
    let mut title = index;
    while belongs(syntax.lines.get(title)?, depth) {
        title = title.checked_sub(1)?;
    }
    syntax.lines.get(title)?.prefix.get(depth).and_then(callout)?;
    let end = index + 1 + syntax.lines.iter().skip(index + 1).take_while(|line| belongs(line, depth)).count();
    state.scopes.insert(depth, title..end);
    Some(title)
}

/// Prepare each ancestor's backdrop, from the outside in, independently of the content owner.
pub(crate) fn prepare(syntax: &Syntax, index: usize, line: &Line, state: &mut State) {
    let mut left = px(0.);
    let mut right = px(0.);
    let mut boxes = Vec::new();
    for (depth, prefix) in line.prefix.iter().enumerate() {
        if let Some((_, kind)) = callout(prefix) {
            let key = key(prefix, depth);
            let folded = key.and_then(|key| state.folded.get(&key).copied()).or(kind.fold).unwrap_or(false);
            let top = kind.title;
            let next = syntax.lines.get(index + 1).is_some_and(|line| belongs(line, depth));
            let bottom = !next || (top && folded);
            boxes.push(Boxed { key, callout: *kind, left, right, top, bottom, folded });
            right += PAD;
        }
        left += prefix_inset(prefix);
    }
    if !boxes.is_empty() {
        state.boxes.insert(line.range.start, boxes);
    }
}

/// A fold override is anchored to the start of its callout markup and shifts with edits above it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    kind: &'static str,
    fold: bool,
    depth: usize,
    anchor: usize,
}

fn key(prefix: &Prefix, depth: usize) -> Option<Key> {
    let (marker, kind) = callout(prefix)?;
    Some(Key { kind: name(kind.kind), fold: kind.fold.filter(|_| kind.title)?, depth, anchor: marker.end })
}

/// Whether a line is one of the body lines of a callout that started above it.
fn belongs(line: &Line, depth: usize) -> bool {
    line.prefix.get(depth).and_then(callout).is_some_and(|(_, callout)| !callout.title)
}

/// What a line of this kind paints of its own, before or after its text: the
/// box of the callout and, on its first line, the icon of its type.
pub fn paint(line: &Line, state: &mut State, stage: Stage, painted: &mut Painted<'_>) {
    if stage != Stage::Before || !crate::reading::formats(painted.mode) {
        return;
    }
    state.ticked.settle(line);
    if let Some(boxes) = state.boxes.get(&line.range.start) {
        for boxed in boxes {
            boxed.paint(painted);
        }
    }
}

impl Boxed {
    fn bounds(self, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
        Bounds::new(
            point(bounds.left() + self.left, bounds.top()),
            size((bounds.size.width - self.left - self.right).max(px(0.)), bounds.size.height),
        )
    }

    /// Paints the box over the line, and the icon and chevron on the title.
    fn paint(self, painted: &mut Painted<'_>) {
        let boxed = self;
        let colour = tone(boxed.callout.kind).colour(painted.style);
        let down = if boxed.top { RADIUS_S } else { px(0.) };
        let up = if boxed.bottom { RADIUS_S } else { px(0.) };
        let corners = Corners { top_left: down, top_right: down, bottom_right: up, bottom_left: up };
        let boxed_bounds = self.bounds(painted.bounds);
        painted.window.paint_quad(fill(boxed_bounds, colour.opacity(BOX_ALPHA)).corner_radii(corners));
        if !boxed.callout.title {
            return;
        }
        let place = Bounds::new(
            point(boxed_bounds.left() + PAD, boxed_bounds.top() + (boxed_bounds.size.height - ICON_SIZE) / 2.),
            size(ICON_SIZE, ICON_SIZE),
        );
        // Headless tests have no assets, where painting an icon draws nothing.
        if let Err(error) = painted.window.paint_svg(
            place,
            icon(boxed.callout.kind).path().into(),
            TransformationMatrix::unit(),
            colour,
            painted.cx,
        ) {
            eprintln!("olivin-editor: cannot paint a callout icon: {error}");
        }
        // A callout with a `-` or a `+` after its type folds: a chevron at the right
        // end of the title says which way.
        if boxed.callout.fold.is_none() {
            return;
        }
        let chevron = if boxed.folded { IconName::ChevronRight } else { IconName::ChevronDown };
        let place = Bounds::new(
            point(
                boxed_bounds.right() - PAD - ICON_SIZE,
                boxed_bounds.top() + (boxed_bounds.size.height - ICON_SIZE) / 2.,
            ),
            size(ICON_SIZE, ICON_SIZE),
        );
        if let Err(error) =
            painted.window.paint_svg(place, chevron.path().into(), TransformationMatrix::unit(), colour, painted.cx)
        {
            eprintln!("olivin-editor: cannot paint a callout chevron: {error}");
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

/// What a click on a line of this kind does: on the chevron at the right end of
/// the line of the title of a callout that folds, it folds or unfolds the body;
/// everywhere else the editor handles it, so that a click on the title puts the
/// caret there.
pub fn click(line: &Line, state: &mut State, click: &Click) -> Answer {
    if !crate::reading::formats(click.mode) || click.button != MouseButton::Left || click.modifiers.secondary() {
        return Answer::Pass;
    }
    if let Some(answer) = state.ticked.click(line, click) {
        // A task on a line of the callout is ticked as one anywhere else.
        return answer;
    }
    let Some(key) = state.boxes.get(&line.range.start).and_then(|boxes| {
        boxes.iter().rev().find_map(|boxed| {
            let bounds = boxed.bounds(click.bounds);
            (bounds.contains(&click.point) && click.point.x >= bounds.right() - CHEVRON).then_some(boxed.key).flatten()
        })
    }) else {
        return Answer::Pass;
    };
    if std::mem::replace(&mut state.pending, true) {
        // The second delivery of one click: the callout is already folded.
        return Answer::Repaint;
    }
    let folded = state.folded.entry(key).or_insert(key.fold);
    *folded = !*folded;
    Answer::Repaint
}

/// The element a line of this kind draws over the editor, a menu: none.
pub fn element(_state: &mut State, _cx: &mut Context<Editor>) -> Option<AnyElement> {
    None
}

#[cfg(test)]
#[path = "callout_tests.rs"]
mod callout_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use olivin_markdown::syntax::syntax;

    #[test]
    fn folds_track_edits_above_but_not_replaced_markers_or_skipped_versions() {
        let mut buffer = Buffer::new("> [!success]- Done\n> body".into());
        let mut state = State::default();
        state.begin(&buffer);
        let key = key(&syntax(buffer.text()).lines[0].prefix[0], 0).unwrap();
        state.folded.insert(key, false);
        buffer.insert("é\n");
        state.begin(&buffer);
        let shifted = Key { anchor: key.anchor + 3, ..key };
        assert_eq!(state.folded.get(&shifted), Some(&false));
        buffer.replace_range(shifted.anchor..shifted.anchor + 1, "x");
        state.begin(&buffer);
        assert!(state.folded.is_empty());
        state.folded.insert(shifted, true);
        buffer.insert("a");
        buffer.insert("b");
        state.begin(&buffer);
        assert!(state.folded.is_empty());
        assert_eq!(hue(CalloutKind::Success), Some(Hue::Green));
    }

    fn marked(text: &str) -> bool {
        marked_at(text, 0)
    }

    fn marked_at(text: &str, index: usize) -> bool {
        let syntax = syntax(text);
        let line = syntax.lines.get(index).cloned().expect("a line");
        let spans = syntax.spans.get(line.spans.clone()).unwrap_or_default();
        spans.iter().any(|span| marker(&line, span))
    }

    #[test]
    fn the_type_of_a_callout_is_its_marker() {
        assert!(marked("> [!tip] A title"));
        assert!(marked("> [!NOTE]- folded"));
    }

    #[test]
    fn a_plain_quote_and_a_later_line_of_a_callout_have_no_marker() {
        assert!(!marked("> quoted"));
        assert!(!marked_at("> [!tip] A title\n> more text", 1), "only the first line carries the type");
    }

    #[test]
    fn the_text_of_a_callout_wraps_twelve_before_the_right_edge_of_its_box() {
        let note = syntax("> [!tip] A title\n> body\n");
        let line = note.lines.get(1).cloned().expect("a body line");
        let marker =
            line.prefix.iter().find_map(callout).map(|(marker, _)| marker.clone()).expect("the marker of a callout");
        let away = Caret { cursor: usize::MAX, selection: None, extra: &[] };
        let mut drawn = Drawn::default();
        draw(&note, &mut drawn, &marker, &line, &away, true);
        assert_eq!(drawn.right, PAD, "the free inside of the box is kept at the right too");
        let mut source = Drawn::default();
        draw(&note, &mut source, &marker, &line, &away, false);
        assert_eq!(source.right, px(0.), "source mode draws every character, to the edge");
    }
}
