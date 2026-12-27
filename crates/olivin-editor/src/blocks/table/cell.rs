//! What a cell of a table draws: its text without the syntax Live Preview leaves
//! out, a new line for every `<br>` while the caret is not in the cell, and the
//! pictures, embedded notes and formulas of the cell as objects in its text.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    Bounds, Corners, FontWeight, ImgResourceLoader, Pixels, Point, Resource, SharedString, Size, TextAlign,
    WindowTextSystem, fill, point, px, size,
};
use olivin_core::Link;
use olivin_markdown::syntax::{Line, SpanKind, Syntax};
use olivin_ui::{FONT_UI_SMALL, RADIUS_S};

use super::{Answer, BORDER, CELL_INSET, Cell, Grid, Inputs, Key, Painted, Space, State, line_of, shift};
use crate::EditorEvent;
use crate::blocks::Drawn;
use crate::blocks::embed::Embed;
use crate::blocks::table_source::Source;
use crate::display::{Display, Piece};
use crate::html::{Mixed, Shaping, TextLine};
use crate::inline::{self, Face, Tone};

/// The character an object stands on in the drawn text of a cell.
const OBJECT: &str = "\u{fffc}";
/// The space round the text of an embedded note.
const NOTE_PAD: Pixels = px(8.);
/// How wide an embedded note is in a cell, at scale 1, before its column makes it narrower.
const NOTE_WIDTH: f32 = 240.;

/// A picture, an embedded note or a formula drawn in a cell.
#[derive(Clone, Debug)]
pub(super) struct Object {
    /// The bytes of the note it stands for.
    pub(super) range: Range<usize>,
    pub(super) size: Size<Pixels>,
    kind: Kind,
}

#[derive(Clone, Debug)]
enum Kind {
    Picture(PathBuf),
    Formula(Arc<crate::math::Picture>),
    /// An embedded note, with the size and the line height of its text.
    Note {
        /// The target as written: what the answer of the host is found by.
        target: String,
        link: Link,
        name: String,
        text: String,
        font_size: Pixels,
        line_height: Pixels,
    },
}

impl PartialEq for Object {
    fn eq(&self, other: &Self) -> bool {
        let kind = match (&self.kind, &other.kind) {
            (Kind::Picture(one), Kind::Picture(other)) => one == other,
            (Kind::Formula(one), Kind::Formula(other)) => Arc::ptr_eq(one, other),
            (
                Kind::Note { target, name, text, .. },
                Kind::Note { target: other_target, name: other_name, text: other_text, .. },
            ) => target == other_target && name == other_name && text == other_text,
            _ => false,
        };
        kind && self.range == other.range && self.size == other.size
    }
}

/// The size a picture is drawn at: the width and the height the note asks for, the rest from its own proportions,
/// never wider than `widest`. A picture that has not loaded yet is a box of the size asked for.
fn picture_size(
    width: Option<u32>,
    height: Option<u32>,
    intrinsic: Option<Size<Pixels>>,
    line: Pixels,
    widest: Pixels,
) -> Size<Pixels> {
    let width = width.map(|width| px(width as f32));
    let height = height.map(|height| px(height as f32));
    let intrinsic = intrinsic.filter(|size| size.width > px(0.) && size.height > px(0.));
    let drawn = match (width, height, intrinsic) {
        (Some(width), Some(height), _) => size(width, height),
        (Some(width), None, Some(own)) => size(width, width * (own.height / own.width)),
        (None, Some(height), Some(own)) => size(height * (own.width / own.height), height),
        (None, None, Some(own)) => own,
        (width, height, None) => size(width.unwrap_or(line * 4.), height.unwrap_or(line * 3.)),
    };
    let fitted = drawn.width.min(widest).max(px(1.));
    size(fitted, drawn.height * (fitted / drawn.width.max(px(1.))))
}

