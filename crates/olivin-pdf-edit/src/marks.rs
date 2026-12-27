//! W1 and W2: highlights, underlines, their colour and comment, and links (ISO 32000-1, 12.5.6.5, 12.5.6.10).

use std::fmt::Write;

use lopdf::{Dictionary, Object, ObjectId, Permissions, Stream, dictionary, text_string};
use olivin_pdf::engine::{inline_annotations, recolorable};
use olivin_pdf::{Destination, PdfRect};

use crate::{Error, Markup, Pdf, Result, Target};

type Quad = [(f32, f32); 4];

impl Pdf {
    /// Adds a highlight or an underline over `quads` (one rectangle per line of a selection). Gives its id.
    pub fn add_markup(
        &mut self,
        page: usize,
        kind: Markup,
        quads: &[PdfRect],
        color: [f32; 3],
        contents: Option<&str>,
    ) -> Result<u32> {
        self.allow(Permissions::ANNOTABLE)?;
        let page_id = self.page_id(page)?;
        let space = self.space(page)?;
        // QuadPoints go top left, top right, bottom left, bottom right, as the text runs on the page as shown.
        let quads: Vec<Quad> = quads
            .iter()
            .map(|r| {
                [space.to_pdf(r.x0, r.y1), space.to_pdf(r.x1, r.y1), space.to_pdf(r.x0, r.y0), space.to_pdf(r.x1, r.y0)]
            })
            .collect();
        let rect = bounds(&quads).ok_or_else(|| Error::Invalid("nothing is selected".into()))?;
        let subtype = match kind {
            Markup::Highlight => "Highlight",
            Markup::Underline => "Underline",
        };
        let line = match kind {
            Markup::Highlight => Line::Highlight,
            Markup::Underline => Line::Under(0.07),
        };
        let appearance = self.add(appearance(line, &quads, rect, color));
        let mut annot = dictionary! {
            "Type" => "Annot",
            "Subtype" => subtype,
            "Rect" => numbers(&rect),
            "QuadPoints" => numbers(&quads.iter().flatten().flat_map(|&(x, y)| [x, y]).collect::<Vec<_>>()),
            "C" => numbers(&color),
            "F" => 4,
            "P" => page_id,
            "AP" => dictionary! { "N" => appearance },
        };
        if let Some(text) = contents.filter(|text| !text.is_empty()) {
            annot.set("Contents", text_string(text));
        }
        let id = self.add(annot);
        self.annots_mut(page_id)?.push(id.into());
        Ok(id.0)
    }

    /// Sets the colour of an annotation; where its look can be written again, it gets a new appearance in it.
    pub fn set_color(&mut self, annotation: u32, color: [f32; 3]) -> Result<()> {
        self.allow(Permissions::ANNOTABLE)?;
        let (_, id) = self.find(annotation)?;
        let dict = self.doc.get_dictionary(id)?;
        let look = if recolorable(&self.doc, dict) { look(&self.doc, dict, color) } else { None };
        let appearance = look.map(|look| self.add(look));
        let dict = self.dict_mut(id)?;
        dict.set("C", numbers(&color));
        if let Some(appearance) = appearance {
            dict.set("AP", dictionary! { "N" => appearance });
        }
        Ok(())
    }

    /// Sets the comment of an annotation; an empty text removes it.
    pub fn set_contents(&mut self, annotation: u32, contents: &str) -> Result<()> {
        self.allow(Permissions::ANNOTABLE)?;
        let (_, id) = self.find(annotation)?;
        let dict = self.dict_mut(id)?;
        // Rich text would be shown instead of the new words.
        dict.remove(b"RC");
        if contents.is_empty() {
            dict.remove(b"Contents");
        } else {
            dict.set("Contents", text_string(contents));
        }
        Ok(())
    }

    /// Takes an annotation or a link, and its pop-up, off its page.
    pub fn delete_annotation(&mut self, annotation: u32) -> Result<()> {
        self.allow(Permissions::ANNOTABLE)?;
        let (page, id) = self.find(annotation)?;
        let popup = self.doc.get_dictionary(id)?.get(b"Popup").and_then(Object::as_reference).ok();
        self.annots_mut(page)?
            .retain(|item| item.as_reference().map_or(true, |item| item != id && Some(item) != popup));
        Ok(())
    }

