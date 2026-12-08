//! A callout: a box of its own colour over all of its lines, the icon of its
//! type and its title in that colour, and its type drawn in place of the markup
//! when it carries no title.

use std::collections::HashMap;
use std::ops::Range;

use gpui::{
    AnyElement, Bounds, Context, Corners, MouseButton, Pixels, Point, TransformationMatrix, WindowTextSystem, fill,
    point, px, size,
};
use olivin_markdown::syntax::{Callout, CalloutKind, Line, Prefix, Span, SpanKind, Syntax};
use olivin_ui::{Hue, ICON_SIZE, IconName, RADIUS_S};

use super::list;
use super::quote;
use super::{Answer, Caret, Click, Drawn, Edit, Keys, Own, Painted, Space, Stage};
use crate::Editor;
use crate::Mode;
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
fn callout(line: &Line) -> Option<(&Range<usize>, &Callout)> {
    line.prefix.iter().find_map(|prefix| match prefix {
        Prefix::Quote { marker, callout: Some(callout) } => Some((marker, callout)),
        _ => None,
    })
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
    let Some((_, callout)) = callout(line) else {
        return;
    };
    drawn.faces.push((marker.clone(), Face::tone(Tone::Faint)));
    if !live {
        return;
    }
    drawn.inset = drawn.inset - quote::INDENT + PAD;
    drawn.right = PAD;
    if callout.title {
        drawn.inset += ICON_SIZE + GAP;
    }
    if caret.touches(&line.range) {
        // The type of the callout shows while the caret is on its line.
        return;
    }
    drawn.pieces.push(Piece { range: marker.clone(), shown: None });
    let Some(markup) = markup(syntax, line) else {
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
fn markup(syntax: &Syntax, line: &Line) -> Option<Range<usize>> {
    let spans = syntax.spans.get(line.spans.clone())?;
    spans.iter().find(|span| matches!(span.kind, SpanKind::Markup) && marker(line, span)).map(|span| span.range.clone())
}

/// Draws the title of a callout in the colour of its kind. The faces of the
/// syntax are all pushed before this one, so that the colour of the callout wins
/// over the faint colour of its markup.
pub fn title(drawn: &mut Drawn, line: &Line) {
    let Some((marker, callout)) = callout(line) else {
        return;
    };
    if !callout.title {
        return;
    }
    let face = Face { bold: true, tone: tone(callout.kind), ..Face::default() };
    drawn.faces.push((marker.end..line.range.end, face));
}

// The ten places a later task plugs in: see the comment at the top of this
// module. A callout keeps the box of its lines between frames and answers the
// default everywhere else.

/// What a line of this kind keeps between frames.
#[derive(Default)]
pub struct State {
    /// The box drawn for the line, by the start of the line on screen.
    boxes: HashMap<usize, Boxed>,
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
    key: Key,
    callout: Callout,
    /// Whether the line is the first of its callout: the box rounds its top.
    top: bool,
    /// Whether the line is the last of its callout: the box rounds its bottom.
    bottom: bool,
    /// Whether the callout was folded when the line was drawn.
    folded: bool,
}

/// What `enter`, `shift-enter`, `tab`, `shift-tab`, `backspace` and `delete` do
/// on a line of this kind: `enter` starts the next line of the quote.
pub fn keys(text: &str, line: &Line, _state: &mut State, _selection: Option<&Range<usize>>) -> Keys {
    quote::next_line(text, line)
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
    let (_, kind) = callout(line)?;
    if kind.title {
        return None;
    }
    let title = first(syntax, index)?;
    if !folded(syntax, title, state)? {
        return None;
    }
    syntax.lines.get(title).map(|title| title.range.end)
}

/// What a line of this kind draws of its own, below its text or instead of it:
/// nothing, the text is the line.
pub fn own(
    syntax: &Syntax,
    index: usize,
    line: &Line,
    state: &mut State,
    space: &Space<'_>,
    _text_system: &WindowTextSystem,
) -> Option<Own> {
    if space.mode != Mode::LivePreview || space.style.single_line {
        return None;
    }
    state.pending = false;
    let (_, kind) = callout(line)?;
    let title = first(syntax, index)?;
    let key = key(syntax, title)?;
    let folded_now = folded(syntax, title, state)?;
    let top = title == index;
    let next = syntax.lines.get(index + 1).is_some_and(belongs);
    // A folded body is not on screen: the box rounds its bottom at the title.
    let bottom = !next || (top && folded_now);
    state.boxes.insert(line.range.start, Boxed { key, callout: *kind, top, bottom, folded: folded_now });
    if top || !folded_now {
        return None;
    }
    if space.caret.touches(&line.range) {
        // The caret was put into the body: the callout unfolds rather than
        // swallowing it.
        state.folded.insert(key, false);
        return None;
    }
    // A folded body takes no height.
    Some(Own { height: px(0.), instead: true })
}

/// The first line of the callout that holds the line at `index`.
fn first(syntax: &Syntax, index: usize) -> Option<usize> {
    let mut index = index;
    loop {
        let line = syntax.lines.get(index)?;
        let (_, callout) = callout(line)?;
        if callout.title {
            return Some(index);
        }
        index = index.checked_sub(1)?;
    }
}

/// Whether the callout that starts at `title` is folded, from the `-` or `+` of
/// its type the first time the line is drawn.
fn folded(syntax: &Syntax, title: usize, state: &mut State) -> Option<bool> {
    let key = key(syntax, title)?;
    Some(*state.folded.entry(key).or_insert(key.fold == Some(true)))
}

/// What makes a callout that callout while the lines above it come and go: its
/// type, the way its type line folds, and how many callouts of that type start
/// before it. A fold is kept by this rather than by the offset of the line, so
/// that a line typed or deleted above it does not lose it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    kind: &'static str,
    fold: Option<bool>,
    number: usize,
}

/// The identity of the callout that starts at `title`.
fn key(syntax: &Syntax, title: usize) -> Option<Key> {
    let (_, mine) = callout(syntax.lines.get(title)?)?;
    let number = syntax.lines.iter().take(title).filter(|line| starts_like(line, mine)).count();
    Some(Key { kind: name(mine.kind), fold: mine.fold, number })
}

/// Whether a line starts a callout that reads like the callout of `mine`.
fn starts_like(line: &Line, mine: &Callout) -> bool {
    callout(line).is_some_and(|(_, other)| other.title && other.kind == mine.kind && other.fold == mine.fold)
}

/// Whether a line is one of the body lines of a callout that started above it.
fn belongs(line: &Line) -> bool {
    callout(line).is_some_and(|(_, callout)| !callout.title)
}

/// What a line of this kind paints of its own, before or after its text: the
/// box of the callout and, on its first line, the icon of its type.
pub fn paint(line: &Line, state: &mut State, stage: Stage, painted: &mut Painted<'_>) {
    if stage != Stage::Before || painted.mode != Mode::LivePreview {
        return;
    }
    boxed(line, state, painted);
    // Over the box of the callout: a task on one of its lines is a task as
    // anywhere else.
    list::paint_task(line, stage, painted);
}

/// Paints the box of a callout over the line, and the icon of its type and the
/// chevron that folds it on the line of its title.
fn boxed(line: &Line, state: &State, painted: &mut Painted<'_>) {
    let Some((_, callout)) = callout(line) else {
        return;
    };
    let Some(boxed) = state.boxes.get(&line.range.start) else {
        return;
    };
    let colour = tone(callout.kind).colour(painted.style);
    let down = if boxed.top { RADIUS_S } else { px(0.) };
    let up = if boxed.bottom { RADIUS_S } else { px(0.) };
    let corners = Corners { top_left: down, top_right: down, bottom_right: up, bottom_left: up };
    let boxed_bounds = painted.bounds;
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
        point(boxed_bounds.right() - PAD - ICON_SIZE, boxed_bounds.top() + (boxed_bounds.size.height - ICON_SIZE) / 2.),
        size(ICON_SIZE, ICON_SIZE),
    );
    if let Err(error) =
        painted.window.paint_svg(place, chevron.path().into(), TransformationMatrix::unit(), colour, painted.cx)
    {
        eprintln!("olivin-editor: cannot paint a callout chevron: {error}");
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
    if click.mode != Mode::LivePreview || click.button != MouseButton::Left || click.modifiers.secondary() {
        return Answer::Pass;
    }
    if let Some(answer) = state.ticked.click(line, click) {
        // A task on a line of the callout is ticked as one anywhere else.
        return answer;
    }
    let Some((_, kind)) = callout(line) else {
        return Answer::Pass;
    };
    if !kind.title || kind.fold.is_none() || !click.bounds.contains(&click.point) {
        return Answer::Pass;
    }
    if click.point.x < click.bounds.right() - CHEVRON {
        // Off the chevron: the caret goes where the click landed.
        return Answer::Pass;
    }
    let Some(key) = state.boxes.get(&line.range.start).map(|boxed| boxed.key) else {
        return Answer::Pass;
    };
    if std::mem::replace(&mut state.pending, true) {
        // The second delivery of one click: the callout is already folded.
        return Answer::Repaint;
    }
    let folded = state.folded.entry(key).or_insert(kind.fold == Some(true));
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
        let marker = callout(&line).map(|(marker, _)| marker.clone()).expect("the marker of a callout");
        let away = Caret { cursor: usize::MAX, selection: None };
        let mut drawn = Drawn::default();
        draw(&note, &mut drawn, &marker, &line, &away, true);
        assert_eq!(drawn.right, PAD, "the free inside of the box is kept at the right too");
        let mut source = Drawn::default();
        draw(&note, &mut source, &marker, &line, &away, false);
        assert_eq!(source.right, px(0.), "source mode draws every character, to the edge");
    }
}
