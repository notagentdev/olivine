//! The tab bar. Contract: `docs/contracts.md`.

use gpui::{
    AnyElement, Context, EventEmitter, IntoElement, Render, ScrollHandle, SharedString, Window, div, prelude::*, px,
    transparent_black,
};
use olivin_ui::theme;

/// The height of the bar, with or without tabs.
const HEIGHT: f32 = 32.;
/// A title longer than this is cut with an ellipsis.
const TITLE_MAX_WIDTH: f32 = 160.;

/// One tab, as the workspace describes it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TabLabel {
    pub title: String,
    pub dirty: bool,
}

/// What the user did with a tab. The index is into the list last given to
/// [`TabBar::set_tabs`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TabBarEvent {
    Activate(usize),
    Close(usize),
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
        let (text, background, hover) = if is_active {
            (theme.accent, theme.background, theme.background)
        } else {
            (theme.text_muted, theme.surface, theme.surface_hover)
        };
        let (muted, accent) = (theme.text_muted, theme.accent);
        let dot = if label.dirty { accent } else { transparent_black() };

        div()
            .id(SharedString::from(format!("tab-{index}")))
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .flex_shrink_0()
            .h_full()
            .bg(background)
            .border_r_1()
            .border_color(theme.border)
            .hover(move |style| style.bg(hover))
            .child(
                // Everything but the close button: one click target per tab.
                div()
                    .id(SharedString::from(format!("tab-{index}-label")))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .flex_1()
                    .h_full()
                    .pl_2()
                    .pr_1()
                    .cursor_pointer()
                    .text_color(text)
                    .child(div().max_w(px(TITLE_MAX_WIDTH)).truncate().child(SharedString::from(label.title.clone())))
                    .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(dot))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(TabBarEvent::Activate(index));
                    })),
            )
            .child(
                div()
                    .id(SharedString::from(format!("tab-{index}-close")))
                    .flex()
                    .items_center()
                    .h_full()
                    .px_1()
                    .rounded_sm()
                    .cursor_pointer()
                    .text_color(muted)
                    .hover(move |style| style.text_color(text))
                    .child("×")
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(TabBarEvent::Close(index));
                    })),
            )
            .into_any_element()
    }
}

impl Render for TabBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let mut tabs = Vec::with_capacity(self.tabs.len());
        for (index, label) in self.tabs.iter().enumerate() {
            tabs.push(self.tab(index, label, cx));
        }

        div()
            .id("tab-bar")
            .flex()
            .flex_row()
            .flex_shrink_0()
            .h(px(HEIGHT))
            .w_full()
            .overflow_x_scroll()
            .bg(theme.surface)
            .border_b_1()
            .border_color(theme.border)
            .text_sm()
            .track_scroll(&self.scroll)
            .children(tabs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(title: &str, dirty: bool) -> TabLabel {
        TabLabel { title: title.to_string(), dirty }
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
