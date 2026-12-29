//! The map layout: a marker for each file with coordinates, over tiles the host loads.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::FluentBuilder;
use gpui::{
    App, Bounds, Context, Font, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, ScrollWheelEvent, SharedString,
    StatefulInteractiveElement, Styled, TextRun, Window, canvas, div, fill, point, px, quad, size,
};
use lucide_icons::{Icon, LUCIDE_FONT_BYTES};
use olivin_bases::expr::Value;
use olivin_bases::map::{self, LatLng};
use olivin_bases::query::ViewResult;
use olivin_core::VaultPath;
use olivin_ui::{FONT_UI_SMALLER, Hue, RADIUS_M, theme};

use crate::map_draw::{self, Op, Resources};
use crate::{BaseMenu, BaseView, BaseViewEvent};

/// The side of the world in pixels at zoom 0, as MapLibre counts.
const WORLD: f64 = 512.;
const MARKER: f32 = 12.;
/// How far a press may move and still be a click.
const SLACK: f32 = 4.;
const KEY_PAN: f32 = 80.;
/// A failed tile answer is asked for again after this, twice as long each time.
const RETRY_AFTER: Duration = Duration::from_millis(500);
/// How many times a failed answer is asked for again.
const RETRIES_MOST: usize = 4;
const LIGHT_STYLE: &str = "https://tiles.openfreemap.org/styles/positron";
const DARK_STYLE: &str = "https://tiles.openfreemap.org/styles/dark";

#[derive(Clone, Debug)]
pub(crate) struct Marker {
    pub path: VaultPath,
    pub at: LatLng,
    world: (f64, f64),
    icon: Option<char>,
    color: Option<String>,
    group: usize,
    row: usize,
}

/// Where the map looks: the middle in the flat world, and the zoom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapCamera {
    pub center: (f64, f64),
    pub zoom: f64,
}

impl Default for MapCamera {
    fn default() -> Self {
        Self { center: (0.5, 0.5), zoom: 1. }
    }
}

impl MapCamera {
    fn scale(self) -> f64 {
        WORLD * 2_f64.powf(self.zoom)
    }

    /// The pixel of a world place in a surface of this size.
    pub(crate) fn pixel(self, world: (f64, f64), size: (f32, f32)) -> (f32, f32) {
        let scale = self.scale();
        (
            ((world.0 - self.center.0) * scale) as f32 + size.0 / 2.,
            ((world.1 - self.center.1) * scale) as f32 + size.1 / 2.,
        )
    }

    pub(crate) fn world(self, pixel: (f32, f32), size: (f32, f32)) -> (f64, f64) {
        let scale = self.scale();
        (
            self.center.0 + f64::from(pixel.0 - size.0 / 2.) / scale,
            self.center.1 + f64::from(pixel.1 - size.1 / 2.) / scale,
        )
    }

    fn pan(&mut self, by: (f32, f32)) {
        let scale = self.scale();
        self.center.0 = (self.center.0 - f64::from(by.0) / scale).rem_euclid(1.);
        self.center.1 = (self.center.1 - f64::from(by.1) / scale).clamp(0., 1.);
    }

    /// Zooms so that the place under `pixel` stays there.
    fn zoom_about(&mut self, zoom: f64, pixel: (f32, f32), size: (f32, f32)) {
        let held = self.world(pixel, size);
        self.zoom = zoom;
        let now = self.world(pixel, size);
        self.center = ((self.center.0 + held.0 - now.0).rem_euclid(1.), (self.center.1 + held.1 - now.1).clamp(0., 1.));
    }
}

struct Press {
    start: (f32, f32),
    last: (f32, f32),
    moved: bool,
    clicks: usize,
}

#[derive(Default)]
pub(crate) struct MapState {
    pub(crate) camera: MapCamera,
    pub(crate) markers: Vec<Marker>,
    /// The settings the camera was set from; another one sets it again.
    placed: Option<(Option<(u64, u64)>, Option<u64>)>,
    center: Option<LatLng>,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    press: Option<Press>,
    hover: Option<usize>,
    /// The markers that lie over each other where the user pressed.
    list: Option<(Point<Pixels>, Vec<usize>)>,
    pub(crate) resources: Rc<RefCell<Resources>>,
    consent: bool,
    /// How many times a failed tile answer was asked for again, and whether one is on its way.
    retries: usize,
    waiting: bool,
    font_added: bool,
    release_registered: bool,
    attribution: SharedString,
    problem: Option<SharedString>,
}

