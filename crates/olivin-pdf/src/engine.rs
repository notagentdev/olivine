//! Read-only PDF engine. All geometry uses the renderer's crop and rotation transform.

use std::collections::{BTreeMap, HashMap, HashSet};

use hayro::hayro_interpret::{
    self as interpret, TransformExt, font,
    hayro_cmap::{BfString, WritingMode},
};
use hayro::hayro_syntax::{LoadPdfError, Pdf, page::Rotation};
use hayro::kurbo::{Affine, BezPath, Rect, Shape};
use hayro::vello_cpu::peniko::{ImageAlphaType, color::palette::css::WHITE};
use lopdf::{Dictionary, LoadOptions, Object, ObjectId, decode_text_string};

use crate::{Annotation, Destination, Glyph, LabelRange, LinkTarget, OutlineItem, PageInfo, PageLink, PdfRect};

#[derive(Debug, PartialEq, Eq)]
pub enum OpenError {
    Encrypted,
    Damaged(String),
}

#[derive(Debug)]
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// The annotations written inside a page, which have no object number of their own: the number each is named by,
/// its page and its place in `Annots`. They count down from the top, where no object of a file is.
pub fn inline_annotations(doc: &lopdf::Document, pages: &[ObjectId]) -> Vec<(u32, ObjectId, usize)> {
    let mut out = Vec::new();
    for &page in pages {
        let annots = doc.get_dictionary(page).and_then(|p| p.get_deref(b"Annots", doc)).and_then(Object::as_array);
        for (index, item) in annots.map(Vec::as_slice).unwrap_or_default().iter().enumerate() {
            if item.as_dict().is_ok() {
                let id = u32::MAX - u32::try_from(out.len()).unwrap_or_default();
                out.push((id, page, index));
            }
        }
    }
    out
}

/// The number after the last `key` of a file: where its last table, or the stream of a hybrid file, begins.
pub fn last_number(bytes: &[u8], key: &str) -> Option<i64> {
    let at = bytes.windows(key.len()).rposition(|window| window == key.as_bytes())?;
    let digits: Vec<u8> = bytes
        .get(at + key.len()..)?
        .iter()
        .copied()
        .skip_while(u8::is_ascii_whitespace)
        .take_while(u8::is_ascii_digit)
        .collect();
    std::str::from_utf8(&digits).ok()?.parse().ok()
}

/// The objects of a file. `lopdf` reads the `XRefStm` of a hybrid file (ISO 32000-1, 7.5.8.4) only when its trailer
/// has a `Prev`; without one, an empty section that has one is put behind the bytes that are parsed.
pub fn load(bytes: &[u8], password: &str) -> lopdf::Result<lopdf::Document> {
    let doc = lopdf::Document::load_mem_with_options(bytes, LoadOptions::with_password(password))?;
    if !doc.trailer.has(b"XRefStm") {
        return Ok(doc);
    }
    let word = b"trailer";
    let trailer = bytes.windows(word.len()).rposition(|window| window == word).and_then(|at| {
        let rest = bytes.get(at + word.len()..)?;
        let open = rest.windows(2).position(|window| window == b"<<")?;
        let end = rest.windows(9).position(|window| window == b"startxref")?;
        rest.get(open + 2..end)
    });
    let (Some(trailer), Some(start)) = (trailer, last_number(bytes, "startxref")) else { return Ok(doc) };
    let header = bytes.windows(5).position(|window| window == b"%PDF-").unwrap_or(0);
    let mut longer = bytes.to_vec();
    longer.extend_from_slice(b"\n");
    let at = longer.len() - header;
    longer.extend_from_slice(format!("xref\n0 1\n0000000000 65535 f \ntrailer\n<< /Prev {start} ").as_bytes());
    longer.extend_from_slice(trailer);
    longer.extend_from_slice(format!("startxref\n{at}\n%%EOF\n").as_bytes());
    lopdf::Document::load_mem_with_options(&longer, LoadOptions::with_password(password))
}

