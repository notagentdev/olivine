//! The sliders of the graph's controls: a name on the left and a track on the
//! right, which the pointer sets in steps of a tenth. Contract: `docs/contracts.md`.
//!
//! A slider shows what the workspace gives it and emits what the user picked;
//! the graph takes the new value in its next frame.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    Bounds, Context, Div, InteractiveElement, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, Pixels,
    Stateful, Styled, div, prelude::*, px,
};
use olivin_graph_view::{GraphDisplay, GraphForces};
use olivin_ui::{FONT_UI_SMALL, Theme, tooltip};

use crate::graph_bar::{GraphBar, GraphBarEvent, PADDING, ROW_HEIGHT};
use crate::named;

/// How wide the track is.
const TRACK_WIDTH: f32 = 96.0;
/// How thick the track is.
const TRACK_HEIGHT: f32 = 4.0;
/// The diameter of the thumb that sits on the track.
const THUMB: f32 = 12.0;
/// The step a value moves in.
const STEP: f32 = 0.1;

/// Where the tracks were last drawn: for every slider, the track's bounds in
/// window coordinates, so a press or a drag becomes a value.
pub(crate) type Tracks = Rc<RefCell<Vec<(Knob, Bounds<Pixels>)>>>;

/// A slider of the box: one of the three of the display or one of the four of
/// the forces.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Knob {
    TextFade,
    NodeSize,
    LinkThickness,
    Center,
    Repel,
    Link,
    Distance,
}

impl Knob {
    /// The sliders under the title row "Display".
    pub(crate) const DISPLAY: [Self; 3] = [Self::TextFade, Self::NodeSize, Self::LinkThickness];
    /// The sliders under the title row "Forces".
    pub(crate) const FORCES: [Self; 4] = [Self::Center, Self::Repel, Self::Link, Self::Distance];

    /// What the row of this slider is called.
    fn label(self) -> &'static str {
        match self {
            Self::TextFade => "Text fade threshold",
            Self::NodeSize => "Node size",
            Self::LinkThickness => "Link thickness",
            Self::Center => "Center force",
            Self::Repel => "Repel force",
            Self::Link => "Link force",
            Self::Distance => "Link distance",
        }
    }

    /// The name this slider is known by, in tests.
    fn key(self) -> &'static str {
        match self {
            Self::TextFade => "graph-text-fade",
            Self::NodeSize => "graph-node-size",
            Self::LinkThickness => "graph-link-thickness",
            Self::Center => "graph-center-force",
            Self::Repel => "graph-repel-force",
            Self::Link => "graph-link-force",
            Self::Distance => "graph-link-distance",
        }
    }

    /// The smallest and the largest value this slider takes.
    fn range(self) -> (f32, f32) {
        match self {
            Self::TextFade => (-3.0, 3.0),
            Self::NodeSize | Self::LinkThickness => (0.1, 5.0),
            Self::Center | Self::Repel | Self::Link | Self::Distance => (0.0, 4.0),
        }
    }

    /// The value the field has before the user moves it, and after a double click.
    fn first(self) -> f32 {
        match self {
            Self::TextFade => 0.0,
            Self::NodeSize | Self::LinkThickness => 1.0,
            Self::Center | Self::Repel | Self::Link | Self::Distance => 1.0,
        }
    }

    /// What the display and the forces say this slider stands at.
    fn value(self, display: &GraphDisplay, forces: &GraphForces) -> f32 {
        match self {
            Self::TextFade => display.text_fade,
            Self::NodeSize => display.node_size,
            Self::LinkThickness => display.link_thickness,
            Self::Center => forces.center,
            Self::Repel => forces.repel,
            Self::Link => forces.link,
            Self::Distance => forces.distance,
        }
    }

    /// Puts `value` on this slider, clamped to its range and on its steps.
    pub(crate) fn set(self, display: &mut GraphDisplay, forces: &mut GraphForces, value: f32) {
        let (min, max) = self.range();
        let value = quantized(value, min, max);
        match self {
            Self::TextFade => display.text_fade = value,
            Self::NodeSize => display.node_size = value,
            Self::LinkThickness => display.link_thickness = value,
            Self::Center => forces.center = value,
            Self::Repel => forces.repel = value,
            Self::Link => forces.link = value,
            Self::Distance => forces.distance = value,
        }
    }

    /// The value a pointer at `x` picks on a track that starts at `left` and is
    /// `width` wide; beyond either end it stays at that end.
    fn value_at(self, x: f32, left: f32, width: f32) -> f32 {
        let (min, max) = self.range();
        let steps = ((max - min) / STEP).round();
        let along = if width > 0.0 { ((x - left) / width).clamp(0.0, 1.0) } else { 0.0 };
        quantized(min + (along * steps).round() * STEP, min, max)
    }

    /// How far along its track this slider shows `value`.
    fn fraction(self, value: f32) -> f32 {
        let (min, max) = self.range();
        if max > min { ((value - min) / (max - min)).clamp(0.0, 1.0) } else { 0.0 }
    }
}

