//! The tab bar. Contract: `docs/contracts.md`.

use gpui::{
    AnyElement, Context, EventEmitter, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, Point, Render,
    ScrollHandle, SharedString, Window, div, prelude::*, px, transparent_black,
};
use olivin_ui::{self, Theme, theme};
use olivin_ui::{FONT_UI_SMALL, IconName, RADIUS_M, RADIUS_S, icon};

use crate::{chrome_icon_button, named};

/// The height of a tab, on the bottom edge of the window header.
const HEIGHT: f32 = 32.;
/// No tab is wider than this; a longer title is cut with an ellipsis.
const MAX_WIDTH: f32 = 200.;
/// No tab is narrower than this.
const MIN_WIDTH: f32 = 80.;
const PADDING_LEFT: f32 = 12.;
const PADDING_RIGHT: f32 = 8.;
/// The dot that says the tab has unsaved changes.
const DOT: f32 = 6.;
const CLOSE_SIZE: f32 = 14.;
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
    /// The icon a whiteboard or a graph shows before its title.
    pub icon: Option<IconName>,
}

/// What the user did with a tab. The index is into the list last given to
/// [`TabBar::set_tabs`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TabBarEvent {
    Activate(usize),
    Close(usize),
    /// A tab dropped on another place: the index it had, and the one it has afterwards.
    Move {
        from: usize,
        to: usize,
    },
    /// The button after the last tab: a new note.
    NewNote,
}

/// The index to keep as active: one that points at a tab.
fn active_index(len: usize, active: Option<usize>) -> Option<usize> {
    active.filter(|index| *index < len)
}

pub struct TabBar {
    tabs: Vec<TabLabel>,
    active: Option<usize>,
    focused: bool,
    group: Option<usize>,
    scroll: ScrollHandle,
    /// A press on a tab that may still become a drag.
    press: Option<Press>,
}

/// A press on a tab: a click while the pointer stays, a drag once it moves.
struct Press {
    from: usize,
    start: Point<gpui::Pixels>,
    moved: bool,
    /// The index the tab would take, in the list as it is now.
    place: Option<usize>,
}

pub(crate) struct TabMenuEvent(pub usize, pub Point<gpui::Pixels>);

impl EventEmitter<TabBarEvent> for TabBar {}
impl EventEmitter<TabMenuEvent> for TabBar {}