/// Whether the look of an annotation can be drawn anew in another colour: markup over text, and the shapes without
/// a border or line ends of a special form.
pub fn recolorable(doc: &lopdf::Document, mark: &Dictionary) -> bool {
    let plain_ends = || {
        mark.get_deref(b"LE", doc).map_or(true, |ends| {
            let none = |end: &Object| end.as_name().is_ok_and(|name| name == b"None");
            ends.as_array().is_ok_and(|ends| ends.iter().all(none))
        })
    };
    let has = |key| mark.has(key);
    match mark.get(b"Subtype").and_then(Object::as_name) {
        Ok(b"Highlight" | b"Underline" | b"StrikeOut" | b"Squiggly") => true,
        Ok(b"Square" | b"Circle") => !has(b"BE"),
        Ok(b"Ink") => has(b"InkList"),
        Ok(b"Line") => has(b"L") && plain_ends(),
        Ok(b"Polygon") => has(b"Vertices") && !has(b"BE"),
        Ok(b"PolyLine") => has(b"Vertices") && plain_ends(),
        _ => false,
    }
}

pub struct Document {
    pdf: Pdf,
    objects: lopdf::Document,
    pages: Vec<ObjectId>,
    indices: HashMap<ObjectId, usize>,
    labels: BTreeMap<usize, Label>,
    names: HashMap<String, Destination>,
    inline: HashMap<(ObjectId, usize), u32>,
}

impl Document {
    pub fn open(bytes: Vec<u8>, password: Option<&str>) -> Result<Self, OpenError> {
        let password = password.unwrap_or_default();
        let pdf = Pdf::new_with_password(bytes, password).map_err(|error| match error {
            LoadPdfError::Decryption(_) => OpenError::Encrypted,
            LoadPdfError::Invalid => OpenError::Damaged(error.to_string()),
        })?;
        let objects = load(pdf.data().as_ref(), password).map_err(|error| OpenError::Damaged(error.to_string()))?;
        let pages: Vec<_> = objects.page_iter().collect();
        if pages.is_empty() || pages.len() != pdf.pages().len() {
            return Err(OpenError::Damaged("Invalid PDF page tree".into()));
        }
        let indices = pages.iter().enumerate().map(|(i, id)| (*id, i)).collect();
        let inline = inline_annotations(&objects, &pages).into_iter().map(|(id, page, at)| ((page, at), id)).collect();
        let labels = BTreeMap::new();
        let mut doc = Self { pdf, objects, pages, indices, labels, names: HashMap::new(), inline };
        let catalog = doc.objects.catalog().map_err(|error| OpenError::Damaged(error.to_string()))?;
        if let Some(root) = doc.dict(catalog, b"PageLabels") {
            doc.labels = doc
                .tree(root, b"Nums")
                .filter_map(|(key, value)| {
                    let index = usize::try_from(key.as_i64().ok()?).ok()?;
                    Some((index, Label::new(value.as_dict().ok()?)))
                })
                .collect();
        }
        if let Some(root) = doc.dict(catalog, b"Names").and_then(|d| doc.dict(d, b"Dests")) {
            doc.names = doc
                .tree(root, b"Names")
                .filter_map(|(key, value)| Some((decode_text_string(key).ok()?, doc.destination(value)?)))
                .collect();
        }
        if let Ok(legacy) = catalog.get_deref(b"Dests", &doc.objects).and_then(Object::as_dict) {
            for (key, value) in legacy.iter() {
                if let Some(dest) = doc.destination(value) {
                    doc.names.entry(String::from_utf8_lossy(key).into_owned()).or_insert(dest);
                }
            }
        }
        Ok(doc)
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    pub fn page(&self, i: usize) -> Option<PageInfo> {
        let page = self.pdf.pages().get(i)?;
        let (width, height) = page.render_dimensions();
        let rotation = match page.rotation() {
            Rotation::None => 0,
            Rotation::Horizontal => 90,
            Rotation::Flipped => 180,
            Rotation::FlippedHorizontal => 270,
        };
        let label = self.labels.range(..=i).next_back().map(|(start, label)| label.format(i - start));
        Some(PageInfo { width, height, rotation, label })
    }

    pub fn page_space(&self, i: usize) -> Option<PageSpace> {
        Some(PageSpace(self.pdf.pages().get(i)?.initial_transform(false).to_kurbo()))
    }

    pub fn render(&self, i: usize, scale: f32) -> Result<Rgba, String> {
        let page = self.pdf.pages().get(i).ok_or("No such PDF page")?;
        let (w, h) = page.render_dimensions();
        // Hayro uses a u16 surface and truncates fractional dimensions.
        let width = (w * scale) as u32;
        let height = (h * scale) as u32;
        if width == 0 || height == 0 || width.max(height) > u16::MAX.into() || width * height > 64_000_000 {
            return Err("Invalid or oversized PDF page surface".into());
        }
        let image = hayro::render(
            page,
            &hayro::RenderCache::new(),
            &Default::default(),
            &Default::default(),
            &hayro::PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE },
        );
        Ok(Rgba { width, height, pixels: image.take_rgba8(ImageAlphaType::Alpha) })
    }