    /// Adds a link over `rects` (one per line of a selection). Gives its id.
    pub fn add_link(&mut self, page: usize, rects: &[PdfRect], target: &Target) -> Result<u32> {
        self.allow(Permissions::ANNOTABLE)?;
        let page_id = self.page_id(page)?;
        let space = self.space(page)?;
        let quads: Vec<Quad> = rects
            .iter()
            .map(|r| {
                [space.to_pdf(r.x0, r.y1), space.to_pdf(r.x1, r.y1), space.to_pdf(r.x0, r.y0), space.to_pdf(r.x1, r.y0)]
            })
            .collect();
        let rect = bounds(&quads).ok_or_else(|| Error::Invalid("nothing is selected".into()))?;
        let mut link = dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Rect" => numbers(&rect),
            "Border" => vec![0.into(), 0.into(), 0.into()],
            "F" => 4,
            "P" => page_id,
        };
        if quads.len() > 1 {
            link.set("QuadPoints", numbers(&quads.iter().flatten().flat_map(|&(x, y)| [x, y]).collect::<Vec<_>>()));
        }
        self.write_target(&mut link, target)?;
        let id = self.add(link);
        self.annots_mut(page_id)?.push(id.into());
        Ok(id.0)
    }

    /// Changes where a link goes.
    pub fn set_link_target(&mut self, link: u32, target: &Target) -> Result<()> {
        self.allow(Permissions::ANNOTABLE)?;
        let (_, id) = self.find(link)?;
        let mut dict = self.doc.get_dictionary(id)?.clone();
        if !dict.get(b"Subtype").and_then(Object::as_name).is_ok_and(|name| name == b"Link") {
            return Err(Error::Invalid("this annotation is not a link".into()));
        }
        self.write_target(&mut dict, target)?;
        *self.dict_mut(id)? = dict;
        Ok(())
    }

    fn write_target(&self, dict: &mut Dictionary, target: &Target) -> Result<()> {
        dict.remove(b"Dest");
        dict.remove(b"A");
        match target {
            Target::Page(destination) => dict.set("Dest", self.destination(destination)?),
            Target::File { path, page, at } => {
                let file = dictionary! { "Type" => "Filespec", "F" => text_string(path), "UF" => text_string(path) };
                let pdf = page.is_some() || path.to_ascii_lowercase().ends_with(".pdf");
                let action = if pdf {
                    let page = i64::try_from(page.unwrap_or_default()).unwrap_or_default();
                    let place = match at {
                        Some((x, y)) => {
                            vec![page.into(), "XYZ".into(), Object::Real(*x), Object::Real(*y), Object::Null]
                        }
                        None => vec![page.into(), "Fit".into()],
                    };
                    dictionary! { "S" => "GoToR", "F" => file, "D" => place }
                } else {
                    dictionary! { "S" => "Launch", "F" => file }
                };
                dict.set("A", action);
            }
            Target::Uri(uri) => {
                dict.set("A", dictionary! { "S" => "URI", "URI" => Object::string_literal(uri.as_str()) })
            }
        }
        Ok(())
    }

    /// An explicit destination: `[page /XYZ left top null]`, or `[page /Fit]` without a place.
    pub(crate) fn destination(&self, destination: &Destination) -> Result<Object> {
        let page = self.page_id(destination.page)?;
        if destination.left.is_none() && destination.top.is_none() {
            return Ok(vec![page.into(), "Fit".into()].into());
        }
        let space = self.space(destination.page)?;
        let (x, y) = space.to_pdf(destination.left.unwrap_or_default(), destination.top.unwrap_or_default());
        let zoom = destination.zoom.map_or(Object::Null, Object::Real);
        Ok(vec![page.into(), "XYZ".into(), Object::Real(x), Object::Real(y), zoom].into())
    }

    /// The page and the object of an annotation by its number.
    fn find(&mut self, annotation: u32) -> Result<(ObjectId, ObjectId)> {
        // One written inside the page gets an object of its own, to be changed or taken off like the others.
        if let Some((_, page, index)) =
            inline_annotations(&self.doc, &self.original).into_iter().find(|&(id, _, _)| id == annotation)
        {
            let Some(dict) = self.annots_mut(page)?.get(index).cloned() else {
                return Err(Error::Invalid(format!("the PDF has no annotation {annotation}")));
            };
            let id = self.add(dict);
            if let Some(item) = self.annots_mut(page)?.get_mut(index) {
                *item = id.into();
            }
            return Ok((page, id));
        }
        self.original
            .iter()
            .find_map(|&page| {
                let annots =
                    self.doc.get_dictionary(page).ok()?.get_deref(b"Annots", &self.doc).ok()?.as_array().ok()?;
                let id = annots.iter().filter_map(|item| item.as_reference().ok()).find(|id| id.0 == annotation)?;
                Some((page, id))
            })
            .ok_or_else(|| Error::Invalid(format!("the PDF has no annotation {annotation}")))
    }

    /// The `Annots` array of a page, which goes into the update with its holder.
    fn annots_mut(&mut self, page: ObjectId) -> Result<&mut Vec<Object>> {
        let holder = match self.doc.get_dictionary(page)?.get(b"Annots") {
            Ok(Object::Reference(id)) => *id,
            _ => page,
        };
        self.touched.insert(holder);
        if holder != page {
            return Ok(self.doc.get_object_mut(holder)?.as_array_mut()?);
        }
        let dict = self.doc.get_dictionary_mut(page)?;
        if !dict.get(b"Annots").is_ok_and(|annots| annots.as_array().is_ok()) {
            dict.set("Annots", Vec::<Object>::new());
        }
        Ok(dict.get_mut(b"Annots")?.as_array_mut()?)
    }
}

