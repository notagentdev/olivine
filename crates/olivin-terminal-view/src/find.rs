//! The search bar over the grid: matches in the grid and the whole scrollback.

use gpui::{
    AnyElement, ClipboardItem, Context, Div, InteractiveElement, IntoElement, KeystrokeEvent, ParentElement,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use olivin_terminal::{SearchMatch, SearchOptions};
use olivin_ui::{FONT_UI_SMALL, IconName, RADIUS_S, icon, icon_button, theme, tooltip};

use crate::TerminalView;

#[derive(Default)]
pub(crate) struct Find {
    pub(crate) query: String,
    pub(crate) options: SearchOptions,
    pub(crate) matches: Vec<SearchMatch>,
    pub(crate) current: usize,
    /// The regular expression does not compile.
    pub(crate) invalid: bool,
    /// The content the matches were found in.
    generation: u64,
}

impl Find {
    /// "2 of 5".
    pub(crate) fn count(&self) -> SharedString {
        if self.invalid {
            "Invalid expression".into()
        } else if self.matches.is_empty() {
            "0 of 0".into()
        } else {
            format!("{} of {}", self.current + 1, self.matches.len()).into()
        }
    }
}

/// Cmd+F on macOS; elsewhere Ctrl+Shift+F, as Ctrl+F belongs to the shell.
fn is_find_key(event: &KeystrokeEvent) -> bool {
    let mods = event.keystroke.modifiers;
    mods.secondary() && !mods.alt && mods.shift != cfg!(target_os = "macos") && event.keystroke.key == "f"
}

impl TerminalView {
    /// Takes the keys of the search bar; whether this one was taken.
    pub(crate) fn find_key(&mut self, event: &KeystrokeEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if is_find_key(event) {
            self.open_find(window, cx);
        } else if !self.find_focus.is_focused(window) {
            return false;
        } else {
            let key = &event.keystroke;
            match key.key.as_str() {
                "escape" => self.close_find(window, cx),
                "enter" => self.step(!key.modifiers.shift, cx),
                "backspace" => self.edit_query(cx, |query| {
                    query.pop();
                }),
                "v" if key.modifiers.secondary() => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|item: ClipboardItem| item.text()) {
                        self.type_query(&text, cx);
                    }
                }
                _ => return false,
            }
        }
        cx.stop_propagation();
        true
    }

    pub(crate) fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.is_none() {
            self.find = Some(Find::default());
        }
        window.focus(&self.find_focus);
        cx.notify();
    }

    pub(crate) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find = None;
        window.focus(&self.focus);
        cx.notify();
    }

    pub(crate) fn type_query(&mut self, text: &str, cx: &mut Context<Self>) {
        self.edit_query(cx, |query| query.extend(text.chars().filter(|c| !c.is_control())));
    }

    fn edit_query(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut String)) {
        if let Some(find) = &mut self.find {
            edit(&mut find.query);
            self.search(true, cx);
        }
    }

    /// Finds the matches. A new query starts at the first match on or below the screen as it is scrolled, else
    /// at the last one; new output keeps the current match.
    pub(crate) fn search(&mut self, fresh: bool, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else { return };
        find.generation = self.terminal.content_generation();
        let previous = find.matches.get(find.current).copied();
        let result = self.terminal.search(&find.query, find.options);
        find.invalid = result.is_err();
        find.matches = result.unwrap_or_default();
        let top = -(self.terminal.display_offset() as i32);
        find.current = previous
            .filter(|_| !fresh)
            .and_then(|previous| find.matches.iter().position(|one| one.start >= previous.start))
            .or_else(|| find.matches.iter().position(|one| one.start.line.0 >= top))
            .unwrap_or_else(|| find.matches.len().saturating_sub(1));
        if fresh {
            self.show_current();
        }
        cx.notify();
    }

    /// Searches again when the terminal has changed since.
    pub(crate) fn refresh_find(&mut self, cx: &mut Context<Self>) {
        if self.find.as_ref().is_some_and(|find| find.generation != self.terminal.content_generation()) {
            self.search(false, cx);
        }
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        self.refresh_find(cx);
        let Some(find) = &mut self.find else { return };
        let count = find.matches.len();
        if count > 0 {
            find.current = (find.current + if forward { 1 } else { count - 1 }) % count;
            self.show_current();
            cx.notify();
        }
    }

    fn show_current(&self) {
        if let Some(find) = &self.find
            && let Some(current) = find.matches.get(find.current)
        {
            self.terminal.scroll_to_line(current.start.line.0);
        }
    }

    fn toggle(&mut self, option: fn(&mut SearchOptions) -> &mut bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(find) = &mut self.find {
            let flag = option(&mut find.options);
            *flag = !*flag;
            window.focus(&self.find_focus);
            self.search(true, cx);
        }
    }

    pub(crate) fn find_bar(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let find = self.find.as_ref()?;
        let focused = self.find_focus.is_focused(window);
        let colors = theme(cx).clone();
        let toggle = |id: &'static str, name, on: bool, label, cx: &mut Context<Self>| -> Stateful<Div> {
            let button = if on {
                let colors = theme(cx);
                div()
                    .id(id)
                    .size(px(26.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(RADIUS_S)
                    .bg(colors.control)
                    .child(icon(name).text_color(colors.accent_text))
            } else {
                icon_button(id, name, cx)
            };
            button.cursor_pointer().tooltip(tooltip(label)).debug_selector(move || id.into())
        };
        let button = |id: &'static str, name, label, cx: &mut Context<Self>| {
            icon_button(id, name, cx).cursor_pointer().tooltip(tooltip(label)).debug_selector(move || id.into())
        };
        let empty = find.query.is_empty();
        let query = div()
            .id("terminal-find-query")
            .debug_selector(|| "terminal-find-query".into())
            .track_focus(&self.find_focus)
            .flex()
            .items_center()
            .w(px(200.))
            .h(px(26.))
            .px(px(8.))
            .rounded(RADIUS_S)
            .bg(colors.control)
            .border_1()
            .border_color(if focused { colors.accent } else { colors.border })
            .overflow_hidden()
            .whitespace_nowrap()
            .cursor_text()
            .text_color(if empty { colors.text_faint } else { colors.text })
            .when(!empty, |query| query.justify_end())
            .child(div().flex_none().child(if empty { "Find in terminal".to_owned() } else { find.query.clone() }))
            .when(focused, |query| query.child(div().flex_none().w(px(1.)).h(px(16.)).bg(colors.accent)));
        Some(
            div()
                .id("terminal-find")
                .debug_selector(|| "terminal-find".into())
                .absolute()
                .top(px(4.))
                .right(px(8.))
                .occlude()
                .flex()
                .items_center()
                .gap(px(4.))
                .p(px(4.))
                .rounded(RADIUS_S)
                .bg(colors.surface)
                .border_1()
                .border_color(colors.border)
                .text_size(FONT_UI_SMALL)
                .text_color(colors.text_muted)
                // A press on the bar selects nothing in the grid below it.
                .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                .child(query)
                .child(
                    div()
                        .debug_selector(|| {
                            // The count is part of the selector, so a test can read it.
                            format!("terminal-find-count {}", find.count())
                        })
                        .child(find.count()),
                )
                .child(
                    button("terminal-find-previous", IconName::ArrowUp, "Previous", cx)
                        .on_click(cx.listener(|view, _, _, cx| view.step(false, cx))),
                )
                .child(
                    button("terminal-find-next", IconName::ArrowDown, "Next", cx)
                        .on_click(cx.listener(|view, _, _, cx| view.step(true, cx))),
                )
                .child(
                    toggle(
                        "terminal-find-case",
                        IconName::CaseSensitive,
                        find.options.case_sensitive,
                        "Match case",
                        cx,
                    )
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.toggle(|options| &mut options.case_sensitive, window, cx);
                    })),
                )
                .child(
                    toggle("terminal-find-regex", IconName::Regex, find.options.regex, "Regular expression", cx)
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.toggle(|options| &mut options.regex, window, cx);
                        })),
                )
                .child(
                    button("terminal-find-close", IconName::Close, "Close", cx)
                        .on_click(cx.listener(|view, _, window, cx| view.close_find(window, cx))),
                )
                .into_any_element(),
        )
    }
}