/// `value` on the step of a tenth, no smaller than `min` and no larger than `max`.
fn quantized(value: f32, min: f32, max: f32) -> f32 {
    ((value * 10.0).round() / 10.0).clamp(min, max)
}

impl GraphBar {
    /// The row of one slider: its name, and the track the pointer sets.
    pub(crate) fn slider_row(&self, knob: Knob, theme: &Theme, cx: &mut Context<GraphBar>) -> Stateful<Div> {
        let value = knob.value(self.display(), self.forces());
        let along = knob.fraction(value);
        let tracks = self.tracks.clone();
        let row = div()
            .flex()
            .items_center()
            .gap_2()
            .h(px(ROW_HEIGHT))
            .px(px(PADDING))
            .child(div().flex_1().min_w(px(0.)).truncate().text_size(FONT_UI_SMALL).child(knob.label()))
            .on_children_prepainted(move |bounds, _, _| {
                if let Some(bounds) = bounds.last() {
                    tracks.borrow_mut().push((knob, *bounds));
                }
            })
            .child(
                named(
                    div()
                        .relative()
                        .flex_shrink_0()
                        .w(px(TRACK_WIDTH))
                        .h(px(ROW_HEIGHT))
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, event: &MouseDownEvent, _, cx| this.press_knob(knob, event, cx)),
                        ),
                    format!("{}-track", knob.key()),
                )
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px((ROW_HEIGHT - TRACK_HEIGHT) / 2.0))
                        .w(px(TRACK_WIDTH))
                        .h(px(TRACK_HEIGHT))
                        .rounded_full()
                        .bg(theme.control),
                )
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px((ROW_HEIGHT - TRACK_HEIGHT) / 2.0))
                        .w(px(TRACK_WIDTH * along))
                        .h(px(TRACK_HEIGHT))
                        .rounded_full()
                        .bg(theme.accent),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(TRACK_WIDTH * along - THUMB / 2.0))
                        .top(px((ROW_HEIGHT - THUMB) / 2.0))
                        .size(px(THUMB))
                        .rounded_full()
                        .bg(theme.accent),
                ),
            );
        named(row, format!("{}-row", knob.key())).tooltip(tooltip(format!("{value:.1}")))
    }

    /// A press on a track: a double click goes back to the first value, any
    /// other press sets the value where it landed and starts a drag.
    fn press_knob(&mut self, knob: Knob, event: &MouseDownEvent, cx: &mut Context<GraphBar>) {
        if event.click_count >= 2 {
            self.dragging = None;
            if knob.value(self.display(), self.forces()) != knob.first() {
                cx.emit(GraphBarEvent::Value(knob, knob.first()));
            }
            return;
        }
        self.dragging = Some(knob);
        self.drag_knob(knob, event.position.x, cx);
    }

    /// A move while a track is dragged sets its value; a move with the button up
    /// ends the drag.
    pub(crate) fn moved_pointer(&mut self, event: &MouseMoveEvent, cx: &mut Context<GraphBar>) {
        let Some(knob) = self.dragging else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            self.dragging = None;
            return;
        }
        self.drag_knob(knob, event.position.x, cx);
    }

    /// Sets the slider `knob` to what a pointer at `x` picks, if that is a new value.
    fn drag_knob(&mut self, knob: Knob, x: Pixels, cx: &mut Context<GraphBar>) {
        let track = self.tracks.borrow().iter().find(|(tracked, _)| *tracked == knob).map(|(_, bounds)| *bounds);
        let Some(track) = track else { return };
        let value = knob.value_at(f32::from(x), f32::from(track.origin.x), f32::from(track.size.width));
        if knob.value(self.display(), self.forces()) == value {
            return;
        }
        cx.emit(GraphBarEvent::Value(knob, value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn moving_without_a_pressed_button_ends_the_slider_drag(cx: &mut gpui::TestAppContext) {
        use crate::ui_tests::{bounds, click, repaint};
        use gpui::Modifiers;

        cx.update(olivin_ui::init);
        let (bar, cx) = cx.add_window_view(|_, cx| GraphBar::new(cx));
        cx.simulate_resize(gpui::size(px(400.), px(800.)));
        repaint(cx);
        click(cx, "graph-controls");
        let track = bounds(cx, "graph-node-size-track");
        cx.simulate_mouse_down(track.center(), MouseButton::Left, Modifiers::none());
        assert_eq!(bar.read_with(cx, |bar, _| bar.dragging), Some(Knob::NodeSize));
        cx.simulate_mouse_move(track.origin, None, Modifiers::none());
        assert!(bar.read_with(cx, |bar, _| bar.dragging.is_none()));
    }

    fn around(display: &GraphDisplay, forces: &GraphForces) -> (f32, f32) {
        (display.node_size, forces.center)
    }

    #[test]
    fn the_first_value_is_the_default_of_its_field() {
        let mut display = GraphDisplay::default();
        let mut forces = GraphForces::default();
        for knob in Knob::DISPLAY.into_iter().chain(Knob::FORCES) {
            knob.set(&mut display, &mut forces, knob.first());
            assert_eq!(knob.value(&display, &forces), knob.first(), "{knob:?} starts on its first value");
        }
    }

    #[test]
    fn a_pointer_picks_the_nearest_tenth() {
        let knob = Knob::NodeSize;
        let (min, max) = knob.range();
        assert_eq!(knob.value_at(100.0, 100.0, 96.0), min, "the left end is the smallest value");
        assert_eq!(knob.value_at(196.0, 100.0, 96.0), max, "the right end is the largest");
        assert_eq!(knob.value_at(20.0, 100.0, 96.0), min, "before the track stays at the smallest");
        assert_eq!(knob.value_at(400.0, 100.0, 96.0), max, "after it stays at the largest");

        let middle = knob.value_at(148.0, 100.0, 96.0);
        let (min, max) = knob.range();
        assert!((middle - (min + max) / 2.0).abs() <= 0.051, "{middle} is the middle of {min}..{max}");
        assert_eq!(middle * 10.0, (middle * 10.0).round(), "and a round number of tenths");
    }

    #[test]
    fn a_value_beyond_the_range_is_the_end_of_it() {
        let mut display = GraphDisplay::default();
        let mut forces = GraphForces::default();
        for knob in Knob::DISPLAY.into_iter().chain(Knob::FORCES) {
            let (min, max) = knob.range();
            knob.set(&mut display, &mut forces, max + 100.0);
            assert_eq!(knob.value(&display, &forces), max, "{knob:?} stops at its largest value");
            knob.set(&mut display, &mut forces, min - 100.0);
            assert_eq!(knob.value(&display, &forces), min, "{knob:?} stops at its smallest");
        }
    }

    #[test]
    fn every_slider_is_its_own_field() {
        let mut display = GraphDisplay::default();
        let mut forces = GraphForces::default();
        for knob in Knob::DISPLAY.into_iter().chain(Knob::FORCES) {
            knob.set(&mut display, &mut forces, knob.range().1);
        }
        assert_eq!(around(&display, &forces), (5.0, 4.0), "each value went to its own field");
        for knob in Knob::DISPLAY.into_iter().chain(Knob::FORCES) {
            assert_eq!(knob.value(&display, &forces), knob.range().1, "{knob:?} took its own value");
        }
    }

    #[test]
    fn a_value_sits_where_its_share_of_the_track_says() {
        for knob in Knob::DISPLAY.into_iter().chain(Knob::FORCES) {
            assert_eq!(knob.fraction(knob.range().0), 0.0, "{knob:?} starts at the left end");
            assert_eq!(knob.fraction(knob.range().1), 1.0, "{knob:?} ends at the right one");
            assert!((0.0..=1.0).contains(&knob.fraction(knob.first())), "{knob:?} has a place on it");
        }
    }
}