/// The objects of the cells of a table: a picture of the vault, an embedded note and a formula, unless the caret is
/// in it, which shows its source.
pub(super) fn objects(
    state: &mut State,
    math: &mut crate::math::Cache,
    syntax: &Syntax,
    text: &str,
    source: &Source,
    inputs: &Inputs<'_>,
) -> Vec<Object> {
    let space = inputs.space;
    let widest = (space.width - (CELL_INSET + BORDER) * 2.).max(px(1.));
    let mut objects = Vec::new();
    for row in &source.rows {
        let Some(line) = syntax.lines.get(row.index) else { continue };
        let Some(spans) = syntax.spans.get(line.spans.clone()) else { continue };
        let mut maths = false;
        for span in spans {
            match &span.kind {
                SpanKind::Image { target, width, height } if !inputs.caret.touches(&span.range) => {
                    // In a cell the pipe of `![[picture.png\|100]]` is written `\|`, and the syntax keeps the `\`.
                    let target = target.strip_suffix('\\').unwrap_or(target);
                    let object = match inputs.embeds.answer(target) {
                        Some((_, Embed::Image(path))) => {
                            let intrinsic = state.pictures.get(path).copied().flatten();
                            let size = picture_size(*width, *height, intrinsic, space.line_height, widest);
                            Some((Kind::Picture(path.clone()), size))
                        }
                        Some((link, Embed::Note { name, text })) => {
                            let width = px(NOTE_WIDTH * inputs.scale()).min(widest);
                            let height = match state.bodies.get(&span.range.start) {
                                Some((measured, body)) if measured == name => {
                                    NOTE_PAD * 2. + name_band(name, space) + *body
                                }
                                _ => note_height(name, text, width, space, inputs.text_system),
                            };
                            let kind = Kind::Note {
                                target: target.to_owned(),
                                link: link.clone(),
                                name: name.clone(),
                                text: text.clone(),
                                font_size: space.font_size,
                                line_height: space.line_height,
                            };
                            Some((kind, size(width, height)))
                        }
                        _ => None,
                    };
                    if let Some((kind, size)) = object {
                        objects.push(Object { range: span.range.clone(), size, kind });
                    }
                }
                SpanKind::Math => maths = true,
                _ => {}
            }
        }
        if maths {
            let mut scratch = Drawn::default();
            let pictures = crate::math::spans(math, syntax, line, text, space, &mut scratch, inputs.text_system);
            for formula in pictures {
                let range = line.range.start + formula.range.start..line.range.start + formula.range.end;
                let size = size(formula.picture.width, formula.picture.height());
                objects.push(Object { range, size, kind: Kind::Formula(formula.picture) });
            }
        }
    }
    objects
}

/// How high an embedded note is in a cell `width` wide: its name, then its text.
fn note_height(name: &str, text: &str, width: Pixels, space: &Space<'_>, text_system: &WindowTextSystem) -> Pixels {
    let inner = (width - NOTE_PAD * 2.).max(px(1.));
    let lines = note_lines(text, inner, space.font_size, space, text_system);
    let body = lines.iter().map(|line| line.size(space.line_height).height).fold(px(0.), |sum, height| sum + height);
    NOTE_PAD * 2. + name_band(name, space) + body
}

/// The height of the line of an embedded note that holds its name.
fn name_band(name: &str, space: &Space<'_>) -> Pixels {
    if name.is_empty() { px(0.) } else { space.line_height }
}

fn note_lines(
    text: &str,
    width: Pixels,
    font_size: Pixels,
    space: &Space<'_>,
    text_system: &WindowTextSystem,
) -> Vec<gpui::WrappedLine> {
    let run = inline::text_run(space.style, text.len(), Face::tone(Tone::Muted));
    text_system
        .shape_text(SharedString::new(text.to_owned()), font_size, &[run], Some(width), None)
        .map(|lines| lines.into_vec())
        .unwrap_or_default()
}

