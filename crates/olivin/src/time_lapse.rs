//! The time-lapse of the graph: its bar and its commands. Contract: `docs/contracts.md`, "Stage 26", "Graph".
//!
//! The graph view plays the time-lapse (`GraphView::set_time_lapse`); this file reads the
//! creation time of each file, as "Sort by created" of the file tree does, and draws the bar at
//! the foot of the graph: play and pause, a slider over the time with its date, the speed, and a
//! button that ends it, as `escape` does.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::time::SystemTime;

use gpui::{
    AnyElement, App, Bounds, Context, Div, Entity, EntityId, FocusHandle, Focusable, Global, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, Pixels, Render, Stateful, Subscription, Window, div, prelude::*, px,
};
use olivin_core::VaultPath;
use olivin_graph_view::{GraphView, TIME_LAPSE_SPEEDS, TimeLapse};
use olivin_ui::{FONT_UI_SMALL, IconName, RADIUS_M, icon_button, theme, tooltip};
use olivin_vault::Vault;

use super::{FLOAT_GAP, TabKind, Workspace};
use crate::commands::Command;
use crate::graph_bar::STATUS_BOX;
use crate::named;

#[derive(Debug, Clone, PartialEq, gpui::Action)]
#[action(namespace = olivin, no_json)]
pub(crate) struct Animate;

pub(crate) static COMMANDS: &[Command] = &[Command {
    id: "graph:animate",
    title: "Graph view: Start time-lapse animation",
    key: None,
    action: || Box::new(Animate),
}];

/// The width of the bar.
const WIDTH: f32 = 560.0;
const HEIGHT: f32 = 36.0;
/// The height of the track, and the size of its thumb.
const TRACK: f32 = 4.0;
const THUMB: f32 = 12.0;
/// How wide the date is, so the slider does not move while the date changes.
const DATE_WIDTH: f32 = 128.0;
const SPEED_WIDTH: f32 = 40.0;

/// When each file was made: the creation time, as the tree of files sorts by; a file the system
/// does not tell it of was last changed at its modified time. Read from the disk, so off the
/// main thread.
pub(crate) fn created_times(root: &Path, paths: &[VaultPath]) -> HashMap<String, SystemTime> {
    let Ok(vault) = Vault::open(root) else { return HashMap::new() };
    paths
        .iter()
        .filter_map(|path| {
            let times = vault.times(path);
            Some((path.as_str().to_string(), times.created.or(times.modified)?))
        })
        .collect()
}

/// The next speed of the bar after `speed`: the one above it, and the first after the last.
fn next_speed(speed: f32) -> f32 {
    let first = TIME_LAPSE_SPEEDS.first().copied().unwrap_or(1.0);
    TIME_LAPSE_SPEEDS.iter().copied().find(|&next| next > speed).unwrap_or(first)
}

/// What the speed button says: `1×`, `0.5×`.
fn speed_label(speed: f32) -> String {
    format!("{speed}×")
}

/// How a time reads in the bar: the date and the hour, in the zone of the user.
fn date_label(time: SystemTime) -> String {
    chrono::DateTime::<chrono::Local>::from(time).format("%Y-%m-%d %H:%M").to_string()
}

/// The bars that are shown, one for each graph, so a drag that outlives a frame of the
/// workspace goes on.
#[derive(Default)]
struct Bars(HashMap<EntityId, Entity<TimeLapseBar>>);

impl Global for Bars {}

pub(crate) struct TimeLapseBar {
    view: Entity<GraphView>,
    /// Where the track was last drawn, in window coordinates.
    track: Rc<Cell<Option<Bounds<Pixels>>>>,
    scrubbing: bool,
    focus: FocusHandle,
    _observing: Subscription,
}

impl TimeLapseBar {
    fn new(view: Entity<GraphView>, cx: &mut Context<Self>) -> Self {
        let observing = cx.observe(&view, |_, _, cx| cx.notify());
        Self {
            view,
            track: Rc::new(Cell::new(None)),
            scrubbing: false,
            focus: cx.focus_handle(),
            _observing: observing,
        }
    }

