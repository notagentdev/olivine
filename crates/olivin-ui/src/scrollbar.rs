//! Overlay scrollbars for gpui's scrollable elements.

use std::{rc::Rc, time::Duration};

type Measure = dyn Fn(&App) -> (Bounds<Pixels>, Pixels, Pixels);
type ScrollTo = dyn Fn(Pixels, &mut App);

use gpui::{
    Along, App, Axis, Bounds, ElementId, Entity, HitboxBehavior, ListState, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollHandle, Task, UniformListScrollHandle, canvas, fill, prelude::*,
    px,
};

use crate::{RADIUS_S, theme};

const HIT: Pixels = px(10.);
const MIN_THUMB: Pixels = px(24.);

/// Pass a reference to the same handle or state that the scrolled element uses.
#[derive(Clone)]
pub enum ScrollSource {
    Handle(ScrollHandle),
    List(ListState),
    Custom { measure: Rc<Measure>, set: Rc<ScrollTo> },
}

impl From<&ScrollHandle> for ScrollSource {
    fn from(handle: &ScrollHandle) -> Self {
        Self::Handle(handle.clone())
    }
}

impl From<&UniformListScrollHandle> for ScrollSource {
    fn from(handle: &UniformListScrollHandle) -> Self {
        Self::Handle(handle.0.borrow().base_handle.clone())
    }
}

impl From<&ListState> for ScrollSource {
    fn from(list: &ListState) -> Self {
        Self::List(list.clone())
    }
}

impl ScrollSource {
    /// For a view that owns its scroll position. Measure after the content's prepaint:
    /// return viewport bounds, total content length and positive distance along the bar's axis.
    pub fn custom(
        measure: impl Fn(&App) -> (Bounds<Pixels>, Pixels, Pixels) + 'static,
        set: impl Fn(Pixels, &mut App) + 'static,
    ) -> Self {
        Self::Custom { measure: Rc::new(measure), set: Rc::new(set) }
    }

    fn scroll(&self, axis: Axis, distance: Pixels, max: Pixels, cx: &mut App) {
        let distance = distance.clamp(px(0.), max);
        let offset = |p: Point<Pixels>| p.apply_along(axis, |_| -distance);
        match self {
            Self::Handle(handle) => handle.set_offset(offset(handle.offset())),
            Self::List(list) => list.set_offset_from_scrollbar(offset(list.scroll_px_offset_for_scrollbar())),
            Self::Custom { set, .. } => set(distance, cx),
        }
    }

    fn layout(&self, axis: Axis, cx: &App) -> Option<Layout> {
        let (area, max, distance) = match self {
            Self::Handle(handle) => (handle.bounds(), handle.max_offset().along(axis), -handle.offset().along(axis)),
            Self::List(list) => (
                list.viewport_bounds(),
                list.max_offset_for_scrollbar().along(axis),
                -list.scroll_px_offset_for_scrollbar().along(axis),
            ),
            Self::Custom { measure, .. } => {
                let (area, length, distance) = measure(cx);
                (area, length - area.size.along(axis), distance)
            }
        };
        let page = area.size.along(axis);
        if max <= px(0.) || page <= px(0.) {
            return None;
        }
        let length = (page * (page / (page + max))).max(MIN_THUMB).min(page);
        let travel = page - length;
        let distance = distance.clamp(px(0.), max);
        let start = area.origin.along(axis) + travel * (distance / max);
        let cross = axis.invert();
        let edge = area.origin.along(cross) + area.size.along(cross);
        let track = Bounds::new(area.origin.apply_along(cross, |_| edge - HIT), area.size.apply_along(cross, |_| HIT));
        let thumb = Bounds::new(track.origin.apply_along(axis, |_| start), track.size.apply_along(axis, |_| length));
        Some(Layout { area, track, thumb, travel, max, distance })
    }
}

#[derive(Clone, Copy)]
struct Layout {
    area: Bounds<Pixels>,
    track: Bounds<Pixels>,
    thumb: Bounds<Pixels>,
    travel: Pixels,
    max: Pixels,
    distance: Pixels,
}

#[derive(Default)]
struct State {
    grab: Option<Pixels>,
    last: Option<Pixels>,
    hide: Option<Task<()>>,
}

fn remember_scroll(state: &Entity<State>, distance: Pixels, cx: &mut App) {
    state.update(cx, |state, cx| {
        if state.last.replace(distance).is_some_and(|last| last != distance) {
            let delay = cx.background_executor().timer(Duration::from_secs(1));
            state.hide = Some(cx.spawn(async move |this, cx| {
                delay.await;
                this.update(cx, |state, cx| {
                    state.hide = None;
                    cx.notify();
                })
                .ok();
            }));
        }
    });
}

fn end_drag(state: &Entity<State>, source: &ScrollSource, cx: &mut App) {
    state.update(cx, |state, _| state.grab = None);
    if let ScrollSource::List(list) = source {
        list.scrollbar_drag_ended();
    }
}