/// The `<br>` tags of the text of a cell, in its bytes: `<br>`, `<br/>`, `<br />` in any case.
pub(super) fn breaks(text: &str) -> Vec<Range<usize>> {
    let lower = text.to_ascii_lowercase();
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(start) = lower.get(at..).and_then(|rest| rest.find("<br")).map(|found| at + found) {
        let rest = lower.get(start + 3..).unwrap_or_default();
        let inner = rest.len() - rest.trim_start().len();
        let after = rest.get(inner..).unwrap_or_default();
        let len = if after.starts_with("/>") {
            Some(inner + 2)
        } else if after.starts_with('>') {
            Some(inner + 1)
        } else {
            None
        };
        match len {
            Some(len) => {
                found.push(start..start + 3 + len);
                at = start + 3 + len;
            }
            None => at = start + 3,
        }
    }
    found
}

/// What a cell draws before it knows how wide it is.
pub(super) struct Content {
    display: Display,
    /// The faces of its drawn text.
    faces: Vec<(Range<usize>, Face)>,
    head: bool,
    /// Where a line starts in the drawn text, one for every `<br>` that is not shown.
    breaks: Vec<usize>,
    objects: Vec<(usize, Object)>,
}

/// The text of the cell at `range`, the one at `at` (row, column), as it is drawn: the pieces of its line clipped to
/// it, its `<br>`s and its objects.
pub(super) fn content(
    syntax: &Syntax,
    text: &str,
    line: &Line,
    range: &Range<usize>,
    key: &Key,
    at: (usize, usize),
) -> Option<Content> {
    let pieces = key.pieces.get(at.0)?;
    let objects = &key.objects;
    let under_caret = key.caret_cell == Some(at);
    let head = at.0 == 0;
    let source = text.get(range.clone())?;
    let local = |outer: &Range<usize>| {
        let start = outer.start.max(range.start).min(range.end) - range.start;
        let end = outer.end.min(range.end).max(range.start) - range.start;
        start..end
    };
    let mine: Vec<&Object> =
        objects.iter().filter(|object| object.range.start >= range.start && object.range.end <= range.end).collect();
    let mut all: Vec<Piece> = pieces
        .iter()
        .filter(|piece| {
            !mine.iter().any(|object| piece.range.start < object.range.end && object.range.start < piece.range.end)
        })
        .filter_map(|piece| {
            let clipped = local(&piece.range);
            (clipped.start < clipped.end).then(|| Piece { range: clipped, shown: piece.shown.clone() })
        })
        .collect();
    all.extend(mine.iter().map(|object| Piece { range: local(&object.range), shown: Some(OBJECT.to_owned()) }));
    let tags = breaks(source);
    if !under_caret {
        all.extend(tags.iter().map(|tag| Piece { range: tag.clone(), shown: None }));
    }
    let display = Display::new(source, all);
    let mut faces: Vec<(Range<usize>, Face)> = inline::faces(syntax, line)
        .into_iter()
        .filter_map(|(outer, face)| {
            let clipped = local(&outer);
            (clipped.start < clipped.end).then_some(clipped).and_then(|clipped| Some((display.range(clipped)?, face)))
        })
        .collect();
    if under_caret {
        faces.extend(tags.iter().filter_map(|tag| Some((display.range(tag.clone())?, Face::tone(Tone::Faint)))));
    }
    let placed: Vec<(usize, Object)> =
        mine.into_iter().map(|object| (display.to_display(local(&object.range).start), object.clone())).collect();
    faces.extend(placed.iter().map(|(at, _)| (*at..*at + OBJECT.len(), Face::tone(Tone::Invisible))));
    let breaks = if under_caret { Vec::new() } else { tags.iter().map(|tag| display.to_display(tag.start)).collect() };
    Some(Content { display, faces, head, breaks, objects: placed })
}