    pub fn thumbnail(&self, i: usize, max_side: u32) -> Result<Rgba, String> {
        let page = self.page(i).ok_or("No such PDF page")?;
        self.render(i, max_side as f32 / page.width.max(page.height))
    }

    pub fn glyphs(&self, i: usize) -> Vec<Glyph> {
        let Some(page) = self.pdf.pages().get(i) else { return Vec::new() };
        let (w, h) = page.render_dimensions();
        let bounds = Rect::new(0., 0., w.into(), h.into());
        let mut context = interpret::Context::new(
            page.initial_transform(false).to_kurbo(),
            bounds,
            &interpret::InterpreterCache::new(),
            page.xref(),
            Default::default(),
        );
        let mut device = TextDevice { bounds, glyphs: Vec::new() };
        interpret::interpret_page(page, &mut context, &mut device);
        device.glyphs
    }

    fn dict<'a>(&'a self, parent: &'a Dictionary, key: &[u8]) -> Option<&'a Dictionary> {
        parent.get_deref(key, &self.objects).ok()?.as_dict().ok()
    }

    // Number trees and name trees share the same structure. Ignore cycles in malformed trees.
    fn tree<'a>(&'a self, root: &'a Dictionary, key: &'static [u8]) -> impl Iterator<Item = (&'a Object, &'a Object)> {
        let mut pending = vec![root];
        let mut seen = HashSet::new();
        std::iter::from_fn(move || {
            let node = pending.pop()?;
            if let Ok(kids) = node.get_deref(b"Kids", &self.objects).and_then(Object::as_array) {
                for kid in kids {
                    if let Ok((_, Object::Dictionary(child))) = self.objects.dereference(kid)
                        && seen.insert(std::ptr::from_ref(child))
                    {
                        pending.push(child);
                    }
                }
            }
            Some(node)
        })
        .filter_map(move |node| node.get_deref(key, &self.objects).ok()?.as_array().ok())
        .flat_map(|items| items.as_chunks::<2>().0)
        .filter_map(|[key, value]| Some((key, self.objects.dereference(value).ok()?.1)))
    }

    pub fn named(&self, name: &str) -> Option<Destination> {
        self.names.get(name).cloned()
    }

    fn destination(&self, value: &Object) -> Option<Destination> {
        let (_, value) = self.objects.dereference(value).ok()?;
        let value = match value {
            Object::Dictionary(dict) => dict.get_deref(b"D", &self.objects).ok()?,
            _ => value,
        };
        let [page, mode, args @ ..] = value.as_array().ok()?.as_slice() else { return None };
        let page = match page {
            Object::Reference(id) => *self.indices.get(id)?,
            _ => usize::try_from(page.as_i64().ok()?).ok()?,
        };
        let transform = self.pdf.pages().get(page)?.initial_transform(false).to_kurbo();
        let num = |i: usize| args.get(i)?.as_float().ok();
        let (x, y, zoom) = match mode.as_name().ok()? {
            b"XYZ" => (num(0), num(1), num(2).filter(|z| *z > 0.)),
            b"FitH" | b"FitBH" => (None, num(0), None),
            b"FitV" | b"FitBV" => (num(0), None, None),
            b"FitR" => {
                let rect = transform.transform_rect_bbox(Rect::new(
                    num(0)?.into(),
                    num(1)?.into(),
                    num(2)?.into(),
                    num(3)?.into(),
                ));
                return Some(Destination { page, left: Some(rect.x0 as f32), top: Some(rect.y1 as f32), zoom: None });
            }
            b"Fit" | b"FitB" => (None, None, None),
            _ => return None,
        };
        // A quarter turn exchanges the specified and unspecified axes of a destination.
        let [a, b, c, d, e, f] = transform.as_coeffs();
        let axis = |u: f64, v: f64, offset: f64| {
            if u != 0. {
                x.map(|x| (u * f64::from(x) + offset) as f32)
            } else {
                y.map(|y| (v * f64::from(y) + offset) as f32)
            }
        };
        Some(Destination { page, left: axis(a, c, e), top: axis(b, d, f), zoom })
    }

    fn target(&self, dict: &Dictionary) -> Option<LinkTarget> {
        let dest = if let Ok(value) = dict.get_deref(b"Dest", &self.objects) {
            value
        } else {
            let action = self.dict(dict, b"A")?;
            match action.get(b"S").ok()?.as_name().ok()? {
                b"GoTo" => action.get_deref(b"D", &self.objects).ok()?,
                b"URI" => {
                    let uri = decode_text_string(action.get_deref(b"URI", &self.objects).ok()?).ok()?;
                    let allowed = uri.split_once(':').is_some_and(|(scheme, _)| {
                        ["http", "https", "mailto"].iter().any(|s| scheme.eq_ignore_ascii_case(s))
                    });
                    return Some(if allowed && !uri.contains(char::is_control) {
                        LinkTarget::Uri(uri)
                    } else {
                        LinkTarget::Unsupported(uri)
                    });
                }
                kind @ (b"GoToR" | b"Launch") => {
                    let path = action.get_deref(b"F", &self.objects).ok().and_then(|file| self.file_name(file));
                    let Some(path) = path else {
                        return Some(LinkTarget::Unsupported(String::from_utf8_lossy(kind).into_owned()));
                    };
                    let place = action
                        .get_deref(b"D", &self.objects)
                        .and_then(Object::as_array)
                        .ok()
                        .filter(|_| kind == b"GoToR");
                    let page = place.and_then(|d| usize::try_from(d.first()?.as_i64().ok()?).ok());
                    let at = place.and_then(|d| {
                        let [_, mode, x, y, ..] = d.as_slice() else { return None };
                        if mode.as_name().ok()? != b"XYZ" {
                            return None;
                        }
                        let (x, y) = (x.as_float().ok()?, y.as_float().ok()?);
                        (x.is_finite() && y.is_finite()).then_some((x, y))
                    });
                    return Some(LinkTarget::File { path, page, at });
                }
                name => return Some(LinkTarget::Unsupported(String::from_utf8_lossy(name).into_owned())),
            }
        };
        let name = match dest {
            Object::Name(name) => String::from_utf8_lossy(name).into_owned(),
            Object::String(..) => decode_text_string(dest).ok()?,
            _ => return self.destination(dest).map(LinkTarget::Internal),
        };
        Some(self.named(&name).map(LinkTarget::Internal).unwrap_or(LinkTarget::Named(name)))
    }

    // A file specification: a string, or a dictionary with `/UF` or `/F` (ISO 32000-1, 7.11).
    fn file_name(&self, file: &Object) -> Option<String> {
        let name = match file {
            Object::Dictionary(dict) => {
                dict.get_deref(b"UF", &self.objects).or_else(|_| dict.get_deref(b"F", &self.objects)).ok()?
            }
            _ => file,
        };
        decode_text_string(name).ok().filter(|name| !name.is_empty())
    }

    /// The page label ranges of the file, in page order.
    pub fn label_ranges(&self) -> Vec<LabelRange> {
        self.labels
            .iter()
            .map(|(&start, label)| LabelRange {
                start,
                style: label.style.map(char::from),
                prefix: label.prefix.clone(),
                first: label.start,
            })
            .collect()
    }

    /// Whether the file is signed, however much of it the signature covers: a change would break it.
    pub fn signed(&self) -> bool {
        fn signature(object: &Object) -> bool {
            match object {
                Object::Array(items) => items.iter().any(signature),
                Object::Dictionary(dict) => {
                    dict.get(b"ByteRange").and_then(Object::as_array).is_ok_and(|range| range.len() >= 4)
                        || dict.iter().any(|(_, value)| signature(value))
                }
                _ => false,
            }
        }
        self.objects.objects.values().any(signature)
    }

    pub fn outline(&self) -> Vec<OutlineItem> {
        let Some(root) = self.objects.catalog().ok().and_then(|c| self.dict(c, b"Outlines")) else { return Vec::new() };
        self.children(root, &mut HashSet::new(), 0)
    }

    fn children(&self, parent: &Dictionary, seen: &mut HashSet<ObjectId>, depth: usize) -> Vec<OutlineItem> {
        let mut items = Vec::new();
        let mut next = parent.get(b"First");
        while let Ok(id) = next.and_then(Object::as_reference) {
            if depth >= 64 || !seen.insert(id) {
                break;
            }
            let Ok(item) = self.objects.get_dictionary(id) else { break };
            items.push(OutlineItem {
                title: item.get_deref(b"Title", &self.objects).and_then(decode_text_string).unwrap_or_default(),
                target: self.target(item),
                children: self.children(item, seen, depth + 1),
            });
            next = item.get(b"Next");
        }
        items
    }

    fn marks(&self, i: usize) -> impl Iterator<Item = (u32, &Dictionary, &[u8], PdfRect, Affine)> {
        self.pages
            .get(i)
            .and_then(|id| self.objects.get_dictionary(*id).ok())
            .and_then(|page| page.get_deref(b"Annots", &self.objects).ok()?.as_array().ok())
            .into_iter()
            .flatten()
            .enumerate()
            .filter_map(move |(at, object)| {
                let (id, object) = self.objects.dereference(object).ok()?;
                let mark = object.as_dict().ok()?;
                let kind = mark.get(b"Subtype").ok()?.as_name().ok()?;
                let transform = self.pdf.pages().get(i)?.initial_transform(false).to_kurbo();
                let rect = bounds(mark.get_deref(b"Rect", &self.objects).ok()?.as_array().ok()?, transform)?;
                let inline = || self.inline.get(&(*self.pages.get(i)?, at)).copied();
                Some((id.map(|id| id.0).or_else(inline)?, mark, kind, rect, transform))
            })
    }

    pub fn links(&self, i: usize) -> Vec<PageLink> {
        self.marks(i)
            .filter(|(_, _, kind, _, _)| *kind == b"Link")
            .filter_map(|(id, mark, _, rect, _)| Some(PageLink { id, rect, target: self.target(mark)? }))
            .collect()
    }

    pub fn annotations(&self, i: usize) -> Vec<Annotation> {
        self.marks(i)
            .filter(|(_, _, kind, _, _)| *kind != b"Link")
            .map(|(id, mark, kind, rect, transform)| {
                let quads = mark
                    .get_deref(b"QuadPoints", &self.objects)
                    .and_then(Object::as_array)
                    .into_iter()
                    .flat_map(|points| points.chunks_exact(8))
                    .filter_map(|quad| bounds(quad, transform))
                    .collect();
                let color = mark.get_deref(b"C", &self.objects).ok().and_then(color);
                let contents = mark.get_deref(b"Contents", &self.objects).and_then(decode_text_string).ok();
                let author = mark.get_deref(b"T", &self.objects).and_then(decode_text_string).ok();
                Annotation {
                    id,
                    kind: String::from_utf8_lossy(kind).into_owned(),
                    rect,
                    quads,
                    contents,
                    author,
                    color,
                    recolor: recolorable(&self.objects, mark),
                }
            })
            .collect()
    }
}

