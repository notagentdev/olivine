//! The foot line of the Vim keys: `:`, `/` and `?`, with their history and the
//! errors of what they ran.

use gpui::prelude::*;
use gpui::{Context, Div, Stateful, div, px};
use olivin_ui::{FONT_UI_SMALL, RADIUS_S, theme};

use crate::Editor;

/// What the line runs when Enter comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// `:`: a range and a command.
    Ex,
    /// `/` and `?`: a pattern, searched forward or back.
    Search { forward: bool },
}

/// The line while it is open: what is typed, and why it failed.
#[derive(Clone, Debug)]
pub(crate) struct Line {
    pub(crate) kind: Kind,
    pub(crate) text: String,
    /// Why the last Enter did nothing, in the `error` colour.
    pub(crate) error: Option<String>,
    /// Where the history led, while the user steps through it.
    pub(crate) index: Option<usize>,
    /// The unfinished line, restored after stepping past the newest entry.
    pub(crate) draft: Option<String>,
}

impl Line {
    pub(crate) fn navigate(&mut self, history: &[String], up: bool) {
        if up {
            let index = match self.index {
                Some(index) => index.checked_sub(1),
                None => history.len().checked_sub(1),
            };
            if let Some((index, text)) = index.and_then(|index| history.get(index).map(|text| (index, text))) {
                if self.index.is_none() {
                    self.draft = Some(self.text.clone());
                }
                self.text = text.clone();
                self.index = Some(index);
                self.error = None;
            }
        } else if let Some(index) = self.index {
            if let Some(text) = history.get(index + 1) {
                self.index = Some(index + 1);
                self.text = text.clone();
            } else {
                self.index = None;
                self.text = self.draft.take().unwrap_or_default();
            }
            self.error = None;
        }
    }

    pub(crate) fn edited(&mut self) {
        self.index = None;
        self.draft = None;
        self.error = None;
    }

    fn prefix(&self) -> &'static str {
        match self.kind {
            Kind::Ex => ":",
            Kind::Search { forward: true } => "/",
            Kind::Search { forward: false } => "?",
        }
    }
}

impl Editor {
    /// The foot line, and the `recording @a` badge; `None` when both are away.
    pub(crate) fn vim_line(&mut self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let recording = self.vim.recording;
        let message = self.vim.message.clone();
        if self.vim.line.is_none() && recording.is_none() && message.is_none() {
            return None;
        }
        let theme = theme(cx).clone();
        let line = self.vim.line.as_ref().map(|line| {
            let color = if line.error.is_some() { theme.error } else { theme.text };
            let shown = match &line.error {
                Some(error) => format!("{} {}", line.prefix(), error),
                None => format!("{}{}", line.prefix(), line.text),
            };
            named("vim-cmdline-text").text_color(color).child(shown)
        });
        let status = message
            .filter(|_| self.vim.line.is_none())
            .map(|message| named("vim-cmdline-message").text_color(theme.text_muted).child(message));
        let badge = recording.map(|name| {
            named("vim-recording")
                .px(px(6.))
                .rounded(RADIUS_S)
                .bg(theme.accent)
                .text_color(theme.background)
                .child(format!("recording @{name}"))
        });
        Some(
            named("vim-cmdline")
                .absolute()
                .left(px(0.))
                .right(px(0.))
                .bottom(px(0.))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(8.))
                .py(px(4.))
                .bg(theme.surface)
                .border_t_1()
                .border_color(theme.border)
                .text_size(FONT_UI_SMALL)
                .text_color(theme.text)
                .children(line)
                .children(status)
                .children(badge),
        )
    }
}

/// An element with an id and, in tests, the selector a headless test finds it by.
fn named(key: &'static str) -> Stateful<Div> {
    div().id(key).debug_selector(move || key.to_owned())
}
