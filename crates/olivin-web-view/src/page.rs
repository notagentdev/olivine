use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use gpui::{
    AnyElement, App, Bounds, ContentMask, Corners, Element, ElementId, GlobalElementId, HitboxBehavior, Hsla,
    InspectorElementId, IntoElement, LayoutId, MouseDownEvent, Pixels, Point, RenderImage, Size, Task, WeakEntity,
    Window, div, fill, prelude::*, px,
};
use olivin_ui::{FONT_UI_MEDIUM, FONT_UI_SMALL, IconName, icon, theme};

use crate::{NativeView, WebView, WidgetFrame};

/// The three-way rule of being shown, for a web page and a widget: the owner allows it, the element is painted, it is
/// not clipped away. Gives whether the request changed; the caller notifies.
pub(crate) fn set_shown(owner: &mut bool, shown: bool, host: Option<&Rc<RefCell<NativeHost>>>) -> bool {
    if *owner == shown {
        return false;
    }
    *owner = shown;
    if let Some(host) = host {
        let mut host = host.borrow_mut();
        host.wanted = shown;
        if !shown {
            if host.picture.is_some() {
                // The native view goes when its picture is on the screen: see `Page::paint`.
                host.native.focus_parent();
            } else {
                host.hide();
            }
        }
    }
    true
}

/// Takes the picture of a visible page before something is put over it, and gives it back when no place shows the page.
pub(crate) fn cover(placed: bool, covered: bool, host: Option<&Rc<RefCell<NativeHost>>>, cx: &mut App) {
    let Some(host) = host else { return };
    let mut host = host.borrow_mut();
    if placed && covered {
        if host.visible
            && host.picture.is_none()
            && let Some(image) = host.native.picture()
        {
            host.picture = Some(Picture { image, offset: host.offset, size: host.bounds.size });
        }
    } else if !placed && let Some(picture) = host.picture.take() {
        host.hide();
        discard(picture.image, cx);
    }
}

/// Frees what the windows keep of `image`, after each drew a frame without it.
fn discard(image: Arc<RenderImage>, cx: &mut App) {
    cx.defer(move |cx| {
        for window in cx.windows() {
            let image = image.clone();
            let _ = window.update(cx, |_, window, _| {
                window.refresh();
                window.on_next_frame(move |window, _| {
                    window.on_next_frame(move |window, _| {
                        let _ = window.drop_image(image);
                    });
                });
            });
        }
    });
}

/// The page as it was when something was put over it.
#[derive(Clone)]
struct Picture {
    image: Arc<RenderImage>,
    /// Where it lies in the element.
    offset: Point<Pixels>,
    size: Size<Pixels>,
}

pub(crate) struct NativeHost {
    native: Box<dyn NativeView>,
    bounds: Bounds<Pixels>,
    visible: bool,
    /// The owner's last request.
    wanted: bool,
    /// Where the native view starts in its element, of which a part may be clipped away.
    offset: Point<Pixels>,
    picture: Option<Picture>,
    paint: u64,
    _events: Task<()>,
}

impl NativeHost {
    pub(crate) fn new(native: Box<dyn NativeView>, events: Task<()>) -> Self {
        Self {
            native,
            bounds: Bounds::default(),
            visible: false,
            wanted: false,
            offset: Point::default(),
            picture: None,
            paint: 0,
            _events: events,
        }
    }

    pub(crate) fn native(&self) -> &dyn NativeView {
        self.native.as_ref()
    }

    #[cfg(test)]
    pub(crate) fn has_picture(&self) -> bool {
        self.picture.is_some()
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
            if self.picture.is_none() {
                self.hide();
            }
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
    /// A widget builds its native view at its first paint that may be shown, and learns where it lies.
    widget: Option<WeakEntity<WidgetFrame>>,
}

impl Page {
    pub(crate) fn new(view: &WebView, cx: &App) -> Self {
        Self {
            stand_in: stand_in(None, view.title(), Some(view.address()), view.unavailable(), cx).into_any_element(),
            host: view.host.as_ref().map(Rc::downgrade).unwrap_or_default(),
            shown: view.shown(),
            widget: None,
        }
    }

