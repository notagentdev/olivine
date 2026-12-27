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

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use gpui::{
    AnyElement, App, Bounds, Context, Corners, ImgResourceLoader, MouseButton, Pixels, Point, Resource, Size,
    TextAlign, Window, WindowTextSystem, WrappedLine, fill, point, px, size,
};
use olivin_core::Link;
use olivin_markdown::syntax::{Line, Span, SpanKind, Syntax};
use olivin_ui::{FONT_UI_SMALL, FONT_UI_SMALLER, RADIUS_S};

use super::{Answer, Caret, Click, Edit, Keys, Own, Painted, Space, Stage};
use crate::Editor;
use crate::EditorEvent;
use crate::Mode;
use crate::display::Piece;
use crate::inline::{self, Face, Tone};
use crate::layout::Style;
use crate::passage::{self, LayerItem, Live};

/// The space between the text of a line and the embed below it.
const GAP: Pixels = px(8.);
/// The space inside a box, around its name and its text.
const PAD: Pixels = px(12.);
/// The height of one line of a name.
const LINE: Pixels = px(20.);
/// The height of a box that holds a name only.
const BOX: Pixels = px(44.);
/// The width of the accent bar at the left of an embedded note.
const BAR: Pixels = px(2.);
const NOTE_CHROME: Pixels = px(44.);
/// The height of a button in the box of a web picture without an answer.
const BUTTON: Pixels = px(24.);
/// The room at the left and right of the label of such a button.
const BUTTON_PAD: Pixels = px(8.);

/// What the host resolved an embed to: what is drawn in place of its text.
#[derive(Clone, Debug, PartialEq)]
pub enum Embed {
    /// A picture on disk.
    Image(PathBuf),
    /// A picture from an in-memory document.
    ImageBytes(Arc<[u8]>),
    /// A note: its name, and the text to draw, cut to the section the link asks
    /// for.
    Note { name: String, text: String },
    /// A file of any other kind.
    File { name: String },
    /// A view drawn by the host.
    View(crate::HostView),
}

/// What the host found for a picture from the web.
#[derive(Clone, Debug, PartialEq)]
pub enum WebPicture {
    /// The file that holds the picture, outside the vault.
    File(PathBuf),
    /// Why there is no picture: one short line for the box.
    Failed(String),
}

/// What a line of this kind keeps between frames.
#[derive(Default)]
pub struct State {
    html_images: crate::html::Images,
    markdown_images: crate::html::Offsets,
    markdown_links: MarkdownLinks,
    web_sources: Vec<String>,
    web_version: u64,
    web_answers: HashMap<String, WebPicture>,
    /// The answer of the host for every embed of the text, with the link it answers.
    embeds: Vec<(Link, Embed)>,
    /// The target an image span draws, as written, to the place in `embeds` of
    /// the link it names. Both `target` and `target#heading` are kept.
    names: HashMap<String, usize>,
    /// What `own` decided for the line starting at this offset, for `paint` and `click`.
    placed: HashMap<usize, Placed>,
    /// The size every picture has on disk: `None` for one that does not load.
    pictures: HashMap<PathBuf, Option<Size<Pixels>>>,
    memory: HashMap<usize, MemoryPicture>,
    picture_files: HashMap<PathBuf, Option<(u64, SystemTime)>>,
    /// An estimate per resolved answer, and a measurement per displayed site.
    estimates: HashMap<usize, Pixels>,
    heights: HashMap<usize, Pixels>,
    has_views: bool,
    pub(crate) live: HashMap<usize, (String, Live)>,
    focused: Option<usize>,
    /// The scale of a bare editor, whose text is a picture of a card: a view with a height of its own grows with it.
    pub(crate) card_scale: Option<f32>,
    nested: bool,
    revision: u64,
    /// The embeds the text had last: what an edit compares against.
    links: Option<Vec<Link>>,
}

/// The indexing parser and the display syntax do not expose the same links.
/// Keep the indexing parser's links until an edit may have changed them.
#[derive(Default)]
struct MarkdownLinks {
    version: u64,
    links: Vec<Link>,
    #[cfg(test)]
    parses: usize,
}

impl MarkdownLinks {
    fn update(&mut self, buffer: &crate::Buffer, has_images: bool) -> &[Link] {
        let version = buffer.version();
        if self.version != version {
            let edit = buffer.last_edit.as_ref().filter(|_| self.version + 1 == version && self.version != 0);
            if !has_images {
                self.links.clear();
            } else if let Some((new, old)) = edit.filter(|(new, old)| !may_change_links(buffer.text(), new, old)) {
                let old_end = new.start + old.len();
                for link in self.links.iter_mut().filter(|link| link.range.start >= old_end) {
                    link.range = (link.range.start - old_end + new.end)..(link.range.end - old_end + new.end);
                }
            } else {
                #[cfg(test)]
                {
                    self.parses += 1;
                }
                self.links = links_of(buffer.text());
            }
            self.version = version;
        }
        &self.links
    }
}