/// The same crop and rotation used to display annotation /Rect values.
#[derive(Clone, Copy)]
pub struct PageSpace(Affine);

impl PageSpace {
    pub fn display(self, [x0, y0, x1, y1]: [f32; 4]) -> PdfRect {
        self.0.transform_rect_bbox(Rect::from_points((x0, y0), (x1, y1))).into()
    }

    pub fn pdf(self, r: PdfRect) -> [f32; 4] {
        let rect: PdfRect = self.0.inverse().transform_rect_bbox(Rect::from_points((r.x0, r.y0), (r.x1, r.y1))).into();
        [rect.x0, rect.y0, rect.x1, rect.y1].map(f32::round)
    }

    /// A point as shown to the same point in the coordinates of the file, not rounded.
    pub fn to_pdf(self, x: f32, y: f32) -> (f32, f32) {
        let point = self.0.inverse() * hayro::kurbo::Point::new(x.into(), y.into());
        (point.x as f32, point.y as f32)
    }
}

fn bounds(points: &[Object], transform: Affine) -> Option<PdfRect> {
    let [[x0, y0], [x1, y1], rest @ ..] = points.as_chunks::<2>().0 else { return None };
    let mut rect =
        Rect::from_points((x0.as_float().ok()?, y0.as_float().ok()?), (x1.as_float().ok()?, y1.as_float().ok()?));
    for [x, y] in rest {
        rect = rect.union_pt((x.as_float().ok()?, y.as_float().ok()?));
    }
    rect.is_finite().then(|| transform.transform_rect_bbox(rect).into())
}

