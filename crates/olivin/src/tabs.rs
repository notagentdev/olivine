//! The tab bar. Contract: `docs/contracts.md`.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Context, EventEmitter, IntoElement, MouseButton, MouseDownEvent, MouseUpEvent, Pixels,
    Point, Render, RenderOnce, ScrollHandle, SharedString, Window, canvas, div, prelude::*, px, rems,
    transparent_black,
};
use olivin_ui::{self, Theme, theme};
use olivin_ui::{FONT_UI_SMALL, ICON_SIZE, IconName, RADIUS_M, RADIUS_S, icon};
use unicode_segmentation::UnicodeSegmentation;

use crate::title_bar::TitleBar;
use crate::{chrome_icon_button, named};

/// The height of a tab, on the bottom edge of the window header.
const HEIGHT: f32 = 32.;
/// No tab is narrower than this.
pub(crate) const MIN_WIDTH: f32 = 80.;
const PADDING_LEFT: f32 = 12.;
const PADDING_RIGHT: f32 = 8.;
/// The dot that says the tab has unsaved changes.
const DOT: f32 = 6.;
const CLOSE_SIZE: f32 = 14.;
/// The line around the active tab.
const BORDER: f32 = 1.;
/// How much more of the free room a tab takes than the drag area behind the tabs.
const TAB_GROW: f32 = 1e6;
/// The rule between two tabs, neither of them active.
const DIVIDER: f32 = 16.;
/// How far the pointer must move for a press on a tab to be a drag instead of a click.
const DRAG_THRESHOLD: f64 = 4.;
/// The width of the line that shows where a dragged tab would go.
const PLACE_LINE: f32 = 2.;

/// One tab, as the workspace describes it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TabLabel {
    pub title: String,
    pub dirty: bool,
    /// The full file name, including any extension hidden from the title.
    pub file_name: Option<String>,
    /// The icon a whiteboard or a graph shows without a file icon.
    pub icon: Option<IconName>,
    /// The tab stands in front and shows `Pinned` where the close button stands.
    pub pinned: bool,
}

/// What the user did with a tab. The index is into the list last given to
/// [`TabBar::set_tabs`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TabBarEvent {
    Activate(usize),
    Close(usize),
    /// A tab dragged to another place in this bar.
    Move {
        from: usize,
        to: usize,
    },
    /// A click on the `Pinned` icon of a tab.
    Unpin(usize),
    /// The button after the last tab: a new, empty tab.
    NewTab,
}

/// The width of a tab that shows its whole title.
fn whole_width(title: &str, has_icon: bool, window: &Window) -> Pixels {
    let rem = window.rem_size();
    let style = window.text_style();
    let title = SharedString::from(title.replace(['\n', '\r'], " "));
    let run = style.to_run(title.len());
    let title = window.text_system().shape_line(title, FONT_UI_SMALL, &[run], None).width.ceil();
    let gap = rems(0.25).to_pixels(rem);
    let icon = if has_icon { ICON_SIZE + gap } else { px(0.) };
    icon + title + gap * 2. + px(PADDING_LEFT + PADDING_RIGHT + DOT + CLOSE_SIZE + 2. * BORDER)
}

/// The index to keep as active: one that points at a tab.
fn active_index(len: usize, active: Option<usize>) -> Option<usize> {
    active.filter(|index| *index < len)
}

type TabBounds = Rc<RefCell<Vec<(usize, Bounds<Pixels>)>>>;

pub struct TabBar {
    tabs: Vec<TabLabel>,
    hidden: Option<usize>,
    active: Option<usize>,
    focused: bool,
    group: Option<usize>,
    title_bar: Option<TitleBar>,
    scroll: ScrollHandle,
    /// A press on a tab that may still become a drag.
    press: Option<Press>,
    /// Where the tabs were painted, in tab order.
    rects: TabBounds,
    /// The tab to bring into view in the next frame.
    reveal: Option<usize>,
    /// Where a dragged tab would go, drawn as a line; the workspace decides.
    place: Option<usize>,
}

/// A press on a tab: a click while the pointer stays, a drag once it moves.
struct Press {
    from: usize,
    start: Point<Pixels>,
    moved: bool,
}

pub(crate) struct TabMenuEvent(pub usize, pub Point<gpui::Pixels>);

#[derive(IntoElement)]
struct TabTitle {
    title: SharedString,
    #[cfg(test)]
    index: usize,
}

