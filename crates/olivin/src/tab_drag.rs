//! A tab dragged out of its strip into another group. Contract: `docs/contracts.md`.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyElement, Bounds, Context, Div, Entity, IntoElement, KeyDownEvent, Pixels, Point, Window, div, point, prelude::*,
    px, size,
};
use olivin_ui::{RADIUS_S, icon, theme};

use super::groups::{Direction, GroupId};
use super::panels::{DockDrop, DockPlace, PanelKind, Side};
use super::{Target, Workspace};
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

#[derive(Clone, Copy)]
enum Source {
    Tab(usize),
    Group(GroupId),
    Panel(PanelKind),
    Ribbon(&'static str),
}

#[derive(Clone, Copy)]
enum Aim {
    Strip(GroupId, usize),
    Document(GroupId, Zone, Bounds<Pixels>),
    /// A whole group dropped beside another one.
    Group(GroupId, Zone, Bounds<Pixels>),
    Dock(DockDrop, Bounds<Pixels>, bool),
    Ribbon(Option<&'static str>, Bounds<Pixels>),
}

struct Drag {
    source: Source,
    pointer: Point<Pixels>,
    aim: Option<Aim>,
}

#[derive(Clone, Copy)]
pub(super) enum Hit {
    DockStrip(Side, usize, usize),
    DockIcon(Side, usize, usize),
    DockBody(Side, usize, usize),
    Ribbon,
    RibbonIcon(&'static str),
}

type Strips = Rc<RefCell<Vec<(GroupId, Entity<TabBar>, Bounds<Pixels>)>>>;
type Documents = Rc<RefCell<Vec<(GroupId, Bounds<Pixels>)>>>;
/// The area each group fills, which a whole group dropped beside another one aims at.
type Panes = Rc<RefCell<Vec<(GroupId, Bounds<Pixels>)>>>;
type Hits = Rc<RefCell<Vec<(Hit, Bounds<Pixels>)>>>;

#[derive(Default)]
pub(crate) struct TabDrag {
    press: Option<(Source, Point<Pixels>)>,
    drag: Option<Drag>,
    cancelled: bool,
    strips: Strips,
    documents: Documents,
    panes: Panes,
    hits: Hits,
    work: u64,
}

fn vertical_line(x: Pixels, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
    Bounds::new(point(x - px(1.), bounds.origin.y), size(px(2.), bounds.size.height))
}

fn horizontal_line(y: Pixels, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
    Bounds::new(point(bounds.origin.x, y - px(1.)), size(bounds.size.width, px(2.)))
}

impl TabDrag {
    pub(super) fn begin_frame(&self) {
        self.strips.borrow_mut().clear();
        self.documents.borrow_mut().clear();
        self.panes.borrow_mut().clear();
        self.hits.borrow_mut().clear();
    }

    pub(super) fn strip_bounds(&self, group: GroupId, bar: Entity<TabBar>, strip: Div) -> Div {
        let strips = self.strips.clone();
        strip.on_children_prepainted(move |bounds, _, _| {
            if let Some(bounds) = bounds.first() {
                strips.borrow_mut().push((group, bar.clone(), *bounds));
            }
        })
    }

    pub(super) fn document_bounds(&self, group: GroupId, body: Div) -> Div {
        let documents = self.documents.clone();
        body.on_children_prepainted(move |bounds, _, _| {
            if let Some(bounds) = bounds.first() {
                documents.borrow_mut().push((group, *bounds));
            }
        })
    }

    pub(super) fn track(&self, hit: Hit, wrapper: Div) -> Div {
        let hits = self.hits.clone();
        wrapper.on_children_prepainted(move |bounds, _, _| {
            if let Some(bounds) = bounds.first() {
                hits.borrow_mut().push((hit, *bounds));
            }
        })
    }

    /// The area a group fills, for a whole group dragged beside another one.
    pub(super) fn pane_bounds(&self, group: GroupId, pane: Div) -> Div {
        let panes = self.panes.clone();
        pane.on_children_prepainted(move |bounds, _, _| {
            let mut all = bounds.iter();
            let Some(first) = all.next() else { return };
            // The header, the toolbars and the document together fill the pane.
            let (mut left, mut top) = (first.origin.x, first.origin.y);
            let (mut right, mut bottom) = (first.right(), first.bottom());
            for bounds in all {
                left = left.min(bounds.origin.x);
                top = top.min(bounds.origin.y);
                right = right.max(bounds.right());
                bottom = bottom.max(bounds.bottom());
            }
            panes.borrow_mut().push((group, Bounds::new(point(left, top), size(right - left, bottom - top))));
        })
    }