impl From<Rect> for PdfRect {
    fn from(rect: Rect) -> Self {
        Self { x0: rect.x0 as f32, y0: rect.y0 as f32, x1: rect.x1 as f32, y1: rect.y1 as f32 }
    }
}

fn color(value: &Object) -> Option<[f32; 3]> {
    let component = |obj: &Object| obj.as_float().ok().map(|n| n.clamp(0., 1.));
    match value.as_array().ok()?.as_slice() {
        [gray] => Some([component(gray)?; 3]),
        [r, g, b] => Some([component(r)?, component(g)?, component(b)?]),
        [c, m, y, k] => {
            let white = 1. - component(k)?;
            Some([component(c)?, component(m)?, component(y)?].map(|v| white * (1. - v)))
        }
        _ => None,
    }
}

struct Label {
    prefix: String,
    start: usize,
    style: Option<u8>,
}

impl Label {
    fn new(dict: &Dictionary) -> Self {
        Self {
            prefix: dict.get(b"P").and_then(decode_text_string).unwrap_or_default(),
            start: usize::try_from(dict.get(b"St").and_then(Object::as_i64).unwrap_or(1)).unwrap_or(1).max(1),
            style: dict.get(b"S").ok().and_then(|s| s.as_name().ok()?.first().copied()),
        }
    }

