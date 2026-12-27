//! Mermaid source stays in the buffer; only its layout is replaced by a picture.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};

use gpui::{
    AnyElement, App, Bounds, ContentMask, Context, Corners, CursorStyle, Hsla, MouseButton, Pixels, Point, RenderImage,
    SharedString, Size, TextRun, WeakEntity, Window, div, point, prelude::*, px, size,
};
use image::{Frame as ImageFrame, ImageBuffer};
use mermaid_rs_renderer::{RenderOptions, Theme, compute_layout, measure_svg_dimensions, parse_mermaid_strict};
use olivin_core::{Link, LinkKind};
use olivin_markdown::syntax::{Line, LineKind, Syntax};
use olivin_ui::{FONT_UI_SMALLER, IconName, RADIUS_S, icon_button, theme};
use resvg::{tiny_skia, usvg};

use super::{Caret, Own, Painted, Stage, code};
use crate::buffer::Buffer;
use crate::passage::{LayerItem, layer};
use crate::{Editor, EditorEvent, Mode, reading};

const PAD: Pixels = px(8.);
const WARNING_HEIGHT: Pixels = px(18.);
static FONTS: LazyLock<Arc<usvg::fontdb::Database>> = LazyLock::new(|| {
    let mut fonts = usvg::fontdb::Database::new();
    fonts.load_system_fonts();
    Arc::new(fonts)
});

#[derive(Clone, Copy, PartialEq)]
struct Settings {
    width: Pixels,
    editor_scale: f32,
    device_scale: f32,
    text: Hsla,
    muted: Hsla,
    surface: Hsla,
    border: Hsla,
}

struct Picture {
    image: Arc<RenderImage>,
    size: Size<Pixels>,
    svg: Arc<str>,
    // The parsed picture, kept to draw the part in view again at a larger size.
    tree: Arc<usvg::Tree>,
    links: Vec<Hotspot>,
}

/// What a node with a link opens.
#[derive(Clone, Debug, PartialEq)]
enum Target {
    Url(String),
    Note(String),
}

/// What a node with a link opens, and its tooltip.
type Linked = (Target, Option<SharedString>);

/// The area of a node with a link, in the units of the SVG.
#[derive(Clone, Debug, PartialEq)]
struct Hotspot {
    area: Bounds<f32>,
    target: Target,
    tip: Option<SharedString>,
}

/// The longest side of a picture that the graphics draw on every system.
const SIDE: f32 = 8_192.;
/// How far one press of a button zooms.
const STEP: f32 = 1.25;
/// Zooms the numbers of the picture cannot follow: a part in view is made at any other size.
const ZOOM: (f32, f32) = (0.001, 1000.);
/// The wheel zooms by this power of e for each pixel it moves.
const WHEEL: f32 = 0.005;
/// How far a press may move and still be a click, as on the board.
const PRESS: f32 = 3.0;
/// The start of the id that the groups of links get in the picture.
const LINK_ID: &str = "olivin-link-";
/// The start of the address of a node that the class `internal-link` makes a link; the rest is the text of the node.
const INTERNAL: &str = "olivin-internal-link:";

/// Where the picture stands in its room: its zoom, and how far it was moved from the middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct View {
    zoom: f32,
    shift: Point<Pixels>,
}

impl Default for View {
    fn default() -> Self {
        Self { zoom: 1., shift: point(px(0.), px(0.)) }
    }
}

/// The sizes a view is measured against: the room of a diagram, and its picture at the first size.
#[derive(Clone, Copy, Debug)]
struct Geometry {
    room: Size<Pixels>,
    fitted: Size<Pixels>,
}

impl Geometry {
    fn new(picture: &Picture, width: Pixels) -> Self {
        let fitted = picture.fitted_size(width);
        Self { room: size(width, fitted.height + 2. * PAD), fitted }
    }

    /// The scale from the units of the SVG to pixels at the first size.
    fn unit(&self, picture: &Picture) -> f32 {
        f32::from(self.fitted.width) / picture.tree.size().width().max(f32::EPSILON)
    }
}

impl View {
    fn is_first(&self) -> bool {
        *self == Self::default()
    }

    fn centre(&self, geometry: &Geometry) -> Point<Pixels> {
        point(
            (geometry.room.width - geometry.fitted.width * self.zoom) / 2.,
            (geometry.room.height - geometry.fitted.height * self.zoom) / 2.,
        )
    }

    /// Where the top left of the picture is, in its room.
    fn origin(&self, geometry: &Geometry) -> Point<Pixels> {
        let centre = self.centre(geometry);
        point(centre.x + self.shift.x, centre.y + self.shift.y)
    }

    /// The picture moves only while it is larger than its room, and never past its edges.
    fn clamped(mut self, geometry: &Geometry) -> Self {
        let reach = |content: Pixels, room: Pixels| ((content - room) / 2.).max(px(0.));
        let x = reach(geometry.fitted.width * self.zoom, geometry.room.width);
        let y = reach(geometry.fitted.height * self.zoom, geometry.room.height);
        self.shift = point(self.shift.x.max(-x).min(x), self.shift.y.max(-y).min(y));
        self
    }

    /// Zoomed by `factor` so that the point `anchor` of the room stays over the same point of the picture.
    fn zoomed(self, geometry: &Geometry, factor: f32, anchor: Point<Pixels>) -> Self {
        let zoom = (self.zoom * factor).clamp(ZOOM.0, ZOOM.1);
        if (zoom - 1.).abs() < 0.001 {
            return Self::default();
        }
        let ratio = zoom / self.zoom;
        let origin = self.origin(geometry);
        let moved = point(anchor.x - (anchor.x - origin.x) * ratio, anchor.y - (anchor.y - origin.y) * ratio);
        let mut next = Self { zoom, shift: point(px(0.), px(0.)) };
        let centre = next.centre(geometry);
        next.shift = point(moved.x - centre.x, moved.y - centre.y);
        next.clamped(geometry)
    }
}