impl RenderOnce for TabTitle {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line_height = style.line_height.to_pixels(font_size.into(), window.rem_size());
        let font = style.font();
        let shape = move |text: SharedString, window: &Window| {
            let run = style.to_run(text.len());
            window.text_system().shape_line(text, font_size, &[run], None)
        };
        let full = shape(self.title, window);
        let width = full.width.ceil();
        canvas(
            move |bounds, window, cx| {
                // GPUI reuses the intrinsic measurement of nowrap text before flex has settled its width.
                let available = bounds.size.width;
                if full.width <= available {
                    return full;
                }
                let mut wrapper = cx.text_system().line_wrapper(font, font_size);
                let title = wrapper.truncate_line(full.text.clone(), available, "…", &mut Vec::new());
                let mut line = shape(title, window);
                // Per-character advances can differ from the shaped width (e.g. with font fallback).
                while line.width > available {
                    let prefix = line.text.strip_suffix('…').unwrap_or(&line.text);
                    let Some((end, _)) = prefix.grapheme_indices(true).next_back() else { break };
                    let Some(prefix) = prefix.get(..end) else { break };
                    line = shape(format!("{prefix}…").into(), window);
                }
                line
            },
            move |bounds, line, window, cx| {
                if line.width <= bounds.size.width {
                    let _ = line.paint(bounds.origin, line_height, window, cx);
                    #[cfg(test)]
                    if cx.has_global::<DrawnTabTitles>() {
                        let ink = Bounds::new(bounds.origin, gpui::size(line.width, line_height));
                        cx.global_mut::<DrawnTabTitles>().0.insert(self.index, (line.text, ink));
                    }
                }
            },
        )
        .flex_auto()
        .w(width)
        .h(line_height)
        .min_w(px(0.))
    }
}

#[cfg(test)]
#[derive(Default)]
pub(crate) struct DrawnTabTitles(pub std::collections::BTreeMap<usize, (SharedString, Bounds<Pixels>)>);

#[cfg(test)]
impl gpui::Global for DrawnTabTitles {}

impl EventEmitter<TabBarEvent> for TabBar {}
impl EventEmitter<TabMenuEvent> for TabBar {}

