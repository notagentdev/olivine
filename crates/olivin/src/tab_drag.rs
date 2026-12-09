//! A tab dragged out of its strip into another group. Contract: `docs/contracts.md`.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyElement, Bounds, Context, Div, Entity, IntoElement, KeyDownEvent, Pixels, Point, Window, div, point, prelude::*,
    px, size,
};
use olivin_ui::{RADIUS_S, theme};

use super::groups::{Direction, GroupId};
use super::{Workspace, title};
use crate::named;
use crate::tabs::TabBar;

/// How much of a document's width or height one edge zone takes.
const EDGE: f32 = 0.25;
/// How far the chip keeps from the pointer, as the file tree's chip does.
const CHIP_GAP: f32 = 12.;
const CHIP_PADDING_X: f32 = 8.;
const CHIP_PADDING_Y: f32 = 2.;

/// Where on a document a dragged tab would land.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Zone {
    Left,
    Right,
    Top,
    Bottom,
    Middle,
}

impl Zone {
    /// The side the new group takes, or none for the middle, which joins the group.
    fn direction(self) -> Option<Direction> {
        match self {
            Zone::Left => Some(Direction::Left),
            Zone::Right => Some(Direction::Right),
            Zone::Top => Some(Direction::Up),
            Zone::Bottom => Some(Direction::Down),
            Zone::Middle => None,
        }
    }
}

/// Whether a dragged tab from `origin`, which has `count` tabs there, may land in `zone`.
fn takes(zone: Zone, group: GroupId, origin: GroupId, count: usize) -> bool {
    match zone {
        Zone::Middle => group != origin,
        _ => group != origin || count > 1,
    }
}

/// The zone of a document under the pointer, and the rectangle it fills.
fn zone_of(bounds: &Bounds<Pixels>, pointer: Point<Pixels>) -> Option<Zone> {
    if !bounds.contains(&pointer) {
        return None;
    }
    let (left, top): (f32, f32) = (bounds.origin.x.into(), bounds.origin.y.into());
    let (width, height): (f32, f32) = (bounds.size.width.into(), bounds.size.height.into());
    let across = ((f32::from(pointer.x) - left) / width.max(1.)).clamp(0., 1.);
    let down = ((f32::from(pointer.y) - top) / height.max(1.)).clamp(0., 1.);
    let edges = [(across, Zone::Left), (1. - across, Zone::Right), (down, Zone::Top), (1. - down, Zone::Bottom)];
    let mut nearest = (f32::MAX, Zone::Middle);
    for (distance, zone) in edges {
        if distance < nearest.0 {
            nearest = (distance, zone);
        }
    }
    Some(if nearest.0 <= EDGE { nearest.1 } else { Zone::Middle })
}

/// The part of the document a zone takes: a quarter at its edge, the whole for the middle.
fn zone_rect(zone: Zone, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
    let column = bounds.size.width * EDGE;
    let row = bounds.size.height * EDGE;
    let (x, y, width, height) = match zone {
        Zone::Left => (bounds.origin.x, bounds.origin.y, column, bounds.size.height),
        Zone::Right => (bounds.origin.x + bounds.size.width - column, bounds.origin.y, column, bounds.size.height),
        Zone::Top => (bounds.origin.x, bounds.origin.y, bounds.size.width, row),
        Zone::Bottom => (bounds.origin.x, bounds.origin.y + bounds.size.height - row, bounds.size.width, row),
        Zone::Middle => (bounds.origin.x, bounds.origin.y, bounds.size.width, bounds.size.height),
    };
    Bounds::new(point(x, y), size(width, height))
}

/// A tab being dragged, and what it is over.
struct Drag {
    /// The tab, by its index among the workspace's tabs.
    tab: usize,
    pointer: Point<Pixels>,
    /// The strip under the pointer, and the place there.
    strip: Option<(GroupId, usize)>,
    /// The document under the pointer, its zone, and the document's bounds.
    zone: Option<(GroupId, Zone, Bounds<Pixels>)>,
}