    pub(super) fn press_panel(&mut self, panel: PanelKind, position: Point<Pixels>) {
        self.press = Some((Source::Panel(panel), position));
        self.cancelled = false;
    }

    pub(super) fn press_ribbon(&mut self, name: &'static str, position: Point<Pixels>) {
        self.press = Some((Source::Ribbon(name), position));
        self.cancelled = false;
    }

    pub(super) fn press_group(&mut self, group: GroupId, position: Point<Pixels>) {
        self.press = Some((Source::Group(group), position));
        self.cancelled = false;
    }

    pub(super) fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub(super) fn allow_click(&self) -> bool {
        !self.dragging() && !self.cancelled
    }

    pub(super) fn pressed(&self, cx: &gpui::App) -> bool {
        self.press.is_some() || self.strips.borrow().iter().any(|(_, bar, _)| bar.read(cx).pressing())
    }

    fn end(&self, cx: &mut Context<Workspace>) {
        for (_, bar, _) in self.strips.borrow().clone() {
            bar.update(cx, |bar, cx| bar.end_drag(cx));
        }
    }

    fn dock_aim(&self, pointer: Point<Pixels>) -> Option<Aim> {
        let hits = self.hits.borrow();
        hits.iter().find_map(|(hit, bounds)| {
            if !bounds.contains(&pointer) {
                return None;
            }
            let (side, row, place, mark, line) = match *hit {
                Hit::DockStrip(side, row, count) => {
                    let mut icons = hits.iter().filter_map(|(hit, rect)| match *hit {
                        Hit::DockIcon(s, r, index) if s == side && r == row => Some((index, *rect)),
                        _ => None,
                    });
                    let (place, x) = icons
                        .clone()
                        .find_map(|(index, icon)| {
                            (pointer.x < icon.center().x).then_some((index, icon.origin.x - px(2.)))
                        })
                        .unwrap_or_else(|| {
                            (count, icons.next_back().map_or(bounds.origin.x, |(_, icon)| icon.right() + px(2.)))
                        });
                    (side, row, DockPlace::Insert(place), vertical_line(x, *bounds), true)
                }
                Hit::DockBody(side, row, count) => {
                    let (place, zone) = if pointer.y <= bounds.origin.y + bounds.size.height * EDGE {
                        (DockPlace::Above, Zone::Top)
                    } else if pointer.y >= bounds.bottom() - bounds.size.height * EDGE {
                        (DockPlace::Below, Zone::Bottom)
                    } else {
                        (DockPlace::Insert(count), Zone::Middle)
                    };
                    (side, row, place, zone_rect(zone, *bounds), false)
                }
                _ => return None,
            };
            Some(Aim::Dock(DockDrop { side, row, place }, mark, line))
        })
    }

