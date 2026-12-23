//! Mermaid source stays in the buffer; only its layout is replaced by a picture.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};

use gpui::{
    App, Bounds, ContentMask, Corners, Hsla, Pixels, Point, RenderImage, Size, TextRun, WeakEntity, point, px, size,
};
use image::{Frame as ImageFrame, ImageBuffer};
use mermaid_rs_renderer::{RenderOptions, Theme, compute_layout, measure_svg_dimensions, parse_mermaid_strict};
use olivin_markdown::syntax::{Line, LineKind, Syntax};
use olivin_ui::FONT_UI_SMALLER;
use resvg::{tiny_skia, usvg};

use super::{Caret, Own, Painted, Stage, code};
use crate::buffer::Buffer;
use crate::{Editor, Mode};

const MAX_LINES: usize = 1_000;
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
    #[cfg(test)]
    renders: usize,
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
            self.blocks.clear();
            return;
        };
        let (old, new_len) = splice.change();
        if self.blocks.last_key_value().is_some_and(|(start, block)| start + block.end < old.start) {
            return;
        }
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
        });
        block.seen = self.generation;
        let rows = syntax.lines.get(index + 1..).unwrap_or_default();
        if !block.dirty
            && rows
                .get(block.lines.saturating_sub(1))
                .is_some_and(|line| line.kind == LineKind::Code && line.range.end == start + block.body.end)
            && (block.lines > MAX_LINES
                || rows.get(block.lines).is_none_or(|line| {
                    line.kind != LineKind::Code
                        && (line.kind != LineKind::Fence || line.range.start == start + block.last)
                }))
        {
            return;
        }
        let mut last = line;
        block.lines = 0;
        let body_start = rows.first().map_or(line.range.end, |line| line.range.start);
        for row in rows.iter().take(MAX_LINES + 1).take_while(|row| row.kind == LineKind::Code) {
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
        if block.lines > MAX_LINES {
            block.requested = None;
            block.result = None;
        }
    }

    pub(crate) fn end(&mut self, hidden: &[Range<usize>]) {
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
            let block = diagrams
                .blocks
                .get(&at)
                .filter(|block| block.seen == diagrams.generation && block.lines <= MAX_LINES)?;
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
                cx.notify();
            });
        })
        .detach();
    }
}

fn render(settings: Settings, source: &str) -> ResultImage {
    let mut options = RenderOptions::default();
    apply_theme(&mut options.theme, settings);
    let parsed = parse_mermaid_strict(source).map_err(|error| error.to_string())?;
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
    let raster = (scale * settings.device_scale).min(8_192. / width.max(height)).min(4_000. / (width * height).sqrt());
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
    let tree = usvg::Tree::from_str(&svg, &options).map_err(|error| error.to_string())?;
    let mut pixmap = tiny_skia::Pixmap::new(
        (tree.size().width() * raster).ceil() as u32,
        (tree.size().height() * raster).ceil() as u32,
    )
    .ok_or("Invalid diagram bitmap")?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(raster, raster), &mut pixmap.as_mut());
    let bytes = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let pixel = pixel.demultiply();
            [pixel.blue(), pixel.green(), pixel.red(), pixel.alpha()]
        })
        .collect();
    let buffer = ImageBuffer::from_raw(pixmap.width(), pixmap.height(), bytes).ok_or("Invalid diagram bitmap")?;
    let image = RenderImage::new([ImageFrame::new(buffer)]);
    Ok(Picture { image: Arc::new(image), size: logical })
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

pub(crate) fn paint(line: &Line, state: &State, stage: Stage, painted: &mut Painted<'_>) {
    let Some(slot) = painted.own.filter(|slot| slot.size.height > px(0.)) else { return };
    if stage != Stage::After || painted.mode == Mode::Source || state.blocks.is_empty() {
        return;
    }
    let at = line.range.start;
    let Some((&start, block)) = state.blocks.range(..=at).next_back() else { return };
    match &block.result {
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