/// Where each strip was last painted, with the bar it holds.
type Strips = Rc<RefCell<Vec<(GroupId, Entity<TabBar>, Bounds<Pixels>)>>>;
/// Where each document was last painted.
type Documents = Rc<RefCell<Vec<(GroupId, Bounds<Pixels>)>>>;

/// The tab being dragged, and where the strips and documents were last painted.
#[derive(Default)]
pub(crate) struct TabDrag {
    drag: Option<Drag>,
    strips: Strips,
    documents: Documents,
    /// The frames that aimed a drag, for the test that a quiet frame aims none.
    work: u64,
}

impl TabDrag {
    /// A frame starts over: each strip and document notes where it is painted.
    pub(super) fn begin_frame(&self) {
        self.strips.borrow_mut().clear();
        self.documents.borrow_mut().clear();
    }

    /// Notes where the bar of `group` is painted.
    pub(super) fn strip_bounds(&self, group: GroupId, bar: Entity<TabBar>, strip: Div) -> Div {
        let strips = self.strips.clone();
        strip.on_children_prepainted(move |bounds, _, _| {
            if let Some(bounds) = bounds.first() {
                strips.borrow_mut().push((group, bar.clone(), *bounds));
            }
        })
    }

    /// Notes where the document of `group` is painted.
    pub(super) fn document_bounds(&self, group: GroupId, body: Div) -> Div {
        let documents = self.documents.clone();
        body.on_children_prepainted(move |bounds, _, _| {
            if let Some(bounds) = bounds.first() {
                documents.borrow_mut().push((group, *bounds));
            }
        })
    }

    /// Whether a tab is being dragged.
    pub(super) fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Whether a press on a tab is waiting to become a drag: the documents answer no pointer.
    pub(super) fn pressed(&self, cx: &gpui::App) -> bool {
        self.strips.borrow().iter().any(|(_, bar, _)| bar.read(cx).pressing())
    }

    /// The drag is over: no strip shows a place line, and no bar holds a press.
    fn end(&self, cx: &mut Context<Workspace>) {
        for (_, bar, _) in self.strips.borrow().clone() {
            bar.update(cx, |bar, cx| bar.end_drag(cx));
        }
    }
}

impl Workspace {
    /// A pointer move: begins a tab drag, or aims the one that is going on.
    pub(super) fn drag_tab(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if self.tab_drag.drag.is_none() && !self.start_tab_drag(position, cx) {
            return;
        }
        if let Some(drag) = self.tab_drag.drag.as_mut() {
            drag.pointer = position;
        }
        self.aim_tab_drag(cx);
        cx.notify();
    }

    /// Starts a drag of the tab whose press passed the threshold: which bar holds it.
    fn start_tab_drag(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        for (group, bar, _) in self.tab_drag.strips.borrow().clone() {
            if let Some(local) = bar.update(cx, |bar, cx| bar.drag_start(position, cx))
                && let Some(tab) = self.tab_index(group, local)
            {
                self.tab_drag.drag = Some(Drag { tab, pointer: position, strip: None, zone: None });
                return true;
            }
        }
        false
    }

    /// Points every strip's place line and the zone mark at what is under the pointer.
    fn aim_tab_drag(&mut self, cx: &mut Context<Self>) {
        let Some(pointer) = self.tab_drag.drag.as_ref().map(|drag| drag.pointer) else { return };
        self.tab_drag.work += 1;
        let mut aimed = None;
        for (group, bar, bounds) in self.tab_drag.strips.borrow().clone() {
            let place = bar.update(cx, |bar, cx| {
                let place = bounds.contains(&pointer).then(|| bar.place_at(pointer.x));
                bar.set_place(place, cx);
                place
            });
            if let Some(place) = place
                && aimed.is_none()
            {
                aimed = Some((group, place));
            }
        }
        let Some(tab) = self.tab_drag.drag.as_ref().map(|drag| drag.tab) else { return };
        let Some(origin) = self.tabs.get(tab).map(|tab| tab.group) else { return };
        let (count, documents) = (self.tab_indexes(origin).count(), self.tab_drag.documents.borrow().clone());
        let zone = documents.iter().find_map(|(group, bounds)| {
            let zone = zone_of(bounds, pointer)?;
            takes(zone, *group, origin, count).then_some((*group, zone, *bounds))
        });
        if let Some(drag) = self.tab_drag.drag.as_mut() {
            drag.strip = aimed;
            drag.zone = zone;
        }
    }

