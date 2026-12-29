use std::sync::Arc;

use gpui::{Bounds, Entity, Modifiers, MouseButton, ScrollDelta, ScrollWheelEvent, TestAppContext, VisualTestContext};
use gpui::{point, px, size};
use olivin_bases::expr::Value;
use olivin_bases::map::LatLng;
use olivin_bases::model::{BaseFile, View};

use super::*;
use crate::tests::{events, open, paint, path, result, row};

fn view(extra: &str) -> View {
    let yaml = format!(
        "views:\n  - type: map\n    coordinates: note.at\n    markerIcon: note.icon\n    markerColor: note.color\n{extra}"
    );
    BaseFile::parse(&yaml).unwrap().views.remove(0)
}

fn places(rows: &[(&str, &str)]) -> olivin_bases::query::ViewResult {
    let rows = rows
        .iter()
        .map(|(name, at)| {
            let cells = vec![Value::Text((*at).into()), Value::Text("map-pin".into()), Value::Text("red".into())];
            row(name, cells)
        })
        .collect();
    result(&["note.at", "note.icon", "note.color"], rows)
}

fn camera(base: &Entity<BaseView>, cx: &mut VisualTestContext) -> MapCamera {
    cx.read(|app| base.read(app).map_camera())
}

fn marker(base: &Entity<BaseView>, cx: &mut VisualTestContext, name: &str) -> Point<Pixels> {
    cx.read(|app| base.read(app).marker_position(&path(name))).unwrap()
}

fn click_at(cx: &mut VisualTestContext, at: Point<Pixels>, modifiers: Modifiers) {
    cx.simulate_click(at, modifiers);
    cx.run_until_parked();
}

const TWO: [(&str, &str); 2] = [("Paris.md", "48.85, 2.35"), ("Lyon.md", "45.76, 4.83")];
const STYLE_ADDRESS: &str = "http://t/style.json";

#[gpui::test]
fn map_drag_wheel_double_click_and_keys_move_and_zoom(cx: &mut TestAppContext) {
    let (base, cx) = open(view(""), places(&TWO), cx);
    paint(&base, cx);
    let start = camera(&base, cx);
    let (from, to) = (point(px(100.), px(100.)), point(px(160.), px(130.)));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    let dragged = camera(&base, cx);
    assert!(dragged.center.0 < start.center.0 && dragged.center.1 < start.center.1);

    cx.simulate_event(ScrollWheelEvent {
        position: from,
        delta: ScrollDelta::Pixels(point(px(0.), px(120.))),
        ..Default::default()
    });
    assert!((camera(&base, cx).zoom - dragged.zoom - 1.).abs() < 1e-6);
    let zoom = camera(&base, cx).zoom;
    cx.simulate_event(gpui::MouseDownEvent { position: from, click_count: 2, ..Default::default() });
    cx.simulate_event(gpui::MouseUpEvent { position: from, click_count: 2, ..Default::default() });
    assert!((camera(&base, cx).zoom - zoom - 1.).abs() < 1e-6);
    let zoom = camera(&base, cx).zoom;
    cx.simulate_keystrokes("+");
    assert!((camera(&base, cx).zoom - zoom - 1.).abs() < 1e-6);
    cx.simulate_keystrokes("-");
    assert!((camera(&base, cx).zoom - zoom).abs() < 1e-6);
    // Each arrow moves the map one way: left shows what lies to the west.
    for (key, x, y) in [("left", -1., 0.), ("right", 1., 0.), ("up", 0., -1.), ("down", 0., 1.)] {
        let before = camera(&base, cx).center;
        cx.simulate_keystrokes(key);
        let after = camera(&base, cx).center;
        let moved = (after.0 - before.0, after.1 - before.1);
        assert!(moved.0 * x + moved.1 * y > 0., "{key}: {moved:?}");
        assert!((moved.0 * y).abs() < 1e-12 && (moved.1 * x).abs() < 1e-12, "{key}: {moved:?}");
    }
}

#[gpui::test]
fn map_settings_place_the_camera_and_hold_the_zoom(cx: &mut TestAppContext) {
    let (base, cx) = open(view("    defaultZoom: 5\n    minZoom: 4\n    maxZoom: 6\n"), places(&TWO), cx);
    base.update(cx, |base, cx| base.set_map_center(LatLng::new(10., 20.), cx));
    paint(&base, cx);
    paint(&base, cx);
    let at = camera(&base, cx);
    assert_eq!(at.zoom, 5.);
    assert_eq!(at.center, LatLng { lat: 10., lng: 20. }.project());
    cx.update(|window, app| window.focus(&base.read(app).focus));
    cx.simulate_keystrokes("+ + +");
    assert_eq!(camera(&base, cx).zoom, 6.);
    cx.simulate_keystrokes("- - - - -");
    assert_eq!(camera(&base, cx).zoom, 4.);
}