impl TabBar {
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self {
            tabs: Vec::new(),
            hidden: None,
            active: None,
            focused: true,
            group: None,
            title_bar: None,
            scroll: ScrollHandle::new(),
            press: None,
            rects: Rc::default(),
            reveal: None,
            place: None,
        }
    }

    pub fn set_tabs(&mut self, tabs: Vec<TabLabel>, active: Option<usize>, cx: &mut Context<Self>) {
        self.set_group_tabs(tabs, active, true, None, cx);
    }

    pub(crate) fn set_hidden(&mut self, hidden: Option<usize>, cx: &mut Context<Self>) {
        if self.hidden != hidden {
            self.hidden = hidden;
            cx.notify();
        }
    }

    pub(crate) fn set_title_bar(&mut self, title_bar: Option<&TitleBar>, cx: &mut Context<Self>) {
        if self.title_bar.is_some() != title_bar.is_some() {
            self.title_bar = title_bar.cloned();
            cx.notify();
        }
    }

    pub(crate) fn set_group_tabs(
        &mut self,
        tabs: Vec<TabLabel>,
        active: Option<usize>,
        focused: bool,
        group: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let active = active_index(tabs.len(), active);
        let changed = self.tabs != tabs || self.active != active;
        if !changed && self.focused == focused && self.group == group {
            return;
        }
        self.tabs = tabs;
        self.active = active;
        self.focused = focused;
        self.group = group;
        if changed && let Some(index) = active {
            self.reveal = Some(index);
        }
        cx.notify();
    }

    fn selector(&self, name: &str) -> String {
        self.group.map_or_else(|| name.to_string(), |group| format!("group-{group}-{name}"))
    }

    fn tab(&self, index: usize, label: &TabLabel, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx).clone();
        let is_active = self.active == Some(index);
        let active_in_focus = is_active && self.focused;
        let (text, muted, faint) = if active_in_focus {
            (theme.text, theme.text, theme.text)
        } else {
            (theme.text_muted, theme.text_muted, theme.text_faint)
        };
        let (surface_hover, radius) = (theme.surface_hover, if is_active { RADIUS_M } else { RADIUS_S });
        let dot = if label.dirty { theme.accent } else { transparent_black() };
        let group = self.selector(&format!("tab-{index}"));
        let tab_icon = label
            .file_name
            .as_deref()
            .filter(|_| crate::file_icons(cx))
            .map(|name| olivin_ui::file_icon_element(name, cx))
            .or_else(|| label.icon.map(|name| icon(name).text_color(faint)));

        let mut tab = named(
            div()
                .group(group.clone())
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                // Too little room: the widest tabs give way first, down to `MIN_WIDTH`, and their titles are cut.
                .flex_1()
                .max_w(whole_width(&label.title, tab_icon.is_some(), window))
                .h(px(HEIGHT))
                .relative()
                .min_w(px(MIN_WIDTH))
                .pl(px(PADDING_LEFT))
                .pr(px(PADDING_RIGHT))
                .cursor_pointer(),
            group.clone(),
        )
        .text_size(FONT_UI_SMALL);
        // The drag area behind the tabs grows too: it gets what the tabs leave.
        tab.style().flex_grow = Some(TAB_GROW);
        let tab = if active_in_focus {
            tab.bg(theme.surface)
                .border_t_1()
                .border_x_1()
                .border_color(theme.border)
                .rounded_t(radius)
                .text_color(text)
        } else if is_active {
            tab.bg(theme.background).rounded_t(radius).text_color(text)
        } else {
            tab.rounded(radius).text_color(muted).hover(move |style| style.bg(surface_hover))
        };

        let pinned = label.pinned;

        tab.on_mouse_down(
            MouseButton::Middle,
            cx.listener(move |_, _, _, cx| {
                cx.emit(TabBarEvent::Close(index));
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                cx.emit(TabMenuEvent(index, event.position));
            }),
        )
        .child(
            // Where the tab is, for the place a dragged tab would take.
            {
                let rects = self.rects.clone();
                canvas(move |bounds, _, _| rects.borrow_mut().push((index, bounds)), |_, _, _, _: &mut gpui::App| {})
                    .absolute()
                    .size_full()
            },
        )
        .child(
            // Everything but the close button: one click target per tab.
            named(
                div().flex().flex_row().items_center().gap_1().flex_1().min_w(px(0.)).h_full().cursor_pointer(),
                format!("{group}-label"),
            )
            .children(tab_icon)
            .child(TabTitle {
                title: label.title.replace(['\n', '\r'], " ").into(),
                #[cfg(test)]
                index,
            })
            .child(div().size(px(DOT)).flex_none().rounded_full().bg(dot))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.pressed(index, event, cx);
                }),
            ),
        )
        .child(
            // The close button; for a pinned tab the icon that unpins it, in the same place.
            named(
                div().flex().items_center().flex_none().rounded_sm().cursor_pointer(),
                format!("{group}-{}", if label.pinned { "pin" } else { "close" }),
            )
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(if pinned { TabBarEvent::Unpin(index) } else { TabBarEvent::Close(index) });
            }))
            .child(if pinned {
                icon(IconName::Pinned).size(px(CLOSE_SIZE)).text_color(theme.text_muted)
            } else {
                icon(IconName::Close)
                    .size(px(CLOSE_SIZE))
                    .text_color(if is_active { muted } else { transparent_black() })
                    .group_hover(group, move |style| style.text_color(muted))
            }),
        )
        .into_any_element()
    }

    /// A press on a tab: a click while the pointer stays put, a drag once it moves.
    fn pressed(&mut self, index: usize, event: &MouseDownEvent, cx: &mut Context<Self>) {
        self.press = Some(Press { from: index, start: event.position, moved: false });
        cx.notify();
    }

    /// Whether a press on a tab is waiting: it may become a click or a drag.
    pub(crate) fn pressing(&self) -> bool {
        self.press.is_some()
    }

    /// The tab a press drags, once the pointer moved further than the threshold.
    pub(crate) fn drag_start(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) -> Option<usize> {
        let press = self.press.as_mut()?;
        if !press.moved {
            if (position - press.start).magnitude() < DRAG_THRESHOLD {
                return None;
            }
            press.moved = true;
            cx.notify();
        }
        Some(press.from)
    }

    /// The place a tab dropped at `x` takes: before the first tab the pointer is left of.
    pub(crate) fn place_at(&self, x: Pixels) -> usize {
        self.rects
            .borrow()
            .iter()
            .find_map(|(index, bounds)| (x <= bounds.origin.x + bounds.size.width).then_some(*index))
            .unwrap_or(self.tabs.len())
    }

    /// Shows the line where a dragged tab would go, or none.
    pub(crate) fn set_place(&mut self, place: Option<usize>, cx: &mut Context<Self>) {
        if self.place == place {
            return;
        }
        self.place = place;
        cx.notify();
    }

    /// A drag is over: no place line and no press are left.
    pub(crate) fn end_drag(&mut self, cx: &mut Context<Self>) {
        let place = self.place.take();
        let press = self.press.take();
        if place.is_some() || press.is_some() {
            cx.notify();
        }
    }

    /// The release inside the tab bar: a click activates, a drag moves the tab to where it was let
    /// go. A release on another bar or outside them is the workspace's (`TabBar::end_drag`).
    fn released(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(press) = self.press.take() else { return };
        if press.moved {
            let place = self.place_at(position.x);
            let to = if place > press.from { place - 1 } else { place };
            cx.emit(TabBarEvent::Move { from: press.from, to });
        } else if press.from < self.tabs.len() {
            cx.emit(TabBarEvent::Activate(press.from));
        }
        cx.notify();
    }

    /// The release outside the tab bar: nothing is activated or moved.
    fn released_outside(&mut self, cx: &mut Context<Self>) {
        if self.press.take().is_some() {
            cx.notify();
        }
    }

    /// The line that shows where a dragged tab would go.
    fn place_line(theme: &Theme) -> AnyElement {
        div().flex_none().w(px(PLACE_LINE)).h(px(HEIGHT)).bg(theme.accent).into_any_element()
    }

    /// The rule that keeps two quiet tabs apart, or nothing between tabs that
    /// do not need one.
    fn divider(&self, index: usize, theme: &Theme) -> Option<AnyElement> {
        let before = index.checked_sub(1)?;
        if self.active == Some(index) || self.active == Some(before) {
            return None;
        }
        Some(div().flex_none().w(px(1.)).h(px(DIVIDER)).bg(theme.border).into_any_element())
    }
}