    fn ribbon_aim(&self, pointer: Point<Pixels>) -> Option<Aim> {
        let hits = self.hits.borrow();
        let bounds = hits
            .iter()
            .find_map(|(hit, bounds)| (matches!(hit, Hit::Ribbon) && bounds.contains(&pointer)).then_some(*bounds))?;
        let mut buttons = hits.iter().filter_map(|(hit, rect)| match *hit {
            Hit::RibbonIcon(name) => Some((name, *rect)),
            _ => None,
        });
        let (before, y) = buttons
            .clone()
            .find_map(|(name, rect)| (pointer.y < rect.center().y).then_some((Some(name), rect.origin.y - px(4.))))
            .or_else(|| buttons.next_back().map(|(_, rect)| (None, rect.bottom() + px(4.))))?;
        Some(Aim::Ribbon(before, horizontal_line(y, bounds)))
    }
}

impl Workspace {
    pub(super) fn drop_tree_file(
        &mut self,
        path: &olivin_core::VaultPath,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let strip =
            self.tab_drag.strips.borrow().iter().find_map(|(group, _, bounds)| bounds.contains(&at).then_some(*group));
        let document =
            self.tab_drag.documents.borrow().iter().find_map(|(group, bounds)| bounds.contains(&at).then_some(*group));
        let Some(group) = strip.or(document) else { return };
        self.preview_close(cx);
        self.focus_group(group, window, cx);
        // A drag begins in the sidebar. Even within the focused group its
        // document needs the keyboard back for the next edit or undo.
        self.focus_active(window, cx);
        if strip.is_none()
            && let Some(tab) = self.groups.active(group).and_then(|index| self.tabs.get(index))
        {
            match &tab.kind {
                super::TabKind::Canvas(board) => {
                    board.update(cx, |board, cx| board.drop_file(path.as_str().to_owned(), at, cx));
                    return;
                }
                super::TabKind::Note(editor) if editor.read(cx).mode() != olivin_editor::Mode::Reading => {
                    let Some(note) = tab.path() else { return };
                    let link = olivin_index::NewLink { embed: crate::embeds::picture(path), ..self.new_link() };
                    let text = self.session.index().link_markup(path, note, &link);
                    editor.update(cx, |editor, cx| editor.drop_link(&text, at, cx));
                    return;
                }
                _ => {}
            }
        }
        // A drop on a strip (or a read-only document) opens the file in that group.
        let target = Target::File(path.clone());
        if let Some(index) = self.index_in_group(group, &target) {
            self.activate(index, window, cx);
        } else if let Some(index) = self.index_of(&target) {
            if path.kind() == olivin_core::FileKind::Note {
                self.show_note_in_group(index, group, window, cx);
            } else {
                self.move_to_existing_group(index, group, None, window, cx);
            }
        } else {
            self.open_path(path, window, cx);
        }
    }
}

impl Workspace {
    pub(super) fn press_group(&mut self, group: GroupId, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.tab_drag.press_group(group, position);
        cx.notify();
    }

    pub(super) fn drag_tab(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if self.tab_drag.drag.is_none() {
            let source = if let Some((source, start)) = self.tab_drag.press {
                if (position - start).magnitude() < 4. {
                    return;
                }
                Some(source)
            } else {
                self.tab_drag.strips.borrow().iter().find_map(|(group, bar, _)| {
                    let local = bar.update(cx, |bar, cx| bar.drag_start(position, cx))?;
                    self.tab_index(*group, local).map(Source::Tab)
                })
            };
            let Some(source) = source else { return };
            self.tab_drag.drag = Some(Drag { source, pointer: position, aim: None });
        }
        self.aim_tab_drag(position, cx);
        cx.notify();
    }

    fn aim_tab_drag(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(source) = self.tab_drag.drag.as_ref().map(|drag| drag.source) else { return };
        self.tab_drag.work += 1;
        if let Source::Group(group) = source {
            // A group moves as one, so no strip shows where a single tab would land.
            for (_, bar, _) in self.tab_drag.strips.borrow().clone() {
                bar.update(cx, |bar, cx| bar.set_place(None, cx));
            }
            let aim = self.group_aim(group, pointer);
            if let Some(drag) = self.tab_drag.drag.as_mut() {
                drag.pointer = pointer;
                drag.aim = aim;
            }
            return;
        }
        let origin = match source {
            Source::Tab(tab) => self.tabs.get(tab).map(|tab| (tab.group, self.tab_indexes(tab.group).count())),
            _ => None,
        };
        let mut aim = match source {
            Source::Ribbon(_) => self.tab_drag.ribbon_aim(pointer),
            Source::Panel(_) => self.tab_drag.dock_aim(pointer),
            Source::Tab(index) if self.tabs.get(index).is_some_and(|tab| matches!(tab.target, Target::Panel(_))) => {
                self.tab_drag.dock_aim(pointer)
            }
            Source::Tab(_) | Source::Group(_) => None,
        };
        if !matches!(source, Source::Ribbon(_)) {
            for (group, bar, bounds) in self.tab_drag.strips.borrow().iter() {
                let place = bar.update(cx, |bar, cx| {
                    let place = (aim.is_none() && bounds.contains(&pointer)).then(|| bar.place_at(pointer.x));
                    bar.set_place(place, cx);
                    place
                });
                if let Some(place) = place {
                    aim = Some(Aim::Strip(*group, place));
                }
            }
            aim = aim.or_else(|| {
                self.tab_drag.documents.borrow().iter().find_map(|(group, bounds)| {
                    let zone = zone_of(bounds, pointer)?;
                    origin
                        .is_none_or(|(from, count)| takes(zone, *group, from, count))
                        .then_some(Aim::Document(*group, zone, *bounds))
                })
            });
        }
        if let Some(drag) = self.tab_drag.drag.as_mut() {
            drag.pointer = pointer;
            drag.aim = aim;
        }
    }