impl Content {
    /// The text shaped, wrapped at `wrap` when there is one.
    pub(super) fn shape(
        &self,
        space: &Space<'_>,
        wrap: Option<Pixels>,
        text_system: &WindowTextSystem,
    ) -> Option<Mixed> {
        let text = SharedString::new(self.display.text().to_owned());
        let faces = inline::runs(&self.faces, text.len());
        let runs: Vec<_> = faces
            .iter()
            .map(|(range, face)| {
                let mut run = inline::text_run(space.style, range.len(), *face);
                if self.head {
                    run.font.weight = FontWeight::SEMIBOLD;
                }
                run
            })
            .collect();
        let small: Vec<bool> = faces.iter().map(|(_, face)| face.small).collect();
        let objects: Vec<(usize, Pixels)> = self.objects.iter().map(|(at, object)| (*at, object.size.width)).collect();
        let shaping = Shaping {
            runs: &runs,
            small: &small,
            objects: &objects,
            breaks: &self.breaks,
            font_size: space.font_size,
            wrap,
            tab_width: text.contains('\t').then_some(space.style.tab_width),
        };
        Some(Mixed::new(&text, &shaping, text_system))
    }

    /// The cell, shaped to the width of its column.
    pub(super) fn into_cell(self, space: &Space<'_>, wrap: Pixels, text_system: &WindowTextSystem) -> Cell {
        let shaped = self.shape(space, Some(wrap), text_system).map(TextLine::Mixed);
        let tallest = self.objects.iter().map(|(_, object)| object.size.height).fold(px(0.), Pixels::max);
        Cell { display: self.display, shaped, line_height: space.line_height.max(tallest), objects: self.objects }
    }
}

/// Where an object of a cell stands, from the left of the table and the top of its row.
pub(super) fn place(grid: &Grid, row: usize, column: usize, at: usize, object: &Object) -> Option<Bounds<Pixels>> {
    let cell = grid.cell(row, column)?;
    let rows = cell.rows();
    let line = line_of(&rows, at);
    let x =
        cell.shaped.as_ref().and_then(|shaped| shaped.position_for_index(at, cell.line_height)).map_or(px(0.), |p| p.x);
    let shift = shift(&rows, line, grid.align(column), grid.text_width(column));
    let origin = point(grid.text_x(column) + shift + x, grid.text_y(row) + cell.line_height * line as f32);
    Some(Bounds::new(origin, object.size))
}

/// What a click on an object of a cell does: a click on the name of an embedded note opens it, as outside a table; a
/// click on its body is the body's own, which is edited in place.
pub(super) fn click(grid: &Grid, row: usize, at: Point<Pixels>) -> Option<Answer> {
    for column in 0..grid.widths.len() {
        let Some(cell) = grid.cell(row, column) else { continue };
        for (index, object) in &cell.objects {
            let Kind::Note { link, name, line_height, .. } = &object.kind else { continue };
            let band = if name.is_empty() { px(0.) } else { *line_height } + NOTE_PAD;
            let band = |bounds: Bounds<Pixels>| Bounds::new(bounds.origin, size(bounds.size.width, band));
            if place(grid, row, column, *index, object).is_some_and(|bounds| band(bounds).contains(&at)) {
                return Some(Answer::Event(EditorEvent::OpenLink(link.clone())));
            }
        }
    }
    None
}

