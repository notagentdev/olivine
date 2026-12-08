//! A picture, an embedded note or an embedded file: what an image link draws.
//!
//! The host resolves every embed of the text and hands the answers to
//! [`Editor::set_embeds`]; a link it did not answer for is drawn as missing, a
//! box with the name of its target. A picture is loaded by the asset cache of
//! gpui, off the main thread and once for the whole session, and the size it
//! has on disk decides the height of its line until the note asks for one.
//!
//! An embed alone on its line draws instead of the line's text, which shows
//! while the caret or the selection is on the line; inside other text it stays a
//! link, with the picture or the box below the text.

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{
    AnyElement, Bounds, Context, Corners, ImgResourceLoader, MouseButton, Pixels, Point, Resource, Size, TextAlign,
    WindowTextSystem, WrappedLine, fill, point, px, size,
};
use olivin_core::Link;
use olivin_markdown::syntax::{Line, Span, SpanKind, Syntax};
use olivin_ui::{FONT_UI_SMALL, RADIUS_S};

use super::{Answer, Caret, Click, Edit, Keys, Own, Painted, Space, Stage, draw};
use crate::Editor;
use crate::EditorEvent;
use crate::Mode;
use crate::display::{Display, Piece};
use crate::inline::{self, Face, Tone};
use crate::layout::Style;

/// The space between the text of a line and the embed below it.
const GAP: Pixels = px(8.);
/// The space inside a box, around its name and its text.
const PAD: Pixels = px(12.);
/// The height of one line of a name or of the text of a note.
const LINE: Pixels = px(20.);
/// The height of a box that holds a name only.
const BOX: Pixels = px(44.);
/// The tallest an embedded note gets: the rest of it is cut off.
const NOTE_MAX: Pixels = px(400.);
/// The width of the accent bar at the left of an embedded note.
const BAR: Pixels = px(2.);
/// How many bytes of an embedded note are drawn at most: more than the box of
/// [`NOTE_MAX`] holds, and little enough to draw in a frame.
const NOTE_BYTES: usize = 4000;

/// What the host resolved an embed to: what is drawn in place of its text.
#[derive(Clone, Debug, PartialEq)]
pub enum Embed {
    /// A picture on disk.
    Image(PathBuf),
    /// A note: its name, and the text to draw, cut to the section the link asks
    /// for.
    Note { name: String, text: String },
    /// A file of any other kind.
    File { name: String },
}

/// What a line of this kind keeps between frames.
#[derive(Default)]
pub struct State {
    /// The answer of the host for every embed of the text, with the link it answers.
    embeds: Vec<(Link, Embed)>,
    /// The target an image span draws, as written, to the place in `embeds` of
    /// the link it names. Both `target` and `target#heading` are kept.
    names: HashMap<String, usize>,
    /// What `own` decided for the line starting at this offset, for `paint` and `click`.
    placed: HashMap<usize, Placed>,
    /// The size every picture has on disk: `None` for one that does not load.
    pictures: HashMap<PathBuf, Option<Size<Pixels>>>,
    /// The name and the text of every embedded note, shaped for a width.
    notes: HashMap<String, Note>,
    /// The embeds the text had last: what an edit compares against.
    links: Option<Vec<Link>>,
}

/// What a line of this kind draws in place of its text or below it.
#[derive(Clone, Debug)]
struct Placed {
    kind: Kind,
    /// The link a click opens.
    link: Option<Link>,
    /// The target of the image span, which names the note of `State::notes`.
    key: String,
    /// The text of the box, shaped.
    name: WrappedLine,
    size: Size<Pixels>,
}

/// What a line of this kind draws.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    /// A link the host did not answer for.
    Missing,
    /// A picture on disk.
    Picture(PathBuf),
    /// A picture from the web, which no host resolves.
    Web(String),
    /// An embedded note.
    Note,
    /// Another file.
    File,
}

impl Placed {
    /// Where the embed is drawn, in the space of its line: at the top of the
    /// space `own` asked for, never wider than the column.
    fn bounds(&self, own: Bounds<Pixels>) -> Bounds<Pixels> {
        let width = self.size.width.min(own.size.width);
        Bounds::new(
            point(own.origin.x, own.origin.y + own.size.height - self.size.height),
            size(width, self.size.height),
        )
    }

    /// The band of the box a click on the name of an embedded note is in.
    fn name_band(&self, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
        Bounds::new(bounds.origin, size(bounds.size.width, PAD + LINE))
    }
}

