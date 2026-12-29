//! Pictures of the visible formulas, produced in a single background batch.

mod boxes;
mod chem;
#[cfg(test)]
mod chem_tests;
mod companion;
mod envs;
mod macros;
mod mathjax;
mod pass;

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

use gpui::{
    App, Bounds, Corners, LineLayout, Pixels, Point, RenderImage, Rgba, WeakEntity, Window, WindowTextSystem,
    WrapBoundary, WrappedLine, WrappedLineLayout, point, px, size,
};
use latex_rust::{Dim, MathBox, MathFont, MathStyle, SvgOptions};
use olivin_markdown::syntax::{Line, SpanKind, Syntax};
use resvg::{tiny_skia, usvg};

use crate::Editor;
use crate::blocks::{Drawn, Patch, Space};
use crate::display::{Display, Piece};
use crate::inline::{Face, Tone};

// shortcut: cap source and bitmap size per formula, use cancellable quotas if larger formulas are needed.
const MAX_BITMAP_SIDE: f32 = 4096.;
const OBJECT: &str = "\u{fffc}";

type Kept<T> = Result<Arc<T>, Arc<str>>;

/// The room under a numbered line for its number, in em: TeX's distance of lines.
const ROOM: f32 = 1.2;

struct Formula {
    svg: String,
    width: f32,
    above: f32,
    below: f32,
    /// The baselines of the lines that have a tag, from the top, in em.
    rows: Vec<f32>,
    /// The tops of the rooms under the numbered lines, in em (only in [`Formula::spread`]).
    under: Vec<f32>,
    /// The formula with room under each numbered line, for a column too narrow for it and its numbers.
    spread: Option<Box<Formula>>,
}

#[derive(Clone, Debug)]
pub(crate) struct Picture {
    image: Option<Arc<RenderImage>>,
    pub width: Pixels,
    pub above: Pixels,
    pub below: Pixels,
    /// The baselines of the lines that have a tag, from the top.
    pub rows: Vec<Pixels>,
    /// The tops of the rooms under the numbered lines, from the top, in a picture made with [`RenderKey::spread`].
    pub under: Vec<Pixels>,
    /// The height of such a room.
    pub room: Pixels,
}