/// The part of a zoomed diagram that is in its room, made at the size it was seen at.
struct Zoomed {
    view: View,
    image: Option<Arc<RenderImage>>,
}

#[derive(Clone)]
struct Drag {
    start: usize,
    from: Point<Pixels>,
    shift: Point<Pixels>,
    /// The link the press was on: it opens when the button comes up and the pointer did not move.
    link: Option<(Target, Range<usize>)>,
}

impl Picture {
    fn bounds(&self, slot: Bounds<Pixels>) -> Bounds<Pixels> {
        let size = self.fitted_size(slot.size.width);
        Bounds::new(point(slot.left() + (slot.size.width - size.width) / 2., slot.top() + PAD), size)
    }

    fn fitted_size(&self, width: Pixels) -> Size<Pixels> {
        let scale = (width / self.size.width).min(1.);
        size(self.size.width * scale, self.size.height * scale)
    }
}

type ResultImage = Result<Picture, String>;

struct Block {
    // The running job follows this opener when a preceding edit moves it.
    start: Rc<Cell<usize>>,
    body: Range<usize>,
    last: usize,
    end: usize,
    lines: usize,
    seen: u64,
    dirty: bool,
    requested: Option<Request>,
    result: Option<ResultImage>,
    view: View,
    zoomed: Option<Zoomed>,
    zooming: Option<Rc<()>>,
}

#[derive(Clone)]
struct Request {
    settings: Settings,
    source: Arc<str>,
    id: Rc<()>,
}

#[derive(Default)]
pub(crate) struct State {
    blocks: BTreeMap<usize, Block>,
    queued: Vec<(Rc<Cell<usize>>, Request)>,
    settings: Option<Settings>,
    version: u64,
    generation: u64,
    // The views of blocks that a missed edit dropped, until their fences are seen again.
    kept: BTreeMap<usize, View>,
    drag: Option<Drag>,
    #[cfg(test)]
    renders: usize,
    #[cfg(test)]
    zooms: usize,
}

#[test]
fn collapsed_diagrams_survive_until_their_source_changes() {
    let source = "```mermaid\ngraph TD\n```\n\n```mermaid\ngraph LR\n```";
    let mut buffer = Buffer::new(source.into());
    let syntax = olivin_markdown::syntax::syntax(source);
    let mut state = State::default();
    state.advance(&buffer);
    state.begin();
    for (index, line) in syntax.lines.iter().enumerate().filter(|(_, l)| l.kind == LineKind::Fence) {
        state.fence(&syntax, source, index, line);
    }
    state.begin();
    state.end(std::slice::from_ref(&(0..source.len())));
    assert_eq!(state.blocks.len(), 2);
    let second = source.rfind("```mermaid").unwrap();
    buffer.replace_range(second - 1..second + 3, "");
    state.advance(&buffer);
    assert_eq!(state.blocks.keys().copied().collect::<Vec<_>>(), [0]);
    buffer.insert("a");
    buffer.insert("b");
    state.advance(&buffer);
    assert!(state.blocks.is_empty(), "missed edits invalidate the whole cache");
}

impl State {
    pub(crate) fn configure(&mut self, width: Pixels, editor_scale: f32, device_scale: f32, cx: &App) {
        let colors = olivin_ui::theme(cx);
        self.settings = Some(Settings {
            width,
            editor_scale,
            device_scale,
            text: colors.text,
            muted: colors.text_muted,
            surface: colors.surface,
            border: colors.border,
        });
    }

    pub(crate) fn advance(&mut self, buffer: &Buffer) {
        let version = buffer.version();
        if version == self.version {
            return;
        }
        let previous = std::mem::replace(&mut self.version, version);
        if self.blocks.is_empty() {
            return;
        }
        let Some(splice) = buffer.last_splice.as_ref().filter(|_| previous + 1 == version) else {
            self.kept = std::mem::take(&mut self.blocks)
                .into_iter()
                .filter(|(_, block)| !block.view.is_first())
                .map(|(start, block)| (start, block.view))
                .collect();
            self.drag = None;
            return;
        };
        let (old, new_len) = splice.change();
        if self.blocks.last_key_value().is_some_and(|(start, block)| start + block.end < old.start) {
            return;
        }
        self.drag = None;
        self.blocks = std::mem::take(&mut self.blocks)
            .into_iter()
            .filter_map(|(start, mut block)| {
                if start + block.end < old.start {
                    Some((start, block))
                } else if old.end <= start && old.start < start {
                    let start = start - old.len() + new_len;
                    block.start.set(start);
                    Some((start, block))
                } else if old.start >= start {
                    block.dirty = true;
                    Some((start, block))
                } else {
                    None
                }
            })
            .collect();
    }

    pub(crate) fn begin(&mut self) {
        self.generation += 1;
    }

