//! The note editor: plain Markdown text.

use gpui::{App, Context, EventEmitter, FocusHandle, Focusable, Window, div, prelude::*};
use olivin_ui::theme;

pub enum EditorEvent {
    /// The text was edited.
    Changed,
    /// The user asked to save (`secondary-s`).
    SaveRequested,
}

pub struct Editor {
    text: String,
    focus_handle: FocusHandle,
}

impl EventEmitter<EditorEvent> for Editor {}

impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Editor {
    pub fn new(text: String, cx: &mut Context<Self>) -> Self {
        Self { text, focus_handle: cx.focus_handle() }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Replaces the whole text, e.g. after the file changed on disk.
    pub fn set_text(&mut self, text: String, cx: &mut Context<Self>) {
        self.text = text;
        cx.notify();
    }
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        // shortcut: read-only lines; replace with a real text editor.
        div()
            .track_focus(&self.focus_handle)
            .size_full()
            .p_4()
            .bg(theme.background)
            .text_color(theme.text)
            .children(self.text.lines().map(|line| div().min_h_5().child(line.to_string())))
    }
}