/// Add after the scroller in a relative container, with a unique id per bar:
/// `.child(scrollbar("rows-bar", Axis::Vertical, &self.rows))`.
/// `rows` can be a `ScrollHandle`, `UniformListScrollHandle` or `ListState`.
/// For a view with its own offset, pass a `ScrollSource::custom` by value.
/// gpui counts only measured rows for `ListState`; use nonzero overdraw so
/// there are measured rows beyond the viewport, including after a resize.
pub fn scrollbar(id: impl Into<ElementId>, axis: Axis, source: impl Into<ScrollSource>) -> impl IntoElement {
    let id = id.into();
    let source = source.into();
    canvas(
        move |_, window, cx| {
            let state = window.use_keyed_state(id, cx, |_, _| State::default());
            let Some(layout) = source.layout(axis, cx) else {
                if state.read(cx).grab.is_some() {
                    end_drag(&state, &source, cx);
                }
                return None;
            };
            remember_scroll(&state, layout.distance, cx);
            let area = window.insert_hitbox(layout.area, HitboxBehavior::Normal);
            let track = window.insert_hitbox(layout.track, HitboxBehavior::BlockMouseExceptScroll);
            Some((source, state, layout, area, track))
        },
        move |_, data, window, cx| {
            let Some((source, state, layout, area, track)) = data else { return };
            let over = area.is_hovered(window);
            let hot = track.is_hovered(window);
            let dragging = state.read(cx).grab.is_some();
            if over || hot || dragging || state.read(cx).hide.is_some() {
                let theme = theme(cx);
                let (width, color) =
                    if hot || dragging { (px(6.), theme.text_muted) } else { (px(4.), theme.text_faint) };
                let thumb = Bounds::new(
                    layout.thumb.origin.apply_along(axis.invert(), |p| p + (HIT - width) / 2.),
                    layout.thumb.size.apply_along(axis.invert(), |_| width),
                );
                window.paint_quad(fill(thumb, color).corner_radii(RADIUS_S));
            }

            let down = state.clone();
            let target = source.clone();
            let strip = track.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if !phase.bubble() || event.button != MouseButton::Left || !strip.is_hovered(window) {
                    return;
                }
                let delta = event.position.along(axis) - layout.thumb.origin.along(axis);
                if layout.thumb.contains(&event.position) {
                    down.update(cx, |state, _| state.grab = Some(delta));
                    if let ScrollSource::List(list) = &target {
                        list.scrollbar_drag_started();
                    }
                } else {
                    let page = layout.area.size.along(axis);
                    target.scroll(axis, layout.distance + if delta < px(0.) { -page } else { page }, layout.max, cx);
                }
                window.prevent_default();
                cx.stop_propagation();
                window.refresh();
            });

            let moving = state.clone();
            let drag_target = source.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if !phase.capture() {
                    return;
                }
                if let Some(grab) = moving.read(cx).grab {
                    let start = event.position.along(axis) - layout.area.origin.along(axis) - grab;
                    if layout.travel > px(0.) {
                        drag_target.scroll(axis, layout.max * (start / layout.travel), layout.max, cx);
                    }
                    cx.stop_propagation();
                    window.refresh();
                } else if over != area.is_hovered(window) || hot != track.is_hovered(window) {
                    window.refresh();
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase.capture() && event.button == MouseButton::Left && state.read(cx).grab.is_some() {
                    end_drag(&state, &source, cx);
                    cx.stop_propagation();
                    window.refresh();
                }
            });
        },
    )
    .absolute()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{
        AnyView, Context, ListAlignment, Modifiers, TestAppContext, VisualTestContext, Window, div, list, point, size,
        uniform_list,
    };

    struct View {
        source: ScrollSource,
        axis: Axis,
        uniform: Option<UniformListScrollHandle>,
        extent: Pixels,
    }

    impl Render for View {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let rows = match (&self.source, &self.uniform) {
                (_, Some(handle)) => {
                    uniform_list("uniform", 40, |range, _, _| range.map(|_| div().h(px(20.))).collect())
                        .track_scroll(handle.clone())
                        .size_full()
                        .into_any_element()
                }
                (ScrollSource::Custom { .. }, _) => div().size_full().into_any_element(),
                (ScrollSource::List(state), _) => {
                    list(state.clone(), |_, _, _| div().h(px(20.)).into_any_element()).size_full().into_any_element()
                }
                (ScrollSource::Handle(handle), _) => div()
                    .id("scroll")
                    .size_full()
                    .overflow_scroll()
                    .track_scroll(handle)
                    .child(div().size(self.extent))
                    .into_any_element(),
            };
            div().relative().size_full().child(rows).child(scrollbar("bar", self.axis, self.source.clone()))
        }
    }

    fn paint(view: &Entity<View>, cx: &mut VisualTestContext) -> Option<Layout> {
        cx.draw(Point::default(), size(px(200.), px(200.)), |_, _| AnyView::from(view.clone()));
        cx.update(|window, _| window.refresh());
        view.read_with(cx, |view, cx| view.source.layout(view.axis, cx))
    }

    fn exercise(cx: &mut TestAppContext, source: ScrollSource, axis: Axis, uniform: Option<UniformListScrollHandle>) {
        cx.update(crate::init);
        let (view, cx) = cx.add_window_view(|_, _| View { source, axis, uniform, extent: px(800.) });
        cx.simulate_resize(size(px(200.), px(200.)));
        let initial = paint(&view, cx).unwrap();
        assert_eq!(initial.thumb.size.along(axis), px(50.));
        assert_eq!(initial.thumb.origin.along(axis), px(0.));
        let click = initial.track.center();
        cx.simulate_mouse_move(click, None, Modifiers::none());
        paint(&view, cx);
        cx.simulate_click(click, Modifiers::none());
        let paged = paint(&view, cx).unwrap();
        assert_eq!(paged.distance, px(200.));
        assert_eq!(paged.thumb.origin.along(axis), px(50.));
        cx.simulate_mouse_down(paged.thumb.center(), MouseButton::Left, Modifiers::none());
        paint(&view, cx);
        let outside = point(px(250.), px(250.));
        cx.simulate_mouse_move(outside, MouseButton::Left, Modifiers::none());
        let end = paint(&view, cx).unwrap();
        assert_eq!(end.distance, end.max);
        assert_eq!(end.thumb.origin.along(axis), px(150.));
        cx.simulate_mouse_up(outside, MouseButton::Left, Modifiers::none());
        paint(&view, cx);
        cx.simulate_mouse_move(click, None, Modifiers::none());
        assert_eq!(paint(&view, cx).unwrap().distance, end.max);
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        paint(&view, cx);
    }

    #[gpui::test]
    fn shrinking_content_cancels_the_grab_even_if_it_grows_again(cx: &mut TestAppContext) {
        cx.update(crate::init);
        let extent = Rc::new(std::cell::Cell::new(px(800.)));
        let read = extent.clone();
        let offset = Rc::new(std::cell::Cell::new(px(0.)));
        let write = offset.clone();
        let source = ScrollSource::custom(
            move |_| (Bounds::new(Point::default(), size(px(200.), px(200.))), read.get(), px(0.)),
            move |distance, _| write.set(distance),
        );
        let (view, cx) =
            cx.add_window_view(|_, _| View { source, axis: Axis::Vertical, uniform: None, extent: px(800.) });
        cx.simulate_resize(size(px(200.), px(200.)));
        let layout = paint(&view, cx).unwrap();
        cx.simulate_mouse_down(layout.thumb.center(), MouseButton::Left, Modifiers::none());
        extent.set(px(100.));
        assert!(paint(&view, cx).is_none());
        extent.set(px(800.));
        let target = paint(&view, cx).unwrap().track.center();
        cx.simulate_mouse_move(target, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
        paint(&view, cx);
        assert_eq!(offset.get(), px(0.));
    }

    #[gpui::test]
    fn custom_offset_pages_and_drags(cx: &mut TestAppContext) {
        let offset = Rc::new(std::cell::Cell::new(px(0.)));
        let read = offset.clone();
        let source = ScrollSource::custom(
            move |_| (Bounds::new(Point::default(), size(px(200.), px(200.))), px(800.), read.get()),
            move |distance, _| offset.set(distance),
        );
        exercise(cx, source, Axis::Vertical, None);
    }

    #[gpui::test]
    fn horizontal_track_pages_and_thumb_drags(cx: &mut TestAppContext) {
        exercise(cx, (&ScrollHandle::new()).into(), Axis::Horizontal, None);
    }

    #[gpui::test]
    fn uniform_list_pages_and_drags(cx: &mut TestAppContext) {
        let handle = UniformListScrollHandle::new();
        exercise(cx, (&handle).into(), Axis::Vertical, Some(handle));
    }

    #[gpui::test]
    fn measured_list_pages_and_drags(cx: &mut TestAppContext) {
        let list = ListState::new(40, ListAlignment::Top, px(800.));
        exercise(cx, (&list).into(), Axis::Vertical, None);
    }

    #[gpui::test]
    fn no_bar_when_content_fits_and_minimum_thumb_when_it_grows(cx: &mut TestAppContext) {
        cx.update(crate::init);
        let (view, cx) = cx.add_window_view(|_, _| View {
            source: (&ScrollHandle::new()).into(),
            axis: Axis::Vertical,
            uniform: None,
            extent: px(100.),
        });
        cx.simulate_resize(size(px(200.), px(200.)));
        assert!(paint(&view, cx).is_none());
        cx.simulate_mouse_move(point(px(195.), px(20.)), None, Modifiers::none());
        assert!(paint(&view, cx).is_none());
        view.update(cx, |view, cx| {
            view.extent = px(5000.);
            cx.notify();
        });
        assert_eq!(paint(&view, cx).unwrap().thumb.size.height, MIN_THUMB);
        cx.simulate_event(gpui::ScrollWheelEvent {
            position: point(px(100.), px(100.)),
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-200.))),
            ..Default::default()
        });
        assert!(paint(&view, cx).unwrap().thumb.top() > px(0.));
    }
}
