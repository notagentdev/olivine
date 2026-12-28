//! A MapLibre style document and TileJSON.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::{Context, Geometry, evaluate};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Source {
    /// `vector`, `raster` or `raster-dem`.
    pub kind: String,
    /// A TileJSON address that names the tiles.
    pub url: Option<String>,
    pub tiles: Vec<String>,
    pub tile_size: f64,
    pub min_zoom: u8,
    pub max_zoom: u8,
    pub attribution: Option<String>,
    /// `mapbox` or `terrarium`, for a `raster-dem`.
    pub encoding: Option<String>,
}

impl Source {
    /// The source an entry of `sources` or a TileJSON document describes.
    pub fn read(value: &Value) -> Self {
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
        let number = |key: &str| value.get(key).and_then(Value::as_f64);
        let zoom = |key: &str, or: u8| number(key).map_or(or, |zoom| zoom.clamp(0., 30.) as u8);
        let tiles = value.get("tiles").and_then(Value::as_array).into_iter().flatten();
        Self {
            kind: text("type").unwrap_or_default(),
            url: text("url"),
            tiles: tiles.filter_map(Value::as_str).map(str::to_owned).collect(),
            tile_size: number("tileSize").unwrap_or(512.).max(1.),
            min_zoom: zoom("minzoom", 0),
            max_zoom: zoom("maxzoom", 22),
            attribution: text("attribution"),
            encoding: text("encoding"),
        }
    }

    /// Takes what the TileJSON of `url` says.
    pub fn take_tile_json(&mut self, json: &Value) {
        let read = Self::read(json);
        self.tiles = read.tiles;
        self.min_zoom = read.min_zoom;
        if json.get("maxzoom").is_some() {
            self.max_zoom = read.max_zoom;
        }
        if read.attribution.is_some() {
            self.attribution = read.attribution;
        }
    }
}

#[derive(Clone, Debug)]
pub struct Layer {
    pub id: String,
    pub kind: String,
    pub source: Option<String>,
    pub source_layer: Option<String>,
    pub min_zoom: f64,
    pub max_zoom: f64,
    pub filter: Option<Value>,
    pub layout: Map<String, Value>,
    pub paint: Map<String, Value>,
}

impl Layer {
    pub fn shown(&self, zoom: f64) -> bool {
        zoom >= self.min_zoom
            && zoom < self.max_zoom
            && self.layout.get("visibility").and_then(Value::as_str) != Some("none")
    }

    /// The value of a paint or layout property for one feature; `Null` when the layer has none.
    pub fn value(&self, key: &str, context: &Context) -> Value {
        let found = self.paint.get(key).or_else(|| self.layout.get(key));
        found.map_or(Value::Null, |value| evaluate(value, context))
    }

    pub fn number(&self, key: &str, or: f64, context: &Context) -> f64 {
        self.value(key, context).as_f64().unwrap_or(or)
    }

    pub fn text(&self, key: &str, context: &Context) -> Option<String> {
        match self.value(key, context) {
            Value::String(text) => Some(text),
            _ => None,
        }
    }

    /// The value at a zoom with no feature, for `background` and whole-layer properties.
    pub fn at_zoom(&self, key: &str, zoom: f64) -> Value {
        let properties = Map::new();
        self.value(key, &Context { zoom, geometry: Geometry::Unknown, properties: &properties, id: None, density: 0. })
    }
}

#[derive(Clone, Debug, Default)]
pub struct Style {
    pub sources: BTreeMap<String, Source>,
    pub layers: Vec<Layer>,
    pub sprite: Option<String>,
    pub glyphs: Option<String>,
}

impl Style {
    /// The style of a plain raster source.
    pub fn raster(source: Source) -> Self {
        let layer = Layer {
            id: "raster".into(),
            kind: "raster".into(),
            source: Some("raster".into()),
            source_layer: None,
            min_zoom: 0.,
            max_zoom: 25.,
            filter: None,
            layout: Map::new(),
            paint: Map::new(),
        };
        Self { sources: BTreeMap::from([("raster".into(), source)]), layers: vec![layer], ..Self::default() }
    }
}

pub fn parse_style(json: &Value) -> Result<Style, &'static str> {
    let layers = json.get("layers").and_then(Value::as_array).ok_or("the style has no layers")?;
    let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
    let object = |value: &Value, key: &str| value.get(key).and_then(Value::as_object).cloned().unwrap_or_default();
    let sources = json.get("sources").and_then(Value::as_object).into_iter().flatten();
    let layers = layers
        .iter()
        .map(|layer| Layer {
            id: text(layer, "id").unwrap_or_default(),
            kind: text(layer, "type").unwrap_or_default(),
            source: text(layer, "source"),
            source_layer: text(layer, "source-layer"),
            min_zoom: layer.get("minzoom").and_then(Value::as_f64).unwrap_or(0.),
            max_zoom: layer.get("maxzoom").and_then(Value::as_f64).unwrap_or(25.),
            filter: layer.get("filter").cloned(),
            layout: object(layer, "layout"),
            paint: object(layer, "paint"),
        })
        .collect();
    Ok(Style {
        sources: sources.map(|(name, source)| (name.clone(), Source::read(source))).collect(),
        layers,
        sprite: text(json, "sprite"),
        glyphs: text(json, "glyphs"),
    })
}