fn may_change_links(text: &str, new: &Range<usize>, removed: &str) -> bool {
    let (Some(before), Some(after)) = (text.get(..new.start), text.get(new.end..)) else { return true };
    let prefix = before.rsplit_once('\n').map_or(before, |(_, prefix)| prefix);
    let suffix = after.split_once('\n').map_or(after, |(suffix, _)| suffix);
    let touches_marker = |lines: &str| {
        lines.lines().any(|line| {
            let line = line.trim_start();
            // Delimiters can hide or reveal embeds on lines the edit did not touch.
            line.contains("![") || line.starts_with("```") || line.starts_with("~~~") || line.trim_end() == "---"
        })
    };
    let lines = new.start - prefix.len()..new.end + suffix.len();
    text.get(lines).is_none_or(touches_marker) || touches_marker(&[prefix, removed, suffix].concat())
}

/// What a line of this kind draws in place of its text or below it.
#[derive(Clone, Debug)]
struct Placed {
    kind: Kind,
    /// The link a click opens.
    link: Option<Link>,
    /// The target of the image span, as written in the embed.
    key: String,
    /// The text of the box, shaped.
    name: WrappedLine,
    reason: Option<WrappedLine>,
    /// "Load this picture" and "Always from <host>" of a web picture without an answer: each label, shaped, and
    /// whether it allows the host from now on.
    buttons: Vec<(WrappedLine, bool)>,
    size: Size<Pixels>,
    inset: Pixels,
}

struct MemoryPicture {
    image: Arc<gpui::Image>,
    size: Option<Size<Pixels>>,
}

/// What a line of this kind draws.
#[derive(Clone, Debug, PartialEq)]
enum Kind {
    /// A link the host did not answer for.
    Missing,
    /// A picture on disk.
    Picture(PathBuf),
    Memory(usize),
    /// A picture from the web, with a file if the host found one.
    Web(Option<PathBuf>),
    /// An embedded note.
    Note,
    /// Another file.
    File,
    /// A view drawn by the host in the embed's bounds.
    View(crate::HostView),
}

impl Placed {
    /// Where the embed is drawn, in the space of its line: at the top of the
    /// space `own` asked for, never wider than the column.
    fn bounds(&self, own: Bounds<Pixels>) -> Bounds<Pixels> {
        let width = self.size.width.min((own.size.width - self.inset).max(px(0.)));
        Bounds::new(
            point(own.origin.x + self.inset, own.origin.y + own.size.height - self.size.height),
            size(width, self.size.height),
        )
    }

    /// The buttons of the box `bounds` of a web picture without an answer, right-aligned in it and centred in its
    /// height, each with whether it allows the host from now on.
    fn button_bounds(&self, bounds: Bounds<Pixels>) -> Vec<(Bounds<Pixels>, bool)> {
        let mut right = bounds.right() - PAD;
        let top = bounds.top() + (bounds.size.height - BUTTON) * 0.5;
        let mut placed: Vec<_> = self
            .buttons
            .iter()
            .rev()
            .map(|(label, always)| {
                let width = label.width() + BUTTON_PAD * 2.;
                right -= width;
                let button = Bounds::new(point(right, top), size(width, BUTTON));
                right -= GAP;
                (button, *always)
            })
            .collect();
        placed.reverse();
        placed
    }

    /// The band of the box a click on the name of an embedded note is in.
    fn name_band(&self, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
        Bounds::new(bounds.origin, size(bounds.size.width, PAD + LINE))
    }

    fn body(&self, own: Bounds<Pixels>) -> Bounds<Pixels> {
        let bounds = self.bounds(own);
        Bounds::new(
            point(bounds.left() + PAD + BAR, bounds.top() + PAD + LINE),
            size((bounds.size.width - PAD * 2. - BAR).max(px(0.)), (bounds.size.height - NOTE_CHROME).max(px(0.))),
        )
    }
}

impl State {
    #[cfg(test)]
    pub(crate) fn placed_bounds(&self, start: usize, slot: Bounds<Pixels>) -> Option<Bounds<Pixels>> {
        Some(self.placed.get(&start)?.bounds(slot))
    }

    pub(crate) fn set_nested(&mut self, nested: bool) {
        self.nested = nested;
    }

    pub(crate) fn set_mode(&self, mode: Mode, cx: &mut App) {
        for (_, live) in self.live.values() {
            live.set_mode(mode, cx);
        }
    }

    pub(crate) fn set_code_font(&self, family: &Option<gpui::SharedString>, cx: &mut App) {
        for (_, live) in self.live.values() {
            live.view.update(cx, |child, cx| child.set_code_font(family.clone(), cx));
        }
    }

    pub(crate) fn set_tab_width(&self, width: u8, cx: &mut App) {
        for (_, live) in self.live.values() {
            live.view.update(cx, |child, cx| child.set_tab_width(width, cx));
        }
    }

    pub(crate) fn set_html_paste(&self, source: &Option<crate::HtmlSource>, cx: &mut App) {
        for (_, live) in self.live.values() {
            live.view.update(cx, |child, cx| child.set_html_paste(source.clone(), cx));
        }
    }

    pub(crate) fn set_strict_line_breaks(&self, strict: bool, cx: &mut App) {
        for (_, live) in self.live.values() {
            live.view.update(cx, |child, cx| child.set_strict_line_breaks(strict, cx));
        }
    }

    pub(crate) fn update_focus(&mut self, window: &Window) {
        self.focused = self.live.iter().find(|(_, (_, live))| live.focus.is_focused(window)).map(|(start, _)| *start);
    }