fn numbers(values: &[f32]) -> Object {
    values.iter().map(|&n| Object::Real(n)).collect::<Vec<_>>().into()
}

fn bounds(quads: &[Quad]) -> Option<[f32; 4]> {
    let mut points = quads.iter().flatten();
    let &(x, y) = points.next()?;
    Some(points.fold([x, y, x, y], |[x0, y0, x1, y1], &(x, y)| [x0.min(x), y0.min(y), x1.max(x), y1.max(y)]))
}

/// What is drawn for markup over text.
#[derive(Clone, Copy)]
enum Line {
    Highlight,
    /// A line this far up each quad.
    Under(f32),
    Squiggle,
}

/// The normal appearance: the quads filled with the colour multiplied onto the page, or a line under each of them.
fn appearance(kind: Line, quads: &[Quad], rect: [f32; 4], [r, g, b]: [f32; 3]) -> Stream {
    let mut content = String::new();
    match kind {
        Line::Highlight => {
            let _ = writeln!(content, "/G0 gs {r:.3} {g:.3} {b:.3} rg");
            for [tl, tr, bl, br] in quads {
                let _ = writeln!(
                    content,
                    "{:.2} {:.2} m {:.2} {:.2} l {:.2} {:.2} l {:.2} {:.2} l h f",
                    tl.0, tl.1, tr.0, tr.1, br.0, br.1, bl.0, bl.1
                );
            }
        }
        Line::Under(up) => {
            let _ = writeln!(content, "{r:.3} {g:.3} {b:.3} RG");
            for [tl, tr, bl, br] in quads {
                let height = (tl.0 - bl.0).hypot(tl.1 - bl.1);
                let lift =
                    |low: (f32, f32), high: (f32, f32)| (low.0 + (high.0 - low.0) * up, low.1 + (high.1 - low.1) * up);
                let (from, to) = (lift(*bl, *tl), lift(*br, *tr));
                let _ = writeln!(
                    content,
                    "{:.2} w {:.2} {:.2} m {:.2} {:.2} l S",
                    (height / 14.).max(0.5),
                    from.0,
                    from.1,
                    to.0,
                    to.1
                );
            }
        }
        Line::Squiggle => {
            let _ = writeln!(content, "{r:.3} {g:.3} {b:.3} RG 0.8 w");
            for [tl, _, bl, br] in quads {
                let height = (tl.0 - bl.0).hypot(tl.1 - bl.1);
                let steps = ((br.0 - bl.0).hypot(br.1 - bl.1) / (height / 5.).max(1.)).ceil().max(1.);
                let _ = writeln!(content, "{:.2} {:.2} m", bl.0, bl.1);
                for step in 1..=steps as usize {
                    let along = step as f32 / steps;
                    let up = if step % 2 == 1 { 0.15 } else { 0. };
                    let x = bl.0 + (br.0 - bl.0) * along + (tl.0 - bl.0) * up;
                    let y = bl.1 + (br.1 - bl.1) * along + (tl.1 - bl.1) * up;
                    let _ = writeln!(content, "{x:.2} {y:.2} l");
                }
                content.push_str("S\n");
            }
        }
    }
    let dict = dictionary! {
        "Type" => "XObject",
        "Subtype" => "Form",
        "BBox" => numbers(&rect),
        "Resources" => dictionary! { "ExtGState" => dictionary! { "G0" => dictionary! { "Type" => "ExtGState", "BM" => "Multiply" } } },
    };
    Stream::new(dict, content.into_bytes())
}

