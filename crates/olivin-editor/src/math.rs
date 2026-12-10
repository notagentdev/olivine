//! Pictures of the visible formulas, produced in a single background batch.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

use gpui::{
    App, Bounds, Corners, LineLayout, Pixels, Point, RenderImage, Rgba, WeakEntity, Window, WindowTextSystem,
    WrapBoundary, WrappedLine, WrappedLineLayout, point, px, size,
};
use latex_rust::{Dim, MathFont, MathStyle, SvgOptions};
use olivin_markdown::syntax::{Line, SpanKind, Syntax};
use resvg::{tiny_skia, usvg};

use crate::Editor;
use crate::blocks::{Drawn, Patch, Space};
use crate::display::{Display, Piece};
use crate::inline::{Face, Tone};

// shortcut: cap source and bitmap size per formula, use cancellable quotas if larger formulas are needed.
const MAX_SOURCE_BYTES: usize = 16_384;
const MAX_BITMAP_SIDE: f32 = 4096.;
const OBJECT: &str = "\u{fffc}";

type Kept<T> = Result<Arc<T>, Arc<str>>;

struct Formula {
    svg: String,
    width: f32,
    above: f32,
    below: f32,
}

#[derive(Clone, Debug)]
pub(crate) struct Picture {
    image: Option<Arc<RenderImage>>,
    pub width: Pixels,
    pub above: Pixels,
    pub below: Pixels,
}

impl Picture {
    pub fn height(&self) -> Pixels {
        self.above + self.below
    }