    pub(crate) fn has_passages(&self) -> bool {
        !self.estimates.is_empty()
    }

    pub(crate) fn has_views(&self) -> bool {
        self.has_views
    }

    pub(crate) fn view_at(&self, start: usize, slot: Bounds<Pixels>) -> Option<(crate::HostView, Bounds<Pixels>)> {
        let placed = self.placed.get(&start)?;
        let Kind::View(view) = &placed.kind else { return None };
        Some((view.clone(), placed.bounds(slot)))
    }

    /// Keeps the height the content of the view on the line at `start` needs. Whether it is another one than before.
    pub(crate) fn view_measured(&mut self, start: usize, height: Pixels) -> bool {
        let Some(answer) = self.placed.get(&start).and_then(|placed| answer_index(self, &placed.key)) else {
            return false;
        };
        let Some((_, Embed::View(view))) = self.embeds.get_mut(answer) else { return false };
        let changed = view.measured(height);
        if changed {
            self.revision = self.revision.wrapping_add(1);
        }
        changed
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn focused(&self) -> Option<usize> {
        self.focused
    }

    pub(crate) fn estimate(&self, syntax: &Syntax, line: &Line, caret: &Caret<'_>, mode: Mode) -> Option<Own> {
        if !line.prefix.is_empty() && !crate::reading::formats(mode) {
            return None;
        }
        let span = image(syntax, line)?;
        let SpanKind::Image { target, .. } = &span.kind else { return None };
        let answer = answer_index(self, target)?;
        let height = match &self.embeds.get(answer)?.1 {
            Embed::View(view) if crate::reading::formats(mode) => self.view_height(view),
            _ => self.note_height(answer, target, line.range.start)?,
        };
        let instead = line.prefix.is_empty()
            && crate::reading::formats(mode)
            && span.range == line.range
            && !caret.touches(&line.range);
        Some(Own { height: if instead { height } else { height + GAP }, instead })
    }

    /// The height of a view of the host. One that fits its content was measured as it is drawn.
    fn view_height(&self, view: &crate::HostView) -> Pixels {
        match self.card_scale {
            Some(scale) if view.fit.is_none() => view.height * scale,
            _ => view.height,
        }
    }

    fn note_height(&self, answer: usize, target: &str, start: usize) -> Option<Pixels> {
        let estimate = self.estimates.get(&answer)?;
        let body = self
            .placed
            .get(&start)
            .filter(|placed| placed.key == target)
            .and_then(|_| self.heights.get(&start))
            .unwrap_or(estimate);
        Some(NOTE_CHROME + *body)
    }
}

/// The link text. An embed drawn instead of its line skips the text entirely.
pub fn piece(span: &Span, _line: &Line) -> Option<Piece> {
    let SpanKind::Image { target, .. } = &span.kind else { return None };
    Some(Piece { range: span.range.clone(), shown: Some(target.clone()) })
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
    own_span(line, state, space, text_system, image(syntax, line)?)
}

pub(crate) fn own_span(
    line: &Line,
    state: &mut State,
    space: &Space<'_>,
    text_system: &WindowTextSystem,
    span: &Span,
) -> Option<Own> {
    if state.nested || space.style.single_line {
        return None;
    }
    let SpanKind::Image { target, width, height } = &span.kind else {
        return None;
    };
    let web = is_web(target);
    let web_answer = state.web_answers.get(target);
    let answer = if web { None } else { answer_of(state, target) };
    let contained = !line.prefix.is_empty();
    if !crate::reading::formats(space.mode) && (contained || !matches!(answer, Some((_, Embed::Note { .. })))) {
        state.placed.remove(&line.range.start);
        return None;
    }
    let (kind, label) = match answer {
        _ if web => {
            let path = match web_answer {
                Some(WebPicture::File(path)) => Some(path.clone()),
                _ => None,
            };
            (Kind::Web(path), target.clone())
        }
        Some((_, embed)) => {
            let kind = match embed {
                Embed::Image(path) => Kind::Picture(path.clone()),
                Embed::ImageBytes(_) => Kind::Memory(answer_index(state, target)?),
                Embed::Note { .. } => Kind::Note,
                Embed::File { .. } => Kind::File,
                Embed::View(view) => Kind::View(view.clone()),
            };
            (kind, box_text(embed).to_owned())
        }
        None => (Kind::Missing, last_segment(target).to_owned()),
    };
    let available = if contained { super::room(line, space.width) } else { space.width };
    let inner_width = available - PAD * 2.;
    let reason = match web_answer {
        Some(WebPicture::Failed(reason)) => {
            Some(box_line(space.style, text_system, reason, inner_width, FONT_UI_SMALLER, Tone::Error))
        }
        _ => None,
    };
    let size = match &kind {
        Kind::View(view) => size(available, state.view_height(view)),
        Kind::Note => size(available, state.note_height(answer_index(state, target)?, target, line.range.start)?),
        Kind::Picture(_) | Kind::Web(Some(_)) | Kind::Memory(_) => {
            let intrinsic = match &kind {
                Kind::Picture(path) | Kind::Web(Some(path)) => state.pictures.get(path).copied().flatten(),
                Kind::Memory(index) => state.memory.get(index).and_then(|picture| picture.size),
                _ => None,
            };
            picture(width.map(|width| px(width as f32)), height.map(|height| px(height as f32)), intrinsic, available)
                .unwrap_or_else(|| size(available, BOX))
        }
        _ => size(available, if reason.is_some() { BOX + LINE } else { BOX }),
    };
    let name = box_line(space.style, text_system, &label, inner_width, FONT_UI_SMALL, Tone::Muted);
    let buttons = if web && web_answer.is_none() {
        let host = format!("Always from {}", host_of(target));
        [("Load this picture", false), (host.as_str(), true)]
            .into_iter()
            .map(|(text, always)| {
                (box_line(space.style, text_system, text, inner_width, FONT_UI_SMALL, Tone::Accent), always)
            })
            .collect()
    } else {
        Vec::new()
    };
    // Only a top-level embed can replace the source line.
    let instead = !contained
        && crate::reading::formats(space.mode)
        && span.range == line.range
        && !space.caret.touches(&line.range);
    let height = if instead { size.height } else { size.height + GAP };
    let link = answer.map(|(link, _)| link.clone());
    let inset = super::container_inset(line);
    let placed = Placed { kind, link, key: target.clone(), name, reason, buttons, size, inset };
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
        Kind::Picture(path) | Kind::Web(Some(path)) => paint_picture(state, painted, &placed, path, bounds),
        Kind::Memory(index) => {
            if let Some(picture) = state.memory.get_mut(index)
                && let Some(data) = picture.image.clone().use_render_image(painted.window, painted.cx)
            {
                if picture.size.is_none() {
                    picture.size = Some(intrinsic_size(&data));
                    painted.cx.notify(painted.window.current_view());
                }
                let _ = painted.window.paint_image(bounds, Corners::all(RADIUS_S), data, 0, false);
            } else {
                paint_box(painted, &placed, bounds);
            }
        }
        Kind::Note => paint_note(painted, &placed, bounds, state.focused == Some(line.range.start)),
        Kind::View(_) => {}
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
    if click.button != MouseButton::Left {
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
    if let Some((_, always_host)) =
        placed.button_bounds(bounds).into_iter().find(|(button, _)| button.contains(&click.point))
    {
        return Answer::Event(EditorEvent::LoadWebPicture { address: placed.key.clone(), always_host });
    }
    match &placed.kind {
        Kind::Web(path) if path.is_none() || click.modifiers.secondary() => {
            Answer::Event(EditorEvent::OpenUrl(placed.key.clone()))
        }
        _ if click.modifiers.secondary() => Answer::Pass,
        Kind::Picture(path) if crate::reading::on(click.mode) => Answer::Event(EditorEvent::OpenPicture(path.clone())),
        Kind::File => open(placed.link.clone()),
        Kind::Note if placed.name_band(bounds).contains(&click.point) => open(placed.link.clone()),
        _ => Answer::Pass,
    }
}

/// The inline layer hosts the visible editable bodies in the boxes from `own`.
pub fn element(state: &mut State, cx: &mut Context<Editor>) -> Option<AnyElement> {
    if !state.has_passages() && state.live.is_empty() {
        return None;
    }
    let entity = cx.entity();
    Some(passage::layer(move |bounds, window, cx| {
        entity.update(cx, |host, cx| host.prepaint_embeds(bounds, window, cx))
    }))
}

impl Editor {
    fn prepaint_embeds(
        &mut self,
        viewport: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<LayerItem> {
        let viewport = viewport.intersect(&window.content_mask().bounds);
        let origin = self.text_origin(self.column.get());
        let mut state = self.state.borrow_mut();
        let state = &mut state.embed;
        let slots = self.layout.borrow().embed_slots(origin, viewport, state.focused);
        let mut keep = HashSet::new();
        let mut items = Vec::new();
        let mut changed = false;
        for (start, bounds) in slots {
            let Some(placed) = state.placed.get(&start) else { continue };
            if placed.kind != Kind::Note {
                continue;
            }
            let bounds = placed.body(bounds);
            if !bounds.intersects(&viewport) && state.focused != Some(start) {
                continue;
            }
            let target = &placed.key;
            let Some(answer) = answer_index(state, target) else { continue };
            let Some((link, Embed::Note { text, .. })) = state.embeds.get(answer) else { continue };
            if state.live.get(&start).is_none_or(|(old, _)| old != target) {
                let changed_target = target.clone();
                let live = Live::new(
                    self,
                    text.clone(),
                    passage::PassageSource::Embed(link.clone()),
                    move |host, text, cx| {
                        host.embed_edited(&changed_target, start, text, cx);
                    },
                    cx,
                );
                state.live.insert(start, (target.clone(), live));
            }
            if let Some((_, live)) = state.live.get(&start) {
                let (item, height) = live.prepaint(bounds, window, cx);
                items.push(item);
                let previous = state.heights.insert(start, height).or_else(|| state.estimates.get(&answer).copied());
                changed |= previous != Some(height);
                keep.insert(start);
            }
        }
        if state.focused.is_some_and(|start| !keep.contains(&start)) {
            window.focus(&self.focus_handle);
        }
        state.live.retain(|start, _| keep.contains(start));
        if changed {
            window.request_animation_frame();
        }
        items
    }

    /// The body of the embed at `start` was edited: the answer kept here takes the text at once, so that no frame
    /// brings the old text back, and the host saves the note.
    pub(crate) fn embed_edited(&mut self, target: &str, start: usize, text: String, cx: &mut Context<Self>) {
        let mut state = self.state.borrow_mut();
        let state = &mut state.embed;
        let Some(answer) = answer_index(state, target) else { return };
        let Some((link, Embed::Note { text: stored, .. })) = state.embeds.get_mut(answer) else { return };
        stored.clone_from(&text);
        state.estimates.insert(answer, passage::estimate(&text));
        let link = state
            .links
            .as_deref()
            .unwrap_or_default()
            .iter()
            .find(|candidate| link_name(candidate) == target)
            .unwrap_or(link)
            .clone();
        for (at, (other, live)) in &state.live {
            if *at != start && answer_index(state, other) == Some(answer) {
                live.set_text(&text, cx);
            }
        }
        cx.emit(EditorEvent::EmbedEdited { link, text });
        cx.notify();
    }

    /// Every embed of the text, in the order it appears and each one once: the
    /// target of `![[Note]]` and of `![alt](pic.png)`, never a link to the web.
    pub fn embeds(&self) -> Vec<Link> {
        let mut state = self.state.borrow_mut();
        let state = &mut state.embed;
        let has_images = !state.markdown_images.starts(&self.buffer, b"![").is_empty();
        let mut links = state.markdown_links.update(&self.buffer, has_images).to_vec();
        if self.input.is_none() && (!self.passages.is_child() || self.passages.origin.is_some()) {
            let starts = state.html_images.starts(&self.buffer);
            self.layout.borrow_mut().html_links(self.text(), starts, &mut links);
        }
        links
    }

    #[cfg(test)]
    pub(crate) fn markdown_embed_parses(&self) -> usize {
        self.state.borrow().embed.markdown_links.parses
    }

    /// The addresses of Markdown, wiki and HTML pictures, in text order, each once.
    pub fn web_pictures(&self) -> Vec<String> {
        if self.input.is_some() || (self.passages.is_child() && self.passages.origin.is_none()) {
            return Vec::new();
        }
        let mut state = self.state.borrow_mut();
        let state = &mut state.embed;
        let version = self.buffer.version();
        if state.web_version != version {
            let markdown = state.markdown_images.starts(&self.buffer, b"![");
            let html = state.html_images.starts(&self.buffer);
            state.web_sources = self.layout.borrow_mut().web_picture_sources(self.text(), markdown, html);
            state.web_version = version;
        }
        state.web_sources.clone()
    }

    pub(crate) fn reset_blocks(&mut self) {
        let mut state = self.state.borrow_mut();
        let web_answers = std::mem::take(&mut state.embed.web_answers);
        let host = std::mem::take(&mut state.host);
        let widths = std::mem::take(&mut state.table.widths);
        *state = super::State::default();
        state.host = host;
        state.table.widths = widths;
        state.embed.web_answers = web_answers;
        state.embed.set_nested(self.passages.is_child() && self.passages.origin.is_none());
        drop(state);
        self.web_pictures();
    }

    /// The buttons of the boxes of web pictures without an answer that the last frame drew, in window pixels: each
    /// with its label and whether it allows the host from now on.
    pub fn web_picture_buttons(&self) -> Vec<(String, Bounds<Pixels>, bool)> {
        let column = self.column.get();
        let slots = self.layout.borrow().embed_slots(self.text_origin(column), column, None);
        let state = self.state.borrow();
        let mut buttons = Vec::new();
        for (start, slot) in slots {
            let Some(placed) = state.embed.placed.get(&start) else { continue };
            for ((label, _), (bounds, always)) in placed.buttons.iter().zip(placed.button_bounds(placed.bounds(slot))) {
                buttons.push((label.text.to_string(), bounds, always));
            }
        }
        buttons
    }

    #[cfg(test)]
    pub(crate) fn web_box_for_test(&self) -> Option<(String, Option<String>, Size<Pixels>)> {
        let state = self.state.borrow();
        let placed = state.embed.placed.values().find(|placed| matches!(placed.kind, Kind::Web(_)))?;
        Some((placed.name.text.to_string(), placed.reason.as_ref().map(|line| line.text.to_string()), placed.size))
    }

    /// The host's answers. A picture without an answer remains a box with its address.
    pub fn set_web_pictures(&mut self, answers: Vec<(String, WebPicture)>, cx: &mut Context<Self>) {
        if self.input.is_some() || (self.passages.is_child() && self.passages.origin.is_none()) {
            return;
        }
        let answers = answers.into_iter().collect();
        let mut state = self.state.borrow_mut();
        let state = &mut state.embed;
        if state.web_answers != answers {
            state.web_answers = answers;
            state.revision = state.revision.wrapping_add(1);
            cx.notify();
        }
    }

    /// What the host resolved the embeds of the text to: [`Editor::embeds`], each
    /// with the picture, note or file it names. A link the host left out is
    /// drawn as missing, and so is every embed before the first call.
    pub fn set_embeds(&mut self, mut embeds: Vec<(Link, Embed)>, cx: &mut Context<Self>) {
        if self.input.is_some() || (self.passages.is_child() && self.passages.origin.is_none()) {
            return;
        }
        let links = self.embeds();
        let mut state = self.state.borrow_mut();
        let state = &mut state.embed;
        state.links = Some(links);
        let mut pictures_changed = false;
        for (_, embed) in &embeds {
            let Embed::Image(path) = embed else { continue };
            let metadata = std::fs::metadata(path).ok().and_then(|m| Some((m.len(), m.modified().ok()?)));
            let failed = state.pictures.get(path) == Some(&None);
            if failed || state.picture_files.get(path).is_some_and(|old| *old != metadata) {
                cx.remove_asset::<ImgResourceLoader>(&Resource::Path(Arc::from(path.as_path())));
                state.pictures.remove(path);
                pictures_changed = true;
            }
            state.picture_files.insert(path.clone(), metadata);
        }
        for ((_, embed), (_, old)) in embeds.iter_mut().zip(&state.embeds) {
            if let (Embed::View(view), Embed::View(old)) = (embed, old) {
                view.keep_height(Some(old));
            }
        }
        if state.embeds == embeds && !pictures_changed {
            return;
        }
        let names = embeds.iter().enumerate().map(|(i, (link, _))| (link_name(link), i)).collect();
        let same_text = |target: &str| {
            let Some((_, Embed::Note { text: old, .. })) = answer_of(state, target) else { return false };
            let new = index_in(&names, target).and_then(|i| embeds.get(i));
            matches!(new, Some((_, Embed::Note { text, .. })) if old == text)
        };
        state.heights = state
            .heights
            .iter()
            .filter(|(start, _)| state.placed.get(start).is_some_and(|placed| same_text(&placed.key)))
            .map(|(start, height)| (*start, *height))
            .collect();
        state.estimates = embeds
            .iter()
            .enumerate()
            .filter_map(|(i, (_, embed))| match embed {
                Embed::Note { text, .. } => Some((i, passage::estimate(text))),
                _ => None,
            })
            .collect();
        state.names = names;
        state.has_views = embeds.iter().any(|(_, embed)| matches!(embed, Embed::View(_)));
        state.memory.clear();
        for (index, (_, embed)) in embeds.iter().enumerate() {
            if let Embed::ImageBytes(bytes) = embed {
                let format = image::guess_format(bytes)
                    .ok()
                    .and_then(|f| gpui::ImageFormat::from_mime_type(f.to_mime_type()))
                    .unwrap_or(gpui::ImageFormat::Svg);
                let image = Arc::new(gpui::Image::from_bytes(format, bytes.to_vec()));
                state.memory.insert(index, MemoryPicture { image, size: None });
            }
        }
        state.embeds = embeds;
        state.revision = state.revision.wrapping_add(1);
        for (target, live) in state.live.values() {
            if let Some((_, Embed::Note { text, .. })) = answer_of(state, target) {
                live.set_text(text, cx);
            }
        }
        cx.notify();
    }

    /// The embeds of the text are not the ones they were: the host resolves them
    /// again and calls [`Editor::set_embeds`]. Sent after an edit that changed
    /// them, never when the text was set.
    pub(crate) fn embeds_changed(&mut self, cx: &mut Context<Self>) {
        if self.passages.is_child() && self.passages.origin.is_none() {
            if self.text().contains("![") || self.text().contains('<') {
                cx.emit(EditorEvent::EmbedsChanged);
            }
            return;
        }
        let (previous_version, previous_web) = {
            let state = self.state.borrow();
            (state.embed.markdown_links.version, state.embed.web_sources.clone())
        };
        let links = self.embeds();
        let web = self.web_pictures();
        let mut state = self.state.borrow_mut();
        let embed = &mut state.embed;
        let previous = embed.links.as_deref().unwrap_or_default();
        let changed = previous_web != web
            || previous.len() != links.len()
            || previous
                .iter()
                .zip(&links)
                .any(|(one, other)| !same(one, other) || one.alias != other.alias || one.embed != other.embed);
        embed.links = Some(links);
        if !changed {
            if previous_version + 1 == self.buffer.version()
                && let Some(splice) = &self.buffer.last_splice
            {
                let (old, inserted) = splice.change();
                remap_sites(&mut embed.placed, self.text(), old, inserted);
                remap_sites(&mut embed.heights, self.text(), old, inserted);
            }
            return;
        }
        embed.placed.clear();
        embed.heights.clear();
        drop(state);
        cx.emit(EditorEvent::EmbedsChanged);
    }
}

fn remap_sites<T>(sites: &mut HashMap<usize, T>, text: &str, old: &Range<usize>, inserted: usize) {
    if sites.is_empty() || (old.is_empty() && inserted == 0) {
        return;
    }
    *sites = std::mem::take(sites)
        .into_iter()
        .filter_map(|(start, site)| {
            if start < old.start {
                return Some((start, site));
            }
            let moved = start.checked_sub(old.end)? + old.start + inserted;
            (moved == 0 || text.as_bytes().get(moved - 1) == Some(&b'\n')).then_some((moved, site))
        })
        .collect();
}

pub(crate) fn web_sources(syntax: &Syntax, text: &str, markdown: &[usize], html: &[usize]) -> Vec<String> {
    let markdown = markdown.iter().filter_map(|&at| {
        let (_, line) = crate::html::line_at(syntax, at)?;
        let span = syntax.spans.get(line.spans.clone())?.iter().find(|span| span.range.start == at)?;
        match &span.kind {
            SpanKind::Image { target, .. } if is_web(target) => Some((at, target.clone())),
            _ => None,
        }
    });
    let html = html.iter().filter_map(|&at| {
        let (_, target) = crate::html::image_link(syntax, text, at)?;
        is_web(&target).then_some((at, target))
    });
    let mut sources: Vec<_> = markdown.chain(html).collect();
    sources.sort_unstable_by_key(|(at, _)| *at);
    let mut seen = HashSet::new();
    sources.into_iter().filter_map(|(_, target)| seen.insert(target.clone()).then_some(target)).collect()
}

/// The embeds of `text`, in the order it appears, each one once.
fn links_of(text: &str) -> Vec<Link> {
    let mut links: Vec<Link> = Vec::new();
    for mut link in olivin_markdown::parse(text).links {
        // In a table the bar of `![[picture.png\|100]]` is written `\|`, and the backslash is read as the end of the
        // target or of the heading.
        if link.alias.is_some() {
            let end = link.heading.as_mut().unwrap_or(&mut link.target);
            if end.ends_with('\\') {
                end.pop();
            }
        }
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
impl State {
    /// The answer of the host for an embed a block draws in a place of its own (a cell of a table, a block of HTML).
    pub(crate) fn answer(&self, target: &str) -> Option<&(Link, Embed)> {
        answer_of(self, target)
    }

    /// What the host found for a picture from the web that a block draws in a place of its own.
    pub(crate) fn web_answer(&self, target: &str) -> Option<&WebPicture> {
        self.web_answers.get(target)
    }

    pub(crate) fn supports_html(&self, target: &str) -> bool {
        !self.nested
            && (is_web(target) || matches!(answer_of(self, target), Some((_, Embed::Image(_) | Embed::ImageBytes(_)))))
    }

    #[cfg(test)]
    pub(crate) fn html_picture_size(&self, start: usize) -> Option<Size<Pixels>> {
        let placed = self.placed.get(&start)?;
        matches!(placed.kind, Kind::Picture(_) | Kind::Memory(_)).then_some(placed.size)
    }
}

fn answer_of<'a>(state: &'a State, target: &str) -> Option<&'a (Link, Embed)> {
    state.embeds.get(answer_index(state, target)?)
}

fn answer_index(state: &State, target: &str) -> Option<usize> {
    index_in(&state.names, target)
}

fn index_in(names: &HashMap<String, usize>, target: &str) -> Option<usize> {
    let target = target.strip_suffix('\\').unwrap_or(target);
    names.get(target).or_else(|| names.get(target.split_once('#').map_or(target, |(base, _)| base))).copied()
}

fn link_name(link: &Link) -> String {
    link.heading.as_ref().map_or_else(|| link.target.clone(), |heading| format!("{}#{heading}", link.target))
}

/// Whether a target names a URL rather than a file of the vault.
pub(crate) fn is_web(target: &str) -> bool {
    target.starts_with("http://") || target.starts_with("https://")
}

/// The last segment of a target: the name a box shows when nothing resolved it.
fn last_segment(target: &str) -> &str {
    let name = target.rsplit('/').next().unwrap_or(target);
    // In a table the bar after the target is written with a backslash.
    name.strip_suffix('\\').unwrap_or(name)
}

/// The text of the box an embed is drawn as.
fn box_text(embed: &Embed) -> &str {
    match embed {
        Embed::Image(path) => path.file_name().and_then(|name| name.to_str()).unwrap_or_default(),
        Embed::Note { name, .. } | Embed::File { name } => name,
        Embed::View(_) | Embed::ImageBytes(_) => "",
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

fn box_line(
    style: &Style,
    text_system: &WindowTextSystem,
    text: &str,
    width: Pixels,
    font_size: Pixels,
    tone: Tone,
) -> WrappedLine {
    let run = inline::text_run(style, text.len(), Face::tone(tone));
    let width = width.max(px(0.));
    let mut lines =
        text_system.shape_text(text.to_owned().into(), font_size, &[run], Some(width), Some(1)).unwrap_or_default();
    lines.pop().unwrap_or_default()
}

fn intrinsic_size(data: &gpui::RenderImage) -> Size<Pixels> {
    let Size { width, height } = data.size(0);
    size(px(width.0 as f32), px(height.0 as f32))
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
        Some(Err(_)) => {
            state.pictures.insert(path.to_path_buf(), None);
            None
        }
        None => None,
    }) else {
        paint_box(painted, placed, bounds);
        return;
    };
    // The size of the picture on disk is the height of its line, until the note
    // asks for one: the frame that learns it asks for another.
    if !state.pictures.contains_key(path) {
        state.pictures.insert(path.to_path_buf(), Some(intrinsic_size(&data)));
        painted.cx.notify(painted.window.current_view());
    }
    let _ = painted.window.paint_image(bounds, Corners::all(RADIUS_S), data, 0, false);
}

/// The child view paints the body; this paints its box and name.
fn paint_note(painted: &mut Painted<'_>, placed: &Placed, bounds: Bounds<Pixels>, focused: bool) {
    let style = painted.style;
    let mut box_fill = fill(bounds, style.surface);
    if focused {
        box_fill = box_fill.border_widths(px(1.)).border_color(style.accent);
    }
    painted.window.paint_quad(box_fill);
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
}

/// Paints the box of an embed that is not a picture: its name, or the URL of a
/// picture from the web.
fn paint_box(painted: &mut Painted<'_>, placed: &Placed, bounds: Bounds<Pixels>) {
    let style = painted.style;
    painted.window.paint_quad(
        fill(bounds, style.surface).corner_radii(RADIUS_S).border_widths(px(1.)).border_color(style.border),
    );
    let left = bounds.left() + PAD;
    let buttons = placed.button_bounds(bounds);
    // The name gives way to the buttons at the right of the box.
    let right = buttons.first().map_or(bounds.right() - PAD, |(button, _)| button.left() - GAP);
    let clip = Bounds::new(point(left, bounds.top()), size((right - left).max(px(0.)), bounds.size.height));
    let top = bounds.top() + if placed.reason.is_some() { PAD } else { (bounds.size.height - LINE) * 0.5 };
    let _ = placed.name.paint(point(left, top), LINE, TextAlign::Left, Some(clip), painted.window, painted.cx);
    if let Some(reason) = &placed.reason {
        let _ = reason.paint(point(left, top + LINE), LINE, TextAlign::Left, Some(clip), painted.window, painted.cx);
    }
    for ((label, _), (button, _)) in placed.buttons.iter().zip(buttons) {
        let button = button.intersect(&bounds);
        painted.window.paint_quad(
            fill(button, style.surface).corner_radii(RADIUS_S).border_widths(px(1.)).border_color(style.accent),
        );
        let at = point(button.left() + BUTTON_PAD, button.top() + (BUTTON - LINE) * 0.5);
        let _ = label.paint(at, LINE, TextAlign::Left, Some(button), painted.window, painted.cx);
    }
}

/// The host of a web address: what lies between `://` and the next `/`, `?` or `#`, without a user or a port.
fn host_of(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    if host.starts_with('[') {
        return host.split_once(']').map_or(host, |(inner, _)| inner.trim_start_matches('['));
    }
    host.split(':').next().unwrap_or(host)
}

#[cfg(test)]
impl Editor {
    pub(crate) fn embed_passage(&self, start: usize) -> Option<(Bounds<Pixels>, gpui::Entity<Self>)> {
        let state = self.state.borrow();
        let embed = &state.embed;
        let column = self.column.get();
        let origin = self.text_origin(column);
        let (_, slot) = self
            .layout
            .borrow()
            .embed_slots(origin, column, Some(start))
            .into_iter()
            .find(|(offset, _)| *offset == start)?;
        Some((embed.placed.get(&start)?.body(slot), embed.live.get(&start)?.1.view.clone()))
    }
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
    fn an_embed_alone_on_its_line_has_link_text_if_its_box_is_disabled() {
        let (syntax, line) = image_of("![[f.png]]");
        let image =
            syntax.spans.iter().find(|span| matches!(span.kind, SpanKind::Image { .. })).expect("an image span");
        assert_eq!(piece(image, &line).and_then(|piece| piece.shown).as_deref(), Some("f.png"));
    }

    #[test]
    fn a_link_is_not_an_image() {
        let (syntax, line) = image_of("[text](p.md)");
        let link = syntax.spans.first().expect("a span");
        assert!(piece(link, &line).is_none());
    }

    #[test]
    fn a_picture_with_no_area_keeps_its_placeholder() {
        let intrinsic = Some(size(px(400.), px(100.)));
        assert_eq!(picture(Some(px(0.)), None, intrinsic, px(700.)), None);
        assert_eq!(picture(None, Some(px(-1.)), intrinsic, px(700.)), None);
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
        assert_eq!(last_segment(r"images/photo.png\"), "photo.png", "the bar of a table cell");
    }

    #[test]
    fn the_embeds_of_a_note_are_its_embeds_in_order_and_each_once() {
        let links = links_of("![[a.png]] then ![b](b.png) and ![[a.png]] again\n\n[a](a.md) ![[Note#Part]]");
        let targets: Vec<&str> = links.iter().map(|link| link.target.as_str()).collect();
        assert_eq!(targets, ["a.png", "b.png", "Note"]);
        assert_eq!(links.get(2).and_then(|link| link.heading.clone()), Some("Part".to_owned()));
    }

    #[test]
    fn edits_to_fence_delimiters_can_change_embeds_on_untouched_lines() {
        for (fence, body) in [("```", "![[hidden]]\n```"), ("---", "![[hidden]]\n---")] {
            let mut buffer = crate::Buffer::new(format!("{fence}\n{body}\n![[visible]]"));
            let mut links = MarkdownLinks::default();
            assert_eq!(links.update(&buffer, true).first().unwrap().target, "visible");
            assert!(buffer.replace_range(0..3, "plain"));
            let edited = links.update(&buffer, true);
            assert_eq!(edited.first().unwrap().target, "hidden");
            assert!(buffer.replace_range(0..5, fence));
            assert_eq!(links.update(&buffer, true).first().unwrap().target, "visible");
        }
    }

    #[test]
    fn a_link_to_the_web_is_no_embed_of_the_note() {
        assert!(links_of("![x](https://e.org/p.png)").is_empty());
        assert!(links_of("![[https://e.org/p.png]]").is_empty());
        assert!(links_of("a plain note, no embed at all").is_empty());
    }
}