    fn state(&self, cx: &App) -> Option<TimeLapse> {
        self.view.read(cx).time_lapse()
    }

    fn toggle(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.state(cx) else { return };
        self.view.update(cx, |view, cx| view.set_time_lapse_playing(!state.playing, cx));
    }

    fn end(&mut self, cx: &mut Context<Self>) {
        self.scrubbing = false;
        self.view.update(cx, |view, cx| view.set_time_lapse(None, cx));
    }

    /// Puts the time where a pointer at `x` is on the track.
    fn scrub(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some(track) = self.track.get() else { return };
        let width = f32::from(track.size.width);
        let along = if width > 0.0 { (f32::from(x - track.origin.x) / width).clamp(0.0, 1.0) } else { 0.0 };
        self.view.update(cx, |view, cx| view.set_time_lapse_position(along, cx));
    }

    fn pressed(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        self.scrubbing = true;
        self.scrub(event.position.x, cx);
    }

    fn moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if !self.scrubbing {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.scrubbing = false;
            return;
        }
        self.scrub(event.position.x, cx);
    }

    /// An element that sees every move and release of the pointer, in the bar or not, so a drag
    /// of the slider goes on beyond the bar and ends where the button is let go.
    fn watch_pointer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let bar = cx.entity();
        gpui::canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let moves = bar.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Bubble {
                        moves.update(cx, |this, cx| this.moved(event, cx));
                    }
                });
                let ups = bar.clone();
                window.on_mouse_event(move |_: &gpui::MouseUpEvent, _, _, cx| {
                    ups.update(cx, |this, _| this.scrubbing = false);
                });
            },
        )
        .size_0()
    }

    fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            self.end(cx);
            cx.stop_propagation();
        }
    }

    /// The button of a bar: a square that takes the pointer and shows `child`.
    fn button(key: &'static str, child: impl IntoElement, theme: &olivin_ui::Theme) -> Stateful<Div> {
        let hover = theme.surface_hover;
        named(
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .size(px(26.))
                .rounded(olivin_ui::RADIUS_S)
                .cursor_pointer()
                .hover(move |this| this.bg(hover)),
            key,
        )
        .child(child)
    }
}

impl Focusable for TimeLapseBar {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TimeLapseBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(state) = self.state(cx) else { return div().into_any_element() };
        let theme = theme(cx).clone();

        let bars = |color| {
            div().flex().gap(px(3.)).children([0, 1].map(|_| div().w(px(3.)).h(px(12.)).rounded(px(1.)).bg(color)))
        };
        let play = if state.playing {
            Self::button("time-lapse-pause", bars(theme.text), &theme)
        } else {
            Self::button("time-lapse-play", olivin_ui::icon(IconName::TriangleRight).text_color(theme.text), &theme)
        }
        .tooltip(tooltip(if state.playing { "Pause" } else { "Play" }))
        .on_click(cx.listener(|this, _, _, cx| this.toggle(cx)));