#[gpui::test]
fn map_markers_hover_open_and_list_those_over_each_other(cx: &mut TestAppContext) {
    let rows = [("Paris.md", "48.85, 2.35"), ("Twin.md", "48.85, 2.35"), ("Lyon.md", "45.76, 4.83")];
    let (base, cx) = open(view(""), places(&rows), cx);
    paint(&base, cx);
    let log = events(&base, cx);
    let lyon = marker(&base, cx, "Lyon.md");
    cx.simulate_mouse_move(lyon, None, Modifiers::default());
    paint(&base, cx);
    assert!(cx.debug_bounds("base-map-card:Lyon.md").is_some());
    click_at(cx, lyon, Modifiers::default());
    click_at(cx, lyon, Modifiers::secondary_key());
    let paris = marker(&base, cx, "Paris.md");
    click_at(cx, paris, Modifiers::default());
    paint(&base, cx);
    let twin = cx.debug_bounds("base-map-list:Twin.md").expect("a list of both").center();
    click_at(cx, twin, Modifiers::default());
    let opened: Vec<_> = log
        .borrow()
        .iter()
        .filter_map(|event| match event {
            BaseViewEvent::Open { path, new_tab } => Some((path.as_str().to_owned(), *new_tab)),
            _ => None,
        })
        .collect();
    assert_eq!(opened, [("Lyon.md".into(), false), ("Lyon.md".into(), true), ("Twin.md".into(), false)]);

    cx.simulate_mouse_down(lyon, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_down(point(px(5.), px(400.)), MouseButton::Right, Modifiers::default());
    let log = log.borrow();
    let menus: Vec<_> = log
        .iter()
        .filter_map(|event| match event {
            BaseViewEvent::Menu { menu, .. } => Some(menu),
            _ => None,
        })
        .collect();
    assert!(matches!(menus[0], BaseMenu::Marker { path, .. } if path.as_str() == "Lyon.md"));
    assert!(matches!(menus[1], BaseMenu::Place { .. }));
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

fn field(number: u64, bytes: &[u8]) -> Vec<u8> {
    let mut out = varint(number << 3 | 2);
    out.extend(varint(bytes.len() as u64));
    out.extend(bytes);
    out
}

/// A layer with one feature of the kind `geometry` across the middle of the tile.
fn layer(name: &str, geometry: u8) -> Vec<u8> {
    let zig = |value: i64| ((value << 1) ^ (value >> 63)) as u64;
    let mut commands = vec![9, zig(1000), zig(1000)];
    if geometry > 1 {
        commands.extend([18, zig(2000), zig(0), zig(0), zig(2000)]);
    }
    if geometry == 3 {
        commands.push(15);
    }
    let commands: Vec<u8> = commands.into_iter().flat_map(varint).collect();
    let mut feature = vec![0x18, geometry];
    feature.extend(field(4, &commands));
    let mut out = field(1, name.as_bytes());
    out.extend(field(2, &feature));
    field(3, &out)
}

fn picture() -> Arc<[u8]> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_fn(16, 16, |x, y| image::Rgba([x as u8 * 16, y as u8 * 16, 128, 255]))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner().into()
}

const STYLE: &str = r##"{
  "sources": {
    "v": {"type": "vector", "url": "http://t/v.json"},
    "r": {"type": "raster", "tiles": ["http://t/r/{z}/{x}/{y}"], "tileSize": 256},
    "d": {"type": "raster-dem", "tiles": ["http://t/d/{z}/{x}/{y}"], "tileSize": 256}
  },
  "layers": [
    {"id": "1", "type": "background", "paint": {"background-color": "#eee"}},
    {"id": "2", "type": "raster", "source": "r", "paint": {"raster-opacity": 0.5}},
    {"id": "3", "type": "hillshade", "source": "d"},
    {"id": "4", "type": "fill", "source": "v", "source-layer": "area", "paint": {"fill-color": "#0f0"}},
    {"id": "5", "type": "line", "source": "v", "source-layer": "road", "paint": {"line-width": 3, "line-dasharray": [2, 1]}},
    {"id": "6", "type": "circle", "source": "v", "source-layer": "poi", "paint": {"circle-radius": 4}},
    {"id": "7", "type": "fill-extrusion", "source": "v", "source-layer": "area", "paint": {"fill-extrusion-height": 30000}},
    {"id": "8", "type": "heatmap", "source": "v", "source-layer": "poi"},
    {"id": "9", "type": "symbol", "source": "v", "source-layer": "poi", "layout": {"text-field": "Name"}}
  ]
}"##;