impl Render for TabBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        self.rects.borrow_mut().clear();
        let place = self.place;
        let reveal = self.reveal.take();
        let mut tabs = Vec::with_capacity(self.tabs.len().saturating_mul(2));
        let mut child = None;
        for (index, label) in self.tabs.iter().enumerate() {
            if place == Some(index) {
                tabs.push(Self::place_line(&theme));
            }
            if self.hidden == Some(index) {
                continue;
            }
            tabs.extend(self.divider(index, &theme));
            if reveal == Some(index) {
                child = Some(tabs.len());
            }
            tabs.push(self.tab(index, label, window, cx));
        }
        if place == Some(self.tabs.len()) {
            tabs.push(Self::place_line(&theme));
        }
        // The rules and the place line stand between the tabs, so a tab is not always child `index`.
        if let Some(child) = child {
            self.scroll.scroll_to_item(child);
        }

        div()
            .relative()
            .flex()
            .flex_row()
            .items_end()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, _, cx| this.released(event.position, cx)),
            )
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.released_outside(cx)))
            .child(
                div()
                    .id("tab-bar")
                    .flex()
                    .flex_row()
                    .items_end()
                    .flex_1()
                    .h_full()
                    .overflow_x_scroll()
                    .track_scroll(&self.scroll)
                    .children(tabs)
                    .children(self.title_bar.as_ref().map(|title_bar| {
                        named(title_bar.drag_area(div().flex_1().min_w(px(0.)).h_full()), self.selector("tab-filler"))
                    })),
            )
            .child(olivin_ui::scrollbar("tab-scrollbar", gpui::Axis::Horizontal, &self.scroll))
            .child(
                div().flex().items_center().flex_none().px_1().pb(px(3.)).child(
                    chrome_icon_button(self.selector("new-tab"), IconName::Add, &theme, theme.text_muted, theme.text)
                        .tooltip(olivin_ui::tooltip("New tab"))
                        .on_click(cx.listener(|_, _, _, cx| {
                            cx.emit(TabBarEvent::NewTab);
                        })),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(title: &str, dirty: bool) -> TabLabel {
        TabLabel { title: title.to_string(), dirty, file_name: None, icon: None, pinned: false }
    }

    #[gpui::test]
    fn a_small_pointer_movement_keeps_the_tab_press_a_click(cx: &mut gpui::TestAppContext) {
        let bar = cx.new(TabBar::new);
        bar.update(cx, |bar, cx| {
            bar.set_tabs(vec![label("A", false), label("B", true)], Some(1), cx);
            assert_eq!(bar.active, Some(1));
            bar.pressed(1, &MouseDownEvent::default(), cx);
            assert_eq!(bar.drag_start(gpui::point(px(1.), px(0.)), cx), None);
            assert_eq!(bar.drag_start(gpui::point(px(40.), px(0.)), cx), Some(1));
            bar.end_drag(cx);
            assert!(!bar.pressing());
        });
    }

    #[test]
    fn tab_lists_are_equal_when_titles_and_dirty_flags_match() {
        let tabs = [label("a", false), label("b", true)];
        assert!(tabs == [label("a", false), label("b", true)]);
        assert!(tabs != [label("a", true), label("b", true)]);
        assert!(tabs[..] != [label("a", false)][..]);
    }

    #[test]
    fn only_an_index_that_points_at_a_tab_is_active() {
        assert_eq!(active_index(3, Some(2)), Some(2));
        assert_eq!(active_index(3, Some(3)), None);
        assert_eq!(active_index(0, Some(0)), None);
        assert_eq!(active_index(3, None), None);
    }
}