    /// Where a dragged group would land: beside another group, or above or below it in its column.
    fn group_aim(&self, group: GroupId, pointer: Point<Pixels>) -> Option<Aim> {
        let column = self.groups.column_of(group);
        let panes = self.tab_drag.panes.borrow();
        panes.iter().find_map(|(target, bounds)| {
            if *target == group {
                return None;
            }
            let zone = zone_of(bounds, pointer)?;
            if matches!(zone, Zone::Middle) {
                // The middle of another group takes no group: only its sides do.
                return None;
            }
            // Across a column the group takes that place; in one column only up or down is a move.
            let row = matches!(zone, Zone::Top | Zone::Bottom);
            if !row && column.is_some() && column == self.groups.column_of(*target) {
                return None;
            }
            Some(Aim::Group(*target, zone, *bounds))
        })
    }

    pub(super) fn end_tab_drag(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.tab_drag.press = None;
        self.tab_drag.cancelled = false;
        self.aim_tab_drag(position, cx);
        let outside = !Bounds::new(point(px(0.), px(0.)), window.viewport_size()).contains(&position);
        self.release_tab_drag(outside, window, cx);
    }

    /// The button came up outside the window: over the title bar, or off it altogether, where a dragged tab
    /// is let go into a window of its own (`detached.rs`).
    pub(super) fn end_tab_drag_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tab_drag.press = None;
        self.tab_drag.cancelled = false;
        self.release_tab_drag(true, window, cx);
    }

    fn release_tab_drag(&mut self, outside: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.tab_drag.drag.take() else { return };
        self.tab_drag.end(cx);
        match (drag.source, outside) {
            (Source::Tab(index), true) => self.detach_tab(index, window, cx),
            _ => self.drop_tab_drag(drag, window, cx),
        }
        cx.notify();
    }

    fn drop_tab_drag(&mut self, drag: Drag, window: &mut Window, cx: &mut Context<Self>) {
        match (drag.source, drag.aim) {
            // The tab bar handles a release in its own strip.
            (Source::Tab(index), Some(Aim::Strip(group, place)))
                if self.tabs.get(index).is_some_and(|tab| tab.group != group) =>
            {
                self.move_tab_into(index, group, place, window, cx);
            }
            (Source::Tab(index), Some(Aim::Document(group, zone, _))) => {
                if let Some(direction) = zone.direction() {
                    self.move_tab_to_new(index, group, direction, window, cx);
                } else {
                    let place = self.tab_indexes(group).count();
                    self.move_tab_into(index, group, place, window, cx);
                }
            }
            (Source::Tab(index), Some(Aim::Dock(drop, _, _))) => {
                if let Some(Target::Panel(panel)) = self.tabs.get(index).map(|tab| &tab.target) {
                    self.drop_in_dock(*panel, Some(index), drop, window, cx);
                }
            }
            (Source::Panel(panel), Some(Aim::Dock(drop, _, _))) => self.drop_in_dock(panel, None, drop, window, cx),
            (Source::Panel(panel), Some(Aim::Strip(group, place))) => {
                self.drop_panel_in_centre(panel, group, Some(place), window, cx);
            }
            (Source::Panel(panel), Some(Aim::Document(group, zone, _))) => {
                let group =
                    zone.direction().map_or(group, |direction| self.groups.insert(group, direction, window, cx));
                self.drop_panel_in_centre(panel, group, None, window, cx);
            }
            (Source::Ribbon(name), Some(Aim::Ribbon(before, _))) => self.move_ribbon(name, before, cx),
            (Source::Group(id), Some(Aim::Group(target, zone, _))) => {
                if let Some(direction) = zone.direction() {
                    self.move_group_beside(id, target, direction, window, cx);
                }
            }
            _ => {}
        }
    }

    pub(super) fn cancel_tab_drag(&mut self, cx: &mut Context<Self>) {
        self.tab_drag.cancelled = self.tab_drag.press.take().is_some();
        if self.tab_drag.drag.take().is_some() {
            self.tab_drag.end(cx);
            cx.notify();
        }
    }

    pub(super) fn tab_drag_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if self.tab_drag.dragging() && event.keystroke.key == "escape" {
            cx.stop_propagation();
            self.cancel_tab_drag(cx);
        }
    }

