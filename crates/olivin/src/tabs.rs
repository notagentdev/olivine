//! The tab bar. Contract: `docs/contracts.md`.

use gpui::{
    AnyElement, Context, EventEmitter, IntoElement, Render, ScrollHandle, SharedString, Window, div, prelude::*, px,
    transparent_black,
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
    scroll: ScrollHandle,
}

impl EventEmitter<TabBarEvent> for TabBar {}

impl TabBar {
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self { tabs: Vec::new(), active: None, scroll: ScrollHandle::new() }
    }

    pub fn set_tabs(&mut self, tabs: Vec<TabLabel>, active: Option<usize>, cx: &mut Context<Self>) {
        let active = active_index(tabs.len(), active);
        if self.tabs == tabs && self.active == active {
            return;
        }
        self.tabs = tabs;
        self.active = active;
        if let Some(index) = active {
            self.scroll.scroll_to_item(index);
        }
        cx.notify();
    }

    fn tab(&self, index: usize, label: &TabLabel, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx).clone();
        let is_active = self.active == Some(index);
        let (text, muted, faint) = if is_active {
            (theme.text, theme.text, theme.text)
        } else {
            (theme.text_muted, theme.text_muted, theme.text_faint)
        };
        let (surface_hover, radius) = (theme.surface_hover, if is_active { RADIUS_M } else { RADIUS_S });
        let dot = if label.dirty { theme.accent } else { transparent_black() };
        let group = format!("tab-{index}");

        let mut tab = named(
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
            format!("tab-{index}"),
        )
        .text_size(FONT_UI_SMALL);
        tab = if is_active {
            tab.bg(theme.background).rounded_t(radius).text_color(text)
        } else {
            tab.rounded(radius).text_color(muted).hover(move |style| style.bg(surface_hover))
        };

        let tab_icon = label.icon.map(|name| icon(name).text_color(faint));

        tab.child(
            // Everything but the close button: one click target per tab.
            named(
                div().flex().flex_row().items_center().gap_1().flex_1().min_w(px(0.)).h_full().cursor_pointer(),
                format!("tab-{index}-label"),
            )
            .children(tab_icon)
            .child(div().flex_1().min_w(px(0.)).truncate().child(SharedString::from(label.title.clone())))
            .child(div().size(px(DOT)).flex_none().rounded_full().bg(dot))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(TabBarEvent::Activate(index));
            })),
        )
        .child(
            named(div().flex().items_center().flex_none().rounded_sm().cursor_pointer(), format!("tab-{index}-close"))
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
        let mut tabs = Vec::with_capacity(self.tabs.len().saturating_mul(2));
        for (index, label) in self.tabs.iter().enumerate() {
            tabs.extend(self.divider(index, &theme));
            tabs.push(self.tab(index, label, cx));
        }

        div()
            .flex()
            .flex_row()
            .items_end()
            .flex_1()
            .min_w(px(0.))
            .h_full()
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
            .child(div().flex().items_center().flex_none().px_1().pb(px(3.)).child(
                chrome_icon_button("new-note", IconName::Add, &theme, theme.text_muted, theme.text).on_click(
                    cx.listener(|_, _, _, cx| {
                        cx.emit(TabBarEvent::NewNote);
                    }),
                ),
            ))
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