    /// The pointer is released: the dragged tab goes where it points, if anywhere.
    pub(super) fn end_tab_drag(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab_drag.drag.is_none() {
            return;
        }
        if let Some(drag) = self.tab_drag.drag.as_mut() {
            drag.pointer = position;
        }
        self.aim_tab_drag(cx);
        let Some(drag) = self.tab_drag.drag.take() else { return };
        self.drop_tab_drag(&drag, window, cx);
        self.tab_drag.end(cx);
        cx.notify();
    }

    /// Puts the dragged tab where it was dropped.
    fn drop_tab_drag(&mut self, drag: &Drag, window: &mut Window, cx: &mut Context<Self>) {
        let Some(origin) = self.tabs.get(drag.tab).map(|tab| tab.group) else { return };
        // In its own bar the release is the bar's (`TabBarEvent::Move`): it knows its own place.
        if let Some((group, place)) = drag.strip {
            if group != origin {
                self.move_tab_into(drag.tab, group, place, window, cx);
            }
            return;
        }
        let Some((group, zone, _)) = drag.zone else { return };
        if let Some(direction) = zone.direction() {
            self.move_tab_to_new(drag.tab, group, direction, window, cx);
        } else {
            let place = self.tab_indexes(group).count();
            self.move_tab_into(drag.tab, group, place, window, cx);
        }
    }

    /// The drag is given up: `escape`, or a release outside the window. Nothing moves.
    pub(super) fn cancel_tab_drag(&mut self, cx: &mut Context<Self>) {
        if self.tab_drag.drag.take().is_some() {
            self.tab_drag.end(cx);
            cx.notify();
        }
    }

    /// Escape while dragging a tab gives the drag up.
    pub(super) fn tab_drag_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if self.tab_drag.drag.is_some() && event.keystroke.key == "escape" {
            cx.stop_propagation();
            self.cancel_tab_drag(cx);
        }
    }

    /// The zone mark and the chip that follow a dragged tab.
    pub(super) fn tab_drag_layer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let drag = self.tab_drag.drag.as_ref()?;
        let theme = theme(cx).clone();
        let mut layer = div().absolute().inset_0();
        if let Some((_, zone, bounds)) = drag.zone {
            let rect = zone_rect(zone, bounds);
            layer = layer.child(named(
                div()
                    .absolute()
                    .left(rect.origin.x)
                    .top(rect.origin.y)
                    .w(rect.size.width)
                    .h(rect.size.height)
                    .bg(theme.selection)
                    .border_1()
                    .border_color(theme.accent),
                "tab-drag-zone",
            ));
        }
        if drag.strip.is_none() {
            let title = self.tabs.get(drag.tab).map(|tab| title(&tab.target)).unwrap_or_default();
            layer = layer.child(named(
                div()
                    .absolute()
                    .left(drag.pointer.x + px(CHIP_GAP))
                    .top(drag.pointer.y + px(CHIP_GAP))
                    .px(px(CHIP_PADDING_X))
                    .py(px(CHIP_PADDING_Y))
                    .rounded(RADIUS_S)
                    .occlude()
                    .bg(theme.surface_hover)
                    .text_color(theme.text)
                    .child(title),
                "tab-drag-chip",
            ));
        }
        Some(layer.into_any_element())
    }
}

#[cfg(test)]
impl Workspace {
    /// The frames that aimed a drag; a frame without one adds nothing.
    pub(crate) fn drag_work_for_test(&self) -> u64 {
        self.tab_drag.work
    }
}