    pub(crate) fn fence(&mut self, syntax: &Syntax, text: &str, index: usize, line: &Line) {
        let name = text.get(line.range.clone()).and_then(|row| code::language(syntax, line, row));
        if !name.is_some_and(|name| name.eq_ignore_ascii_case("mermaid")) {
            return;
        }
        let start = line.range.start;
        let kept = &mut self.kept;
        let block = self.blocks.entry(start).or_insert_with(|| Block {
            start: Rc::new(Cell::new(start)),
            body: 0..0,
            last: 0,
            end: 0,
            lines: 0,
            seen: 0,
            dirty: true,
            requested: None,
            result: None,
            view: kept.remove(&start).unwrap_or_default(),
            zoomed: None,
            zooming: None,
        });
        block.seen = self.generation;
        let rows = syntax.lines.get(index + 1..).unwrap_or_default();
        if !block.dirty
            && rows
                .get(block.lines.saturating_sub(1))
                .is_some_and(|line| line.kind == LineKind::Code && line.range.end == start + block.body.end)
            && rows.get(block.lines).is_none_or(|line| {
                line.kind != LineKind::Code && (line.kind != LineKind::Fence || line.range.start == start + block.last)
            })
        {
            return;
        }
        let mut last = line;
        block.lines = 0;
        let body_start = rows.first().map_or(line.range.end, |line| line.range.start);
        for row in rows.iter().take_while(|row| row.kind == LineKind::Code) {
            last = row;
            block.lines += 1;
        }
        let body_end = if block.lines == 0 { body_start } else { last.range.end };
        if let Some(close) = rows.get(block.lines).filter(|row| row.kind == LineKind::Fence)
            && text.get(close.range.clone()).and_then(|row| code::language(syntax, close, row)).is_none()
        {
            last = close;
        }
        block.body = body_start - start..body_end - start;
        block.last = last.range.start - start;
        block.end = last.range.end - start;
        block.dirty = false;
        let source = text.get(body_start..body_end);
        if block.requested.as_ref().is_some_and(|request| Some(request.source.as_ref()) != source) {
            block.requested = None;
            if matches!(block.result, Some(Err(_))) {
                block.result = None;
            }
        }
    }

    pub(crate) fn end(&mut self, hidden: &[Range<usize>]) {
        self.kept.clear();
        self.blocks.retain(|start, block| {
            block.seen == self.generation
                || hidden
                    .get(hidden.partition_point(|range| range.end <= *start))
                    .is_some_and(|range| range.contains(start))
        });
    }

    pub(crate) fn frame(&self, mode: Mode) -> Frame {
        Frame { active: None, enabled: mode != Mode::Source && !self.blocks.is_empty() }
    }

    fn queue(&mut self, start: usize, text: &str) {
        let Some(settings) = self.settings else { return };
        let Some(block) = self.blocks.get_mut(&start) else { return };
        if settings.width <= px(0.) || block.requested.as_ref().is_some_and(|request| request.settings == settings) {
            return;
        }
        let Some(source) = text.get(start + block.body.start..start + block.body.end) else { return };
        let request = Request { settings, source: Arc::from(source), id: Rc::new(()) };
        block.requested = Some(request.clone());
        self.queued.push((block.start.clone(), request));
    }
}

#[derive(Clone, Copy)]
struct Placement {
    start: usize,
    last: usize,
    height: Option<Pixels>,
    warning: bool,
    queued: bool,
}

/// The existing layout pass visits each row; no separate scan of the note is needed.
pub(crate) struct Frame {
    active: Option<Placement>,
    enabled: bool,
}

impl Frame {
    pub(crate) fn own(
        &mut self,
        state: &std::cell::RefCell<super::State>,
        line: &Line,
        text: &str,
        caret: &Caret<'_>,
        on_screen: bool,
    ) -> Option<Own> {
        if !self.enabled {
            return None;
        }
        let at = line.range.start;
        if self.active.is_some_and(|active| at > active.last) {
            self.active = None;
        }
        if self.active.is_none() && line.kind == LineKind::Fence {
            let state = state.borrow();
            let diagrams = &state.diagram;
            let block = diagrams.blocks.get(&at).filter(|block| block.seen == diagrams.generation)?;
            let height = match &block.result {
                Some(Ok(picture)) if !caret.touches(&(at..at + block.end)) => {
                    let width = diagrams.settings.map_or(picture.size.width, |settings| settings.width);
                    Some(picture.fitted_size(width).height + 2. * PAD)
                }
                _ => None,
            };
            self.active = Some(Placement {
                start: at,
                last: at + block.last,
                height,
                warning: matches!(block.result, Some(Err(_))),
                queued: false,
            });
        }
        let active = self.active.as_mut()?;
        if on_screen && !active.queued {
            state.borrow_mut().diagram.queue(active.start, text);
            active.queued = true;
        }
        if let Some(height) = active.height {
            Some(Own { height: if at == active.start { height } else { px(0.) }, instead: true })
        } else if active.warning && at == active.last {
            Some(Own { height: WARNING_HEIGHT, instead: false })
        } else {
            None
        }
    }
}

pub(crate) fn launch(editor: &Editor, view: WeakEntity<Editor>, cx: &App) {
    let mut state = editor.state.borrow_mut();
    let cache = &mut state.diagram;
    for (start, request) in std::mem::take(&mut cache.queued) {
        #[cfg(test)]
        {
            cache.renders += 1;
        }
        let Request { settings, source, id } = request;
        let task = cx
            .background_executor()
            .spawn(async move { render(settings, &source).map_err(|error| error.replace(['\n', '\r'], " ")) });
        let view = view.clone();
        cx.spawn(async move |cx| {
            let result = task.await;
            let _ = view.update(cx, |editor, cx| {
                let mut state = editor.state.borrow_mut();
                let cache = &mut state.diagram;
                cache.advance(&editor.buffer);
                let Some(block) = cache.blocks.get_mut(&start.get()) else { return };
                if !block.requested.as_ref().is_some_and(|request| Rc::ptr_eq(&request.id, &id)) {
                    return;
                }
                if block.dirty || cache.settings != Some(settings) {
                    block.requested = None;
                    return;
                }
                block.result = Some(result);
                block.zoomed = None;
                block.zooming = None;
                if let (Some(Ok(picture)), Some(width)) = (&block.result, cache.settings.map(|s| s.width)) {
                    block.view = block.view.clamped(&Geometry::new(picture, width));
                }
                cx.notify();
            });
        })
        .detach();
    }
    zoom_jobs(&mut state.diagram, &view, cx);
}

