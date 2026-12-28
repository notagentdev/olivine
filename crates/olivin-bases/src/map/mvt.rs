//! Mapbox Vector Tiles 2.1: the protocol buffer of a tile.

use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Geometry {
    Unknown,
    Point,
    Line,
    Polygon,
}

#[derive(Clone, Debug)]
pub struct Feature {
    pub id: Option<u64>,
    pub geometry: Geometry,
    pub properties: Map<String, Value>,
    /// Points, lines or rings, in the units of the layer's extent.
    pub paths: Vec<Vec<(f32, f32)>>,
}

#[derive(Clone, Debug)]
pub struct TileLayer {
    pub name: String,
    pub extent: u32,
    pub features: Vec<Feature>,
}

#[derive(Clone, Debug, Default)]
pub struct Tile {
    pub layers: Vec<TileLayer>,
}

impl Tile {
    pub fn layer(&self, name: &str) -> Option<&TileLayer> {
        self.layers.iter().find(|layer| layer.name == name)
    }
}

enum Field<'a> {
    Number(u64),
    Bytes(&'a [u8]),
    Fixed32(u32),
    Fixed64(u64),
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn varint(&mut self) -> Option<u64> {
        let mut value = 0;
        for shift in (0..64).step_by(7) {
            let (byte, rest) = self.0.split_first()?;
            self.0 = rest;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }

    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(head)
    }

    /// The next field and its number; `Ok(None)` at the end.
    fn field(&mut self) -> Result<Option<(u64, Field<'a>)>, &'static str> {
        const BROKEN: &str = "the tile is cut off";
        if self.0.is_empty() {
            return Ok(None);
        }
        let key = self.varint().ok_or(BROKEN)?;
        let field = match key & 7 {
            0 => Field::Number(self.varint().ok_or(BROKEN)?),
            1 => {
                let bytes = self.take(8).and_then(|bytes| bytes.try_into().ok()).ok_or(BROKEN)?;
                Field::Fixed64(u64::from_le_bytes(bytes))
            }
            2 => {
                let length = usize::try_from(self.varint().ok_or(BROKEN)?).map_err(|_| BROKEN)?;
                Field::Bytes(self.take(length).ok_or(BROKEN)?)
            }
            5 => {
                let bytes = self.take(4).and_then(|bytes| bytes.try_into().ok()).ok_or(BROKEN)?;
                Field::Fixed32(u32::from_le_bytes(bytes))
            }
            _ => return Err("the tile has an unknown kind of field"),
        };
        Ok(Some((key >> 3, field)))
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn unzigzag(value: u64) -> i64 {
    ((value >> 1) as i64) ^ -((value & 1) as i64)
}

pub fn parse_tile(bytes: &[u8]) -> Result<Tile, &'static str> {
    let mut reader = Reader(bytes);
    let mut tile = Tile::default();
    while let Some((number, field)) = reader.field()? {
        if let (3, Field::Bytes(bytes)) = (number, field) {
            tile.layers.push(layer(bytes)?);
        }
    }
    Ok(tile)
}

fn layer(bytes: &[u8]) -> Result<TileLayer, &'static str> {
    let mut reader = Reader(bytes);
    let (mut name, mut extent) = (String::new(), 4096);
    let (mut features, mut keys, mut values) = (Vec::new(), Vec::new(), Vec::new());
    while let Some((number, field)) = reader.field()? {
        match (number, field) {
            (1, Field::Bytes(bytes)) => name = text(bytes),
            (2, Field::Bytes(bytes)) => features.push(bytes),
            (3, Field::Bytes(bytes)) => keys.push(text(bytes)),
            (4, Field::Bytes(bytes)) => values.push(value(bytes)?),
            (5, Field::Number(number)) => extent = u32::try_from(number).unwrap_or(4096).max(1),
            _ => {}
        }
    }
    let features = features.into_iter().map(|bytes| feature(bytes, &keys, &values)).collect::<Result<Vec<_>, _>>()?;
    Ok(TileLayer { name, extent, features })
}

fn value(bytes: &[u8]) -> Result<Value, &'static str> {
    let mut reader = Reader(bytes);
    let mut out = Value::Null;
    while let Some((number, field)) = reader.field()? {
        out = match (number, field) {
            (1, Field::Bytes(bytes)) => Value::String(text(bytes)),
            (2, Field::Fixed32(bits)) => Value::from(f64::from(f32::from_bits(bits))),
            (3, Field::Fixed64(bits)) => Value::from(f64::from_bits(bits)),
            (4, Field::Number(number)) => Value::from(number as i64),
            (5, Field::Number(number)) => Value::from(number),
            (6, Field::Number(number)) => Value::from(unzigzag(number)),
            (7, Field::Number(number)) => Value::Bool(number != 0),
            _ => out,
        };
    }
    Ok(out)
}

fn packed(bytes: &[u8]) -> Vec<u64> {
    let mut reader = Reader(bytes);
    std::iter::from_fn(|| reader.varint()).collect()
}

fn feature(bytes: &[u8], keys: &[String], values: &[Value]) -> Result<Feature, &'static str> {
    let mut reader = Reader(bytes);
    let mut out = Feature { id: None, geometry: Geometry::Unknown, properties: Map::new(), paths: Vec::new() };
    let mut commands = Vec::new();
    while let Some((number, field)) = reader.field()? {
        match (number, field) {
            (1, Field::Number(id)) => out.id = Some(id),
            (2, Field::Bytes(bytes)) => {
                for pair in packed(bytes).chunks_exact(2) {
                    if let [key, value] = pair
                        && let Some(key) = keys.get(*key as usize)
                        && let Some(value) = values.get(*value as usize)
                    {
                        out.properties.insert(key.clone(), value.clone());
                    }
                }
            }
            (3, Field::Number(kind)) => {
                out.geometry = match kind {
                    1 => Geometry::Point,
                    2 => Geometry::Line,
                    3 => Geometry::Polygon,
                    _ => Geometry::Unknown,
                }
            }
            (4, Field::Bytes(bytes)) => commands = packed(bytes),
            _ => {}
        }
    }
    out.paths = paths(&commands, out.geometry);
    Ok(out)
}

fn paths(commands: &[u64], geometry: Geometry) -> Vec<Vec<(f32, f32)>> {
    let mut out: Vec<Vec<(f32, f32)>> = Vec::new();
    let (mut x, mut y) = (0_i64, 0_i64);
    let mut rest = commands.iter();
    while let Some(command) = rest.next() {
        let (id, count) = (command & 7, command >> 3);
        if id == 7 {
            if let Some(path) = out.last_mut()
                && let Some(first) = path.first().copied()
            {
                path.push(first);
            }
            continue;
        }
        for _ in 0..count {
            let (Some(dx), Some(dy)) = (rest.next(), rest.next()) else { return out };
            x = x.saturating_add(unzigzag(*dx));
            y = y.saturating_add(unzigzag(*dy));
            let point = (x as f32, y as f32);
            // Each point of a multipoint and each start of a line begins a path.
            if id == 1 || geometry == Geometry::Point || out.is_empty() {
                out.push(vec![point]);
            } else if let Some(path) = out.last_mut() {
                path.push(point);
            }
        }
    }
    out
}
