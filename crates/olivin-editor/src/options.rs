//! Switches for the editor of a note.

use gpui::Context;

use crate::Editor;

/// What the user can switch on and off for the editor of a note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditorOptions {
    pub readable_line_length: bool,
    pub line_numbers: bool,
    pub indentation_guides: bool,
    pub pair_brackets: bool,
    pub pair_markdown: bool,
}

impl Default for EditorOptions {
    fn default() -> Self {
        Self {
            readable_line_length: true,
            line_numbers: false,
            indentation_guides: true,
            pair_brackets: true,
            pair_markdown: true,
        }
    }
}

impl Editor {
    pub fn options(&self) -> EditorOptions {
        self.options
    }

    pub fn set_options(&mut self, options: EditorOptions, cx: &mut Context<Self>) {
        if !self.is_input() && self.options != options {
            self.options = options;
            self.column_x.reset();
            self.reveal.set(true);
            cx.notify();
        }
    }

    pub(crate) fn pair_options(&self) -> Option<EditorOptions> {
        (!self.is_input() && (self.options.pair_brackets || self.options.pair_markdown)).then_some(self.options)
    }
}
