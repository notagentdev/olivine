use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::*;

fn text(value: &str) -> crate::expr::Value {
    crate::expr::Value::Text(value.into())
}

#[test]
fn every_format_of_map_coordinates_and_the_wrong_ones() {
    use crate::expr::Value::{List, Null, Number};
    let at = |lat, lng| Some(LatLng { lat, lng });
    assert_eq!(coordinates(&text("48.85, 2.29")), at(48.85, 2.29));
    assert_eq!(coordinates(&text("[48.85,2.29]")), at(48.85, 2.29));
    assert_eq!(coordinates(&text("34.1 N, -118.2 E")), at(34.1, -118.2));
    assert_eq!(coordinates(&List([text("48.85"), text("2.29")].into())), at(48.85, 2.29));
    assert_eq!(coordinates(&List([Number(-1.), Number(2.), Number(3.)].into())), at(-1., 2.));
    for wrong in [
        text(""),
        text("48.85"),
        text("north, south"),
        text("91, 0"),
        text("0, 181"),
        Number(3.),
        Null,
        List([Number(1.)].into()),
    ] {
        assert_eq!(coordinates(&wrong), None, "{wrong:?}");
    }
}

#[test]
fn a_map_place_projects_and_comes_back() {
    let place = LatLng { lat: 48.85837, lng: 2.29448 };
    let (x, y) = place.project();
    let back = LatLng::unproject(x, y);
    assert!((back.lat - place.lat).abs() < 1e-9 && (back.lng - place.lng).abs() < 1e-9);
    assert_eq!(LatLng { lat: 0., lng: 0. }.project(), (0.5, 0.5));
    assert_eq!(place.text(), "48.85837, 2.29448");
}

#[test]
fn a_map_tile_address_takes_every_placeholder() {
    let tile = TileId { z: 3, x: 1, y: 2 };
    assert_eq!(tile_address("https://{s}.x/{z}/{x}/{y}{r}.png", tile, true), "https://a.x/3/1/2@2x.png");
    assert_eq!(tile_address("https://x/{z}/{x}/{-y}{r}", tile, false), "https://x/3/1/5");
}

fn holds(filter: Value, properties: &Map<String, Value>) -> bool {
    let context = Context { zoom: 10., geometry: Geometry::Line, properties, id: Some(7), density: 0. };
    filter_matches(&filter, &context)
}

#[test]
fn a_style_filter_in_both_forms() {
    let properties = json!({"class": "primary", "rank": 3}).as_object().cloned().unwrap();
    for yes in [
        json!(["==", "class", "primary"]),
        json!(["in", "class", "primary", "minor"]),
        json!(["!in", "class", "path"]),
        json!(["all", ["==", "$type", "LineString"], ["<=", "rank", 3]]),
        json!(["==", ["get", "class"], "primary"]),
        json!(["match", ["geometry-type"], ["LineString", "MultiLineString"], true, false]),
        json!(["in", ["get", "class"], ["literal", ["primary"]]]),
        json!(["has", "rank"]),
        json!(["!has", "name"]),
    ] {
        assert!(holds(yes.clone(), &properties), "{yes}");
    }
    for no in [json!(["!=", "class", "primary"]), json!(["none", ["has", "rank"]]), json!([">", "rank", 3])] {
        assert!(!holds(no.clone(), &properties), "{no}");
    }
}

#[test]
fn a_style_expression_of_each_family() {
    let properties = json!({"name": "Seine", "h": 12}).as_object().cloned().unwrap();
    let context = Context { zoom: 10., geometry: Geometry::Point, properties: &properties, id: None, density: 0. };
    for (expression, wanted) in [
        (json!(["concat", ["upcase", ["get", "name"]], "!"]), json!("SEINE!")),
        (json!(["interpolate", ["linear"], ["zoom"], 5, 1, 15, 3]), json!(2.0)),
        (json!({"stops": [[5, 1], [15, 3]]}), json!(2.0)),
        (json!({"base": 2, "stops": [[9, 0], [11, 3]]}), json!(1.0)),
        (json!(["step", ["zoom"], "a", 9, "b", 11, "c"]), json!("b")),
        (json!(["case", ["has", "name"], ["get", "name"], "x"]), json!("Seine")),
        (json!(["coalesce", ["get", "none"], ["get", "h"]]), json!(12)),
        (json!(["let", "v", 4, ["*", ["var", "v"], ["var", "v"]]]), json!(16.0)),
        (json!(["to-string", ["get", "h"]]), json!("12")),
        (json!(["interpolate", ["linear"], ["zoom"], 5, "#000000", 15, "#ffffff"]), json!("rgba(128,128,128,1)")),
        (json!(["slice", ["get", "name"], 0, 2]), json!("Se")),
        (json!(["number-format", 3.14159, {"max-fraction-digits": 2}]), json!("3.14")),
    ] {
        assert_eq!(evaluate(&expression, &context), wanted, "{expression}");
    }
}

#[test]
fn the_three_map_styles_of_openfreemap_parse_without_an_unknown_layer_or_expression() {
    for (name, style) in [
        ("positron", include_str!("fixtures/positron.json")),
        ("dark", include_str!("fixtures/dark.json")),
        ("liberty", include_str!("fixtures/liberty.json")),
    ] {
        let style = parse_style(&serde_json::from_str(style).unwrap()).unwrap();
        assert!(!style.layers.is_empty() && !style.sources.is_empty());
        let mut unknown = BTreeSet::new();
        for layer in &style.layers {
            let kinds =
                ["background", "fill", "line", "symbol", "circle", "raster", "fill-extrusion", "heatmap", "hillshade"];
            assert!(kinds.contains(&layer.kind.as_str()), "{name}: layer {}", layer.kind);
            for value in layer.filter.iter().chain(layer.paint.values()).chain(layer.layout.values()) {
                unknown_operators(value, &mut unknown);
            }
        }
        assert!(unknown.is_empty(), "{name}: {unknown:?}");
    }
}

/// A protocol buffer field.
fn field(number: u64, bytes: &[u8]) -> Vec<u8> {
    let mut out = varint(number << 3 | 2);
    out.extend(varint(bytes.len() as u64));
    out.extend(bytes);
    out
}

fn varint(mut value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
    out
}

#[test]
fn a_vector_tile_reads_its_layers_features_and_geometry() {
    // A square with one tag: move to (1, 1), line to (+2, 0), (0, +2), (-2, 0), close.
    let commands: Vec<u8> = [9, 2, 2, 26, 4, 0, 0, 4, 3, 0, 15].iter().flat_map(|value| varint(*value)).collect();
    let mut feature = field(2, &[0, 0]);
    feature.extend([0x18, 3]);
    feature.extend(field(4, &commands));
    let mut layer = field(1, b"water");
    layer.extend(field(2, &feature));
    layer.extend(field(3, b"class"));
    layer.extend(field(4, &field(1, b"lake")));
    layer.extend([0x28, 0x80, 0x20]);
    let tile = parse_tile(&field(3, &layer)).unwrap();
    let layer = tile.layer("water").unwrap();
    assert_eq!(layer.extent, 4096);
    let feature = &layer.features[0];
    assert_eq!(feature.geometry, Geometry::Polygon);
    assert_eq!(feature.properties["class"], "lake");
    assert_eq!(feature.paths, vec![vec![(1., 1.), (3., 1.), (3., 3.), (1., 3.), (1., 1.)]]);
    assert!(parse_tile(&[0x1a, 0x05, 0x01]).is_err());
}
