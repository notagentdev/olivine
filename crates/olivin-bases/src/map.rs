//! The data of a map view: coordinates, the projection, tile addresses, styles and vector tiles.

mod expression;
mod mvt;
mod style;

use olivin_vault::Moment;

use crate::expr::{self, Scope, Value};
use crate::{FileRecord, Files};

pub use csscolorparser::Color;
pub use expression::{Context, evaluate, filter_matches, unknown_operators};
pub use mvt::{Feature, Geometry, Tile, TileLayer, parse_tile};
pub use style::{Layer, Source, Style, parse_style};

/// The latitude beyond which the projection of web maps has no place.
pub const MAX_LATITUDE: f64 = 85.051_128_779_806_59;

/// A latitude and a longitude.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LatLng {
    pub lat: f64,
    pub lng: f64,
}

impl LatLng {
    pub fn new(lat: f64, lng: f64) -> Option<Self> {
        ((-90. ..=90.).contains(&lat) && (-180. ..=180.).contains(&lng)).then_some(Self { lat, lng })
    }

    /// The place on the flat world: both axes from 0 to 1, north and west at 0.
    pub fn project(self) -> (f64, f64) {
        let lat = self.lat.clamp(-MAX_LATITUDE, MAX_LATITUDE).to_radians();
        let y = 0.5 - (lat.tan() + 1. / lat.cos()).ln() / std::f64::consts::TAU;
        ((self.lng + 180.) / 360., y)
    }

    pub fn unproject(x: f64, y: f64) -> Self {
        let lat = (std::f64::consts::PI * (1. - 2. * y)).sinh().atan().to_degrees();
        Self { lat, lng: (x.rem_euclid(1.)) * 360. - 180. }
    }

    /// `lat, lng` with five places, about a metre.
    pub fn text(self) -> String {
        format!("{}, {}", round5(self.lat), round5(self.lng))
    }

    /// The two texts a list property keeps.
    pub fn parts(self) -> [String; 2] {
        [round5(self.lat).to_string(), round5(self.lng).to_string()]
    }
}

fn round5(value: f64) -> f64 {
    (value * 100_000.).round() / 100_000.
}

/// The number a coordinate starts with, as the Maps plugin reads it: `34.1 N` is 34.1.
fn leading_number(text: &str) -> Option<f64> {
    let text = text.trim();
    let end = text
        .char_indices()
        .find(|(index, c)| !(c.is_ascii_digit() || *c == '.' || (*index == 0 && matches!(c, '-' | '+'))))
        .map_or(text.len(), |(index, _)| index);
    text.get(..end)?.parse().ok()
}

fn part(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => Some(*number).filter(|number| number.is_finite()),
        Value::Text(text) => leading_number(text),
        _ => None,
    }
}

/// The place a property or a formula gives: a text `lat, lng` or a list of two.
pub fn coordinates(value: &Value) -> Option<LatLng> {
    let (lat, lng) = match value {
        Value::List(items) => (part(items.first()?)?, part(items.get(1)?)?),
        Value::Text(text) => {
            let text = text.trim().trim_start_matches('[').trim_end_matches(']');
            let mut parts = text.split(',');
            (leading_number(parts.next()?)?, leading_number(parts.next()?)?)
        }
        _ => return None,
    };
    LatLng::new(lat, lng)
}

/// The `center` of a map view: a formula, or the text `lat, lng`.
pub fn center(text: &str, files: &dyn Files, this: Option<&FileRecord>, now: Moment) -> Option<LatLng> {
    if let Some(place) = coordinates(&Value::Text(text.into())) {
        return Some(place);
    }
    let expression = expr::parse(text).ok()?;
    let mut scope = Scope::new(files, now);
    scope.this = this;
    scope.row = this;
    coordinates(&expression.eval(&scope))
}

/// Any CSS colour.
pub fn parse_color(text: &str) -> Option<Color> {
    csscolorparser::parse(text).ok()
}

/// What a tile address is filled with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TileId {
    pub z: u8,
    pub x: u32,
    pub y: u32,
}

/// Fills `{z}`, `{x}`, `{y}`, `{-y}`, `{s}` and `{r}` of a tile address.
pub fn tile_address(template: &str, tile: TileId, retina: bool) -> String {
    let flipped = (1_u64 << tile.z).saturating_sub(1).saturating_sub(u64::from(tile.y));
    let server = ["a", "b", "c"].get((tile.x + tile.y) as usize % 3).copied().unwrap_or("a");
    template
        .replace("{z}", &tile.z.to_string())
        .replace("{x}", &tile.x.to_string())
        .replace("{y}", &tile.y.to_string())
        .replace("{-y}", &flipped.to_string())
        .replace("{s}", server)
        .replace("{r}", if retina { "@2x" } else { "" })
}

/// True for an address that names tiles itself; any other is a TileJSON or a style document.
pub fn is_template(address: &str) -> bool {
    address.contains("{x}") && address.contains("{z}")
}

#[cfg(test)]
mod tests;