impl TabBar {
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self { tabs: Vec::new(), active: None, focused: true, group: None, scroll: ScrollHandle::new(), press: None }
    }

    pub fn set_tabs(&mut self, tabs: Vec<TabLabel>, active: Option<usize>, cx: &mut Context<Self>) {
        self.set_group_tabs(tabs, active, true, None, cx);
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
            self.scroll.scroll_to_item(index);
        }
        cx.notify();
    }

    fn selector(&self, name: &str) -> String {
        self.group.map_or_else(|| name.to_string(), |group| format!("group-{group}-{name}"))
    }

    fn tab(&self, index: usize, label: &TabLabel, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx).clone();
        let is_active = self.active == Some(index);
        let (text, muted, faint) = if is_active && self.focused {
            (theme.text, theme.text, theme.text)
        } else {
            (theme.text_muted, theme.text_muted, theme.text_faint)
        };
        let (surface_hover, radius) = (theme.surface_hover, if is_active { RADIUS_M } else { RADIUS_S });
        let dot = if label.dirty { theme.accent } else { transparent_black() };
        let group = self.selector(&format!("tab-{index}"));

        let tab = named(
            div()
                .group(group.clone())
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .flex_shrink_0()
                .h(px(HEIGHT))
                .min_w(px(MIN_WIDTH))
                .max_w(px(MAX_WIDTH))
                .pl(px(PADDING_LEFT))
                .pr(px(PADDING_RIGHT))
                .cursor_pointer(),
            group.clone(),
        )
        .text_size(FONT_UI_SMALL);
        let tab = if is_active {
            tab.bg(theme.background).rounded_t(radius).text_color(text)
        } else {
            tab.rounded(radius).text_color(muted).hover(move |style| style.bg(surface_hover))
        };

        let tab_icon = label.icon.map(|name| icon(name).text_color(faint));

        tab.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                cx.emit(TabMenuEvent(index, event.position));
            }),
        )
        .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
            this.dragged(event, index, cx);
        }))
        .child(
            // Everything but the close button: one click target per tab.
            named(
                div().flex().flex_row().items_center().gap_1().flex_1().min_w(px(0.)).h_full().cursor_pointer(),
                format!("{group}-label"),
            )
            .children(tab_icon)
            .child(div().flex_1().min_w(px(0.)).truncate().child(SharedString::from(label.title.clone())))
            .child(div().size(px(DOT)).flex_none().rounded_full().bg(dot))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.pressed(index, event, cx);
                }),
            ),
        )
        .child(
            named(div().flex().items_center().flex_none().rounded_sm().cursor_pointer(), format!("{group}-close"))
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(TabBarEvent::Close(index));
                }))
                .child(
                    icon(IconName::Close)
                        .size(px(CLOSE_SIZE))
                        .text_color(if is_active { muted } else { transparent_black() })
                        .group_hover(group, move |style| style.text_color(muted)),
                ),
        )
        .into_any_element()
    }

    /// A press on a tab: a click while the pointer stays put, a drag once it moves.
    fn pressed(&mut self, index: usize, event: &MouseDownEvent, cx: &mut Context<Self>) {
        self.press = Some(Press { from: index, start: event.position, moved: false, place: None });
        cx.notify();
    }

    /// Moves further than the threshold, or not: a dragged tab goes where
    /// `place` says, and the tab under the pointer is that place.
    fn dragged(&mut self, event: &MouseMoveEvent, place: usize, cx: &mut Context<Self>) {
        let Some(press) = &mut self.press else { return };
        if !press.moved && (event.position - press.start).magnitude() > DRAG_THRESHOLD {
            press.moved = true;
        }
        if !press.moved {
            return;
        }
        press.place = Some(place);
        cx.notify();
        // The tab bar would otherwise take every move for the place after the last tab.
        cx.stop_propagation();
    }

    /// A move over the tab bar itself: the dragged tab goes after the last one.
    fn dragged_to_end(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        self.dragged(event, self.tabs.len(), cx);
    }

    /// The release inside the tab bar: a click activates, a drag moves.
    fn released(&mut self, cx: &mut Context<Self>) {
        let Some(press) = self.press.take() else { return };
        let len = self.tabs.len();
        if press.moved {
            if let Some(place) = press.place {
                let to = if place > press.from { place - 1 } else { place };
                cx.emit(TabBarEvent::Move { from: press.from, to });
            }
        } else if press.from < len {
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let place = self.press.as_ref().filter(|press| press.moved).and_then(|press| press.place);
        let mut tabs = Vec::with_capacity(self.tabs.len().saturating_mul(2));
        for (index, label) in self.tabs.iter().enumerate() {
            if place == Some(index) {
                tabs.push(Self::place_line(&theme));
            }
            tabs.extend(self.divider(index, &theme));
            tabs.push(self.tab(index, label, cx));
        }
        if place == Some(self.tabs.len()) {
            tabs.push(Self::place_line(&theme));
        }

        div()
            .flex()
            .flex_row()
            .items_end()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                this.dragged_to_end(event, cx);
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.released(cx)))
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
                    .children(tabs),
            )
            .child(
                div().flex().items_center().flex_none().px_1().pb(px(3.)).child(
                    chrome_icon_button(self.selector("new-note"), IconName::Add, &theme, theme.text_muted, theme.text)
                        .on_click(cx.listener(|_, _, _, cx| {
                            cx.emit(TabBarEvent::NewNote);
                        })),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(title: &str, dirty: bool) -> TabLabel {
        TabLabel { title: title.to_string(), dirty, icon: None }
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