/// `var(--color-…)` as the theme's colour, else any CSS colour.
fn marker_color(text: Option<&str>, cx: &App) -> gpui::Hsla {
    let colors = theme(cx);
    let Some(text) = text else { return colors.accent };
    if let Some(name) = text.trim().strip_prefix("var(").and_then(|rest| rest.strip_suffix(')')) {
        let name = name.split(',').next().unwrap_or(name).trim();
        let name = name.strip_prefix("--color-").or_else(|| name.strip_prefix("--")).unwrap_or(name);
        return Hue::from_name(name).map_or(colors.accent, |hue| colors.hue(hue));
    }
    map::parse_color(text).map_or(colors.accent, map_draw::hsla)
}

fn text_of(value: &Value) -> Option<String> {
    let text = value.display();
    let text = text.trim();
    (!matches!(value, Value::Error(_)) && !matches!(text, "" | "null" | "undefined")).then(|| text.to_owned())
}

fn icon_of(value: &Value) -> Option<char> {
    let name = text_of(value)?;
    let name = name.strip_prefix("lucide-").unwrap_or(&name);
    Icon::try_from(name).ok().map(Icon::unicode)
}

impl MapState {
    fn size(&self) -> (f32, f32) {
        let size = self.bounds.get().size;
        (size.width.into(), size.height.into())
    }

    fn local(&self, position: Point<Pixels>) -> (f32, f32) {
        let origin = self.bounds.get().origin;
        ((position.x - origin.x).into(), (position.y - origin.y).into())
    }

    /// The markers under a pixel, the topmost first.
    fn hits(&self, at: (f32, f32)) -> Vec<usize> {
        let size = self.size();
        (0..self.markers.len())
            .rev()
            .filter(|index| {
                self.markers.get(*index).is_some_and(|marker| {
                    let (x, y) = self.camera.pixel(marker.world, size);
                    (x - at.0).hypot(y - at.1) <= MARKER
                })
            })
            .collect()
    }
}

impl BaseView {
    pub(crate) fn map_columns(view: &olivin_bases::model::View) -> Vec<&str> {
        ["coordinates", "markerIcon", "markerColor"]
            .into_iter()
            .filter_map(|key| view.option_text(key).filter(|property| !property.is_empty()))
            .collect()
    }

    pub(crate) fn set_markers(&mut self, result: &ViewResult) {
        let column = |key: &str| {
            let property = self.view.option_text(key)?;
            result.columns.iter().position(|column| column.property == property)
        };
        let (place, icon, color) = (column("coordinates"), column("markerIcon"), column("markerColor"));
        let mut markers = Vec::new();
        for (group, entry) in result.groups.iter().enumerate() {
            for (row, data) in entry.rows.iter().enumerate() {
                let Some(at) = place.and_then(|i| data.cells.get(i)).and_then(map::coordinates) else { continue };
                markers.push(Marker {
                    path: data.path.clone(),
                    at,
                    world: at.project(),
                    icon: icon.and_then(|i| data.cells.get(i)).and_then(icon_of),
                    color: color.and_then(|i| data.cells.get(i)).and_then(text_of),
                    group,
                    row,
                });
            }
        }
        self.map.markers = markers;
        self.map.hover = None;
        self.map.list = None;
    }

    /// The `center` the host worked out from the view's formula.
    pub fn set_map_center(&mut self, center: Option<LatLng>, cx: &mut Context<Self>) {
        if self.map.center != center {
            self.map.center = center;
            cx.notify();
        }
    }

    /// Whether tiles may be asked for: the user said yes for this vault.
    pub fn set_map_consent(&mut self, consent: bool, cx: &mut Context<Self>) {
        if self.map.consent != consent {
            self.map.consent = consent;
            cx.notify();
        }
    }

    /// The answers to `BaseViewEvent::Fetch`.
    pub fn set_map_resources(&mut self, answers: Vec<(String, Result<Arc<[u8]>, String>)>, cx: &mut Context<Self>) {
        let mut failed = false;
        for (address, answer) in answers {
            let is_error = answer.is_err();
            if self.map.resources.borrow_mut().arrived(&address, answer) && is_error {
                failed = true;
            }
        }
        self.retry_later(failed, cx);
        cx.notify();
    }