/// The name, the text and the height of an embedded note, shaped for a width.
struct Note {
    /// The width of the column it was shaped for.
    width: Pixels,
    body: Vec<WrappedLine>,
    height: Pixels,
}

/// The piece that draws an image as the text of its target, if the span is one:
/// nothing at all for an embed that is alone on its line, while the caret is
/// away from it.
pub fn piece(span: &Span, line: &Line) -> Option<Piece> {
    match &span.kind {
        SpanKind::Image { target, .. } => {
            let alone = span.range == line.range;
            Some(Piece { range: span.range.clone(), shown: (!alone).then(|| target.clone()) })
        }
        _ => None,
    }
}

// The ten places a later task plugs in: see the comment at the top of this
// module. An embed takes no key, no text and no move, and has no menu of its
// own: a click on it is all it answers.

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

/// What a line of this kind draws of its own: the picture, or the box of the
/// embed, below its text, or instead of it while the caret is away from the line.
pub fn own(
    syntax: &Syntax,
    line: &Line,
    state: &mut State,
    space: &Space<'_>,
    text_system: &WindowTextSystem,
) -> Option<Own> {
    if space.mode != Mode::LivePreview || space.style.single_line {
        state.placed.remove(&line.range.start);
        return None;
    }
    let span = image(syntax, line)?;
    let SpanKind::Image { target, width, height } = &span.kind else {
        return None;
    };
    // A picture from the web is no link of the note: nothing resolves it.
    let web = is_web(target);
    let answer = if web { None } else { answer_of(state, target) };
    let (kind, label) = match &answer {
        _ if web => (Kind::Web(target.clone()), target.clone()),
        Some((_, embed)) => {
            let kind = match embed {
                Embed::Image(path) => Kind::Picture(path.clone()),
                Embed::Note { .. } => Kind::Note,
                Embed::File { .. } => Kind::File,
            };
            (kind, box_text(embed).to_owned())
        }
        None => (Kind::Missing, last_segment(target).to_owned()),
    };
    let size = match (&kind, &answer) {
        (Kind::Note, Some((_, Embed::Note { text, .. }))) => {
            note_size(state, target, text, space.width, space.style, text_system)
        }
        (Kind::Picture(path), _) => {
            let intrinsic = state.pictures.get(path).copied().flatten();
            picture(width.map(|width| px(width as f32)), height.map(|height| px(height as f32)), intrinsic, space.width)
                .unwrap_or_else(|| size(space.width, BOX))
        }
        _ => size(space.width, BOX),
    };
    let name = box_name(space.style, text_system, &label, space.width - PAD * 2.);
    // An embed alone on its line is the whole line: it draws instead of its text.
    let instead = span.range == line.range && !space.caret.touches(&line.range);
    let height = if instead { size.height } else { size.height + GAP };
    let link = answer.map(|(link, _)| link);
    let placed = Placed { kind, link, key: target.clone(), name, size };
    state.placed.insert(line.range.start, placed);
    Some(Own { height, instead })
}