/// Makes the part of each zoomed diagram that is in its room again at its size, one job for each diagram at a time.
fn zoom_jobs(cache: &mut State, editor: &WeakEntity<Editor>, cx: &App) {
    let Some(settings) = cache.settings else { return };
    for block in cache.blocks.values_mut() {
        let Some(Ok(picture)) = &block.result else { continue };
        if block.view.is_first()
            || block.zooming.is_some()
            || block.zoomed.as_ref().is_some_and(|zoomed| zoomed.view == block.view)
        {
            continue;
        }
        let id = Rc::new(());
        block.zooming = Some(id.clone());
        let (tree, view, geometry) = (picture.tree.clone(), block.view, Geometry::new(picture, settings.width));
        let unit = geometry.unit(picture);
        let task = cx
            .background_executor()
            .spawn(async move { render_view(&tree, view, geometry, unit, settings.device_scale) });
        let (start, editor) = (block.start.clone(), editor.clone());
        let tree = picture.tree.clone();
        cx.spawn(async move |cx| {
            let image = task.await;
            let _ = editor.update(cx, |editor, cx| {
                let mut state = editor.state.borrow_mut();
                let cache = &mut state.diagram;
                cache.advance(&editor.buffer);
                #[cfg(test)]
                {
                    cache.zooms += 1;
                }
                let Some(block) = cache.blocks.get_mut(&start.get()) else { return };
                if !block.zooming.as_ref().is_some_and(|zooming| Rc::ptr_eq(zooming, &id)) {
                    return;
                }
                block.zooming = None;
                if matches!(&block.result, Some(Ok(picture)) if Arc::ptr_eq(&picture.tree, &tree)) {
                    block.zoomed = Some(Zoomed { view, image });
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

/// The room of a diagram drawn at `view`: its picture is made at the size it has there.
fn render_view(
    tree: &usvg::Tree,
    view: View,
    geometry: Geometry,
    unit: f32,
    device_scale: f32,
) -> Option<Arc<RenderImage>> {
    let origin = view.origin(&geometry);
    // A room longer than the graphics draw is made at the largest size they take, and drawn stretched.
    let longest = f32::from(geometry.room.width.max(geometry.room.height));
    let device_scale = device_scale.min(SIDE / longest.max(1.));
    let mut pixmap = tiny_skia::Pixmap::new(
        (f32::from(geometry.room.width) * device_scale).ceil() as u32,
        (f32::from(geometry.room.height) * device_scale).ceil() as u32,
    )?;
    let scale = device_scale * view.zoom * unit;
    let transform = tiny_skia::Transform::from_scale(scale, scale)
        .post_translate(f32::from(origin.x) * device_scale, f32::from(origin.y) * device_scale);
    resvg::render(tree, transform, &mut pixmap.as_mut());
    image_of(&pixmap)
}

fn image_of(pixmap: &tiny_skia::Pixmap) -> Option<Arc<RenderImage>> {
    let bytes = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let pixel = pixel.demultiply();
            [pixel.blue(), pixel.green(), pixel.red(), pixel.alpha()]
        })
        .collect();
    let buffer = ImageBuffer::from_raw(pixmap.width(), pixmap.height(), bytes)?;
    Some(Arc::new(RenderImage::new([ImageFrame::new(buffer)])))
}

fn render(settings: Settings, source: &str) -> ResultImage {
    let mut options = RenderOptions::default();
    apply_theme(&mut options.theme, settings);
    let mut parsed = parse_mermaid_strict(source).map_err(|error| error.to_string())?;
    linked(&mut parsed.graph, source);
    let layout = compute_layout(&parsed.graph, &options.theme, &options.layout);
    if let mermaid_rs_renderer::layout::DiagramData::Error(error) = &layout.diagram {
        return Err(error.message.clone());
    }
    let dimensions = measure_svg_dimensions(&layout, &options.layout, None);
    let (width, height) = (dimensions.width, dimensions.height);
    if !(width.is_finite() && width > 0. && height.is_finite() && height > 0.) {
        return Err("The diagram has no usable dimensions".into());
    }
    let scale = settings.editor_scale.min(f32::from(settings.width) / width);
    let logical = size(px(width * scale), px(height * scale));
    // shortcut: very large diagrams trade raster sharpness for bounded memory, until the raster is tiled.
    let raster = (scale * settings.device_scale).min(SIDE / width.max(height)).min(4_000. / (width * height).sqrt());
    let svg = mermaid_rs_renderer::render::render_svg_with_dimensions(
        &layout,
        &options.theme,
        &options.layout,
        Some((width, height)),
    );
    let options = usvg::Options {
        fontdb: FONTS.clone(),
        image_href_resolver: usvg::ImageHrefResolver {
            // A note cannot read files through the image URLs in its diagram.
            resolve_string: Box::new(|_, _| None),
            ..Default::default()
        },
        ..Default::default()
    };
    let (grouped, targets) = link_groups(&svg).unwrap_or_else(|| (svg.clone(), Vec::new()));
    let tree = usvg::Tree::from_str(&grouped, &options).map_err(|error| error.to_string())?;
    let links = targets
        .into_iter()
        .enumerate()
        .filter_map(|(index, (target, tip))| {
            let area = tree.node_by_id(&format!("{LINK_ID}{index}"))?.abs_stroke_bounding_box();
            (area.width() > 0. && area.height() > 0.).then(|| Hotspot {
                area: Bounds::new(point(area.x(), area.y()), size(area.width(), area.height())),
                target,
                tip,
            })
        })
        .collect();
    let mut pixmap = tiny_skia::Pixmap::new(
        (tree.size().width() * raster).ceil() as u32,
        (tree.size().height() * raster).ceil() as u32,
    )
    .ok_or("Invalid diagram bitmap")?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(raster, raster), &mut pixmap.as_mut());
    let image = image_of(&pixmap).ok_or("Invalid diagram bitmap")?;
    Ok(Picture { image, size: logical, svg: svg.into(), tree: Arc::new(tree), links })
}

/// Makes the nodes that the text asks to be links links of the graph: the class `internal-link` makes the text of a
/// node the name of a note, and a `click` that calls a script is no link.
fn linked(graph: &mut mermaid_rs_renderer::ir::Graph, source: &str) {
    for row in source.lines().flat_map(|line| line.split(';')) {
        let mut words = row.split_whitespace();
        if !words.next().is_some_and(|word| word.eq_ignore_ascii_case("click")) {
            continue;
        }
        let (Some(id), next) = (words.next(), words.next()) else { continue };
        if next.is_some_and(|word| {
            word.eq_ignore_ascii_case("call") || !(word.starts_with('"') || word.eq_ignore_ascii_case("href"))
        }) {
            graph.node_links.remove(id);
        }
    }
    let mut internal: Vec<String> = graph
        .node_classes
        .iter()
        .filter(|(_, classes)| classes.iter().any(|class| class.trim_end_matches(';') == "internal-link"))
        .map(|(id, _)| id.clone())
        .collect();
    // The renderer does not keep every `A[Text]:::internal-link`, so the text names those nodes itself.
    internal.extend(source.match_indices(":::internal-link").filter_map(|(at, _)| inline_id(source.get(..at)?)));
    for id in internal {
        if !graph.node_links.contains_key(&id)
            && let Some(node) = graph.nodes.get(&id)
        {
            let link = mermaid_rs_renderer::ir::NodeLink {
                url: format!("{INTERNAL}{}", node.label.trim()),
                title: None,
                target: None,
            };
            graph.node_links.insert(id, link);
        }
    }
}

/// The id of the node that ends `before`: its shape in brackets is passed over.
fn inline_id(before: &str) -> Option<String> {
    let mut rest = before.trim_end();
    if rest.ends_with([']', ')', '}']) {
        let mut depth = 0;
        for (at, c) in rest.char_indices().rev() {
            match c {
                ']' | ')' | '}' => depth += 1,
                '[' | '(' | '{' => {
                    depth -= 1;
                    if depth == 0 {
                        rest = rest.get(..at)?;
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    let start =
        rest.char_indices().rev().take_while(|(_, c)| c.is_alphanumeric() || *c == '_').last().map(|(at, _)| at)?;
    rest.get(start..).map(str::to_owned)
}

/// The SVG with each link `<a>` written as a group with an id of its own, so that the tree of the picture knows where
/// the node stands; and the targets of the links in the order of those ids.
fn link_groups(svg: &str) -> Option<(String, Vec<Linked>)> {
    let document = usvg::roxmltree::Document::parse(svg).ok()?;
    let (mut grouped, mut targets, mut at) = (String::with_capacity(svg.len()), Vec::new(), 0);
    for node in document.descendants().filter(|node| node.has_tag_name("a")) {
        let range = node.range();
        let element = svg.get(range.clone())?;
        let open = element.find('>')?;
        let (Some(href), Some(body)) =
            (node.attribute("href"), element.get(open + 1..element.len().checked_sub("</a>".len())?))
        else {
            continue;
        };
        if !element.ends_with("</a>") {
            continue;
        }
        grouped.push_str(svg.get(at..range.start)?);
        grouped.push_str(&format!("<g id=\"{LINK_ID}{}\">{body}</g>", targets.len()));
        at = range.end;
        let target = match href.strip_prefix(INTERNAL) {
            Some(name) => Target::Note(name.to_owned()),
            None if has_scheme(href) => Target::Url(href.to_owned()),
            None => Target::Note(href.to_owned()),
        };
        let tip = node.children().find(|child| child.has_tag_name("title")).and_then(|title| title.text());
        targets.push((target, tip.map(|tip| SharedString::from(tip.to_owned()))));
    }
    grouped.push_str(svg.get(at..)?);
    Some((grouped, targets))
}

/// Whether an address starts with a scheme (`https:`, `mailto:`), as those that leave the vault do.
fn has_scheme(href: &str) -> bool {
    href.split_once(':').is_some_and(|(scheme, _)| {
        scheme.len() > 1
            && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    })
}

fn apply_theme(theme: &mut Theme, settings: Settings) {
    let hex = |color: Hsla| format!("#{:06x}", u32::from(color.to_rgb()) >> 8);
    let text = hex(settings.text);
    let muted = hex(settings.muted);
    let surface = hex(settings.surface);
    let border = hex(settings.border);
    theme.background = "none".into();
    theme.line_color = muted.clone();
    theme.sequence_actor_line = muted;
    for field in [
        &mut theme.primary_text_color,
        &mut theme.text_color,
        &mut theme.pie_title_text_color,
        &mut theme.pie_section_text_color,
        &mut theme.pie_legend_text_color,
        &mut theme.git_commit_label_color,
        &mut theme.git_tag_label_color,
    ]
    .into_iter()
    .chain(theme.git_branch_label_colors.iter_mut())
    {
        field.clone_from(&text);
    }
    for field in [
        &mut theme.primary_color,
        &mut theme.secondary_color,
        &mut theme.tertiary_color,
        &mut theme.edge_label_background,
        &mut theme.cluster_background,
        &mut theme.sequence_actor_fill,
        &mut theme.sequence_note_fill,
        &mut theme.sequence_activation_fill,
        &mut theme.git_commit_label_background,
        &mut theme.git_tag_label_background,
    ] {
        field.clone_from(&surface);
    }
    for field in [
        &mut theme.primary_border_color,
        &mut theme.cluster_border,
        &mut theme.sequence_actor_border,
        &mut theme.sequence_note_border,
        &mut theme.sequence_activation_border,
        &mut theme.pie_stroke_color,
        &mut theme.pie_outer_stroke_color,
        &mut theme.git_tag_label_border,
    ] {
        field.clone_from(&border);
    }
}

/// The diagram at the byte `offset` of the text, as a picture.
pub(crate) fn drawn(editor: &Editor, offset: usize) -> Option<crate::Drawn> {
    let state = editor.state.borrow();
    let (start, block) = state.diagram.blocks.range(..=offset).next_back()?;
    if offset > start + block.end {
        return None;
    }
    match &block.result {
        Some(Ok(picture)) => Some(crate::Drawn { svg: picture.svg.clone() }),
        _ => None,
    }
}

/// The start of the diagram whose picture is under `position`, a point of the window.
pub(crate) fn at(editor: &Editor, position: Point<Pixels>, window: &Window) -> Option<usize> {
    rooms(editor, window).into_iter().find(|room| room.bounds.contains(&position)).map(|room| room.start)
}

/// A diagram that shows its picture, where its room is on the screen.
struct Room {
    start: usize,
    bounds: Bounds<Pixels>,
    reading: bool,
    length: usize,
    /// The areas of the nodes with a link, in the room.
    links: Vec<(Bounds<Pixels>, Target, Option<SharedString>)>,
}

/// The rooms of the diagrams that show their picture, with the area of every link inside them.
fn rooms(editor: &Editor, window: &Window) -> Vec<Room> {
    let mut rooms = rooms_in_place(editor, window);
    // The caret of a block borrows the state of the blocks, so it is read after them.
    let layout = editor.layout.borrow();
    for room in &mut rooms {
        room.bounds.origin.y += layout.caret(room.start).y;
    }
    rooms
}

/// The rooms, each as high on the screen as the top of the text.
fn rooms_in_place(editor: &Editor, window: &Window) -> Vec<Room> {
    let state = editor.state.borrow();
    let diagrams = &state.diagram;
    let Some(settings) = diagrams.settings.filter(|_| editor.mode != Mode::Source) else { return Vec::new() };
    let column = editor.column.get();
    let origin = editor.text_origin(column);
    let reading = reading::on(editor.mode);
    let hidden = reading || (editor.passages.is_child() && !editor.focus_handle.is_focused(window));
    let selection = editor.buffer.selection();
    let caret =
        Caret { cursor: editor.buffer.cursor(), selection: selection.as_ref(), extra: editor.buffer.extra_carets() };
    diagrams
        .blocks
        .iter()
        .filter(|(_, block)| block.seen == diagrams.generation)
        .filter_map(|(&start, block)| {
            let Some(Ok(picture)) = &block.result else { return None };
            if !hidden && caret.touches(&(start..start + block.end)) {
                return None;
            }
            let geometry = Geometry::new(picture, settings.width);
            let bounds = Bounds::new(origin, geometry.room);
            let (unit, at) = (geometry.unit(picture), block.view.origin(&geometry));
            let whole = Bounds::new(point(px(0.), px(0.)), geometry.room);
            let links = picture
                .links
                .iter()
                .filter_map(|link| {
                    let [x, y] = [link.area.origin.x, link.area.origin.y].map(|v| v * unit * block.view.zoom);
                    let [width, height] =
                        [link.area.size.width, link.area.size.height].map(|v| v * unit * block.view.zoom);
                    let area =
                        Bounds::new(point(at.x + px(x), at.y + px(y)), size(px(width), px(height))).intersect(&whole);
                    (area.size.width > px(0.) && area.size.height > px(0.))
                        .then(|| (area, link.target.clone(), link.tip.clone()))
                })
                .collect();
            Some(Room { start, bounds, reading, length: block.end, links })
        })
        .collect()
}

/// The link at a point of the window, as the pointer shows it with a hand.
#[cfg(test)]
fn link_at(editor: &Editor, window: &Window, position: Point<Pixels>) -> Option<Target> {
    rooms(editor, window).into_iter().find_map(|room| {
        let inside = point(position.x - room.bounds.left(), position.y - room.bounds.top());
        room.links.into_iter().find_map(|(area, target, _)| area.contains(&inside).then_some(target))
    })
}

enum Change {
    Larger,
    Smaller,
    First,
}

impl Editor {
    fn diagram_zoom(&mut self, start: usize, factor: f32, anchor: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let mut state = self.state.borrow_mut();
        let diagrams = &mut state.diagram;
        let (Some(width), Some(block)) =
            (diagrams.settings.map(|settings| settings.width), diagrams.blocks.get_mut(&start))
        else {
            return;
        };
        let Some(Ok(picture)) = &block.result else { return };
        let geometry = Geometry::new(picture, width);
        let anchor = anchor.unwrap_or_else(|| point(geometry.room.width / 2., geometry.room.height / 2.));
        let view = block.view.zoomed(&geometry, factor, anchor);
        if view != block.view {
            block.view = view;
            cx.notify();
        }
    }

    fn diagram_change(&mut self, start: usize, change: Change, cx: &mut Context<Self>) {
        match change {
            Change::Larger => self.diagram_zoom(start, STEP, None, cx),
            Change::Smaller => self.diagram_zoom(start, 1. / STEP, None, cx),
            Change::First => {
                let mut state = self.state.borrow_mut();
                if let Some(block) = state.diagram.blocks.get_mut(&start).filter(|block| !block.view.is_first()) {
                    block.view = View::default();
                    cx.notify();
                }
            }
        }
    }

    /// A press on a diagram: whether it is taken here. A double click gives the first size back; where the diagram is at
    /// another size, a press takes hold of it to move it; at the first size the press goes on and puts the caret in.
    fn diagram_press(
        &mut self,
        start: usize,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let first = self.state.borrow().diagram.blocks.get(&start).is_none_or(|block| block.view.is_first());
        if event.click_count >= 2 && !first {
            self.diagram_change(start, Change::First, cx);
            return true;
        }
        if first {
            return false;
        }
        let mut state = self.state.borrow_mut();
        let shift = state.diagram.blocks.get(&start).map(|block| block.view.shift);
        state.diagram.drag = shift.map(|shift| Drag { start, from: event.position, shift, link: None });
        window.focus(&self.focus_handle);
        true
    }

    /// A press on a link: held until the button comes up, or until a move makes it a drag of the picture.
    fn diagram_link_press(
        &mut self,
        start: usize,
        link: (Target, Range<usize>),
        from: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let mut state = self.state.borrow_mut();
        let shift = state.diagram.blocks.get(&start).map(|block| block.view.shift);
        state.diagram.drag = shift.map(|shift| Drag { start, from, shift, link: Some(link) });
        cx.notify();
    }

    fn diagram_drag(&mut self, event: &gpui::MouseMoveEvent, cx: &mut Context<Self>) {
        let mut state = self.state.borrow_mut();
        let diagrams = &mut state.diagram;
        let Some(drag) = &mut diagrams.drag else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            diagrams.drag = None;
            cx.notify();
            return;
        }
        if drag.link.is_some() {
            let by = event.position - drag.from;
            if f32::from(by.x).hypot(f32::from(by.y)) < PRESS {
                return;
            }
            drag.link = None;
        }
        let drag = drag.clone();
        let (Some(width), Some(block)) =
            (diagrams.settings.map(|settings| settings.width), diagrams.blocks.get_mut(&drag.start))
        else {
            diagrams.drag = None;
            return;
        };
        let Some(Ok(picture)) = &block.result else { return };
        let geometry = Geometry::new(picture, width);
        let shift = point(drag.shift.x + event.position.x - drag.from.x, drag.shift.y + event.position.y - drag.from.y);
        let view = View { zoom: block.view.zoom, shift }.clamped(&geometry);
        if view != block.view {
            block.view = view;
            cx.notify();
        }
    }

    fn diagram_release(&mut self, cx: &mut Context<Self>) {
        let drag = self.state.borrow_mut().diagram.drag.take();
        if let Some(drag) = drag {
            if let Some((target, range)) = drag.link {
                cx.emit(event_of(&target, range));
            }
            cx.notify();
        }
    }
}

fn event_of(target: &Target, range: Range<usize>) -> EditorEvent {
    match target {
        Target::Url(url) => EditorEvent::OpenUrl(url.clone()),
        Target::Note(text) => {
            let (name, heading) = match text.split_once('#') {
                Some((name, heading)) => (name, Some(heading.trim().to_owned())),
                None => (text.as_str(), None),
            };
            EditorEvent::OpenLink(Link {
                kind: LinkKind::Wiki,
                target: name.trim().to_owned(),
                heading,
                alias: None,
                embed: false,
                range,
            })
        }
    }
}

/// The buttons over a diagram, and what takes the wheel, a pinch, a drag or a click there.
pub(crate) fn overlay(editor: &Editor, _window: &Window, cx: &Context<Editor>) -> Vec<AnyElement> {
    if editor.mode == Mode::Source || editor.state.borrow().diagram.blocks.is_empty() {
        return Vec::new();
    }
    let entity = cx.entity();
    vec![layer(move |bounds, window, cx| {
        let viewport = bounds.intersect(&window.content_mask().bounds);
        let (rooms, dragging) = {
            let editor = entity.read(cx);
            (rooms(editor, window), editor.state.borrow().diagram.drag.is_some())
        };
        let mut items: Vec<LayerItem> = rooms
            .into_iter()
            .filter(|room| room.bounds.intersects(&viewport))
            .map(|room| {
                let clip = room.bounds.intersect(&viewport);
                LayerItem::prepaint_clipped(room_element(&room, &entity, cx), room.bounds, clip, window, cx)
            })
            .collect();
        if dragging {
            let (mover, releaser, outside) = (entity.clone(), entity.clone(), entity.clone());
            let catcher = div()
                .size_full()
                .on_mouse_move(move |event, _, cx| mover.update(cx, |editor, cx| editor.diagram_drag(event, cx)))
                .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                    releaser.update(cx, |editor, cx| editor.diagram_release(cx))
                })
                .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                    outside.update(cx, |editor, cx| editor.diagram_release(cx))
                });
            items.push(LayerItem::prepaint_clipped(catcher.into_any_element(), bounds, viewport, window, cx));
        }
        items
    })]
}

fn room_element(room: &Room, entity: &gpui::Entity<Editor>, cx: &App) -> AnyElement {
    let colors = theme(cx);
    let (start, origin) = (room.start, room.bounds.origin);
    let group = SharedString::from(format!("diagram-room-{start}"));
    let links = room.links.iter().enumerate().map(|(index, (area, target, tip))| {
        let (entity, target, reading, range) =
            (entity.clone(), target.clone(), room.reading, start..start + room.length);
        let releaser = entity.clone();
        div()
            .id(SharedString::from(format!("diagram-link-{start}-{index}")))
            .absolute()
            .left(area.origin.x)
            .top(area.origin.y)
            .w(area.size.width)
            .h(area.size.height)
            .cursor(CursorStyle::PointingHand)
            .debug_selector(move || format!("diagram-link-{start}-{index}"))
            .when_some(tip.clone(), |link, tip| link.tooltip(olivin_ui::tooltip(tip)))
            .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                // A link opens with `secondary` while the note is edited; the same click without it puts the caret in.
                if reading || event.modifiers.secondary() {
                    let link = (target.clone(), range.clone());
                    entity.update(cx, |editor, cx| editor.diagram_link_press(start, link, event.position, cx));
                    cx.stop_propagation();
                }
            })
            // The catcher of a drag is there from the next frame on; a quicker click ends here.
            .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                releaser.update(cx, |editor, cx| editor.diagram_release(cx))
            })
    });
    let button = |name: &'static str, icon: IconName, change: fn() -> Change| {
        let entity = entity.clone();
        icon_button(SharedString::from(format!("{name}-{start}")), icon, cx)
            .debug_selector(|| name.to_owned())
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                entity.update(cx, |editor, cx| editor.diagram_change(start, change(), cx));
                cx.stop_propagation();
            })
    };
    let wheel = entity.clone();
    let press = entity.clone();
    div()
        .id(("diagram", start))
        .group(group.clone())
        .relative()
        .size_full()
        .on_scroll_wheel(move |event, window, cx| {
            // The wheel alone goes on to the note. gpui 0.2.2 hands on no pinch of a touchpad on macOS and Linux.
            if event.modifiers.secondary() {
                let factor = (f32::from(event.delta.pixel_delta(window.line_height()).y) * WHEEL).exp();
                let anchor = point(event.position.x - origin.x, event.position.y - origin.y);
                wheel.update(cx, |editor, cx| editor.diagram_zoom(start, factor, Some(anchor), cx));
                cx.stop_propagation();
            }
        })
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            if press.update(cx, |editor, cx| editor.diagram_press(start, event, window, cx)) {
                cx.stop_propagation();
            }
        })
        .children(links)
        .child(
            div()
                .id(("diagram-buttons", start))
                .absolute()
                .top(px(4.))
                .right(px(4.))
                .flex()
                .gap_1()
                .p_1()
                .rounded(RADIUS_S)
                .bg(colors.surface)
                .border_1()
                .border_color(colors.border)
                .opacity(0.)
                .group_hover(group, |style| style.opacity(1.))
                .child(button("diagram-larger", IconName::ZoomIn, || Change::Larger))
                .child(button("diagram-smaller", IconName::ZoomOut, || Change::Smaller))
                .child(button("diagram-first", IconName::ScreenNormal, || Change::First)),
        )
        .into_any_element()
}