    /// Asks for what failed again, a few times, further apart each time: a network that came back must
    /// not need a reload.
    fn retry_later(&mut self, failed: bool, cx: &mut Context<Self>) {
        if !failed {
            self.map.retries = 0;
            return;
        }
        if self.map.retries >= RETRIES_MOST || self.map.waiting {
            return;
        }
        self.map.retries += 1;
        let wait = RETRY_AFTER * (1u32 << (self.map.retries - 1));
        self.map.waiting = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |this, cx| {
                this.map.waiting = false;
                this.map.resources.borrow_mut().retry();
                cx.notify();
            });
        })
        .detach();
    }

    pub fn map_camera(&self) -> MapCamera {
        self.map.camera
    }

    /// Where the marker of a file is drawn, in the window; for tests.
    pub fn marker_position(&self, path: &VaultPath) -> Option<Point<Pixels>> {
        let marker = self.map.markers.iter().find(|marker| &marker.path == path)?;
        let (x, y) = self.map.camera.pixel(marker.world, self.map.size());
        Some(self.map.bounds.get().origin + point(px(x), px(y)))
    }

    fn zoom_limits(&self) -> (f64, f64) {
        let option = |key: &str, or: f64| self.view.option_number(key).unwrap_or(or).clamp(0., 24.);
        let least = option("minZoom", 0.);
        (least, option("maxZoom", 18.).max(least))
    }

    /// Sets the camera from the settings, once the size of the surface is known.
    fn place_camera(&mut self) {
        let size = self.map.size();
        if size.0 <= 0. || size.1 <= 0. {
            return;
        }
        let center = self.map.center;
        let first = self.view.option_number("defaultZoom");
        let wanted = (center.map(|c| (c.lat.to_bits(), c.lng.to_bits())), first.map(f64::to_bits));
        // Without settings the first markers decide, so wait for some.
        if self.map.placed == Some(wanted)
            || (self.map.placed.is_none()
                && self.result.total > 0
                && self.map.markers.is_empty()
                && center.is_none()
                && first.is_none())
        {
            return;
        }
        let (least, most) = self.zoom_limits();
        let mut bounds: Option<((f64, f64), (f64, f64))> = None;
        for marker in &self.map.markers {
            let (x, y) = marker.world;
            let (low, high) = bounds.unwrap_or(((x, y), (x, y)));
            bounds = Some(((low.0.min(x), low.1.min(y)), (high.0.max(x), high.1.max(y))));
        }
        let middle = bounds.map(|(low, high)| ((low.0 + high.0) / 2., (low.1 + high.1) / 2.));
        let fitting = bounds.map(|(low, high)| {
            let fit = |span: f64, room: f32| {
                if span <= 0. { 14. } else { (f64::from((room - 4. * MARKER).max(1.)) / (span * WORLD)).log2() }
            };
            fit(high.0 - low.0, size.0).min(fit(high.1 - low.1, size.1)).min(14.)
        });
        self.map.camera = MapCamera {
            center: center.map(LatLng::project).or(middle).unwrap_or((0.5, 0.5)),
            zoom: first.or(fitting).unwrap_or(1.).clamp(least, most),
        };
        self.map.placed = Some(wanted);
    }

    fn zoom_by(&mut self, steps: f64, at: Option<(f32, f32)>, cx: &mut Context<Self>) {
        let size = self.map.size();
        let (least, most) = self.zoom_limits();
        let zoom = (self.map.camera.zoom + steps).clamp(least, most);
        self.map.camera.zoom_about(zoom, at.unwrap_or((size.0 / 2., size.1 / 2.)), size);
        self.map.list = None;
        cx.notify();
    }

    pub(crate) fn map_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.secondary() || modifiers.alt {
            return;
        }
        let pan = match event.keystroke.key.as_str() {
            "left" => Some((KEY_PAN, 0.)),
            "right" => Some((-KEY_PAN, 0.)),
            "up" => Some((0., KEY_PAN)),
            "down" => Some((0., -KEY_PAN)),
            "+" | "=" => return self.zoom_by(1., None, cx),
            "-" => return self.zoom_by(-1., None, cx),
            "escape" => {
                self.map.list = None;
                None
            }
            _ => return,
        };
        if let Some(by) = pan {
            self.map.camera.pan(by);
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn map_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus);
        let at = self.map.local(event.position);
        if event.button == MouseButton::Right {
            let menu = match self.map.hits(at).first().and_then(|index| self.map.markers.get(*index)) {
                Some(marker) => BaseMenu::Marker { path: marker.path.clone(), at: marker.at },
                None => {
                    let (x, y) = self.map.camera.world(at, self.map.size());
                    BaseMenu::Place { at: LatLng::unproject(x, y), zoom: self.map.camera.zoom }
                }
            };
            cx.emit(BaseViewEvent::Menu { menu, position: event.position });
        } else {
            self.map.press = Some(Press { start: at, last: at, moved: false, clicks: event.click_count });
        }
        cx.stop_propagation();
    }

    fn map_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let at = self.map.local(event.position);
        if let Some(press) = &mut self.map.press {
            if event.pressed_button != Some(MouseButton::Left) {
                self.map.press = None;
                return;
            }
            press.moved |= (at.0 - press.start.0).hypot(at.1 - press.start.1) > SLACK;
            if press.moved {
                let by = (at.0 - press.last.0, at.1 - press.last.1);
                press.last = at;
                self.map.camera.pan(by);
                self.map.list = None;
                self.map.hover = None;
                cx.notify();
            }
            return;
        }
        let hover = self.map.hits(at).first().copied();
        if hover != self.map.hover {
            self.map.hover = hover;
            cx.notify();
        }
    }

    fn map_up(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(press) = self.map.press.take() else { return };
        if press.moved {
            return;
        }
        let at = self.map.local(event.position);
        let hits = self.map.hits(at);
        match hits.as_slice() {
            [] => {
                self.map.list = None;
                if press.clicks == 2 {
                    return self.zoom_by(1., Some(at), cx);
                }
            }
            [one] => self.open_marker(*one, event.modifiers.secondary(), cx),
            _ => self.map.list = Some((point(px(at.0), px(at.1)), hits)),
        }
        cx.notify();
    }

    fn open_marker(&mut self, index: usize, new_tab: bool, cx: &mut Context<Self>) {
        if let Some(marker) = self.map.markers.get(index) {
            cx.emit(BaseViewEvent::Open { path: marker.path.clone(), new_tab });
        }
    }

    fn map_scroll(&mut self, event: &ScrollWheelEvent, _: &mut Window, cx: &mut Context<Self>) {
        let dy: f32 = event.delta.pixel_delta(px(20.)).y.into();
        if dy != 0. {
            let at = self.map.local(event.position);
            self.zoom_by(f64::from(dy) / 120., Some(at), cx);
        }
        cx.stop_propagation();
    }

    /// The tile addresses of the view for the theme.
    fn tile_addresses(&self, dark: bool) -> Vec<String> {
        let mut addresses = if dark { self.view.option_texts("mapTilesDark") } else { Vec::new() };
        if addresses.is_empty() {
            addresses = self.view.option_texts("mapTiles");
        }
        if addresses.is_empty() {
            addresses.push(if dark { DARK_STYLE } else { LIGHT_STYLE }.into());
        }
        addresses
    }

    pub(crate) fn render_map(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.map.release_registered {
            self.map.release_registered = true;
            cx.on_release(|this, cx| this.map.resources.borrow_mut().release(cx)).detach();
        }
        if !self.map.font_added {
            self.map.font_added = true;
            // Without the font the markers keep their dot.
            let _ = cx.text_system().add_fonts(vec![std::borrow::Cow::Borrowed(LUCIDE_FONT_BYTES)]);
        }
        let colors = theme(cx).clone();
        let dark = colors.background.l < 0.5;
        let addresses = self.tile_addresses(dark);
        let size = self.map.size();
        let consent_host = (!self.map.consent).then(|| {
            let first = addresses.first().map(String::as_str).unwrap_or_default();
            let rest = first.split_once("://").map_or(first, |(_, rest)| rest);
            rest.split('/').next().unwrap_or(rest).to_owned()
        });

        let entity = cx.entity();
        let surface = canvas(
            move |bounds, window, cx| entity.update(cx, |this, cx| this.map_scene(bounds, &addresses, window, cx)),
            move |bounds, ops: Vec<Op>, window, cx| {
                window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                    for op in &ops {
                        op.paint(window, cx);
                    }
                });
            },
        )
        .absolute()
        .size_full();

        let hover = self.map.hover.filter(|_| self.map.press.is_none() && self.map.list.is_none());
        let card = hover.and_then(|index| {
            let marker = self.map.markers.get(index)?;
            let data = self.result.groups.get(marker.group)?.rows.get(marker.row)?;
            let (x, y) = self.map.camera.pixel(marker.world, size);
            let width = px(220.);
            let left = if x + 236. > size.0 { x - 232. } else { x + 16. };
            Some(
                crate::cards::card_surface(cx)
                    .absolute()
                    .left(px(left.max(0.)))
                    .top(px((y - 40.).max(0.)))
                    .w(width)
                    .debug_selector(|| format!("base-map-card:{}", data.path.as_str()))
                    .child(self.card_face(data, width, cx)),
            )
        });
        let list = self.map.list.as_ref().map(|(at, hits)| {
            let rows = hits.iter().filter_map(|index| {
                let marker = self.map.markers.get(*index)?;
                let index = *index;
                let path = marker.path.clone();
                Some(
                    div()
                        .id(("base-map-list-row", index))
                        .px(px(8.))
                        .py(px(3.))
                        .cursor_pointer()
                        .hover(|d| d.bg(colors.surface_hover))
                        .debug_selector(move || format!("base-map-list:{}", path.as_str()))
                        .child(SharedString::from(marker.path.stem().to_owned()))
                        .on_click(cx.listener(move |this, click: &gpui::ClickEvent, _, cx| {
                            this.map.list = None;
                            this.open_marker(index, click.modifiers().secondary(), cx);
                            cx.notify();
                        })),
                )
            });
            crate::cards::card_surface(cx)
                .id("base-map-list")
                .absolute()
                .left(at.x + px(12.))
                .top(at.y)
                .max_h(px((size.1 - f32::from(at.y)).max(80.)))
                .overflow_y_scroll()
                .occlude()
                .children(rows)
        });
        let consent = consent_host.map(|host| {
            div().absolute().top(px(8.)).left(px(8.)).right(px(8.)).flex().justify_center().child(
                crate::cards::card_surface(cx)
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(6.))
                    .occlude()
                    .child(format!("Load map tiles from {host}?"))
                    .child(
                        div()
                            .id("base-map-consent")
                            .debug_selector(|| "base-map-consent".into())
                            .px(px(8.))
                            .rounded(RADIUS_M)
                            .bg(colors.accent)
                            .text_color(colors.background)
                            .cursor_pointer()
                            .child("Load")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(BaseViewEvent::MapConsent))),
                    ),
            )
        });
        let attribution = (!self.map.attribution.is_empty()).then(|| {
            div()
                .absolute()
                .bottom_0()
                .right_0()
                .px(px(4.))
                .bg(colors.surface)
                .text_size(FONT_UI_SMALLER)
                .text_color(colors.text_muted)
                .debug_selector(|| "base-map-attribution".into())
                .child(self.map.attribution.clone())
        });
        let problem = self.map.problem.clone().map(|problem| {
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .px(px(4.))
                .bg(colors.surface)
                .text_size(FONT_UI_SMALLER)
                .text_color(colors.error)
                .debug_selector(|| "base-map-problem".into())
                .child(problem)
        });
        div()
            .id("base-map")
            .debug_selector(|| "base-map".into())
            .size_full()
            .relative()
            .overflow_hidden()
            .when(self.fit, |d| d.min_h(px(200.)))
            .when(self.map.hover.is_some(), |d| d.cursor_pointer())
            .on_mouse_down(MouseButton::Left, cx.listener(Self::map_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::map_down))
            .on_mouse_move(cx.listener(Self::map_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::map_up))
            .on_scroll_wheel(cx.listener(Self::map_scroll))
            .child(surface)
            .children(card)
            .children(list)
            .children(consent)
            .children(attribution)
            .children(problem)
    }

    /// What is painted: the tiles (or the grid of degrees) and the markers, for the surface as it is now.
    fn map_scene(
        &mut self,
        bounds: Bounds<Pixels>,
        addresses: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Op> {
        let moved = self.map.bounds.get() != bounds;
        self.map.bounds.set(bounds);
        self.place_camera();
        let size = self.map.size();
        let drawn = self.map.resources.borrow_mut().draw(addresses, self.map.camera, bounds, self.map.consent, window);
        if !drawn.needed.is_empty() {
            cx.emit(BaseViewEvent::Fetch(drawn.needed));
        }
        // The overlays of this frame were laid out with what was known before it.
        if moved || self.map.attribution != drawn.attribution || self.map.problem != drawn.problem {
            self.map.attribution = drawn.attribution;
            self.map.problem = drawn.problem;
            let entity = cx.entity_id();
            window.defer(cx, move |_, cx| cx.notify(entity));
        }
        let mut ops = if drawn.ops.is_empty() { self.grid_ops(size, window, cx) } else { drawn.ops };
        ops.extend(self.marker_ops(size, window, cx));
        ops
    }

    fn marker_ops(&self, size: (f32, f32), window: &mut Window, cx: &App) -> Vec<Op> {
        let origin = self.map.bounds.get().origin;
        let font = Font { family: "lucide".into(), ..window.text_style().font() };
        let mut glyphs: HashMap<char, gpui::ShapedLine> = HashMap::new();
        let mut colors: HashMap<Option<&str>, gpui::Hsla> = HashMap::new();
        let white = gpui::white();
        let mut ops = Vec::new();
        let mut covered = HashSet::new();
        for marker in &self.map.markers {
            let (x, y) = self.map.camera.pixel(marker.world, size);
            if x < -MARKER || y < -MARKER || x > size.0 + MARKER || y > size.1 + MARKER {
                continue;
            }
            // A marker that lies exactly on one already drawn hides it: draw the pixel once.
            if !covered.insert((x as i32, y as i32, marker.icon, marker.color.as_deref())) {
                continue;
            }
            let color =
                *colors.entry(marker.color.as_deref()).or_insert_with(|| marker_color(marker.color.as_deref(), cx));
            let circle = |radius: f32, color: gpui::Hsla| {
                Op::Quad(quad(
                    Bounds::new(origin + point(px(x - radius), px(y - radius)), size_of(2. * radius)),
                    px(radius),
                    color,
                    px(0.),
                    color,
                    Default::default(),
                ))
            };
            ops.push(circle(MARKER, white));
            ops.push(circle(MARKER - 2., color));
            match marker.icon {
                None => ops.push(circle(3., white)),
                Some(icon) => {
                    let line = glyphs.entry(icon).or_insert_with(|| {
                        let text = icon.to_string();
                        let run = TextRun {
                            len: text.len(),
                            font: font.clone(),
                            color: white,
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        window.text_system().shape_line(text.into(), px(13.), &[run], None)
                    });
                    let at = origin + point(px(x) - line.width / 2., px(y - 7.));
                    ops.push(Op::Text(at, line.clone(), px(14.)));
                }
            }
        }
        ops
    }

    /// A grid of degrees under the markers when there are no tiles.
    fn grid_ops(&self, size: (f32, f32), window: &mut Window, cx: &App) -> Vec<Op> {
        let colors = theme(cx);
        let camera = self.map.camera;
        let origin = self.map.bounds.get().origin;
        let step = [0.001, 0.002, 0.005, 0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1., 2., 5., 10., 15., 30., 45.]
            .into_iter()
            .find(|step| step / 360. * camera.scale() >= 80.)
            .unwrap_or(45.);
        let top_left = camera.world((0., 0.), size);
        let bottom_right = camera.world(size, size);
        let (west, east) = (top_left.0 * 360. - 180., bottom_right.0 * 360. - 180.);
        let north = LatLng::unproject(0.5, top_left.1.max(0.)).lat;
        let south = LatLng::unproject(0.5, bottom_right.1.min(1.)).lat;
        let line = |x: f32, y: f32, width: f32, height: f32| {
            Op::Quad(fill(Bounds::new(origin + point(px(x), px(y)), gpui::size(px(width), px(height))), colors.border))
        };
        let mut ops = Vec::new();
        let mut label = |text: String, x: f32, y: f32, window: &mut Window| {
            let run = TextRun {
                len: text.len(),
                font: window.text_style().font(),
                color: colors.text_faint,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped = window.text_system().shape_line(text.into(), FONT_UI_SMALLER, &[run], None);
            ops.push(Op::Text(origin + point(px(x), px(y)), shaped, px(14.)));
        };
        let mut lines = Vec::new();
        let mut lng = (west / step).floor() * step;
        while lng <= east {
            let x = camera.pixel(((lng + 180.) / 360., camera.center.1), size).0;
            lines.push(line(x, 0., 1., size.1));
            let shown = (lng + 180.).rem_euclid(360.) - 180.;
            label(format!("{}°", (shown * 1000.).round() / 1000.), x + 3., 2., window);
            lng += step;
        }
        let mut lat = (south / step).floor() * step;
        while lat <= north {
            if lat.abs() <= map::MAX_LATITUDE {
                let y = camera.pixel(LatLng { lat, lng: 0. }.project(), size).1;
                lines.push(line(0., y, size.0, 1.));
                label(format!("{}°", (lat * 1000.).round() / 1000.), 3., y + 1., window);
            }
            lat += step;
        }
        lines.extend(ops);
        lines
    }
}

fn size_of(side: f32) -> gpui::Size<Pixels> {
    size(px(side), px(side))
}

#[cfg(test)]
#[path = "map_tests.rs"]
mod tests;