        let along = state.fraction.clamp(0.0, 1.0);
        let track = self.track.clone();
        let slider = div()
            .flex_1()
            .min_w(px(0.))
            .h(px(HEIGHT))
            .on_children_prepainted(move |bounds, _, _| track.set(bounds.first().copied()))
            .child(
                named(div().relative().size_full().cursor_pointer(), "time-lapse-track")
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, event, _, cx| this.pressed(event, cx)))
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(px((HEIGHT - TRACK) / 2.0))
                            .h(px(TRACK))
                            .rounded_full()
                            .bg(theme.control),
                    )
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .w(gpui::relative(along))
                            .top(px((HEIGHT - TRACK) / 2.0))
                            .h(px(TRACK))
                            .rounded_full()
                            .bg(theme.accent),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(gpui::relative(along))
                            .ml(px(-THUMB / 2.0))
                            .top(px((HEIGHT - THUMB) / 2.0))
                            .size(px(THUMB))
                            .rounded_full()
                            .bg(theme.accent),
                    ),
            );

        let date = named(
            div()
                .flex_shrink_0()
                .w(px(DATE_WIDTH))
                .whitespace_nowrap()
                .text_color(theme.text)
                .child(date_label(state.now)),
            "time-lapse-date",
        );
        let count = named(
            div()
                .flex_shrink_0()
                .text_color(theme.text_muted)
                .child(format!("{} / {}", state.nodes, state.total_nodes)),
            "time-lapse-count",
        );
        let speed = Self::button("time-lapse-speed", speed_label(state.speed), &theme)
            .w(px(SPEED_WIDTH))
            .text_color(theme.text)
            .tooltip(tooltip("Speed"))
            .on_click(cx.listener(|this, _, _, cx| {
                let Some(state) = this.state(cx) else { return };
                this.view.update(cx, |view, cx| view.set_time_lapse_speed(next_speed(state.speed), cx));
            }));
        let close = icon_button("time-lapse-close", IconName::Close, cx)
            .debug_selector(|| "time-lapse-close".to_string())
            .tooltip(tooltip("End the time-lapse (escape)"))
            .on_click(cx.listener(|this, _, _, cx| this.end(cx)));

        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(FLOAT_GAP + STATUS_BOX))
            .flex()
            .justify_center()
            .child(
                named(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px(px(8.))
                        .w(px(WIDTH))
                        .max_w_full()
                        .h(px(HEIGHT))
                        .occlude()
                        .track_focus(&self.focus)
                        .on_key_down(cx.listener(|this, event, _, cx| this.key(event, cx)))
                        .bg(theme.surface)
                        .text_size(FONT_UI_SMALL)
                        .border_1()
                        .border_color(theme.border)
                        .rounded(RADIUS_M),
                    "time-lapse-bar",
                )
                .child(self.watch_pointer(cx))
                .child(play)
                .child(slider)
                .child(date)
                .child(count)
                .child(speed)
                .child(close),
            )
            .into_any_element()
    }
}

impl Workspace {
    pub(super) fn time_lapse_actions(root: Div, cx: &Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &Animate, window, cx| this.start_time_lapse(window, cx)))
    }

    /// The graph view of the graph tab, if there is one.
    fn graph_tab_view(&self) -> Option<Entity<GraphView>> {
        match &self.tabs.get(self.index_of(&super::Target::Graph)?)?.kind {
            TabKind::Graph(view) => Some(view.clone()),
            _ => None,
        }
    }

    /// Opens the graph when it is not the active tab, and starts the animation.
    pub(super) fn start_time_lapse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_graph(window, cx);
        let Some(view) = self.graph_tab_view() else { return };
        let root = self.session.vault().root().to_path_buf();
        let paths = self.session.file_paths().to_vec();
        let times = cx.background_executor().spawn(async move { created_times(&root, &paths) });
        let view = view.downgrade();
        cx.spawn_in(window, async move |this, cx| {
            let times = times.await;
            this.update_in(cx, |this, window, cx| {
                if let Some(view) = view.upgrade() {
                    this.show_time_lapse(&view, times, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Starts the time-lapse of `view` with these times, playing, and gives it the keys.
    pub(super) fn show_time_lapse(
        &mut self,
        view: &Entity<GraphView>,
        times: HashMap<String, SystemTime>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        view.update(cx, |view, cx| {
            view.set_time_lapse(Some(times), cx);
            view.set_time_lapse_playing(true, cx);
        });
        window.focus(&view.focus_handle(cx));
        cx.notify();
    }

    /// The graph in its tab, with the bar of the time-lapse over its foot while one runs.
    pub(super) fn graph_document(&self, view: &Entity<GraphView>, cx: &mut Context<Self>) -> AnyElement {
        let key = view.entity_id();
        let bar = if view.read(cx).time_lapse().is_some() {
            let known = cx.default_global::<Bars>().0.get(&key).cloned();
            Some(known.unwrap_or_else(|| {
                let bar = cx.new(|cx| TimeLapseBar::new(view.clone(), cx));
                cx.default_global::<Bars>().0.insert(key, bar.clone());
                bar
            }))
        } else {
            cx.default_global::<Bars>().0.remove(&key);
            None
        };
        div().relative().size_full().child(view.clone()).children(bar).into_any_element()
    }
}

#[cfg(test)]
#[path = "time_lapse_tests.rs"]
mod tests;
