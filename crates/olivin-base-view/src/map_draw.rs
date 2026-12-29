//! Tiles and styles of a map, painted natively.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, Bounds, FontStyle, FontWeight, Hsla, PaintQuad, Path, PathBuilder, Pixels, Point, RenderImage, ShapedLine,
    SharedString, TextRun, Window, fill, point, px, quad, size,
};
use image::{Frame, RgbaImage};
use olivin_bases::map::{self, Color, Context, Geometry, Layer, Source, Style, Tile, TileId};
use serde_json::{Map, Value};

use crate::map::MapCamera;

/// One thing to paint, in window pixels.
pub(crate) enum Op {
    Quad(PaintQuad),
    Path(Path<Pixels>, Hsla),
    Image(Bounds<Pixels>, Arc<RenderImage>),
    Text(Point<Pixels>, ShapedLine, Pixels),
}

impl Op {
    pub(crate) fn paint(&self, window: &mut Window, cx: &mut App) {
        match self {
            Self::Quad(quad) => window.paint_quad(quad.clone()),
            Self::Path(path, color) => window.paint_path(path.clone(), *color),
            // A picture that cannot be drawn leaves its place empty.
            Self::Image(bounds, image) => {
                let _ = window.paint_image(*bounds, Default::default(), image.clone(), 0, false);
            }
            Self::Text(at, line, height) => {
                let _ = line.paint(*at, *height, window, cx);
            }
        }
    }
}

pub(crate) fn hsla(color: Color) -> Hsla {
    let [r, g, b, a] = color.to_rgba8();
    gpui::Rgba { r: f32::from(r) / 255., g: f32::from(g) / 255., b: f32::from(b) / 255., a: f32::from(a) / 255. }.into()
}

fn color_of(value: &Value) -> Option<Hsla> {
    map::parse_color(value.as_str()?).map(hsla)
}

/// What an address that was asked for holds.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Want {
    Json,
    Vector,
    Picture,
}

enum Held {
    Waiting,
    Json(Rc<Value>),
    Vector(Rc<Tile>),
    /// The pixels, for the shading of heights, and the picture as it is painted.
    Picture(Rc<RgbaImage>, Arc<RenderImage>),
    Failed(SharedString),
}

/// What is held for an address, and the frame it was last used in.
struct Kept {
    want: Want,
    held: Held,
    used: u64,
}

/// The most tiles, filtered tiles and copies a view keeps at once; more than a whole world in sight.
const HELD_MOST: usize = 512;
const PASSED_MOST: usize = 1024;
const MADE_MOST: usize = 128;

#[derive(Default)]
pub(crate) struct Resources {
    held: HashMap<String, Kept>,
    /// The style in use and the addresses it was made of.
    style: Option<(Vec<String>, Rc<Style>)>,
    /// The features of a tile that pass the filter of a layer, at a zoom step, and the frame.
    passed: HashMap<(String, usize, i32), (u64, Rc<Vec<usize>>)>,
    /// Shaded or faded copies of pictures, and the frame each was last used in.
    made: HashMap<(String, u64), (u64, Arc<RenderImage>)>,
    /// The frame being drawn.
    frame: u64,
    /// The pictures only the frame being drawn needs; the card gets them back once it is painted.
    temps: Vec<Arc<RenderImage>>,
}

#[derive(Default)]
pub(crate) struct Drawn {
    pub ops: Vec<Op>,
    pub needed: Vec<String>,
    pub attribution: SharedString,
    pub problem: Option<SharedString>,
}

fn render_image(mut pixels: RgbaImage) -> Arc<RenderImage> {
    // GPUI takes blue, green, red, alpha.
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![Frame::new(pixels)]))
}