    pub fn paint(&self, origin: Point<Pixels>, window: &mut Window) {
        if let Some(image) = &self.image {
            let bounds = Bounds::new(origin, size(self.width, self.height()));
            let _ = window.paint_image(bounds, Corners::default(), image.clone(), 0, false);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct RenderKey {
    em: u32,
    width: u32,
    above: u32,
    below: u32,
    scale: u32,
    bgra: [u8; 4],
}

impl RenderKey {
    pub fn new(space: &Space<'_>, limits: (Pixels, Pixels, Pixels), scale: f32) -> Self {
        let rgba = Rgba::from(space.style.color);
        Self {
            em: f32::from(space.font_size).to_bits(),
            width: f32::from(limits.0).max(0.).to_bits(),
            above: f32::from(limits.1).max(0.).to_bits(),
            below: f32::from(limits.2).max(0.).to_bits(),
            scale: scale.to_bits(),
            bgra: [rgba.b, rgba.g, rgba.r, rgba.a].map(|channel| (channel * 255.).round() as u8),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Recipe {
    source: Arc<str>,
    display: bool,
}

#[derive(Default)]
struct Entry {
    formula: Option<Kept<Formula>>,
    pictures: HashMap<RenderKey, Kept<Picture>>,
}

#[derive(Default)]
pub(crate) struct Cache {
    entries: [HashMap<Arc<str>, Entry>; 2],
    wanted: HashMap<Recipe, Vec<RenderKey>>,
    running: Option<Arc<()>>,
    version: u64,
    pub scale: f32,
    pub blocks: crate::blocks::math::Blocks,
    #[cfg(test)]
    pub typeset: usize,
    #[cfg(test)]
    pub pictures: usize,
}

impl Cache {
    pub fn begin(&mut self, version: u64) {
        self.version = version;
        self.wanted.clear();
    }

    pub fn picture(&mut self, source: &str, display: bool, key: RenderKey) -> Option<Kept<Picture>> {
        if source.len() > MAX_SOURCE_BYTES {
            return Some(Err(Arc::from("Formula is too long to typeset")));
        }
        let entries = self.entries.get_mut(usize::from(display))?;
        let source = if let Some((source, entry)) = entries.get_key_value(source) {
            if let Some(Err(error)) = &entry.formula {
                return Some(Err(error.clone()));
            }
            if let Some(picture) = entry.pictures.get(&key) {
                return Some(picture.clone());
            }
            source.clone()
        } else {
            Arc::from(source)
        };
        let renders = self.wanted.entry(Recipe { source, display }).or_default();
        if !renders.contains(&key) {
            renders.push(key);
        }
        None
    }
}

struct Work {
    recipe: Recipe,
    formula: Option<Kept<Formula>>,
    renders: Vec<RenderKey>,
}

struct Done {
    recipe: Recipe,
    formula: Kept<Formula>,
    pictures: Vec<(RenderKey, Kept<Picture>)>,
    #[cfg(test)]
    was_new: bool,
}

pub(crate) fn launch(editor: &Editor, view: WeakEntity<Editor>, cx: &App) {
    let mut state = editor.state.borrow_mut();
    let cache = &mut state.math;
    if cache.running.is_some() || cache.wanted.is_empty() {
        return;
    }
    let ticket = Arc::new(());
    cache.running = Some(ticket.clone());
    let batch: Vec<_> = cache
        .wanted
        .iter()
        .map(|(recipe, renders)| Work {
            formula: cache
                .entries
                .get(usize::from(recipe.display))
                .and_then(|entries| entries.get(&recipe.source))
                .and_then(|entry| entry.formula.clone()),
            recipe: recipe.clone(),
            renders: renders.clone(),
        })
        .collect();
    let job = cx.background_executor().spawn(async move { batch.into_iter().map(run).collect::<Vec<_>>() });
    cx.spawn(async move |cx| {
        let batch = job.await;
        let _ = view.update(cx, |editor, cx| {
            let mut state = editor.state.borrow_mut();
            let cache = &mut state.math;
            if cache.running.take_if(|running| Arc::ptr_eq(running, &ticket)).is_none() {
                return;
            }
            if cache.version != editor.buffer.version() {
                // The input changed before the frame for the edit was presented.
                cx.notify();
                return;
            }
            let mut changed = false;
            for done in batch {
                #[cfg(test)]
                {
                    cache.typeset += usize::from(done.was_new);
                    cache.pictures += done.pictures.len();
                }
                let Some(wanted) = cache.wanted.get(&done.recipe) else { continue };
                let Some(entries) = cache.entries.get_mut(usize::from(done.recipe.display)) else { continue };
                let entry = entries.entry(done.recipe.source).or_default();
                changed |= entry.formula.is_none();
                entry.formula = Some(done.formula);
                for (key, picture) in done.pictures.into_iter().filter(|(key, _)| wanted.contains(key)) {
                    changed |= entry.pictures.insert(key, picture).is_none();
                }
            }
            if changed || !cache.wanted.is_empty() {
                cx.notify();
            }
        });
    })
    .detach();
}

fn run(work: Work) -> Done {
    #[cfg(test)]
    let was_new = work.formula.is_none();
    let formula = work.formula.unwrap_or_else(|| typeset(&work.recipe).map(Arc::new).map_err(Arc::from));
    let pictures = match &formula {
        Ok(formula) => work
            .renders
            .into_iter()
            .map(|key| (key, rasterize(formula, key).map(Arc::new).map_err(Arc::from)))
            .collect(),
        Err(_) => Vec::new(),
    };
    Done {
        recipe: work.recipe,
        formula,
        pictures,
        #[cfg(test)]
        was_new,
    }
}

fn typeset(recipe: &Recipe) -> Result<Formula, String> {
    static FONT: OnceLock<Result<MathFont, String>> = OnceLock::new();
    let font = FONT
        .get_or_init(|| MathFont::stix_two_math().map_err(|error| error.to_string()))
        .as_ref()
        .map_err(Clone::clone)?;
    let parsed = latex_rust::parse(&recipe.source).map_err(|error| error.to_string())?;
    let style = if recipe.display { MathStyle::Display } else { MathStyle::Text };
    let em = Dim::one();
    let layout = latex_rust::layout_with_em_size_pt(&parsed, font, style, &em).map_err(|error| error.to_string())?;
    let dim = |value: &Dim| f32::from_bits(value.to_ieee32_bits()).max(0.);
    let width = dim(&layout.width);
    let above = dim(&layout.height);
    let below = dim(&layout.depth);
    if !width.is_finite() || !(above + below).is_finite() {
        return Err("Formula has invalid dimensions".into());
    }
    let options = SvgOptions { font_size_pt: em, ..SvgOptions::new() };
    let svg = latex_rust::render_svg(&layout, font, &options).map_err(|error| error.to_string())?;
    Ok(Formula { svg, width, above, below })
}

fn rasterize(formula: &Formula, key: RenderKey) -> Result<Picture, String> {
    let em = f32::from_bits(key.em)
        .min(f32::from_bits(key.width) / formula.width)
        .min(f32::from_bits(key.above) / formula.above)
        .min(f32::from_bits(key.below) / formula.below);
    let mut picture = Picture {
        image: None,
        width: px(formula.width * em),
        above: px(formula.above * em),
        below: px(formula.below * em),
    };
    if picture.width > px(0.) && picture.height() > px(0.) {
        let tree = usvg::Tree::from_str(&formula.svg, &usvg::Options::default()).map_err(|error| error.to_string())?;
        let svg = tree.size();
        // SVG dimensions are in points; usvg converts them to CSS pixels.
        let scale = (em * f32::from_bits(key.scale) * 0.75).min(MAX_BITMAP_SIDE / svg.width().max(svg.height()));
        let width = (svg.width() * scale).ceil().max(1.) as u32;
        let height = (svg.height() * scale).ceil().max(1.) as u32;
        let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or("Invalid formula bitmap size")?;
        resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
        let mut bytes = pixmap.take();
        let [b, g, r, a] = key.bgra;
        for pixel in bytes.chunks_exact_mut(4) {
            if let [blue, green, red, alpha] = pixel {
                *blue = b;
                *green = g;
                *red = r;
                *alpha = (u16::from(*alpha) * u16::from(a) / 255) as u8;
            }
        }
        let buffer = image::RgbaImage::from_raw(width, height, bytes).ok_or("Invalid formula bitmap")?;
        picture.image = Some(Arc::new(RenderImage::new([image::Frame::new(buffer)])));
    }
    Ok(picture)
}

#[derive(Clone, Debug)]
pub(crate) struct SpanPicture {
    pub range: Range<usize>,
    pub picture: Arc<Picture>,
}

pub(crate) fn spans(
    cache: &mut Cache,
    syntax: &Syntax,
    line: &Line,
    text: &str,
    space: &Space<'_>,
    drawn: &mut Drawn,
    text_system: &WindowTextSystem,
) -> Vec<SpanPicture> {
    let mut pictures = Vec::new();
    let Some(spans) = syntax.spans.get(line.spans.clone()) else { return pictures };
    let mut key = None;
    for span in spans.iter().filter(|span| span.kind == SpanKind::Math) {
        let range = span.range.clone();
        let Some(source) = text.get(range.clone()) else { continue };
        let source = if let Some(body) = source.strip_prefix("$$").and_then(|body| body.strip_suffix("$$")) {
            body
        } else if let Some(body) = source.strip_prefix('$').and_then(|body| body.strip_suffix('$')) {
            body
        } else {
            continue;
        };
        let key = *key.get_or_insert_with(|| {
            let font = text_system.resolve_font(&space.style.font);
            let ascent = text_system.ascent(font, space.font_size);
            let descent = text_system.descent(font, space.font_size).abs();
            let baseline = (space.line_height + ascent - descent) / 2.;
            RenderKey::new(space, (space.width, baseline, space.line_height - baseline), cache.scale)
        });
        let picture = cache.picture(source, false, key);
        drawn.pieces.retain(|piece| !range_contains(&range, &piece.range));
        match picture {
            Some(Ok(picture)) if !space.caret.touches(&range) => {
                drawn.pieces.push(Piece { range: range.clone(), shown: Some(OBJECT.into()) });
                drawn.faces.retain(|(inner, _)| !range_contains(&range, inner));
                drawn.faces.push((range.clone(), Face::tone(Tone::Invisible)));
                drawn.patches.push((range.clone(), Patch::Math));
                pictures
                    .push(SpanPicture { range: range.start - line.range.start..range.end - line.range.start, picture });
            }
            Some(Err(_)) => error_face(drawn, &range),
            _ => {}
        }
    }
    pictures
}

fn range_contains(outer: &Range<usize>, inner: &Range<usize>) -> bool {
    outer.start <= inner.start && inner.end <= outer.end
}

pub(crate) fn error_face(drawn: &mut Drawn, range: &Range<usize>) {
    for (_, face) in drawn.faces.iter_mut().filter(|(inner, _)| range_contains(range, inner)) {
        face.tone = Tone::Error;
    }
    drawn.faces.push((range.clone(), Face::mono(Tone::Error)));
}

/// Override individual advances before wrapping, without changing glyph indices.
pub(crate) fn fit_advances(
    layout: &LineLayout,
    mut advance: impl FnMut(usize, Pixels, Pixels) -> Option<Pixels>,
) -> LineLayout {
    let mut layout = LineLayout {
        font_size: layout.font_size,
        width: layout.width,
        ascent: layout.ascent,
        descent: layout.descent,
        runs: layout.runs.clone(),
        len: layout.len,
    };
    let mut delta = px(0.);
    let mut glyphs = layout.runs.iter_mut().flat_map(|run| &mut run.glyphs).peekable();
    while let Some(glyph) = glyphs.next() {
        let x = glyph.position.x;
        glyph.position.x += delta;
        let old_width = glyphs.peek().map_or(layout.width, |next| next.position.x) - x;
        if let Some(width) = advance(glyph.index, glyph.position.x, old_width) {
            delta += width - old_width;
        }
    }
    layout.width += delta;
    layout
}

pub(crate) fn fit_objects(line: &mut WrappedLine, text: &str, objects: &[(usize, Pixels)], wrap: Option<Pixels>) {
    let mut objects = objects.iter().peekable();
    let layout = fit_advances(&line.unwrapped_layout, |index, _, _| width_at(&mut objects, index));
    let boundaries = wrap.map(|width| object_wraps(&layout, text, width));
    **line = Arc::new(WrappedLineLayout {
        unwrapped_layout: Arc::new(layout),
        wrap_boundaries: boundaries.into_iter().flatten().collect(),
        wrap_width: wrap,
    });
}

pub(crate) fn width_at<'a>(
    widths: &mut std::iter::Peekable<impl Iterator<Item = &'a (usize, Pixels)>>,
    index: usize,
) -> Option<Pixels> {
    widths.next_if(|(at, _)| *at == index).map(|(_, width)| *width)
}

fn object_wraps(layout: &LineLayout, text: &str, width: Pixels) -> Vec<WrapBoundary> {
    let mut boundaries = Vec::new();
    let mut glyphs = layout
        .runs
        .iter()
        .enumerate()
        .flat_map(|(run_ix, run)| {
            run.glyphs.iter().enumerate().map(move |(glyph_ix, glyph)| (WrapBoundary { run_ix, glyph_ix }, glyph))
        })
        .peekable();
    let mut start = WrapBoundary { run_ix: 0, glyph_ix: 0 };
    let mut left = px(0.);
    let mut candidate = None;
    let mut whitespace = false;
    while let Some((boundary, glyph)) = glyphs.next() {
        let Some(ch) = text.get(glyph.index..).and_then(|rest| rest.chars().next()) else { continue };
        let x = glyph.position.x;
        if boundary > start && !ch.is_whitespace() && (whitespace || ch == '\u{fffc}') {
            candidate = Some((boundary, x));
        }
        let right = glyphs.peek().map_or(layout.width, |(_, next)| next.position.x);
        if boundary > start && right - left > width {
            (start, left) = candidate.take().unwrap_or((boundary, x));
            boundaries.push(start);
            if boundary > start && right - left > width {
                (start, left) = (boundary, x);
                boundaries.push(start);
            }
        }
        whitespace = ch.is_whitespace();
    }
    boundaries
}

pub(crate) fn span_bounds(
    span: &SpanPicture,
    line: &crate::html::TextLine,
    display: &Display,
    line_height: Pixels,
    origin: Point<Pixels>,
) -> Option<Bounds<Pixels>> {
    let at = line.object_baseline(display.to_display(span.range.start), line_height)?;
    Some(Bounds::new(
        point(origin.x + at.x, origin.y + at.y - span.picture.above),
        size(span.picture.width, span.picture.height()),
    ))
}

pub(crate) fn hit_span<'a>(
    spans: &'a [SpanPicture],
    line: &crate::html::TextLine,
    display: &Display,
    line_height: Pixels,
    origin: Point<Pixels>,
    position: Point<Pixels>,
) -> Option<&'a SpanPicture> {
    spans.iter().find(|span| {
        span_bounds(span, line, display, line_height, origin).is_some_and(|bounds| bounds.contains(&position))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_keeps_width_and_baseline_and_reports_parse_errors() {
        let recipe = Recipe { source: Arc::from(r"\frac{a}{b}"), display: true };
        let formula = typeset(&recipe).unwrap();
        assert!(formula.width > 0. && formula.above > 0. && formula.below > 0.);
        assert!(formula.svg.contains("<path"));
        assert!(typeset(&Recipe { source: Arc::from(r"\notacommand"), ..recipe }).is_err());
    }
}