#[gpui::test]
fn map_tiles_of_a_style_with_each_layer_are_asked_for_after_consent_and_painted(cx: &mut TestAppContext) {
    let (base, cx) = open(view("    mapTiles: [\"http://t/style.json\"]\n    defaultZoom: 2\n"), places(&TWO), cx);
    paint(&base, cx);
    let log = events(&base, cx);
    let asked = || -> Vec<String> {
        log.borrow()
            .iter()
            .filter_map(|event| match event {
                BaseViewEvent::Fetch(addresses) => Some(addresses.clone()),
                _ => None,
            })
            .flatten()
            .collect()
    };
    paint(&base, cx);
    assert!(asked().is_empty(), "nothing before the consent");
    let consent = cx.debug_bounds("base-map-consent").unwrap().center();
    click_at(cx, consent, Modifiers::default());
    assert!(log.borrow().iter().any(|event| matches!(event, BaseViewEvent::MapConsent)));

    base.update(cx, |base, cx| base.set_map_consent(true, cx));
    // Style, then TileJSON, then tiles: each answer lets the next be named.
    let mut answered = std::collections::HashSet::new();
    for _ in 0..6 {
        paint(&base, cx);
        let answers: Vec<_> = asked()
            .into_iter()
            .filter(|address| answered.insert(address.clone()))
            .map(|address| {
                let bytes: Arc<[u8]> = if address.ends_with("style.json") {
                    STYLE.as_bytes().into()
                } else if address.ends_with("v.json") {
                    br#"{"tiles": ["http://t/v/{z}/{x}/{y}"], "attribution": "<a>OSM</a>", "maxzoom": 14}"#
                        .as_slice()
                        .into()
                } else if address.contains("/v/") {
                    let mut tile = layer("area", 3);
                    tile.extend(layer("road", 2));
                    tile.extend(layer("poi", 1));
                    tile.into()
                } else {
                    picture()
                };
                (address, Ok(bytes))
            })
            .collect();
        base.update(cx, |base, cx| base.set_map_resources(answers, cx));
    }
    paint(&base, cx);
    for part in ["style.json", "v.json", "/v/", "/r/", "/d/"] {
        assert!(asked().iter().any(|address| address.contains(part)), "{part}");
    }
    let ops = base.update_in(cx, |base, window, cx| {
        let bounds = Bounds::new(point(px(0.), px(0.)), size(px(960.), px(500.)));
        base.map_scene(bounds, &["http://t/style.json".to_owned()], window, cx)
    });
    let count = |wanted: fn(&Op) -> bool| ops.iter().filter(|op| wanted(op)).count();
    assert!(count(|op| matches!(op, Op::Quad(_))) > 2, "background, circles and markers");
    assert!(count(|op| matches!(op, Op::Path(..))) > 2, "fill, line and extrusion");
    assert!(count(|op| matches!(op, Op::Image(..))) > 2, "raster, hillshade and heatmap");
    assert!(count(|op| matches!(op, Op::Text(..))) > 0, "labels");
    assert!(cx.debug_bounds("base-map-attribution").is_some());
    assert!(cx.debug_bounds("base-map-problem").is_none());

    // Late duplicate and unsolicited failures must not replace the loaded style or start retries.
    base.update(cx, |base, cx| {
        base.set_map_resources(
            vec![
                ("http://t/style.json".to_owned(), Err("late failure".into())),
                ("http://t/unrequested".to_owned(), Err("unrequested failure".into())),
            ],
            cx,
        );
    });
    paint(&base, cx);
    assert!(cx.debug_bounds("base-map-problem").is_none());
    assert!(cx.debug_bounds("base-map-attribution").is_some());
}

#[gpui::test]
fn map_with_10_000_markers_moves_in_the_budget_of_a_frame(cx: &mut TestAppContext) {
    let names: Vec<(String, String)> = (0..10_000)
        .map(|i| (format!("{i}.md"), format!("{}, {}", 40. + f64::from(i % 100) * 0.1, f64::from(i / 100) * 0.1)))
        .collect();
    let rows: Vec<_> = names.iter().map(|(name, at)| (name.as_str(), at.as_str())).collect();
    let (base, cx) = open(view(""), places(&rows), cx);
    paint(&base, cx);
    let bounds = Bounds::new(point(px(0.), px(0.)), size(px(960.), px(500.)));
    base.update_in(cx, |base, window, cx| base.map_scene(bounds, &[], window, cx));
    let started = std::time::Instant::now();
    let ops = base.update_in(cx, |base, window, cx| {
        base.map.camera.pan((5., 5.));
        base.map_scene(bounds, &[], window, cx)
    });
    let took = started.elapsed();
    assert!(ops.len() > 10_000);
    // A debug build: several times as slow as what ships.
    assert!(took < std::time::Duration::from_millis(100), "{took:?}");
}

