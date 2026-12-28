//! Pointer capture for the header of the note prompt.
use super::*;

const REST_TOP: f32 = super::super::super::MODAL_TOP;
/// The width of the assistant panel in `assistant_dialog`; it must match there.
const PANEL_WIDTH: f32 = 560.;
/// The height of the row that moves the panel: the header.
const HANDLE: f32 = 56.;
/// The least gap between the panel and the edge of the window.
const MARGIN: f32 = 8.;

/// How far a panel may move from the place the overlay gives it.
///
/// Both ends are offsets in window pixels, so the middle of the panel is not
/// needed: the overlay centres it and the same room is on both sides.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Limits {
    pub x: (f32, f32),
    pub y: (f32, f32),
}

impl Limits {
    /// The room a panel has in a window of `viewport`'s size.
    pub(super) fn of(viewport: gpui::Size<Pixels>) -> Self {
        let width = f32::from(viewport.width);
        let height = f32::from(viewport.height);
        let side = ((width - PANEL_WIDTH) / 2. - MARGIN).max(0.);
        // At the top end the header sits one margin below the top edge; at the
        // bottom end it sits one margin above the bottom edge.
        let top = MARGIN - REST_TOP;
        let bottom = (height - REST_TOP - HANDLE - MARGIN).max(top);
        Self { x: (-side, side), y: (top, bottom) }
    }

    fn clamp(&self, point: Point<Pixels>) -> Point<Pixels> {
        gpui::point(px(f32::from(point.x).clamp(self.x.0, self.x.1)), px(f32::from(point.y).clamp(self.y.0, self.y.1)))
    }
}

#[derive(Default)]
pub(super) struct Position {
    offset: Point<Pixels>,
    anchor: Option<Point<Pixels>>,
}

impl Position {
    pub(super) fn offset(&self, window: &Window) -> Point<Pixels> {
        Limits::of(window.viewport_size()).clamp(self.offset)
    }
}

impl Workspace {
    pub(super) fn grab_prompt(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.toolbar.assistant.dialog.as_mut() else { return };
        let position = &mut dialog.position;
        position.anchor = Some(event.position - position.offset(window));
        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn watch_prompt(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let ws = cx.weak_entity();
        gpui::canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let moves = ws.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase != gpui::DispatchPhase::Capture {
                        return;
                    }
                    moves
                        .update(cx, |this, cx| {
                            let Some(dialog) = this.toolbar.assistant.dialog.as_mut() else { return };
                            let position = &mut dialog.position;
                            let Some(anchor) = position.anchor else { return };
                            if event.pressed_button == Some(MouseButton::Left) {
                                position.offset = event.position - anchor;
                                position.offset = position.offset(window);
                            } else {
                                position.anchor = None;
                            }
                            cx.notify();
                        })
                        .ok();
                });
                let ups = ws.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase != gpui::DispatchPhase::Capture || event.button != MouseButton::Left {
                        return;
                    }
                    ups.update(cx, |this, cx| {
                        if let Some(dialog) = this.toolbar.assistant.dialog.as_mut()
                            && dialog.position.anchor.take().is_some()
                        {
                            cx.notify();
                        }
                    })
                    .ok();
                });
            },
        )
        .absolute()
        .size_0()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};

    #[test]
    fn the_header_never_leaves_the_window() {
        for (width, height) in [(400., 1400.), (900., 120.), (1600., 900.)] {
            let limits = Limits::of(size(px(width), px(height)));
            for distance in [-5000., 0., 5000.] {
                let at = limits.clamp(point(px(distance), px(distance)));
                let top = REST_TOP + f32::from(at.y);
                assert!(top >= MARGIN && top + HANDLE <= height - MARGIN);
                if width < PANEL_WIDTH {
                    assert_eq!(at.x, px(0.));
                }
            }
        }
    }
}