    pub(crate) fn widget(frame: &WidgetFrame, entity: WeakEntity<WidgetFrame>, cx: &App) -> Self {
        let mark = icon(IconName::Extensions).size(px(32.0)).text_color(theme(cx).text_faint);
        Self {
            stand_in: stand_in(Some(mark.into_any_element()), None, None, frame.unavailable(), cx).into_any_element(),
            host: frame.host().map(Rc::downgrade).unwrap_or_default(),
            shown: frame.shown(),
            widget: Some(entity),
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
    /// The whole element and the part of it that is not clipped.
    type PrepaintState = (Bounds<Pixels>, Bounds<Pixels>);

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
    ) -> (Bounds<Pixels>, Bounds<Pixels>) {
        self.stand_in.prepaint(window, cx);
        let clipped = bounds.intersect(&window.content_mask().bounds);
        if self.shown
            && !clipped.is_empty()
            && self.host.strong_count() == 0
            && let Some(widget) = &self.widget
        {
            self.host = widget.update(cx, |frame, cx| frame.build_native(window, cx)).unwrap_or_default();
        }
        if self.shown && self.host.strong_count() > 0 && !clipped.is_empty() {
            window.insert_hitbox(clipped, HitboxBehavior::Normal);
        }
        (bounds, clipped)
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        (): &mut (),
        (whole, clipped): &mut (Bounds<Pixels>, Bounds<Pixels>),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(host) = self.host.upgrade() {
            let mut host = host.borrow_mut();
            host.paint = host.paint.wrapping_add(1);
            host.offset = if self.shown { clipped.origin - whole.origin } else { host.offset };
            let placed = host.place(*clipped, self.shown);
            if let Some(picture) = host.picture.clone() {
                paint_picture(&picture, *whole, *clipped, window, cx);
                if placed {
                    // It lies under the native view in this frame only, so that no gap is seen.
                    host.picture = None;
                    discard(picture.image, cx);
                } else {
                    if host.visible {
                        let host = self.host.clone();
                        window.on_next_frame(move |_, _| hide_unwanted(&host));
                    }
                    return;
                }
            }
            if placed {
                let paint = host.paint;
                // The widget may post its place, which reaches the native view: the host is free again.
                drop(host);
                if let Some(widget) = &self.widget {
                    let (whole, clipped) = (*whole, *clipped);
                    let _ = widget.update(cx, |frame, _| frame.set_place(whole, clipped));
                }
                let presence = FramePresence { host: self.host.clone(), paint };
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

fn paint_picture(picture: &Picture, whole: Bounds<Pixels>, clipped: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    window.paint_quad(fill(clipped, theme(cx).background));
    window.with_content_mask(Some(ContentMask { bounds: clipped }), |window| {
        let bounds = Bounds::new(whole.origin + picture.offset, picture.size);
        let _ = window.paint_image(bounds, Corners::default(), picture.image.clone(), 0, false);
    });
}

/// The picture is on the screen now: the native view goes, unless it is wanted again.
pub(crate) fn hide_unwanted(host: &Weak<RefCell<NativeHost>>) {
    if let Some(host) = host.upgrade() {
        let mut host = host.borrow_mut();
        if !host.wanted {
            host.hide();
        }
    }
}

/// The look of a page without its native view: a mark, its title and address when it has them, the reason.
fn stand_in(
    mark: Option<AnyElement>,
    title: Option<&str>,
    address: Option<&str>,
    reason: Option<&str>,
    cx: &App,
) -> impl IntoElement {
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
            .items_center()
            .gap(px(6.0))
            .children(mark)
            .when_some(title, |div, title| div.child(line(title, theme.text, FONT_UI_MEDIUM, "title")))
            .when_some(address, |div, address| div.child(line(address, theme.text_muted, FONT_UI_SMALL, "address")))
            .when_some(reason, |div, reason| div.child(line(reason, theme.text_faint, FONT_UI_SMALL, "reason"))),
    )
}