fn without_tags(text: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in text.chars() {
        match c {
            '<' => tag = true,
            '>' => tag = false,
            c if !tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&copy;", "©").replace("&amp;", "&")
}

fn host(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    rest.split('/').next().unwrap_or(rest)
}

/// A style for vector tiles that come with no style of their own.
fn plain_style(source: Source, json: &Value) -> Style {
    let mut layers = Vec::new();
    let names = json.get("vector_layers").and_then(Value::as_array).into_iter().flatten();
    for name in names.filter_map(|layer| layer.get("id").and_then(Value::as_str)) {
        for (kind, filter, color) in
            [("fill", "Polygon", "rgba(127,127,127,0.15)"), ("line", "LineString", "#888"), ("circle", "Point", "#888")]
        {
            let mut paint = Map::new();
            paint.insert(format!("{kind}-color"), Value::from(color));
            if kind == "circle" {
                paint.insert("circle-radius".into(), Value::from(2));
            }
            layers.push(Layer {
                id: format!("{name}-{kind}"),
                kind: kind.into(),
                source: Some("vector".into()),
                source_layer: Some(name.to_owned()),
                min_zoom: 0.,
                max_zoom: 25.,
                filter: Some(serde_json::json!(["==", "$type", filter])),
                layout: Map::new(),
                paint,
            });
        }
    }
    Style { sources: BTreeMap::from([("vector".into(), source)]), layers, ..Style::default() }
}

impl Resources {
    /// What could not be loaded is asked for again: the network may be back.
    pub(crate) fn retry(&mut self) {
        self.held.retain(|_, kept| !matches!(&kept.held, Held::Failed(_)));
    }

    pub(crate) fn arrived(&mut self, address: &str, answer: Result<Arc<[u8]>, String>) -> bool {
        let Some(kept) = self.held.get_mut(address) else { return false };
        if !matches!(kept.held, Held::Waiting) {
            return false;
        }
        kept.held = match answer {
            Err(error) => Held::Failed(error.into()),
            Ok(bytes) => match &kept.want {
                Want::Json => match serde_json::from_slice(&bytes) {
                    Ok(json) => Held::Json(Rc::new(json)),
                    Err(error) => Held::Failed(format!("not a style or TileJSON: {error}").into()),
                },
                Want::Vector => match map::parse_tile(&bytes) {
                    Ok(tile) => Held::Vector(Rc::new(tile)),
                    Err(error) => Held::Failed(error.into()),
                },
                Want::Picture => match image::load_from_memory(&bytes) {
                    Ok(picture) => {
                        let pixels = picture.into_rgba8();
                        Held::Picture(Rc::new(pixels.clone()), render_image(pixels))
                    }
                    Err(error) => Held::Failed(format!("not a picture: {error}").into()),
                },
            },
        };
        true
    }

    pub(crate) fn release(&mut self, cx: &mut gpui::App) {
        for kept in self.held.drain().map(|(_, kept)| kept) {
            if let Held::Picture(_, image) = kept.held {
                cx.drop_image(image, None);
            }
        }
        for (_, image) in self.made.drain().map(|(_, value)| value) {
            cx.drop_image(image, None);
        }
        for image in self.temps.drain(..) {
            cx.drop_image(image, None);
        }
        self.passed.clear();
        self.style = None;
    }

    /// What is held for `address`; asks for it when nothing is.
    fn get(&mut self, address: &str, want: Want, drawn: &mut Drawn) -> &Held {
        let frame = self.frame;
        let kept = self.held.entry(address.to_owned()).or_insert_with(|| {
            drawn.needed.push(address.to_owned());
            Kept { want, held: Held::Waiting, used: frame }
        });
        kept.used = frame;
        if let Held::Failed(error) = &kept.held
            && drawn.problem.is_none()
        {
            drawn.problem = Some(format!("{}: {error}", host(address)).into());
        }
        &kept.held
    }

    fn json(&mut self, address: &str, drawn: &mut Drawn) -> Option<Rc<Value>> {
        match self.get(address, Want::Json, drawn) {
            Held::Json(json) => Some(json.clone()),
            _ => None,
        }
    }

    /// The style the addresses of a view stand for, with the tiles of every source known.
    fn style(&mut self, addresses: &[String], drawn: &mut Drawn) -> Option<Rc<Style>> {
        if let Some((of, style)) = &self.style
            && of == addresses
        {
            return Some(style.clone());
        }
        let mut style = Style::default();
        let mut complete = true;
        for (index, address) in addresses.iter().enumerate() {
            let part = if map::is_template(address) {
                let source = Source {
                    kind: "raster".into(),
                    tiles: vec![address.clone()],
                    tile_size: 256.,
                    max_zoom: 19,
                    attribution: Some(host(address).to_owned()),
                    ..Source::default()
                };
                Style::raster(source)
            } else {
                let Some(json) = self.json(address, drawn) else {
                    complete = false;
                    continue;
                };
                if json.get("layers").is_some() {
                    match map::parse_style(&json) {
                        Ok(style) => style,
                        Err(error) => {
                            drawn.problem = Some(error.into());
                            // A style that is not understood is asked for again: it may be a bad answer.
                            complete = false;
                            continue;
                        }
                    }
                } else {
                    let mut source = Source::read(&json);
                    source.attribution.get_or_insert_with(|| host(address).to_owned());
                    if source.tiles.is_empty() {
                        drawn.problem = Some(format!("{}: neither a style nor TileJSON", host(address)).into());
                        complete = false;
                        continue;
                    }
                    if json.get("vector_layers").is_some() {
                        source.kind = "vector".into();
                        plain_style(source, &json)
                    } else {
                        source.kind = "raster".into();
                        source.tile_size = json.get("tileSize").and_then(Value::as_f64).unwrap_or(256.);
                        Style::raster(source)
                    }
                }
            };
            // Several addresses lie over each other, the first lowest.
            let name = |source: &str| format!("{index}:{source}");
            style.sources.extend(part.sources.into_iter().map(|(key, source)| (name(&key), source)));
            style.layers.extend(part.layers.into_iter().map(|mut layer| {
                layer.source = layer.source.as_deref().map(name);
                layer
            }));
            style.sprite = style.sprite.or(part.sprite);
            style.glyphs = style.glyphs.or(part.glyphs);
        }
        for source in style.sources.values_mut() {
            if source.tiles.is_empty()
                && let Some(url) = source.url.clone()
            {
                match self.json(&url, drawn) {
                    Some(json) => source.take_tile_json(&json),
                    None => complete = false,
                }
            }
        }
        let style = Rc::new(style);
        if complete {
            self.passed.clear();
            self.style = Some((addresses.to_vec(), style.clone()));
        }
        Some(style)
    }

    /// What is painted this frame: the tiles and the labels, and the pictures only it needs.
    pub(crate) fn draw(
        &mut self,
        addresses: &[String],
        camera: MapCamera,
        bounds: Bounds<Pixels>,
        consent: bool,
        window: &mut Window,
    ) -> Drawn {
        self.frame += 1;
        // The pictures of the frame before were painted; the card can have them back.
        for image in std::mem::take(&mut self.temps) {
            _ = window.drop_image(image);
        }
        let drawn = self.frame_of(addresses, camera, bounds, consent, window);
        self.shed(window);
        drawn
    }

    /// Lets go of the tiles and copies that have been out of sight the longest, so a long session on a
    /// large map does not keep every zoom it ever showed in memory and on the card.
    fn shed(&mut self, window: &mut Window) {
        let frame = self.frame;
        if self.held.len() > HELD_MOST {
            let mut ages: Vec<(u64, String)> = self
                .held
                .iter()
                .filter(|(_, kept)| kept.used < frame)
                .map(|(address, kept)| (kept.used, address.clone()))
                .collect();
            ages.sort();
            let most = self.held.len() - HELD_MOST;
            for (_, address) in ages.into_iter().take(most) {
                if let Some(Kept { held: Held::Picture(_, image), .. }) = self.held.remove(&address) {
                    _ = window.drop_image(image);
                }
            }
        }
        if self.made.len() > MADE_MOST {
            let mut ages: Vec<(u64, (String, u64))> = self
                .made
                .iter()
                .filter(|(_, (used, _))| *used < frame)
                .map(|(key, (used, _))| (*used, key.clone()))
                .collect();
            ages.sort();
            let most = self.made.len() - MADE_MOST;
            for (_, key) in ages.into_iter().take(most) {
                if let Some((_, image)) = self.made.remove(&key) {
                    _ = window.drop_image(image);
                }
            }
        }
        if self.passed.len() > PASSED_MOST {
            let mut ages: Vec<(u64, (String, usize, i32))> = self
                .passed
                .iter()
                .filter(|(_, (used, _))| *used < frame)
                .map(|(key, (used, _))| (*used, key.clone()))
                .collect();
            ages.sort();
            let most = self.passed.len() - PASSED_MOST;
            for (_, key) in ages.into_iter().take(most) {
                self.passed.remove(&key);
            }
        }
    }

    fn frame_of(
        &mut self,
        addresses: &[String],
        camera: MapCamera,
        bounds: Bounds<Pixels>,
        consent: bool,
        window: &mut Window,
    ) -> Drawn {
        let mut drawn = Drawn::default();
        let size = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        if !consent || size.0 <= 0. || size.1 <= 0. {
            return drawn;
        }
        let Some(style) = self.style(addresses, &mut drawn) else { return drawn };
        let mut attribution: Vec<String> = Vec::new();
        for source in style.sources.values() {
            if let Some(text) = source.attribution.as_deref().map(without_tags)
                && !attribution.contains(&text)
            {
                attribution.push(text);
            }
        }
        drawn.attribution = attribution.join(" · ").into();
        let frame = Frame_ { camera, origin: bounds.origin, size, scale: window.scale_factor() };
        let sprite = style.sprite.clone().and_then(|base| self.sprite(&base, frame.scale, &mut drawn));
        let mut labels = Vec::new();
        for (index, layer) in style.layers.iter().enumerate() {
            if !layer.shown(camera.zoom) {
                continue;
            }
            if layer.kind == "background" {
                if let Some(color) = color_of(&layer.at_zoom("background-color", camera.zoom)) {
                    let opacity = layer.at_zoom("background-opacity", camera.zoom).as_f64().unwrap_or(1.);
                    drawn.ops.push(Op::Quad(fill(bounds, color.opacity(opacity as f32))));
                }
                continue;
            }
            let Some(source) = layer.source.as_ref().and_then(|name| style.sources.get(name)) else { continue };
            for (address, place) in frame.tiles(source) {
                match layer.kind.as_str() {
                    "raster" => self.raster(layer, &address, place, camera.zoom, &mut drawn),
                    "hillshade" => self.hillshade(layer, source, &address, place, camera.zoom, &mut drawn),
                    _ => {
                        let tile = match self.get(&address, Want::Vector, &mut drawn) {
                            Held::Vector(tile) => tile.clone(),
                            _ => continue,
                        };
                        let Some(data) = layer.source_layer.as_deref().and_then(|name| tile.layer(name)) else {
                            continue;
                        };
                        let step = (camera.zoom * 4.).floor() as i32;
                        let zoom = f64::from(step) / 4.;
                        let here = self.frame;
                        let passed = self.passed.entry((address, index, step)).or_insert_with(|| {
                            (
                                here,
                                Rc::new(
                                    data.features
                                        .iter()
                                        .enumerate()
                                        .filter(|(_, feature)| {
                                            layer.filter.as_ref().is_none_or(|filter| {
                                                map::filter_matches(filter, &context(feature, zoom))
                                            })
                                        })
                                        .map(|(at, _)| at)
                                        .collect(),
                                ),
                            )
                        });
                        passed.0 = here;
                        let passed = passed.1.clone();
                        let to = |(x, y): (f32, f32)| {
                            let unit = f32::from(place.size.width) / data.extent as f32;
                            place.origin + point(px(x * unit), px(y * unit))
                        };
                        let features = passed.iter().filter_map(|at| data.features.get(*at));
                        match layer.kind.as_str() {
                            "symbol" => {
                                for feature in features {
                                    if let Some(label) = label(layer, feature, zoom, &to) {
                                        labels.push(label);
                                    }
                                }
                            }
                            "heatmap" => heatmap(layer, features, zoom, &to, bounds, &mut drawn, &mut self.temps),
                            _ => {
                                for feature in features {
                                    shape(layer, feature, zoom, &frame, &to, &mut drawn);
                                }
                            }
                        }
                    }
                }
            }
        }
        place_labels(labels, sprite.as_ref(), bounds, window, &mut drawn);
        drawn
    }

    fn sprite(&mut self, base: &str, scale: f32, drawn: &mut Drawn) -> Option<Sprite> {
        let suffix = if scale >= 1.5 { "@2x" } else { "" };
        let index = self.json(&format!("{base}{suffix}.json"), drawn);
        let sheet = match self.get(&format!("{base}{suffix}.png"), Want::Picture, drawn) {
            Held::Picture(pixels, _) => Some(pixels.clone()),
            _ => None,
        };
        Some(Sprite { index: index?, sheet: sheet?, key: format!("{base}{suffix}") })
    }

    fn raster(&mut self, layer: &Layer, address: &str, place: Bounds<Pixels>, zoom: f64, drawn: &mut Drawn) {
        let (pixels, image) = match self.get(address, Want::Picture, drawn) {
            Held::Picture(pixels, image) => (pixels.clone(), image.clone()),
            _ => return,
        };
        let opacity = layer.at_zoom("raster-opacity", zoom).as_f64().unwrap_or(1.).clamp(0., 1.);
        if opacity >= 0.999 {
            drawn.ops.push(Op::Image(place, image));
            return;
        }
        let steps = (opacity * 20.).round() as u64;
        if steps == 0 {
            return;
        }
        let frame = self.frame;
        let faded = self.made.entry((address.to_owned(), steps)).or_insert_with(|| {
            let mut copy = (*pixels).clone();
            for pixel in copy.pixels_mut() {
                pixel.0[3] = (u64::from(pixel.0[3]) * steps / 20) as u8;
            }
            (frame, render_image(copy))
        });
        faded.0 = frame;
        drawn.ops.push(Op::Image(place, faded.1.clone()));
    }

    fn hillshade(
        &mut self,
        layer: &Layer,
        source: &Source,
        address: &str,
        place: Bounds<Pixels>,
        zoom: f64,
        drawn: &mut Drawn,
    ) {
        let pixels = match self.get(address, Want::Picture, drawn) {
            Held::Picture(pixels, _) => pixels.clone(),
            _ => return,
        };
        let color = |key: &str, or: &str| {
            let value = layer.at_zoom(key, zoom);
            map::parse_color(value.as_str().unwrap_or(or)).map_or([0, 0, 0, 0], |color| color.to_rgba8())
        };
        let shadow = color("hillshade-shadow-color", "#000000");
        let light = color("hillshade-highlight-color", "#ffffff");
        let exaggeration = layer.at_zoom("hillshade-exaggeration", zoom).as_f64().unwrap_or(0.5);
        let direction = layer.at_zoom("hillshade-illumination-direction", zoom).as_f64().unwrap_or(335.);
        let terrarium = source.encoding.as_deref() == Some("terrarium");
        let key = (address.to_owned(), 100 + (exaggeration * 100.) as u64);
        let frame = self.frame;
        let image = self.made.entry(key).or_insert_with(|| {
            (frame, render_image(shade(&pixels, terrarium, exaggeration, direction, shadow, light)))
        });
        image.0 = frame;
        drawn.ops.push(Op::Image(place, image.1.clone()));
    }
}

#[cfg(test)]
impl Resources {
    /// The tiles, copies, filtered tiles and one-frame pictures held; for tests.
    pub(crate) fn kept_counts(&self) -> (usize, usize, usize, usize) {
        (self.held.len(), self.made.len(), self.passed.len(), self.temps.len())
    }
}

/// The light and shadow of a tile of heights.
fn shade(
    heights: &RgbaImage,
    terrarium: bool,
    exaggeration: f64,
    direction: f64,
    shadow: [u8; 4],
    light: [u8; 4],
) -> RgbaImage {
    let (width, height) = heights.dimensions();
    let at = |x: u32, y: u32| {
        let pixel = heights.get_pixel(x.min(width.saturating_sub(1)), y.min(height.saturating_sub(1)));
        let [r, g, b, _] = pixel.0.map(f64::from);
        if terrarium { r * 256. + g + b / 256. - 32768. } else { -10000. + (r * 65536. + g * 256. + b) * 0.1 }
    };
    let angle = direction.to_radians();
    let (to_x, to_y) = (angle.sin(), -angle.cos());
    RgbaImage::from_fn(width, height, |x, y| {
        let dx = at(x + 1, y) - at(x.saturating_sub(1), y);
        let dy = at(x, y + 1) - at(x, y.saturating_sub(1));
        let slope = (-(dx * to_x + dy * to_y) * exaggeration / 40.).clamp(-1., 1.);
        let [r, g, b, a] = if slope < 0. { shadow } else { light };
        image::Rgba([r, g, b, (f64::from(a) * slope.abs()) as u8])
    })
}

/// The camera and the surface of one frame.
struct Frame_ {
    camera: MapCamera,
    origin: Point<Pixels>,
    size: (f32, f32),
    scale: f32,
}

impl Frame_ {
    /// The addresses of the tiles of a source that are in sight, and where each lies.
    fn tiles(&self, source: &Source) -> Vec<(String, Bounds<Pixels>)> {
        let Some(template) = source.tiles.first() else { return Vec::new() };
        let wanted = self.camera.zoom + (512. / source.tile_size).log2();
        if wanted + 1. < f64::from(source.min_zoom) {
            return Vec::new();
        }
        let z = (wanted.round().max(0.) as u8).clamp(source.min_zoom, source.max_zoom);
        let count = 1_i64 << z.min(30);
        let from = self.camera.world((0., 0.), self.size);
        let to = self.camera.world(self.size, self.size);
        let range = |a: f64, b: f64| ((a * count as f64).floor() as i64, (b * count as f64).floor() as i64);
        let (west, east) = range(from.0, to.0);
        let (north, south) = range(from.1, to.1);
        let mut out = Vec::new();
        for y in north.max(0)..=south.min(count - 1) {
            for x in west..=east {
                let id = TileId { z, x: x.rem_euclid(count) as u32, y: y as u32 };
                let corner = |x: i64, y: i64| {
                    let world = (x as f64 / count as f64, y as f64 / count as f64);
                    let (x, y) = self.camera.pixel(world, self.size);
                    self.origin + point(px(x), px(y))
                };
                let (low, high) = (corner(x, y), corner(x + 1, y + 1));
                let place = Bounds::new(low, size(high.x - low.x, high.y - low.y));
                out.push((map::tile_address(template, id, self.scale >= 1.5), place));
            }
        }
        out
    }
}

fn context(feature: &map::Feature, zoom: f64) -> Context<'_> {
    Context { zoom, geometry: feature.geometry, properties: &feature.properties, id: feature.id, density: 0. }
}

fn pair(value: &Value) -> (f32, f32) {
    let at = |index: usize| value.get(index).and_then(Value::as_f64).unwrap_or(0.) as f32;
    (at(0), at(1))
}

fn path(mut builder: PathBuilder, lines: &[Vec<Point<Pixels>>], closed: bool, color: Hsla, drawn: &mut Drawn) {
    for line in lines {
        let mut points = line.iter();
        let Some(first) = points.next() else { continue };
        builder.move_to(*first);
        points.for_each(|point| builder.line_to(*point));
        if closed {
            builder.close();
        }
    }
    // A shape with no area or length has nothing to paint.
    if let Ok(path) = builder.build() {
        drawn.ops.push(Op::Path(path, color));
    }
}

/// A line beside `line`, `by` pixels to its right.
fn beside(line: &[Point<Pixels>], by: f32) -> Vec<Point<Pixels>> {
    line.iter()
        .enumerate()
        .map(|(index, at)| {
            let previous = index.checked_sub(1).and_then(|i| line.get(i)).unwrap_or(at);
            let next = line.get(index + 1).unwrap_or(at);
            let (dx, dy) = (f32::from(next.x - previous.x), f32::from(next.y - previous.y));
            let length = dx.hypot(dy).max(f32::EPSILON);
            *at + point(px(-dy / length * by), px(dx / length * by))
        })
        .collect()
}

/// The geometry of a fill, line, circle or extrusion layer.
fn shape(
    layer: &Layer,
    feature: &map::Feature,
    zoom: f64,
    frame: &Frame_,
    to: &impl Fn((f32, f32)) -> Point<Pixels>,
    drawn: &mut Drawn,
) {
    let context = context(feature, zoom);
    let paint = |key: &str| {
        let color = color_of(&layer.value(&format!("{key}-color"), &context));
        let color = color.unwrap_or_else(gpui::black);
        color.opacity(layer.number(&format!("{key}-opacity"), 1., &context) as f32)
    };
    let shift = |key: &str| {
        let (x, y) = pair(&layer.value(key, &context));
        point(px(x), px(y))
    };
    let lines = |shift: Point<Pixels>| {
        feature.paths.iter().map(|line| line.iter().map(|p| to(*p) + shift).collect()).collect::<Vec<Vec<_>>>()
    };
    match layer.kind.as_str() {
        "fill" if feature.geometry == Geometry::Polygon => {
            let lines = lines(shift("fill-translate"));
            let pattern = !layer.value("fill-pattern", &context).is_null();
            // GPUI cannot clip a picture to a shape: a pattern is shown as a light wash of the fill.
            let color = if pattern { paint("fill").opacity(0.15) } else { paint("fill") };
            path(PathBuilder::fill(), &lines, true, color, drawn);
            if let Some(outline) = color_of(&layer.value("fill-outline-color", &context)) {
                path(PathBuilder::stroke(px(1.)), &lines, true, outline, drawn);
            }
        }
        "line" => {
            let width = layer.number("line-width", 1., &context) as f32;
            let color = paint("line");
            if width <= 0. || color.a <= 0. {
                return;
            }
            let mut builder = PathBuilder::stroke(px(width));
            let dashes = layer.value("line-dasharray", &context);
            if let Some(dashes) = dashes.as_array().filter(|dashes| !dashes.is_empty()) {
                let dashes: Vec<Pixels> =
                    dashes.iter().map(|dash| px((dash.as_f64().unwrap_or(1.) as f32 * width).max(0.1))).collect();
                builder = builder.dash_array(&dashes);
            }
            let mut lines = lines(shift("line-translate"));
            let offset = layer.number("line-offset", 0., &context) as f32;
            if offset != 0. {
                lines = lines.iter().map(|line| beside(line, offset)).collect();
            }
            let gap = layer.number("line-gap-width", 0., &context) as f32;
            if gap > 0. {
                let by = (gap + width) / 2.;
                lines = lines.iter().flat_map(|line| [beside(line, by), beside(line, -by)]).collect();
            }
            path(builder, &lines, false, color, drawn);
        }
        "circle" => {
            let radius = layer.number("circle-radius", 5., &context) as f32;
            let stroke = layer.number("circle-stroke-width", 0., &context) as f32;
            let border = color_of(&layer.value("circle-stroke-color", &context)).unwrap_or_else(gpui::black);
            let outer = radius + stroke;
            for at in feature.paths.iter().flatten().map(|p| to(*p) + shift("circle-translate")) {
                drawn.ops.push(Op::Quad(quad(
                    Bounds::new(at - point(px(outer), px(outer)), size(px(2. * outer), px(2. * outer))),
                    px(outer),
                    paint("circle"),
                    px(stroke),
                    border,
                    Default::default(),
                )));
            }
        }
        "fill-extrusion" if feature.geometry == Geometry::Polygon => {
            // Metres on the ground for a pixel at the middle of the view.
            let lat = map::LatLng::unproject(frame.camera.center.0, frame.camera.center.1).lat;
            let metres = 40_075_016.7 * lat.to_radians().cos() / (512. * 2_f64.powf(frame.camera.zoom));
            let rise = |key: &str| px((layer.number(key, 0., &context) / metres * 0.5) as f32);
            let (base, top) = (rise("fill-extrusion-base"), rise("fill-extrusion-height"));
            let ground = lines(shift("fill-extrusion-translate"));
            let color = paint("fill-extrusion");
            let side = Hsla { l: color.l * 0.8, ..color };
            for ring in &ground {
                for edge in ring.windows(2) {
                    if let [a, b] = edge {
                        let wall = vec![vec![
                            *a - point(px(0.), base),
                            *b - point(px(0.), base),
                            *b - point(px(0.), top),
                            *a - point(px(0.), top),
                        ]];
                        path(PathBuilder::fill(), &wall, true, side, drawn);
                    }
                }
            }
            let roof: Vec<Vec<_>> =
                ground.iter().map(|ring| ring.iter().map(|p| *p - point(px(0.), top)).collect()).collect();
            path(PathBuilder::fill(), &roof, true, color, drawn);
        }
        _ => {}
    }
}

struct Label {
    at: Point<Pixels>,
    text: Option<String>,
    icon: Option<String>,
    size: f32,
    icon_size: f32,
    color: Hsla,
    halo: Option<Hsla>,
    weight: FontWeight,
    style: FontStyle,
    anchor: String,
    offset: (f32, f32),
    max_width: f32,
    overlap: bool,
}

/// `{name}` in a text of the old form stands for the property.
fn fill_tokens(text: &str, properties: &Map<String, Value>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        let Some((key, after)) = after.split_once('}') else { break };
        out.push_str(before);
        match properties.get(key) {
            Some(Value::String(value)) => out.push_str(value),
            Some(value) => out.push_str(&value.to_string()),
            None => {}
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

fn label(layer: &Layer, feature: &map::Feature, zoom: f64, to: &impl Fn((f32, f32)) -> Point<Pixels>) -> Option<Label> {
    let context = context(feature, zoom);
    // A label of a line stands at its middle; GPUI draws text level only.
    let longest = feature.paths.iter().max_by_key(|line| line.len())?;
    let at = to(*longest.get(longest.len() / 2)?);
    let word = |key: &str| {
        layer.text(key, &context).map(|text| fill_tokens(&text, &feature.properties)).filter(|t| !t.is_empty())
    };
    let text = word("text-field").map(|text| match layer.text("text-transform", &context).as_deref() {
        Some("uppercase") => text.to_uppercase(),
        Some("lowercase") => text.to_lowercase(),
        _ => text,
    });
    let icon = word("icon-image");
    if text.is_none() && icon.is_none() {
        return None;
    }
    let fonts = layer.value("text-font", &context).to_string();
    let opacity = layer.number("text-opacity", 1., &context) as f32;
    let halo_width = layer.number("text-halo-width", 0., &context);
    let flag = |key: &str| layer.value(key, &context).as_bool().unwrap_or(false);
    Some(Label {
        at,
        size: layer.number("text-size", 16., &context) as f32,
        icon_size: layer.number("icon-size", 1., &context) as f32,
        color: color_of(&layer.value("text-color", &context)).unwrap_or_else(gpui::black).opacity(opacity),
        halo: color_of(&layer.value("text-halo-color", &context)).filter(|_| halo_width > 0.),
        weight: if fonts.contains("Bold") { FontWeight::BOLD } else { FontWeight::NORMAL },
        style: if fonts.contains("Italic") { FontStyle::Italic } else { FontStyle::Normal },
        anchor: layer.text("text-anchor", &context).unwrap_or_else(|| "center".into()),
        offset: pair(&layer.value("text-offset", &context)),
        max_width: layer.number("text-max-width", 10., &context) as f32,
        overlap: flag("text-allow-overlap") || flag("icon-allow-overlap"),
        text,
        icon,
    })
}

struct Sprite {
    index: Rc<Value>,
    sheet: Rc<RgbaImage>,
    key: String,
}

thread_local! {
    /// Icons cut out of a sprite sheet, painted on the thread of the window only.
    static ICONS: std::cell::RefCell<HashMap<(String, String), (f32, f32, Arc<RenderImage>)>> = Default::default();
}

impl Sprite {
    /// The picture of an icon and its size in pixels of the style.
    fn icon(&self, name: &str) -> Option<(f32, f32, Arc<RenderImage>)> {
        let key = (self.key.clone(), name.to_owned());
        if let Some(found) = ICONS.with(|icons| icons.borrow().get(&key).cloned()) {
            return Some(found);
        }
        let entry = self.index.get(name)?;
        let number = |key: &str| entry.get(key).and_then(Value::as_f64).unwrap_or(0.) as u32;
        let (width, height) = (number("width"), number("height"));
        if width == 0 || height == 0 {
            return None;
        }
        let cut = image::imageops::crop_imm(&*self.sheet, number("x"), number("y"), width, height).to_image();
        let ratio = entry.get("pixelRatio").and_then(Value::as_f64).unwrap_or(1.).max(1.) as f32;
        let found = (width as f32 / ratio, height as f32 / ratio, render_image(cut));
        ICONS.with(|icons| icons.borrow_mut().insert(key, found.clone()));
        Some(found)
    }
}

/// Where the box of a text of `width` by `height` begins, for the point the style names.
fn anchored(anchor: &str, width: f32, height: f32) -> (f32, f32) {
    let x = if anchor.contains("left") {
        0.
    } else if anchor.contains("right") {
        -width
    } else {
        -width / 2.
    };
    let y = if anchor.contains("top") {
        0.
    } else if anchor.contains("bottom") {
        -height
    } else {
        -height / 2.
    };
    (x, y)
}

/// Words put on lines of at most `width` characters.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for part in text.split('\n') {
        let mut line = String::new();
        for word in part.split_whitespace() {
            if !line.is_empty() && line.chars().count() + word.chars().count() + 1 > width {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    lines
}

/// Places labels, the topmost layer first, and leaves out what would cover one already placed.
fn place_labels(
    labels: Vec<Label>,
    sprite: Option<&Sprite>,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    drawn: &mut Drawn,
) {
    let mut taken: Vec<Bounds<Pixels>> = Vec::new();
    let mut seen = HashSet::new();
    let base = window.text_style().font();
    for label in labels.into_iter().rev() {
        if !bounds.contains(&label.at) {
            continue;
        }
        let icon = label.icon.as_deref().and_then(|name| sprite?.icon(name)).map(|(width, height, image)| {
            let (width, height) = (px(width * label.icon_size), px(height * label.icon_size));
            let corner = label.at - point(width / 2., height / 2.);
            (Bounds::new(corner, size(width, height)), image)
        });
        let size_px = px(label.size.max(1.));
        let line_height = size_px * 1.2;
        let mut font = base.clone();
        (font.weight, font.style) = (label.weight, label.style);
        let shape = |text: String, color: Hsla, window: &mut Window| {
            let run = TextRun {
                len: text.len(),
                font: font.clone(),
                color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window.text_system().shape_line(text.into(), size_px, &[run], None)
        };
        // A character is about half as wide as the font is high.
        let lines = label.text.as_deref().map_or_else(Vec::new, |text| wrap(text, (label.max_width * 2.) as usize));
        let shaped: Vec<_> =
            lines.iter().map(|line| (line.clone(), shape(line.clone(), label.color, window))).collect();
        let width = shaped.iter().map(|(_, line)| line.width).fold(px(0.), Pixels::max);
        let height = line_height * shaped.len() as f32;
        let (dx, dy) = anchored(&label.anchor, width.into(), height.into());
        let corner = label.at + point(px(dx + label.offset.0 * label.size), px(dy + label.offset.1 * label.size));
        let text_box = Bounds::new(corner, size(width, height));
        let boxes: Vec<_> =
            icon.iter().map(|(place, _)| *place).chain((!shaped.is_empty()).then_some(text_box)).collect();
        if boxes.is_empty() || (!label.overlap && boxes.iter().any(|a| taken.iter().any(|b| a.intersects(b)))) {
            continue;
        }
        // The same name of neighbouring tiles is written once.
        if let Some(text) = &label.text
            && !seen.insert((
                text.clone(),
                (f32::from(label.at.x) / 256.) as i32,
                (f32::from(label.at.y) / 256.) as i32,
            ))
        {
            continue;
        }
        taken.extend(boxes);
        if let Some((place, image)) = icon {
            drawn.ops.push(Op::Image(place, image));
        }
        for (row, (text, line)) in shaped.into_iter().enumerate() {
            let at = corner + point((width - line.width) / 2., line_height * row as f32);
            if let Some(color) = label.halo {
                let halo = shape(text, color, window);
                for (x, y) in [(-1., 0.), (1., 0.), (0., -1.), (0., 1.)] {
                    drawn.ops.push(Op::Text(at + point(px(x), px(y)), halo.clone(), line_height));
                }
            }
            drawn.ops.push(Op::Text(at, line, line_height));
        }
    }
}

/// The density of the points of a layer, painted in its colour ramp.
fn heatmap<'a>(
    layer: &Layer,
    features: impl Iterator<Item = &'a map::Feature>,
    zoom: f64,
    to: &impl Fn((f32, f32)) -> Point<Pixels>,
    bounds: Bounds<Pixels>,
    drawn: &mut Drawn,
    temps: &mut Vec<Arc<RenderImage>>,
) {
    // One density for four pixels is smooth enough and cheap.
    const CELL: f32 = 4.;
    let columns = (f32::from(bounds.size.width) / CELL).ceil().max(1.) as u32;
    let rows = (f32::from(bounds.size.height) / CELL).ceil().max(1.) as u32;
    let mut density = vec![0_f32; (columns * rows) as usize];
    let intensity = layer.at_zoom("heatmap-intensity", zoom).as_f64().unwrap_or(1.) as f32;
    let mut any = false;
    for feature in features {
        let context = context(feature, zoom);
        let radius = layer.number("heatmap-radius", 30., &context).max(1.) as f32 / CELL;
        let weight = layer.number("heatmap-weight", 1., &context) as f32;
        for at in feature.paths.iter().flatten().map(|p| to(*p) - bounds.origin) {
            let (x, y) = (f32::from(at.x) / CELL, f32::from(at.y) / CELL);
            let span = |middle: f32, most: u32| {
                ((middle - radius).max(0.) as u32)..((middle + radius + 1.).clamp(0., most as f32) as u32)
            };
            for row in span(y, rows) {
                for column in span(x, columns) {
                    let far = (column as f32 - x).hypot(row as f32 - y) / radius;
                    if far < 1.
                        && let Some(cell) = density.get_mut((row * columns + column) as usize)
                    {
                        *cell += weight * intensity * (-4.5 * far * far).exp() * 0.3989;
                        any = true;
                    }
                }
            }
        }
    }
    if !any {
        return;
    }
    let none = Map::new();
    let ramp: Vec<[u8; 4]> = (0..=255)
        .map(|step| {
            let context = Context {
                zoom,
                geometry: Geometry::Point,
                properties: &none,
                id: None,
                density: f64::from(step) / 255.,
            };
            let value = layer.value("heatmap-color", &context);
            match value.as_str().and_then(map::parse_color) {
                Some(color) => color.to_rgba8(),
                // The ramp of MapLibre when the style has none: blue to red.
                None => [step as u8, 64, 255 - step as u8, step as u8],
            }
        })
        .collect();
    let opacity = layer.at_zoom("heatmap-opacity", zoom).as_f64().unwrap_or(1.).clamp(0., 1.);
    let picture = RgbaImage::from_fn(columns, rows, |x, y| {
        let value = density.get((y * columns + x) as usize).copied().unwrap_or(0.);
        let mut color = ramp.get((value.clamp(0., 1.) * 255.) as usize).copied().unwrap_or([0; 4]);
        color[3] = if value > 0. { (f64::from(color[3]) * opacity) as u8 } else { 0 };
        image::Rgba(color)
    });
    let place = Bounds::new(bounds.origin, size(px(columns as f32 * CELL), px(rows as f32 * CELL)));
    // A heatmap is of this camera only: its picture is not kept past the frame that paints it.
    let image = render_image(picture);
    drawn.ops.push(Op::Image(place, image.clone()));
    temps.push(image);
}
