use std::cell::RefCell;
use std::rc::{Rc, Weak};

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, HitboxBehavior, Hsla, InspectorElementId,
    IntoElement, LayoutId, MouseDownEvent, Pixels, Point, Task, Window, div, prelude::*, px,
};
use olivin_ui::{FONT_UI_MEDIUM, FONT_UI_SMALL, theme};

use crate::{NativeView, WebView};

pub(crate) struct NativeHost {
    native: Box<dyn NativeView>,
    bounds: Bounds<Pixels>,
    visible: bool,
    paint: u64,
    _events: Task<()>,
}

impl NativeHost {
    pub(crate) fn new(native: Box<dyn NativeView>, events: Task<()>) -> Self {
        Self { native, bounds: Bounds::default(), visible: false, paint: 0, _events: events }
    }

    pub(crate) fn native(&self) -> &dyn NativeView {
        self.native.as_ref()
    }

    pub(crate) fn focus(&self) {
        if self.visible {
            self.native.focus();
        }
    }

    pub(crate) fn hide(&mut self) {
        if self.visible {
            self.native.focus_parent();
            self.visible = !self.native.set_visible(false);
        }
    }

    fn place(&mut self, bounds: Bounds<Pixels>, shown: bool) -> bool {
        if bounds.is_empty() {
            self.hide();
            return false;
        }
        if bounds != self.bounds {
            if !self.native.set_bounds(bounds) {
                self.hide();
                return false;
            }
            self.bounds = bounds;
        }
        if !shown {
            self.hide();
            return false;
        }
        if !self.visible {
            self.visible = self.native.set_visible(true);
        }
        self.visible
    }
}

impl Drop for NativeHost {
    fn drop(&mut self) {
        self.hide();
    }
}

/// The rendered frame owns the mouse listener (including when gpui reuses cached paint).
/// When a new frame omits this element, gpui drops the old listener before presenting it.
/// A fresh paint takes over before the previous listener is dropped.
struct FramePresence {
    host: Weak<RefCell<NativeHost>>,
    paint: u64,
}

impl FramePresence {
    fn focus_parent_outside(&self, position: Point<Pixels>) {
        if let Some(host) = self.host.upgrade() {
            let host = host.borrow();
            if host.paint == self.paint && host.visible && !host.bounds.contains(&position) {
                host.native.focus_parent();
            }
        }
    }
}

impl Drop for FramePresence {
    fn drop(&mut self) {
        if let Some(host) = self.host.upgrade() {
            let mut host = host.borrow_mut();
            if host.paint == self.paint {
                host.hide();
            }
        }
    }
}

pub(crate) struct Page {
    stand_in: AnyElement,
    host: Weak<RefCell<NativeHost>>,
    shown: bool,
}

impl Page {
    pub(crate) fn new(view: &WebView, cx: &App) -> Self {
        Self {
            stand_in: stand_in(view, cx).into_any_element(),
            host: view.host.as_ref().map(Rc::downgrade).unwrap_or_default(),
            shown: view.shown(),
        }
    }
}

impl IntoElement for Page {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Page {
    type RequestLayoutState = ();
    type PrepaintState = Bounds<Pixels>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.stand_in.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Bounds<Pixels> {
        self.stand_in.prepaint(window, cx);
        let clipped = bounds.intersect(&window.content_mask().bounds);
        if self.shown && self.host.strong_count() > 0 && !clipped.is_empty() {
            window.insert_hitbox(clipped, HitboxBehavior::Normal);
        }
        clipped
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        (): &mut (),
        clipped: &mut Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(host) = self.host.upgrade() {
            let mut host = host.borrow_mut();
            host.paint = host.paint.wrapping_add(1);
            if host.place(*clipped, self.shown) {
                let presence = FramePresence { host: self.host.clone(), paint: host.paint };
                window.on_mouse_event(move |event: &MouseDownEvent, phase, _, _| {
                    if phase.capture() {
                        presence.focus_parent_outside(event.position);
                    }
                });
                return;
            }
        }
        self.stand_in.paint(window, cx);
    }
}

fn stand_in(view: &WebView, cx: &App) -> impl IntoElement {
    let theme = theme(cx);
    let line = |text: &str, color: Hsla, font: Pixels, _kind: &str| {
        let text = text.replace(['\n', '\r'], " ");
        let line = div().w_full().truncate().text_center().text_color(color).text_size(font);
        #[cfg(test)]
        let line = line.debug_selector(|| format!("web-{_kind}: {text}"));
        line.child(text)
    };
    div().size_full().flex().justify_center().items_center().bg(theme.background).overflow_hidden().child(
        div()
            .flex()
            .flex_col()
            .w_full()
            .max_w(px(480.0))
            .min_w_0()
            .gap(px(6.0))
            .when_some(view.title(), |div, title| div.child(line(title, theme.text, FONT_UI_MEDIUM, "title")))
            .child(line(view.address(), theme.text_muted, FONT_UI_SMALL, "address"))
            .when_some(view.unavailable(), |div, reason| {
                div.child(line(reason, theme.text_faint, FONT_UI_SMALL, "reason"))
            }),
    )
}