impl Object {
    /// Paints the object at `bounds`, in window pixels. A picture that loaded, or failed to, tells its size.
    pub(super) fn paint(
        &self,
        bounds: Bounds<Pixels>,
        painted: &mut Painted<'_>,
        edited: bool,
    ) -> Option<(PathBuf, Option<Size<Pixels>>)> {
        let style = painted.style;
        match &self.kind {
            Kind::Formula(picture) => {
                picture.paint(bounds.origin, painted.window);
                None
            }
            Kind::Picture(path) => {
                let resource = Resource::Path(Arc::from(path.as_path()));
                match painted.window.use_asset::<ImgResourceLoader>(&resource, painted.cx) {
                    Some(Ok(data)) => {
                        let own = data.size(0);
                        let intrinsic = size(px(own.width.0 as f32), px(own.height.0 as f32));
                        let _ = painted.window.paint_image(bounds, Corners::all(RADIUS_S), data, 0, false);
                        Some((path.clone(), Some(intrinsic)))
                    }
                    Some(Err(_)) => {
                        painted.window.paint_quad(fill(bounds, style.surface));
                        Some((path.clone(), None))
                    }
                    None => {
                        painted.window.paint_quad(fill(bounds, style.surface));
                        None
                    }
                }
            }
            Kind::Note { name, text, font_size, line_height, .. } => {
                painted.window.paint_quad(fill(bounds, style.surface));
                painted
                    .window
                    .paint_quad(fill(Bounds::new(bounds.origin, size(px(2.), bounds.size.height)), style.accent));
                let left = bounds.left() + NOTE_PAD;
                let inner = (bounds.size.width - NOTE_PAD * 2.).max(px(1.));
                let mut top = bounds.top() + NOTE_PAD;
                let system = painted.window.text_system().clone();
                if !name.is_empty() {
                    let run = inline::text_run(style, name.len(), Face::tone(Tone::Accent));
                    if let Ok(lines) =
                        system.shape_text(SharedString::new(name.clone()), FONT_UI_SMALL, &[run], Some(inner), Some(1))
                    {
                        for line in lines {
                            let _ = line.paint(
                                point(left, top),
                                *line_height,
                                TextAlign::Left,
                                None,
                                painted.window,
                                painted.cx,
                            );
                        }
                    }
                    top += *line_height;
                }
                // An edited body is drawn by its own editor, over the box.
                if edited {
                    return None;
                }
                let run = inline::text_run(style, text.len(), Face::tone(Tone::Muted));
                if let Ok(lines) =
                    system.shape_text(SharedString::new(text.clone()), *font_size, &[run], Some(inner), None)
                {
                    for line in lines {
                        let height = line.size(*line_height).height;
                        let _ = line.paint(
                            point(left, top),
                            *line_height,
                            TextAlign::Left,
                            None,
                            painted.window,
                            painted.cx,
                        );
                        top += height;
                    }
                }
                None
            }
        }
    }
}

/// An embedded note in a cell, where its editable body goes.
pub(super) struct Site {
    /// The offset of the embed in the note: what its editor is kept by.
    pub(super) at: usize,
    pub(super) target: String,
    pub(super) link: Link,
    pub(super) name: String,
    /// The body, from the left and the top of its row.
    pub(super) body: Bounds<Pixels>,
}

impl Object {
    /// Where the body of an embedded note is, in the box at `bounds`.
    fn site(&self, bounds: Bounds<Pixels>) -> Option<Site> {
        let Kind::Note { target, link, name, line_height, .. } = &self.kind else { return None };
        let band = if name.is_empty() { px(0.) } else { *line_height };
        let origin = point(bounds.left() + NOTE_PAD, bounds.top() + NOTE_PAD + band);
        let body = Bounds::new(
            origin,
            size(
                (bounds.size.width - NOTE_PAD * 2.).max(px(1.)),
                (bounds.size.height - NOTE_PAD * 2. - band).max(px(1.)),
            ),
        );
        Some(Site { at: self.range.start, target: target.clone(), link: link.clone(), name: name.clone(), body })
    }
}

/// Every embedded note of a grid with its body, from the top left of the table.
pub(super) fn sites(grid: &Grid) -> Vec<Site> {
    let mut sites = Vec::new();
    for row in 0..grid.rows.len() {
        for column in 0..grid.widths.len() {
            let Some(cell) = grid.cell(row, column) else { continue };
            for (at, object) in &cell.objects {
                let Some(mut bounds) = place(grid, row, column, *at, object) else { continue };
                bounds.origin.y += grid.row_top(row);
                sites.extend(object.site(bounds));
            }
        }
    }
    sites
}