    fn format(&self, offset: usize) -> String {
        let mut n = self.start.saturating_add(offset);
        let mut label = self.prefix.clone();
        // Bound expansion of hostile start numbers in alphabetic and Roman labels.
        let suffix = match self.style {
            None => return label,
            Some(b'A' | b'a') if n <= 26 * 1024 => {
                char::from(b'A' + ((n - 1) % 26) as u8).to_string().repeat(n.div_ceil(26))
            }
            Some(b'R' | b'r') if n <= 3999 => {
                let mut roman = String::new();
                for (value, digits) in [
                    (1000, "M"),
                    (900, "CM"),
                    (500, "D"),
                    (400, "CD"),
                    (100, "C"),
                    (90, "XC"),
                    (50, "L"),
                    (40, "XL"),
                    (10, "X"),
                    (9, "IX"),
                    (5, "V"),
                    (4, "IV"),
                    (1, "I"),
                ] {
                    while n >= value {
                        roman.push_str(digits);
                        n -= value;
                    }
                }
                roman
            }
            _ => n.to_string(),
        };
        if matches!(self.style, Some(b'a' | b'r')) {
            label.push_str(&suffix.to_ascii_lowercase());
        } else {
            label.push_str(&suffix);
        }
        label
    }
}

struct TextDevice {
    bounds: Rect,
    glyphs: Vec<Glyph>,
}

impl interpret::Device<'_> for TextDevice {
    fn draw_glyph_run(
        &mut self,
        run: &font::GlyphRun<'_, '_>,
        props: interpret::DrawProps<'_>,
        mode: &interpret::DrawMode,
    ) {
        let start = self.glyphs.len();
        for glyph in run.glyphs() {
            let transform = props.transform * glyph.transform();
            let (ink, advance) = match &**glyph {
                font::Glyph::Outline(g) => (g.outline().bounding_box(), g.advance_width()),
                font::Glyph::Type3(g) => (Rect::ZERO, g.advance_width()),
            };
            // Hayro normalizes to 1000 units per em. Spaces and Type 3 glyphs need an advance box.
            let local = if ink.area() > 0. { ink } else { Rect::new(0., -200., advance.unwrap_or(500.).into(), 800.) };
            let rect = transform.transform_rect_bbox(local).intersect(self.bounds);
            if !rect.is_finite() || rect.area() <= 0. {
                continue;
            }
            let text = match glyph.as_unicode() {
                Some(BfString::Char(ch)) => ch.to_string(),
                Some(BfString::String(s)) => s,
                None => String::new(),
            };
            let [_, _, c, d, _, _] = transform.as_coeffs();
            self.glyphs.push(Glyph {
                text,
                rect: rect.into(),
                size: (1000. * c.hypot(d)) as f32,
                vertical: run.writing_mode() == WritingMode::Vertical,
            });
        }
        // Fill-and-stroke emits the same glyph run twice.
        let len = self.glyphs.len() - start;
        if matches!(mode, interpret::DrawMode::Stroke(_))
            && len <= start
            && self.glyphs.get(start - len..start) == self.glyphs.get(start..)
        {
            self.glyphs.truncate(start);
        }
    }
    fn draw_path(&mut self, _: &BezPath, _: interpret::DrawProps<'_>, _: &interpret::DrawMode) {}
    fn push_clip_path(&mut self, _: &interpret::ClipPath) {}
    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<interpret::SoftMask<'_>>,
        _: interpret::BlendMode,
        _: bool,
        _: bool,
    ) {
    }
    fn draw_image(&mut self, _: interpret::Image<'_, '_>, _: interpret::ImageDrawProps<'_>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}