/// What a line of this kind paints of its own: nothing before its text, the
/// picture or the box after it.
pub fn paint(line: &Line, state: &mut State, stage: Stage, painted: &mut Painted<'_>) {
    if stage != Stage::After {
        return;
    }
    let Some(own) = painted.own else {
        return;
    };
    let Some(placed) = state.placed.get(&line.range.start).cloned() else {
        return;
    };
    let bounds = placed.bounds(own);
    match &placed.kind {
        Kind::Picture(path) => paint_picture(state, painted, &placed, path, bounds),
        Kind::Note => match state.notes.get(&placed.key) {
            Some(note) => paint_note(painted, &placed, note, bounds),
            None => paint_box(painted, &placed, bounds),
        },
        _ => paint_box(painted, &placed, bounds),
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

/// What a click on a line of this kind does: a click on the box of a file or on
/// the name of an embedded note opens it, a click on a picture from the web
/// opens the URL, and any other click is the editor's own.
pub fn click(line: &Line, state: &mut State, click: &Click) -> Answer {
    if click.button != MouseButton::Left || click.modifiers.secondary() {
        return Answer::Pass;
    }
    let Some(own) = click.own else {
        return Answer::Pass;
    };
    let Some(placed) = state.placed.get(&line.range.start) else {
        return Answer::Pass;
    };
    let bounds = placed.bounds(own);
    if !bounds.contains(&click.point) {
        return Answer::Pass;
    }
    let open = |link: Option<Link>| link.map_or(Answer::Pass, |link| Answer::Event(EditorEvent::OpenLink(link)));
    match &placed.kind {
        Kind::Web(url) => Answer::Event(EditorEvent::OpenUrl(url.clone())),
        Kind::File => open(placed.link.clone()),
        Kind::Note if placed.name_band(bounds).contains(&click.point) => open(placed.link.clone()),
        _ => Answer::Pass,
    }
}

/// The element a line of this kind draws over the editor, a menu: none.
pub fn element(_state: &mut State, _cx: &mut Context<Editor>) -> Option<AnyElement> {
    None
}

impl Editor {
    /// Every embed of the text, in the order it appears and each one once: the
    /// target of `![[Note]]` and of `![alt](pic.png)`, never a link to the web.
    pub fn embeds(&self) -> Vec<Link> {
        links_of(self.text())
    }

    /// What the host resolved the embeds of the text to: [`Editor::embeds`], each
    /// with the picture, note or file it names. A link the host left out is
    /// drawn as missing, and so is every embed before the first call.
    pub fn set_embeds(&mut self, embeds: Vec<(Link, Embed)>, cx: &mut Context<Self>) {
        let mut names = HashMap::new();
        for (index, (link, _)) in embeds.iter().enumerate() {
            names.insert(link.target.clone(), index);
            if let Some(heading) = &link.heading {
                names.insert(format!("{}#{heading}", link.target), index);
            }
        }
        let links = links_of(self.buffer.text());
        let mut state = self.state.borrow_mut();
        state.embed.embeds = embeds;
        state.embed.names = names;
        state.embed.notes.clear();
        state.embed.placed.clear();
        state.embed.links = Some(links);
        drop(state);
        cx.notify();
    }

    /// The embeds of the text are not the ones they were: the host resolves them
    /// again and calls [`Editor::set_embeds`]. Sent after an edit that changed
    /// them, never when the text was set.
    pub(crate) fn embeds_changed(&mut self, cx: &mut Context<Self>) {
        let links = links_of(self.buffer.text());
        let mut state = self.state.borrow_mut();
        if state.embed.links.as_deref().unwrap_or_default() == links.as_slice() {
            return;
        }
        state.embed.links = Some(links);
        state.embed.placed.clear();
        drop(state);
        cx.emit(EditorEvent::EmbedsChanged);
    }
}

/// The embeds of `text`, in the order it appears, each one once.
fn links_of(text: &str) -> Vec<Link> {
    // shortcut: a note that embeds something is read whole again after every
    // edit, because the syntax cache of the layout keeps no links; read only the
    // lines an edit touched if typing in such a note ever gets slow.
    if !text.contains("![") {
        return Vec::new();
    }
    let mut links: Vec<Link> = Vec::new();
    for link in olivin_markdown::parse(text).links {
        if !link.embed || is_web(&link.target) || links.iter().any(|seen| same(seen, &link)) {
            continue;
        }
        links.push(link);
    }
    links
}

/// Whether two links name the same embed, wherever they are in the text.
fn same(one: &Link, other: &Link) -> bool {
    one.kind == other.kind && one.target == other.target && one.heading == other.heading
}

/// The image span of `line`, if it has one.
fn image<'a>(syntax: &'a Syntax, line: &Line) -> Option<&'a Span> {
    syntax.spans.get(line.spans.clone())?.iter().find(|span| matches!(span.kind, SpanKind::Image { .. }))
}

/// The answer of the host for `target`, with the link it answers: the target as
/// written, or its note without the heading its section is in.
fn answer_of(state: &State, target: &str) -> Option<(Link, Embed)> {
    let index =
        state.names.get(target).or_else(|| state.names.get(target.split_once('#').map_or(target, |(base, _)| base)))?;
    state.embeds.get(*index).map(|(link, embed)| (link.clone(), embed.clone()))
}

/// Whether a target names a URL rather than a file of the vault.
fn is_web(target: &str) -> bool {
    target.starts_with("http://") || target.starts_with("https://")
}

/// The last segment of a target: the name a box shows when nothing resolved it.
fn last_segment(target: &str) -> &str {
    target.rsplit('/').next().unwrap_or(target)
}

/// The text of the box an embed is drawn as.
fn box_text(embed: &Embed) -> &str {
    match embed {
        Embed::Image(path) => path.file_name().and_then(|name| name.to_str()).unwrap_or_default(),
        Embed::Note { name, .. } | Embed::File { name } => name,
    }
}