    /// The title of the tab a group shows, for the chip that follows the pointer.
    fn group_title(&self, group: GroupId) -> String {
        self.groups
            .active(group)
            .and_then(|local| self.tab_index(group, local))
            .and_then(|index| self.tabs.get(index))
            .map_or_else(|| "Group".to_owned(), |tab| tab.title())
    }

    pub(super) fn tab_drag_layer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let drag = self.tab_drag.drag.as_ref()?;
        let theme = theme(cx).clone();
        let mut layer = div().absolute().inset_0();
        let mark = match drag.aim {
            Some(Aim::Document(_, zone, bounds)) => Some((zone_rect(zone, bounds), false, "tab-drag-zone")),
            Some(Aim::Dock(_, bounds, line)) => {
                Some((bounds, line, if line { "panel-drag-place" } else { "panel-drag-zone" }))
            }
            Some(Aim::Ribbon(_, bounds)) => Some((bounds, true, "ribbon-drag-place")),
            Some(Aim::Group(_, zone, bounds)) => Some((zone_rect(zone, bounds), false, "group-drag-zone")),
            _ => None,
        };
        if let Some((rect, line, selector)) = mark {
            layer = layer.child(named(
                div()
                    .absolute()
                    .left(rect.origin.x)
                    .top(rect.origin.y)
                    .w(rect.size.width)
                    .h(rect.size.height)
                    .when(line, |mark| mark.bg(theme.accent))
                    .when(!line, |mark| mark.bg(theme.selection).border_1().border_color(theme.accent)),
                selector,
            ));
        }
        let panel = match drag.source {
            Source::Panel(panel) => Some(panel),
            Source::Tab(index) => self.tabs.get(index).and_then(|tab| match tab.target {
                Target::Panel(panel) => Some(panel),
                _ => None,
            }),
            Source::Group(_) | Source::Ribbon(_) => None,
        };
        let chip = if let Some(panel) = panel {
            let (image, _, title) = panel.chrome();
            Some((Some(image), title.to_owned(), "panel-drag-chip"))
        } else if let Source::Group(group) = drag.source {
            Some((None, self.group_title(group), "group-drag-chip"))
        } else if let Source::Tab(index) = drag.source
            && !matches!(drag.aim, Some(Aim::Strip(..)))
        {
            self.tabs.get(index).map(|tab| (None, tab.title(), "tab-drag-chip"))
        } else {
            None
        };
        if let Some((image, title, selector)) = chip {
            layer = layer.child(named(
                div()
                    .absolute()
                    .left(drag.pointer.x + px(CHIP_GAP))
                    .top(drag.pointer.y + px(CHIP_GAP))
                    .px(px(CHIP_PADDING_X))
                    .py(px(CHIP_PADDING_Y))
                    .rounded(RADIUS_S)
                    .occlude()
                    .flex()
                    .items_center()
                    .gap_1()
                    .bg(theme.surface_hover)
                    .text_color(theme.text)
                    .children(image.map(|image| icon(image).text_color(theme.text)))
                    .child(title),
                selector,
            ));
        }
        Some(layer.into_any_element())
    }
}

#[cfg(test)]
#[gpui::test]
fn dropping_past_the_last_visible_dock_icon_appends_the_panel(cx: &mut gpui::TestAppContext) {
    use crate::ui_tests::{Fixture, bounds, opening, repaint, start};
    use gpui::{Modifiers, MouseButton};
    let fixture = Fixture::new(&[]);
    let (_, cx) = start(cx, &fixture, opening(&fixture));
    cx.simulate_resize(gpui::size(px(1500.), px(800.)));
    repaint(cx);
    let source = bounds(cx, "right-tab-outline").center();
    let last = bounds(cx, "right-tab-footnotes");
    let target = gpui::point(last.right() - px(2.), last.center().y);
    cx.simulate_mouse_down(source, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(source + gpui::point(px(1.), px(0.)), Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_move(target, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
    repaint(cx);
    assert!(bounds(cx, "right-tab-outline").center().x > bounds(cx, "right-tab-footnotes").center().x);
}

#[cfg(test)]
impl Workspace {
    pub(crate) fn drag_layer_for_test(&self, cx: &mut Context<Self>) -> bool {
        self.tab_drag_layer(cx).is_some()
    }

    /// The frames that aimed a drag; a frame without one adds nothing.
    pub(crate) fn drag_work_for_test(&self) -> u64 {
        self.tab_drag.work
    }
}