pub(crate) fn paint(line: &Line, state: &State, stage: Stage, painted: &mut Painted<'_>) {
    let Some(slot) = painted.own.filter(|slot| slot.size.height > px(0.)) else { return };
    if stage != Stage::After || painted.mode == Mode::Source || state.blocks.is_empty() {
        return;
    }
    let at = line.range.start;
    let Some((&start, block)) = state.blocks.range(..=at).next_back() else { return };
    match &block.result {
        Some(Ok(picture)) if at == start && !block.view.is_first() => {
            let geometry = Geometry::new(picture, slot.size.width);
            let at = block.view.origin(&geometry);
            // Until the part in view is made again, the picture of the first size stands in for it.
            let (image, bounds) =
                match block.zoomed.as_ref().and_then(|zoomed| Some((zoomed.view, zoomed.image.as_ref()?))) {
                    Some((made, image)) => {
                        let (ratio, from) = (block.view.zoom / made.zoom, made.origin(&geometry));
                        let origin = point(slot.left() + at.x - from.x * ratio, slot.top() + at.y - from.y * ratio);
                        (image.clone(), Bounds::new(origin, size(slot.size.width * ratio, slot.size.height * ratio)))
                    }
                    None => {
                        let size =
                            size(geometry.fitted.width * block.view.zoom, geometry.fitted.height * block.view.zoom);
                        (picture.image.clone(), Bounds::new(point(slot.left() + at.x, slot.top() + at.y), size))
                    }
                };
            painted.window.with_content_mask(Some(ContentMask { bounds: slot }), |window| {
                let _ = window.paint_image(bounds, Corners::all(px(0.)), image, 0, false);
            });
        }
        Some(Ok(picture)) if at == start => {
            let bounds = picture.bounds(slot);
            let _ = painted.window.paint_image(bounds, Corners::all(px(0.)), picture.image.clone(), 0, false);
        }
        Some(Err(message)) if at == start + block.last => {
            let run = TextRun {
                len: message.len(),
                font: painted.style.font.clone(),
                color: olivin_ui::theme(painted.cx).error,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line =
                painted.window.text_system().shape_line(message.to_owned().into(), FONT_UI_SMALLER, &[run], None);
            painted.window.with_content_mask(Some(ContentMask { bounds: slot }), |window| {
                let _ = line.paint(slot.origin, slot.size.height, window, painted.cx);
            });
        }
        _ => {}
    }
}

pub(crate) fn offset_at(line: &Line, state: &State, width: Pixels, point: Point<Pixels>) -> Option<usize> {
    let start = line.range.start;
    let block = state.blocks.get(&start)?;
    let picture = block.result.as_ref()?.as_ref().ok()?;
    let slot = Bounds::new(gpui::point(px(0.), px(0.)), size(width, picture.size.height + 2. * PAD));
    picture.bounds(slot).contains(&point).then_some(start + block.body.start)
}

#[cfg(test)]
#[path = "diagram_tests.rs"]
mod diagram_tests;