/// The size a picture is drawn at: its own size, the width or the height the
/// note asks for with the rest from its proportions, never wider than `column`.
fn picture(
    width: Option<Pixels>,
    height: Option<Pixels>,
    intrinsic: Option<Size<Pixels>>,
    column: Pixels,
) -> Option<Size<Pixels>> {
    let intrinsic = intrinsic.filter(|size| size.width > px(0.) && size.height > px(0.));
    let drawn = match (width, height) {
        (Some(width), Some(height)) => size(width, height),
        (Some(width), None) => {
            let intrinsic = intrinsic?;
            size(width, width * (intrinsic.height / intrinsic.width))
        }
        (None, Some(height)) => {
            let intrinsic = intrinsic?;
            size(height * (intrinsic.width / intrinsic.height), height)
        }
        (None, None) => intrinsic?,
    };
    if drawn.width <= px(0.) || drawn.height <= px(0.) {
        return None;
    }
    let width = drawn.width.min(column);
    Some(size(width, drawn.height * (width / drawn.width)))
}

/// The box of an embedded note: its name, shaped for the width of the column.
fn box_name(style: &Style, text_system: &WindowTextSystem, name: &str, width: Pixels) -> WrappedLine {
    let run = inline::text_run(style, name.len(), Face::tone(Tone::Muted));
    let width = width.max(px(0.));
    let mut lines =
        text_system.shape_text(name.to_owned().into(), FONT_UI_SMALL, &[run], Some(width), Some(1)).unwrap_or_default();
    lines.pop().unwrap_or_default()
}

/// How big the box of an embedded note is, shaping its text the first time or
/// when the column is a different width.
fn note_size(
    state: &mut State,
    key: &str,
    text: &str,
    column: Pixels,
    style: &Style,
    text_system: &WindowTextSystem,
) -> Size<Pixels> {
    let width = (column - PAD * 2. - BAR).max(px(64.));
    if let Some(note) = state.notes.get(key)
        && note.width == width
    {
        return size(column, note.height);
    }
    let (body_text, faces) = drawn_text(text);
    let runs: Vec<_> = inline::runs(&faces, body_text.len())
        .into_iter()
        .map(|(range, face)| inline::text_run(style, range.len(), face))
        .collect();
    let room = NOTE_MAX - (PAD * 2. + LINE);
    let clamp = (room / LINE).max(1.) as usize;
    let mut body =
        text_system.shape_text(body_text.into(), FONT_UI_SMALL, &runs, Some(width), Some(clamp)).unwrap_or_default();
    body.truncate(clamp);
    let height = body.iter().fold(PAD * 2. + LINE, |height, line| height + line.size(LINE).height);
    state.notes.insert(key.to_owned(), Note { width, body: body.into_vec(), height });
    size(column, height)
}

/// The text of an embedded note as Live Preview draws it, with the faces of
/// every byte of it, cut to what the box can hold.
fn drawn_text(text: &str) -> (String, Vec<(Range<usize>, Face)>) {
    let text = clip(text);
    let syntax = olivin_markdown::syntax::syntax(text);
    let mut drawn = String::new();
    let mut faces: Vec<(Range<usize>, Face)> = Vec::new();
    for (index, line) in syntax.lines.iter().enumerate() {
        let source = text.get(line.range.clone()).unwrap_or_default();
        let caret = Caret { cursor: usize::MAX, selection: None };
        let block = draw(&syntax, index, source, &caret, Mode::LivePreview);
        let local = |range: &Range<usize>| {
            range.start.saturating_sub(line.range.start)..range.end.saturating_sub(line.range.start)
        };
        let pieces: Vec<Piece> =
            block.pieces.iter().map(|piece| Piece { range: local(&piece.range), shown: piece.shown.clone() }).collect();
        let display = Display::new(source, pieces);
        if index > 0 {
            drawn.push('\n');
        }
        let start = drawn.len();
        drawn.push_str(display.text());
        for (range, face) in &block.faces {
            if let Some(shown) = display.range(local(range)) {
                faces.push((start + shown.start..start + shown.end, *face));
            }
        }
    }
    (drawn, faces)
}