impl Picture {
    #[cfg(test)]
    pub fn blank(width: Pixels, above: Pixels, below: Pixels, rows: Vec<Pixels>) -> Self {
        Self { image: None, width, above, below, rows, under: Vec::new(), room: px(0.) }
    }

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct RenderKey {
    em: u32,
    width: u32,
    above: u32,
    below: u32,
    scale: u32,
    bgra: [u8; 4],
    /// The picture with room under each numbered line.
    spread: bool,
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
            spread: false,
        }
    }

    pub fn spread(self) -> Self {
        Self { spread: true, ..self }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Recipe {
    source: Arc<str>,
    display: bool,
}

/// The available line width affects only width-sensitive display environments.
#[derive(Clone, PartialEq, Eq, Hash)]
struct WidthRecipe {
    recipe: Recipe,
    width: Option<u32>,
}

impl WidthRecipe {
    fn new(source: &str, display: bool, key: RenderKey) -> Self {
        let marker = format!(r"\textcolor[RGB]{{1,2,{}}}{{", boxes::FLALIGN);
        let width = f32::from_bits(key.width) / f32::from_bits(key.em);
        let width = (display && source.contains(&marker) && width.is_finite() && width > 0.).then(|| width.to_bits());
        Self { recipe: Recipe { source: Arc::from(source), display }, width }
    }
}

#[derive(Default)]
struct Entry {
    formula: Option<Kept<Formula>>,
    pictures: HashMap<RenderKey, Kept<Picture>>,
}

#[derive(Default)]
pub(crate) struct Cache {
    entries: HashMap<WidthRecipe, Entry>,
    wanted: HashMap<WidthRecipe, Vec<RenderKey>>,
    running: Option<Arc<()>>,
    version: u64,
    pub scale: f32,
    pub blocks: crate::blocks::math::Blocks,
    /// The formulas of the note after the pass, for the buffer version `pass_version`.
    formulas: Vec<pass::Resolved>,
    pass_version: Option<u64>,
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

    /// The source the typesetter reads for the formula whose source starts at `key`, and the TeX of its tags. The pass
    /// over the note runs once for each version of the text.
    pub fn resolved(&mut self, syntax: &Syntax, text: &str, key: usize) -> Option<(Arc<str>, Vec<Arc<str>>)> {
        if self.pass_version != Some(self.version) {
            self.formulas = pass::run(syntax, text);
            self.pass_version = Some(self.version);
        }
        let index = self.formulas.binary_search_by_key(&key, |formula| formula.key).ok()?;
        self.formulas.get(index).map(|formula| (formula.source.clone(), formula.tags.clone()))
    }

    /// Keeps the size and colour the formula whose source starts at `key` is drawn with, for its export.
    pub fn drawn_as(&mut self, key: usize, look: RenderKey) {
        if let Ok(index) = self.formulas.binary_search_by_key(&key, |formula| formula.key)
            && let Some(formula) = self.formulas.get_mut(index)
        {
            formula.look = Some(look);
        }
    }

    /// What the typesetter reads for each formula of the note, after the last pass.
    #[cfg(test)]
    pub fn sources(&self) -> Vec<Arc<str>> {
        self.formulas.iter().map(|formula| formula.source.clone()).collect()
    }

    pub fn picture(&mut self, source: &str, display: bool, key: RenderKey) -> Option<Kept<Picture>> {
        let recipe = WidthRecipe::new(source, display, key);
        if let Some(entry) = self.entries.get(&recipe) {
            if let Some(Err(error)) = &entry.formula {
                return Some(Err(error.clone()));
            }
            if let Some(picture) = entry.pictures.get(&key) {
                return Some(picture.clone());
            }
        }
        let renders = self.wanted.entry(recipe).or_default();
        if !renders.contains(&key) {
            renders.push(key);
        }
        None
    }
}

struct Work {
    recipe: WidthRecipe,
    formula: Option<Kept<Formula>>,
    renders: Vec<RenderKey>,
}

struct Done {
    recipe: WidthRecipe,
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
            formula: cache.entries.get(recipe).and_then(|entry| entry.formula.clone()),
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
                let entry = cache.entries.entry(done.recipe).or_default();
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
    let formula = work.formula.unwrap_or_else(|| {
        typeset_at_width(&work.recipe.recipe, work.recipe.width.map(f32::from_bits)).map(Arc::new).map_err(Arc::from)
    });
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

fn font() -> Result<&'static MathFont, String> {
    static FONT: OnceLock<Result<MathFont, String>> = OnceLock::new();
    FONT.get_or_init(|| MathFont::stix_two_math().map_err(|error| error.to_string())).as_ref().map_err(Clone::clone)
}

/// The box tree of a formula, after the operations of [`boxes`].
#[cfg(test)]
fn layout(recipe: &Recipe) -> Result<MathBox, String> {
    layout_at_width(recipe, None)
}

fn layout_at_width(recipe: &Recipe, width_em: Option<f32>) -> Result<MathBox, String> {
    let font = font()?;
    if let Some(error) = recipe.source.strip_prefix(pass::ERROR) {
        return Err(error.to_owned());
    }
    let parsed = parse(&companion::marked(&recipe.source))?;
    let style = if recipe.display { MathStyle::Display } else { MathStyle::Text };
    // TeX's 10 pt: the distances of environments are given in points.
    let mut layout = latex_rust::layout_with_em_size_pt(&parsed, font, style, &Dim::from_i64(10))
        .map_err(|error| error.to_string())?;
    boxes::apply(&mut layout, font, width_em);
    Ok(layout)
}

/// What latex_rust's rewrite before parsing (`preprocess`) finds by text and not by command: `\over` in `\overset`,
/// `\overline`, `\overbrace`, `\overrightarrow` …, and the font switches `\rm`, `\it`, `\bf`, `\sf`, `\tt`, `\cal`
/// at the start of a longer command such as `\int` or `\iota` after a brace. Inside a group it turns
/// `{a\overset{b}{c}}` into a fraction of `a` over `set{b}{c}`, and `{\int x}` into `\mathit{nt x}`.
///
/// Its rewrite of `\over` stops at the first `\over` that stands in no group. So the formula starts with one, which is
/// taken off the tree after parsing, and a real `{a \over b}` is turned into `\frac{a}{b}` here, by the command. A
/// space after the brace keeps a longer command from being taken for a font switch.
const GUARD: &str = r"\overset{}{}";

fn parse(source: &str) -> Result<latex_rust::MathNode, String> {
    use latex_rust::MathNode;
    let guarded = format!("{GUARD}{}", spaced_font_switches(&fractions(source)));
    let parsed = latex_rust::parse(&guarded).map_err(|error| error.to_string())?;
    let is_guard = |node: &MathNode| {
        matches!(node, MathNode::OverUnder(base, Some(over), None)
            if matches!(**base, MathNode::Row(ref kids) if kids.is_empty())
                && matches!(**over, MathNode::Row(ref kids) if kids.is_empty()))
    };
    let empty = || Box::new(MathNode::Row(Vec::new()));
    // The guard, or a script that a formula starting with `^` or `_` put on it.
    let unguarded = |node: MathNode| match node {
        node if is_guard(&node) => None,
        MathNode::Superscript(base, script) if is_guard(&base) => Some(MathNode::Superscript(empty(), script)),
        MathNode::Subscript(base, script) if is_guard(&base) => Some(MathNode::Subscript(empty(), script)),
        MathNode::SubSup(base, low, high) if is_guard(&base) => Some(MathNode::SubSup(empty(), low, high)),
        node => Some(node),
    };
    Ok(match parsed {
        MathNode::Row(kids) => {
            let mut kids = kids.into_iter();
            let first = kids.next().and_then(unguarded);
            MathNode::Row(first.into_iter().chain(kids).collect())
        }
        node => unguarded(node).unwrap_or(MathNode::Row(Vec::new())),
    })
}

/// `{a \over b}` and `{a \choose b}` as `\frac{a}{b}` and `\binom{a}{b}`: the command only, not `\overline`.
fn fractions(source: &str) -> String {
    let mut text = source.to_owned();
    for (command, replacement) in [(r"\over", r"\frac"), (r"\choose", r"\binom")] {
        let mut from = 0;
        while let Some(found) = text.get(from..).and_then(|rest| rest.find(command)).map(|at| from + at) {
            let after = found + command.len();
            from = after;
            if text.get(after..).and_then(|rest| rest.chars().next()).is_some_and(|ch| ch.is_ascii_alphabetic()) {
                continue;
            }
            let Some(open) = group_start(text.get(..found).unwrap_or_default()) else { continue };
            let Some(close) = group_end(text.get(after..).unwrap_or_default()).map(|at| after + at) else { continue };
            let top = text.get(open + 1..found).unwrap_or_default().trim().to_owned();
            let bottom = text.get(after..close).unwrap_or_default().trim().to_owned();
            let new = format!("{replacement}{{{top}}}{{{bottom}}}");
            text.replace_range(open..=close, &new);
            from = open + new.len();
        }
    }
    text
}

/// The byte of the `{` that opens the group `before` ends in.
fn group_start(before: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (at, ch) in before.char_indices().rev() {
        match ch {
            '}' => depth += 1,
            '{' if depth == 0 => return Some(at),
            '{' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// The byte of the `}` that closes the group `after` starts in.
fn group_end(after: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (at, ch) in after.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' if depth == 0 => return Some(at),
            '}' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// A space between a brace and a command that starts with the name of a font switch but is longer: `{ \int`.
fn spaced_font_switches(source: &str) -> String {
    const SWITCHES: [&str; 6] = ["rm", "bf", "cal", "it", "sf", "tt"];
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(at) = rest.find("{\\") {
        let (before, from) = rest.split_at(at + 1);
        out.push_str(before);
        let name: String = from.chars().skip(1).take_while(char::is_ascii_alphabetic).collect();
        if SWITCHES.iter().any(|switch| name.len() > switch.len() && name.starts_with(switch)) {
            out.push(' ');
        }
        rest = from;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
fn typeset(recipe: &Recipe) -> Result<Formula, String> {
    typeset_at_width(recipe, None)
}

fn typeset_at_width(recipe: &Recipe, width_em: Option<f32>) -> Result<Formula, String> {
    let font = font()?;
    let preferred = mathjax::prefers(&recipe.source);
    if preferred && let Some(formula) = mathjax::typeset(recipe) {
        return Ok(formula);
    }
    let layout = match layout_at_width(recipe, width_em) {
        Ok(layout) => layout,
        Err(error) if !preferred => return mathjax::typeset(recipe).ok_or(error),
        Err(error) => return Err(error),
    };
    let mut formula = measure(&layout, font)?;
    if !formula.rows.is_empty() {
        let (spread, under) = boxes::spread(&layout, ROOM);
        let mut spread = measure(&spread, font)?;
        spread.under = under;
        formula.spread = Some(Box::new(spread));
    }
    Ok(formula)
}

/// The height in em of the display formula `source` after the pass of a note that holds only it.
#[cfg(test)]
pub(crate) fn height_em(source: &str) -> f32 {
    let text = format!("$$\n{source}\n$$");
    let resolved = pass::run(&olivin_markdown::syntax(&text), &text);
    resolved
        .first()
        .and_then(|formula| typeset(&Recipe { source: formula.source.clone(), display: true }).ok())
        .map_or(0., |formula| formula.above + formula.below)
}

/// The size, the numbered lines and the SVG of a laid out formula.
fn measure(layout: &MathBox, font: &MathFont) -> Result<Formula, String> {
    let dim = |value: &Dim| f32::from_bits(value.to_ieee32_bits()).max(0.);
    let width = dim(&layout.width);
    let above = dim(&layout.height);
    let below = dim(&layout.depth);
    if !width.is_finite() || !(above + below).is_finite() {
        return Err("Formula has invalid dimensions".into());
    }
    let mut rows = Vec::new();
    boxes::positions(layout, above, boxes::MARKER, &mut rows);
    let options = SvgOptions { font_size_pt: Dim::one(), ..SvgOptions::new() };
    let svg = latex_rust::render_svg(layout, font, &options).map_err(|error| error.to_string())?;
    Ok(Formula { svg, width, above, below, rows, under: Vec::new(), spread: None })
}

fn rasterize(formula: &Formula, key: RenderKey) -> Result<Picture, String> {
    let formula = if key.spread { formula.spread.as_deref().unwrap_or(formula) } else { formula };
    let em = f32::from_bits(key.em)
        .min(f32::from_bits(key.width) / formula.width)
        .min(f32::from_bits(key.above) / formula.above)
        .min(f32::from_bits(key.below) / formula.below);
    let mut picture = Picture {
        image: None,
        width: px(formula.width * em),
        above: px(formula.above * em),
        below: px(formula.below * em),
        rows: formula.rows.iter().map(|row| px(row * em)).collect(),
        under: formula.under.iter().map(|top| px(top * em)).collect(),
        room: px(ROOM * em),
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
        let Some(raw) = text.get(range.clone()) else { continue };
        let resolved = cache.resolved(syntax, text, range.start).map(|(source, _)| source);
        let source = if let Some(source) = resolved.as_deref() {
            source
        } else if let Some(body) = raw.strip_prefix("$$").and_then(|body| body.strip_suffix("$$")) {
            body
        } else if let Some(body) = raw.strip_prefix('$').and_then(|body| body.strip_suffix('$')) {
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
        cache.drawn_as(range.start, key);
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

/// The formula at the byte `offset` of the text with its numbers, as a picture in the colour it is drawn in. A number
/// stands 1 em right of the formula, on the baseline of its line.
pub(crate) fn drawn(editor: &Editor, offset: usize) -> Option<crate::Drawn> {
    let state = editor.state.borrow();
    let cache = &state.math;
    if cache.pass_version != Some(editor.buffer.version()) {
        return None;
    }
    let formula = cache.formulas.iter().find(|formula| formula.range.contains(&offset))?;
    let key = formula.look?;
    let entry = cache.entries.get(&WidthRecipe::new(&formula.source, formula.display, key))?;
    let Some(Ok(typeset)) = &entry.formula else { return None };
    // The size of the text around it, in the pixels of an SVG.
    let em = f32::from_bits(key.em);
    let [b, g, r, a] = key.bgra;
    let fill = format!("<g fill=\"#{r:02x}{g:02x}{b:02x}\" fill-opacity=\"{:.3}\">", f32::from(a) / 255.);
    let coloured = |svg: &str| {
        let coloured = svg.replacen("<g fill=\"#000000\">", &fill, 1);
        // The offline extension draws strokes as well as solid paths.
        coloured.replace("=\"currentColor\"", &format!("=\"#{r:02x}{g:02x}{b:02x}\""))
    };
    let tags: Vec<(&Formula, f32)> = formula
        .tags
        .iter()
        .zip(&typeset.rows)
        .filter_map(|(tag, row)| match cache.entries.get(&WidthRecipe::new(tag, false, key))?.formula.as_ref()? {
            Ok(tag) => Some((tag.as_ref(), *row)),
            Err(_) => None,
        })
        .collect();
    let width = tags.iter().fold(typeset.width, |width, (tag, _)| width.max(typeset.width + 1. + tag.width));
    let top = tags.iter().fold(0f32, |top, (tag, row)| top.min(row - tag.above));
    let bottom = tags.iter().fold(typeset.above + typeset.below, |bottom, (tag, row)| bottom.max(row + tag.below));
    // The drawing of an SVG of latex_rust inside the whole one, moved to `x`, `y` in points: its view box starts at
    // 0, 0 and has the size of the formula in points.
    let inner = |svg: &str, x: f32, y: f32| {
        let start = svg.find("<svg").and_then(|at| svg.get(at..)?.find('>').map(|end| at + end + 1)).unwrap_or(0);
        let end = svg.rfind("</svg>").unwrap_or(svg.len());
        let body = svg.get(start..end).unwrap_or_default();
        format!("<g transform=\"translate({x} {y})\">{}</g>\n", coloured(body))
    };
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {width} {}\">\n",
        width * em,
        (bottom - top) * em,
        bottom - top
    );
    svg.push_str(&inner(&typeset.svg, 0., -top));
    for (tag, row) in &tags {
        svg.push_str(&inner(&tag.svg, width - tag.width, row - tag.above - top));
    }
    svg.push_str("</svg>\n");
    Some(crate::Drawn { svg: Arc::from(svg) })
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
    fn width_recipe_tracks_only_finite_flalign_widths() {
        let key = RenderKey {
            em: 10f32.to_bits(),
            width: 200f32.to_bits(),
            above: 0,
            below: 0,
            scale: 1f32.to_bits(),
            bgra: [0; 4],
            spread: false,
        };
        let wider = RenderKey { width: 300f32.to_bits(), ..key };
        let source = boxes::op(boxes::FLALIGN, "x");
        assert_eq!(WidthRecipe::new(&source, true, key).width.map(f32::from_bits), Some(20.));
        assert!(WidthRecipe::new(&source, true, key) != WidthRecipe::new(&source, true, wider));
        assert!(WidthRecipe::new("x", true, key) == WidthRecipe::new("x", true, wider));
        assert_eq!(WidthRecipe::new(&source, false, key).width, None);
        assert_eq!(WidthRecipe::new(&source, true, RenderKey { width: f32::INFINITY.to_bits(), ..key }).width, None);
    }

    #[test]
    fn layout_keeps_width_and_baseline_and_reports_parse_errors() {
        let recipe = Recipe { source: Arc::from(r"\frac{a}{b}"), display: true };
        let formula = typeset(&recipe).unwrap();
        assert!(formula.width > 0. && formula.above > 0. && formula.below > 0.);
        assert!(formula.svg.contains("<path"));
        assert!(typeset(&Recipe { source: Arc::from(r"\notacommand"), ..recipe }).is_err());
    }

    #[test]
    fn a_relation_at_the_start_of_a_column_has_room_on_both_sides() {
        let width = |body: &str| {
            let text = format!("$$\n{body}\n$$");
            let resolved = pass::run(&olivin_markdown::syntax(&text), &text);
            typeset(&Recipe { source: resolved[0].source.clone(), display: true }).unwrap().width
        };
        let plain = width("a = b");
        for (env, count) in [("align*", ""), ("align", ""), ("alignat*", "{1}"), ("flalign*", ""), ("split", "")] {
            let found = width(&format!(r"\begin{{{env}}}{count} a &= b \end{{{env}}}"));
            assert!((found - plain).abs() < 0.01, "{env}: {found}, not {plain}");
        }
    }

    #[test]
    fn a_space_in_a_cell_keeps_its_width() {
        let width = |body: &str| {
            let text = format!("$$\n{body}\n$$");
            let resolved = pass::run(&olivin_markdown::syntax(&text), &text);
            typeset(&Recipe { source: resolved[0].source.clone(), display: true }).unwrap().width
        };
        for (env, spec) in [("align*", ""), ("aligned", ""), ("pmatrix", ""), ("cases", ""), ("array", "{l}")] {
            let cell = |space: &str| width(&format!(r"\begin{{{env}}}{spec} x {space} y \end{{{env}}}"));
            let room = cell(r"\quad") - cell("");
            assert!((room - 1.).abs() < 0.01, "{env}: {room}");
        }
    }

    #[test]
    fn markers_give_the_baselines_of_the_tagged_lines() {
        let single =
            typeset(&Recipe { source: Arc::from(format!(r"\frac{{a}}{{b}}{}", pass::MARKER)), display: true }).unwrap();
        assert_eq!(single.rows.len(), 1);
        assert!((single.rows[0] - single.above).abs() < 1e-4, "{:?} {}", single.rows, single.above);
        for env in ["align", "gather"] {
            let text = format!(
                "$$\n\\begin{{{env}}} a &= \\frac{{1}}{{2}} \\tag{{1}} \\\\ b &= c \\\\ d &= e \\tag{{3}} \\end{{{env}}}\n$$"
            );
            let resolved = pass::run(&olivin_markdown::syntax(&text), &text);
            let formula = typeset(&Recipe { source: resolved[0].source.clone(), display: true }).unwrap();
            assert_eq!(formula.rows.len(), 2, "{env}");
            assert!(formula.rows[0] > 0. && formula.rows[1] > formula.rows[0] + 1., "{env}: {:?}", formula.rows);
            assert!(formula.rows[1] < formula.above + formula.below, "{env}");
        }
        let plain =
            typeset(&Recipe { source: Arc::from(r"\begin{align} a \notag \end{align}"), display: true }).unwrap();
        assert!(plain.rows.is_empty());
    }

    #[test]
    fn an_error_of_the_pass_is_an_error_of_the_formula() {
        let error = typeset(&Recipe { source: Arc::from(format!("{}Multiple \\tag", pass::ERROR)), display: true });
        assert_eq!(error.err().as_deref(), Some("Multiple \\tag"));
    }

    fn resolved(text: &str) -> pass::Resolved {
        pass::run(&olivin_markdown::syntax(text), text).remove(0)
    }

    fn display(source: &str) -> Formula {
        typeset(&Recipe { source: Arc::from(source), display: true }).unwrap()
    }

    /// The environments of MathJax's list (<https://docs.mathjax.org/en/latest/input/tex/macros/index.html>).
    /// With the star forms the contract names: alignedat, gathered and xxalignat.
    const ENVIRONMENTS: &[&str] = &[
        "align",
        "align*",
        "alignat",
        "alignat*",
        "aligned",
        "alignedat",
        "array",
        "bmatrix",
        "Bmatrix",
        "bmatrix*",
        "Bmatrix*",
        "bsmallmatrix",
        "Bsmallmatrix",
        "bsmallmatrix*",
        "Bsmallmatrix*",
        "cases",
        "cases*",
        "CD",
        "crampedsubarray",
        "darray",
        "dcases",
        "dcases*",
        "displaymath",
        "drcases",
        "drcases*",
        "empheq",
        "eqnarray",
        "eqnarray*",
        "equation",
        "equation*",
        "flalign",
        "flalign*",
        "gather",
        "gather*",
        "gathered",
        "indentalign",
        "lgathered",
        "math",
        "matrix",
        "matrix*",
        "multline",
        "multline*",
        "multlined",
        "numcases",
        "pmatrix",
        "pmatrix*",
        "prooftree",
        "psmallmatrix",
        "psmallmatrix*",
        "rcases",
        "rcases*",
        "rgathered",
        "smallmatrix",
        "smallmatrix*",
        "split",
        "spreadlines",
        "subarray",
        "subnumcases",
        "vmatrix",
        "Vmatrix",
        "vmatrix*",
        "Vmatrix*",
        "vsmallmatrix",
        "Vsmallmatrix",
        "vsmallmatrix*",
        "Vsmallmatrix*",
        "xalignat",
        "xalignat*",
        "xxalignat",
        "xxalignat*",
        "alignedat*",
        "gathered*",
    ];

    /// An example of the environment `name` and the count of its numbers.
    fn example(name: &str) -> (String, usize) {
        let bare = name.trim_end_matches('*');
        let lines = r"a &= b \tag{1} \\ c &= d \tag{2}";
        let (arguments, body, numbers) = match bare {
            "align" | "flalign" | "gather" => ("", lines, 2),
            "alignat" | "xalignat" | "xxalignat" => ("{2}", lines, 2),
            "eqnarray" => ("", r"a &=& b \tag{1} \\ c &=& d \tag{2}", 2),
            "numcases" | "subnumcases" => ("{f(x)=}", r"1 & x > 0 \tag{1} \\ 0 & x \le 0 \tag{2}", 2),
            "empheq" => (r"[left=\empheqlbrace]{align}", lines, 2),
            "equation" | "displaymath" => ("", r"x = 1 \tag{1}", 1),
            "multline" => ("", r"a + b \\ = c \tag{1}", 1),
            "alignedat" => ("{2}", r"a &= b \\ c &= d", 0),
            "array" | "darray" | "subarray" | "crampedsubarray" => ("{cc}", r"a & b \\ c & d", 0),
            "spreadlines" => ("{1em}", r"x = 1", 0),
            "math" | "indentalign" => ("", r"x = 1", 0),
            "CD" => ("", r"A @>a>> B \\ @VbVV @AAcA \\ C @<<< D @= E", 0),
            "prooftree" => ("", r"\AxiomC{A}\AxiomC{B}\RightLabel{r}\BinaryInfC{C}\noLine\UnaryInfC{D}", 0),
            _ if name.ends_with('*') && bare.ends_with("matrix") => ("[r]", r"a & -b \\ -c & d", 0),
            _ => ("", r"a & b \\ c & d", 0),
        };
        (format!("$$\n\\begin{{{name}}}{arguments} {body} \\end{{{name}}}\n$$"), numbers)
    }

    #[test]
    fn every_environment_of_mathjax_typesets_with_its_numbers_on_their_lines() {
        let mut failed = Vec::new();
        for name in ENVIRONMENTS {
            let (text, numbers) = example(name);
            let formula = resolved(&text);
            match typeset(&Recipe { source: formula.source.clone(), display: true }) {
                Err(error) => failed.push(format!("{name}: {error} in {}", formula.source)),
                Ok(typeset) => {
                    let height = typeset.above + typeset.below;
                    if !(0.5..8.).contains(&height) {
                        failed.push(format!("{name}: height {height}"));
                    }
                    if typeset.rows.len() != numbers || formula.tags.len() != numbers {
                        failed.push(format!("{name}: rows {:?}, tags {:?}", typeset.rows, formula.tags));
                    }
                    if typeset.rows.windows(2).any(|pair| pair[1] < pair[0] + 1.) {
                        failed.push(format!("{name}: two numbers on one line {:?}", typeset.rows));
                    }
                    if typeset.rows.iter().any(|row| *row <= 0. || *row > height) {
                        failed.push(format!("{name}: a number outside the formula {:?}", typeset.rows));
                    }
                }
            }
        }
        assert!(failed.is_empty(), "{failed:#?}");
    }

    #[test]
    fn the_lines_of_align_and_gather_stand_a_jot_apart() {
        let fraction = display(r"a = \frac{b}{c}");
        let sum = display(r"d = \sum_{i=0}^{n} i^2");
        let text =
            "$$\n\\begin{align} a &= \\frac{b}{c} \\tag{2a} \\\\ d &= \\sum_{i=0}^{n} i^2 \\tag{2b}\\end{align}\n$$";
        let align = display(&resolved(text).source);
        // TeX: at least 1 pt between the lines, and the 3 pt of `\jot`.
        let gap = align.rows[1] - align.rows[0] - fraction.below - sum.above;
        assert!((gap - 0.4).abs() < 0.01, "{gap}");
        // Short lines: 12 pt from baseline to baseline, and 3 pt.
        let gather = display(&resolved("$$\n\\begin{gather} a \\tag{1} \\\\ b \\tag{2} \\end{gather}\n$$").source);
        assert!((gather.rows[1] - gather.rows[0] - 1.5).abs() < 0.01, "{:?}", gather.rows);
        // A matrix keeps TeX's 12 pt from baseline to baseline, not 12 em.
        let matrix = display(r"\begin{matrix} a \\ b \end{matrix}");
        assert!(matrix.above + matrix.below < 2.5, "{}", matrix.above + matrix.below);
    }

    #[test]
    fn labelled_arrows_and_declared_pairs_reach_the_typesetter() {
        for source in [
            r"\xrightarrow[b]{a}",
            r"\DeclarePairedDelimiter{\abs}{(}{)}\abs*{x}",
            r"\abs{x}",
            r"\newcommand{\nextstep}{\xrightarrow{go}}a\nextstep b",
        ] {
            let formula = resolved(&format!("$$\n{source}\n$$"));
            assert!(!formula.source.starts_with(pass::ERROR), "{}", formula.source);
            assert!(typeset(&Recipe { source: formula.source.clone(), display: true }).is_ok(), "{}", formula.source);
        }
    }

    #[test]
    fn a_formula_of_20_kilobytes_with_a_macro_typesets() {
        let text = format!("$$\n\\newcommand{{\\x}}{{x}}{}x\n$$", r"\x + ".repeat(4_200));
        assert!(text.len() > 20 * 1024);
        let formula = resolved(&text);
        assert!(!formula.source.starts_with(pass::ERROR), "{}", formula.source.get(..80).unwrap_or_default());
        assert!(typeset(&Recipe { source: formula.source, display: true }).is_ok());
    }

    #[test]
    fn a_number_gets_room_under_its_line() {
        let text = "$$\n\\begin{align} a &= b \\tag{1} \\\\ c &= d \\tag{2} \\end{align}\n$$";
        let formula = display(&resolved(text).source);
        let spread = formula.spread.as_ref().unwrap();
        assert_eq!(spread.under.len(), 2);
        // The room of the first line lies between it and the second line, which moved down by the room.
        assert!(spread.under[0] > spread.rows[0] && spread.under[0] + ROOM <= spread.rows[1], "{:?}", spread.under);
        assert!((spread.rows[1] - spread.rows[0] - (formula.rows[1] - formula.rows[0]) - ROOM).abs() < 0.01);
        assert!((spread.above + spread.below - (formula.above + formula.below) - 2. * ROOM).abs() < 0.01);
        let single = display(&resolved("$$\nx = 1 \\tag{1}\n$$").source);
        let spread = single.spread.as_ref().unwrap();
        assert_eq!(spread.under, vec![single.above + single.below]);
        assert!(display("x").spread.is_none());
    }

    /// Measures, and does not judge: one example of each command of MathJax's list goes through the pass and the
    /// typesetter, and those that give an error in every form are written to `target/mathjax-commands.tsv`: the
    /// command, the extension of MathJax the list names for it, the last example tried, its error.
    #[test]
    fn measure_the_commands_of_mathjax() {
        let mut errors = Vec::new();
        let commands = include_str!("math/mathjax_commands.txt");
        for line in commands.lines().filter(|line| !line.is_empty()) {
            let (name, extension) = line.split_once('\t').unwrap_or((line, ""));
            let forms = match name {
                r"\begin" | r"\end" => vec![r"\begin{matrix}a\end{matrix}".to_owned()],
                r"\(" | r"\)" | r"\[" | r"\]" => vec![name.to_owned()],
                _ => ["", "{a}", "{a}{b}", "[a]{b}", "{a}{b}{c}", "{a}[b]{c}"]
                    .iter()
                    .map(|arguments| format!("{name}{arguments} x"))
                    .collect(),
            };
            let mut last = (String::new(), String::new());
            let typesets = forms.iter().any(|form| {
                let text = format!("$$\n{form}\n$$");
                let resolved = pass::run(&olivin_markdown::syntax(&text), &text);
                let Some(formula) = resolved.first() else { return false };
                match typeset(&Recipe { source: formula.source.clone(), display: true }) {
                    Ok(_) => true,
                    Err(error) => {
                        last = (form.clone(), error.replace(['\t', '\n'], " "));
                        false
                    }
                }
            });
            if !typesets {
                errors.push(format!("{name}\t{extension}\t{}\t{}", last.0, last.1));
            }
        }
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
            .join("mathjax-commands.tsv");
        std::fs::write(&path, errors.join("\n") + "\n").unwrap();
        eprintln!("{} of {} commands give an error: {}", errors.len(), commands.lines().count(), path.display());
    }
}
