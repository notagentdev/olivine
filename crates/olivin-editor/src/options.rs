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
    /// Whether the text under a heading folds away.
    pub fold_headings: bool,
    /// Whether the items under a list item fold away.
    pub fold_indent: bool,
    /// Whether Enter continues a list and keeps the numbers of an ordered one right.
    pub smart_lists: bool,
    /// Whether Tab puts a tab character instead of four spaces.
    pub indent_with_tabs: bool,
}

impl Default for EditorOptions {
    fn default() -> Self {
        Self {
            readable_line_length: true,
            line_numbers: false,
            indentation_guides: true,
            pair_brackets: true,
            pair_markdown: true,
            fold_headings: true,
            fold_indent: true,
            smart_lists: true,
            indent_with_tabs: true,
        }
    }
}

impl Editor {
    pub fn options(&self) -> EditorOptions {
        self.options
    }

    pub fn set_options(&mut self, options: EditorOptions, cx: &mut Context<Self>) {
        if !self.is_input() && self.options != options {
            let folds_changed =
                self.options.fold_headings != options.fold_headings || self.options.fold_indent != options.fold_indent;
            self.options = options;
            if folds_changed {
                self.update_fold_options(cx);
            }
            self.column_x.reset();
            self.reveal.set(true);
            cx.notify();
        }
    }

    pub(crate) fn pair_options(&self) -> Option<EditorOptions> {
        (!self.is_input() && (self.options.pair_brackets || self.options.pair_markdown)).then_some(self.options)
    }
}