/// A style whose tiles of every kind are answered is panned over for a long while: what the view keeps
/// stays bounded, and the heatmap, which is of one camera only, lives for one frame.
#[gpui::test]
fn map_tiles_out_of_sight_are_let_go_and_a_heatmap_picture_lives_one_frame(cx: &mut TestAppContext) {
    let (base, cx) = open(view("    mapTiles: [\"http://t/style.json\"]\n    defaultZoom: 12\n"), places(&TWO), cx);
    paint(&base, cx);
    let log = events(&base, cx);
    base.update(cx, |base, cx| base.set_map_consent(true, cx));
    let mut answered = std::collections::HashSet::new();
    let mut pictures_of_a_frame = 0;
    for _ in 0..120 {
        // The tiles the camera stands on are answered before the frame that paints them, so the
        // pavement, the roads and the heatmap are drawn from them.
        for _ in 0..2 {
            let asked: Vec<String> = log
                .borrow()
                .iter()
                .filter_map(|event| match event {
                    BaseViewEvent::Fetch(addresses) => Some(addresses.clone()),
                    _ => None,
                })
                .flatten()
                .collect();
            let answers: Vec<_> = asked
                .into_iter()
                .filter(|address| answered.insert(address.clone()))
                .map(|address| {
                    let bytes: Arc<[u8]> = if address.ends_with("style.json") {
                        STYLE.as_bytes().into()
                    } else if address.ends_with("v.json") {
                        br#"{"tiles": ["http://t/v/{z}/{x}/{y}"], "maxzoom": 14}"#.as_slice().into()
                    } else if address.contains("/v/") {
                        let mut tile = layer("area", 3);
                        tile.extend(layer("road", 2));
                        tile.extend(layer("poi", 1));
                        tile.into()
                    } else {
                        picture()
                    };
                    (address, Ok(bytes))
                })
                .collect();
            base.update(cx, |base, cx| base.set_map_resources(answers, cx));
            paint(&base, cx);
        }
        let (_, _, _, temps) = base.update(cx, |base, _| base.map.resources.borrow().kept_counts());
        pictures_of_a_frame = pictures_of_a_frame.max(temps);
        // A pan of many tiles between frames: entirely other tiles come into sight at this zoom, and
        // the tiles left behind are let go.
        base.update(cx, |base, _| base.map.camera.pan((4096., 1024.)));
    }
    let (held, made, passed, _) = base.update(cx, |base, _| base.map.resources.borrow().kept_counts());
    // HELD_MOST, MADE_MOST and PASSED_MOST in map_draw.
    assert!(held <= 512, "{held} tiles");
    assert!(made <= 128, "{made} copies");
    assert!(passed <= 1024, "{passed} filtered tiles");
    // Tiles that went out of sight were let go, not kept for the whole session.
    assert!(held < answered.len(), "{} tiles, {} fetched", held, answered.len());
    // One heatmap image for each tile in sight; none of them outlives the frame that paints it.
    assert!((1..=32).contains(&pictures_of_a_frame), "{pictures_of_a_frame} heatmap pictures in one frame");
}

/// A server that is down is asked again a few times, further apart each time, and then left alone.
#[gpui::test]
fn a_failed_tile_answer_is_asked_for_again_and_then_left_alone(cx: &mut TestAppContext) {
    let (base, cx) = open(view("    mapTiles: [\"http://t/style.json\"]\n"), places(&TWO), cx);
    paint(&base, cx);
    let log = events(&base, cx);
    base.update(cx, |base, cx| base.set_map_consent(true, cx));
    let asked = || log.borrow().iter().filter(|event| matches!(event, BaseViewEvent::Fetch(_))).count();
    paint(&base, cx);
    assert_eq!(asked(), 1, "the style is asked for once");
    let refuse = |base: &Entity<BaseView>, cx: &mut VisualTestContext| {
        base.update(cx, |base, cx| {
            base.set_map_resources(vec![(STYLE_ADDRESS.to_owned(), Err("no network".into()))], cx)
        });
    };
    refuse(&base, cx);
    paint(&base, cx);
    assert_eq!(asked(), 1, "a failed answer is not asked for again at once");
    // After a wait the view lets the failure go, and the next frame asks again.
    cx.executor().advance_clock(std::time::Duration::from_secs(10));
    paint(&base, cx);
    assert_eq!(asked(), 2, "it is asked for again after a while");
    for _ in 0..8 {
        refuse(&base, cx);
        cx.executor().advance_clock(std::time::Duration::from_secs(10));
        paint(&base, cx);
    }
    assert_eq!(asked(), 5, "asked once, then RETRIES_MOST times");
}