/// The appearance of an annotation of another program in `color`.
fn look(doc: &lopdf::Document, dict: &Dictionary, color: [f32; 3]) -> Option<Stream> {
    let values = |object: &Object| -> Vec<f32> {
        let items = doc.dereference(object).and_then(|(_, o)| o.as_array()).map(Vec::as_slice).unwrap_or_default();
        items.iter().filter_map(|n| n.as_float().ok()).collect()
    };
    let get = |key: &[u8]| dict.get(key).map(&values).unwrap_or_default();
    let &[a, b, c, d] = get(b"Rect").as_slice() else { return None };
    let rect = [a.min(c), b.min(d), a.max(c), b.max(d)];
    let kind = dict.get(b"Subtype").and_then(Object::as_name).ok()?;
    if matches!(kind, b"Highlight" | b"Underline" | b"StrikeOut" | b"Squiggly") {
        let mut quads: Vec<Quad> = get(b"QuadPoints")
            .as_chunks::<8>()
            .0
            .iter()
            .map(|&[a, b, c, d, e, f, g, h]| [(a, b), (c, d), (e, f), (g, h)])
            .collect();
        if quads.is_empty() {
            let [x0, y0, x1, y1] = rect;
            quads.push([(x0, y1), (x1, y1), (x0, y0), (x1, y0)]);
        }
        let kind = match kind {
            b"Highlight" => Line::Highlight,
            b"Underline" => Line::Under(0.07),
            b"StrikeOut" => Line::Under(0.5),
            _ => Line::Squiggle,
        };
        let around = bounds(&quads)?;
        return Some(appearance(kind, &quads, around, color));
    }
    let style = dict.get_deref(b"BS", doc).and_then(Object::as_dict).ok();
    let border = dict.get(b"Border").map(&values).unwrap_or_default();
    let width = style.and_then(|s| s.get(b"W").and_then(Object::as_float).ok());
    let width = width.or_else(|| border.get(2).copied()).unwrap_or(1.);
    let [r, g, b] = color;
    let mut content = format!("{r:.3} {g:.3} {b:.3} RG {width:.2} w\n");
    if let Some(style) = style
        && style.get(b"S").and_then(Object::as_name).is_ok_and(|s| s == b"D")
    {
        let dash = style.get(b"D").map(&values).unwrap_or_else(|_| vec![3.]);
        let dash: Vec<_> = dash.iter().map(f32::to_string).collect();
        let _ = writeln!(content, "[{}] 0 d", dash.join(" "));
    }
    let path = |content: &mut String, points: &[f32]| {
        for (index, [x, y]) in points.as_chunks::<2>().0.iter().enumerate() {
            let _ = writeln!(content, "{x:.2} {y:.2} {}", if index == 0 { "m" } else { "l" });
        }
    };
    match kind {
        b"Square" | b"Circle" => {
            let inside = get(b"IC");
            let fill = match inside.as_slice() {
                [r, g, b] => {
                    let _ = writeln!(content, "{r:.3} {g:.3} {b:.3} rg");
                    "b"
                }
                _ => "s",
            };
            let [x0, y0, x1, y1] = rect;
            let (x0, y0, x1, y1) = (x0 + width / 2., y0 + width / 2., x1 - width / 2., y1 - width / 2.);
            if kind == b"Square" {
                let _ = writeln!(content, "{x0:.2} {y0:.2} {:.2} {:.2} re", x1 - x0, y1 - y0);
            } else {
                // Four Bézier arcs.
                let (cx, cy, rx, ry) = ((x0 + x1) / 2., (y0 + y1) / 2., (x1 - x0) / 2., (y1 - y0) / 2.);
                let (kx, ky) = (rx * 0.5523, ry * 0.5523);
                let _ = writeln!(content, "{x1:.2} {cy:.2} m");
                for [a, b, c, d, e, f] in [
                    [x1, cy + ky, cx + kx, y1, cx, y1],
                    [cx - kx, y1, x0, cy + ky, x0, cy],
                    [x0, cy - ky, cx - kx, y0, cx, y0],
                    [cx + kx, y0, x1, cy - ky, x1, cy],
                ] {
                    let _ = writeln!(content, "{a:.2} {b:.2} {c:.2} {d:.2} {e:.2} {f:.2} c");
                }
            }
            content.push_str(fill);
        }
        b"Ink" => {
            let strokes = dict.get_deref(b"InkList", doc).and_then(Object::as_array).ok()?;
            for stroke in strokes {
                path(&mut content, &values(stroke));
                content.push_str("S\n");
            }
        }
        b"Line" => {
            path(&mut content, &get(b"L"));
            content.push('S');
        }
        _ => {
            path(&mut content, &get(b"Vertices"));
            content.push_str(if kind == b"Polygon" { "s" } else { "S" });
        }
    }
    let form = dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => numbers(&rect) };
    Some(Stream::new(form, content.into_bytes()))
}