/// The start of `text`, cut to a character boundary, that the box holds at most.
fn clip(text: &str) -> &str {
    let mut end = text.len().min(NOTE_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.get(..end).unwrap_or_default()
}

/// Paints the picture of an embed, or the box with its name while it loads or
/// when it does not load at all.
fn paint_picture(state: &mut State, painted: &mut Painted<'_>, placed: &Placed, path: &Path, bounds: Bounds<Pixels>) {
    let source = Resource::Path(Arc::from(path));
    // Loaded once, off the main thread, and kept by the asset cache: this only
    // looks the answer up after the first frame.
    let loaded = painted.window.use_asset::<ImgResourceLoader>(&source, painted.cx);
    let Some(data) = (match loaded {
        Some(Ok(data)) => Some(data),
        Some(Err(_)) | None => None,
    }) else {
        paint_box(painted, placed, bounds);
        return;
    };
    // The size of the picture on disk is the height of its line, until the note
    // asks for one: the frame that learns it asks for another.
    if !state.pictures.contains_key(path) {
        let Size { width, height } = data.size(0);
        state.pictures.insert(path.to_path_buf(), Some(size(px(width.0 as f32), px(height.0 as f32))));
        painted.cx.notify(painted.window.current_view());
    }
    let _ = painted.window.paint_image(bounds, Corners::all(RADIUS_S), data, 0, false);
}

/// Paints the box of a note: the accent bar at the left, the name, and the text.
fn paint_note(painted: &mut Painted<'_>, placed: &Placed, note: &Note, bounds: Bounds<Pixels>) {
    let style = painted.style;
    painted.window.paint_quad(fill(bounds, style.surface));
    painted.window.paint_quad(fill(Bounds::new(bounds.origin, size(BAR, bounds.size.height)), style.accent));
    let left = bounds.left() + PAD + BAR;
    let name = Bounds::new(bounds.origin, size(bounds.size.width, bounds.size.height));
    let _ = placed.name.paint(
        point(left, bounds.top() + PAD),
        LINE,
        TextAlign::Left,
        Some(name),
        painted.window,
        painted.cx,
    );
    let top = bounds.top() + PAD + LINE;
    let height = (bounds.bottom() - PAD - top).max(px(0.));
    let clip = Bounds::new(point(left, top), size((bounds.size.width - PAD * 2. - BAR).max(px(0.)), height));
    let mut origin = top;
    for line in &note.body {
        let _ = line.paint(point(left, origin), LINE, TextAlign::Left, Some(clip), painted.window, painted.cx);
        origin += line.size(LINE).height;
    }
}

/// Paints the box of an embed that is not a picture: its name, or the URL of a
/// picture from the web.
fn paint_box(painted: &mut Painted<'_>, placed: &Placed, bounds: Bounds<Pixels>) {
    let style = painted.style;
    painted.window.paint_quad(
        fill(bounds, style.surface).corner_radii(RADIUS_S).border_widths(px(1.)).border_color(style.border),
    );
    let left = bounds.left() + PAD;
    let clip =
        Bounds::new(point(left, bounds.top()), size((bounds.size.width - PAD * 2.).max(px(0.)), bounds.size.height));
    let origin = point(left, bounds.top() + (bounds.size.height - LINE) * 0.5);
    let _ = placed.name.paint(origin, LINE, TextAlign::Left, Some(clip), painted.window, painted.cx);
}

#[cfg(test)]
#[path = "embed_tests.rs"]
mod embed_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use olivin_markdown::syntax::syntax;

    fn image_of(text: &str) -> (Syntax, Line) {
        let syntax = syntax(text);
        let line = syntax.lines.first().cloned().expect("a line");
        (syntax, line)
    }

    #[test]
    fn an_image_becomes_the_text_of_its_target() {
        let (syntax, line) = image_of("a ![alt](p.png) b");
        let image =
            syntax.spans.iter().find(|span| matches!(span.kind, SpanKind::Image { .. })).expect("an image span");
        let piece = piece(image, &line).expect("a piece");
        assert_eq!(piece.shown.as_deref(), Some("p.png"));
        assert_eq!(piece.range, 2..15);
    }

    #[test]
    fn a_wiki_embed_becomes_the_text_of_its_target() {
        let (syntax, line) = image_of("a ![[f.png]] b");
        let image =
            syntax.spans.iter().find(|span| matches!(span.kind, SpanKind::Image { .. })).expect("an image span");
        assert_eq!(piece(image, &line).and_then(|piece| piece.shown).as_deref(), Some("f.png"));
    }

    #[test]
    fn an_embed_alone_on_its_line_is_drawn_as_nothing_at_all() {
        let (syntax, line) = image_of("![[f.png]]");
        let image =
            syntax.spans.iter().find(|span| matches!(span.kind, SpanKind::Image { .. })).expect("an image span");
        assert_eq!(piece(image, &line).and_then(|piece| piece.shown), None);
    }

    #[test]
    fn a_link_is_not_an_image() {
        let (syntax, line) = image_of("[text](p.md)");
        let link = syntax.spans.first().expect("a span");
        assert!(piece(link, &line).is_none());
    }

    #[test]
    fn a_picture_is_drawn_at_the_size_its_note_asks_for() {
        let column = px(700.);
        assert_eq!(
            picture(Some(px(300.)), Some(px(200.)), None, column),
            Some(size(px(300.), px(200.))),
            "both, without loading the picture"
        );
        // A width only follows the proportions of the picture.
        let intrinsic = Some(size(px(400.), px(100.)));
        assert_eq!(picture(Some(px(300.)), None, intrinsic, column), Some(size(px(300.), px(75.))));
        // Never wider than the column, and the height follows it.
        assert_eq!(picture(Some(px(1400.)), Some(px(700.)), None, column), Some(size(column, px(350.))));
        assert_eq!(picture(None, None, Some(size(px(1400.), px(700.))), column), Some(size(column, px(350.))));
        // A picture that fits is drawn as it is.
        assert_eq!(picture(None, None, Some(size(px(120.), px(80.))), column), Some(size(px(120.), px(80.))));
    }

    #[test]
    fn a_picture_of_an_unknown_size_is_a_box_until_it_loads() {
        assert_eq!(picture(None, None, None, px(700.)), None);
        assert_eq!(picture(Some(px(300.)), None, None, px(700.)), None, "its proportions are not known yet");
        assert_eq!(picture(None, Some(px(300.)), Some(size(px(0.), px(0.))), px(700.)), None, "a size of nothing");
    }

    #[test]
    fn a_box_shows_the_name_of_what_an_embed_names() {
        let image = Embed::Image(PathBuf::from("/vault/images/photo.png"));
        assert_eq!(box_text(&image), "photo.png");
        assert_eq!(box_text(&Embed::Note { name: "Note".to_owned(), text: String::new() }), "Note");
        assert_eq!(box_text(&Embed::File { name: "doc.pdf".to_owned() }), "doc.pdf");
        assert_eq!(last_segment("images/photo.png"), "photo.png");
        assert_eq!(last_segment("photo.png"), "photo.png");
    }

    #[test]
    fn the_embeds_of_a_note_are_its_embeds_in_order_and_each_once() {
        let links = links_of("![[a.png]] then ![b](b.png) and ![[a.png]] again\n\n[a](a.md) ![[Note#Part]]");
        let targets: Vec<&str> = links.iter().map(|link| link.target.as_str()).collect();
        assert_eq!(targets, ["a.png", "b.png", "Note"]);
        assert_eq!(links.get(2).and_then(|link| link.heading.clone()), Some("Part".to_owned()));
    }

    #[test]
    fn a_link_to_the_web_is_no_embed_of_the_note() {
        assert!(links_of("![x](https://e.org/p.png)").is_empty());
        assert!(links_of("![[https://e.org/p.png]]").is_empty());
        assert!(links_of("a plain note, no embed at all").is_empty());
    }

    #[test]
    fn an_embedded_note_keeps_live_preview_and_drops_the_syntax() {
        let (text, faces) = drawn_text("# Title\n\nsome **bold** text\n\n- an item");
        assert!(text.contains("Title") && !text.contains('#'), "the marks of a heading are syntax: {text:?}");
        assert!(!text.contains("**"), "the marks of an element the caret is not in are gone: {text:?}");
        assert!(text.contains("bold"), "{text:?}");
        assert!(!text.contains("- "), "a list marker is syntax: {text:?}");
        assert!(faces.iter().any(|(_, face)| *face == Face::bold()), "the word is still bold: {faces:?}");
        // Every face is inside the text it was drawn for.
        assert!(faces.iter().all(|(range, _)| range.end <= text.len()), "{faces:?} in {text:?}");
    }

    #[test]
    fn an_embedded_note_is_cut_to_what_the_box_holds() {
        let long = "a line of text\n".repeat(2000);
        let cut = clip(&long);
        assert!(cut.len() <= NOTE_BYTES, "{} bytes", cut.len());
        assert!(long.starts_with(cut));
        // A cut is never inside a character.
        let wide = "日本語".repeat(2000);
        let cut = clip(&wide);
        assert!(wide.starts_with(cut));
        assert!(cut.len() <= NOTE_BYTES);
    }
}
