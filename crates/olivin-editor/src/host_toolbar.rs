//! What the editing toolbar of the app needs from the editor (`docs/contracts.md`, "Stage 14: editing toolbar").
//! Declared by the orchestrator; the editor worker of stage 14 fills the bodies.

use gpui::{Bounds, Context, Pixels};

use crate::Editor;

/// Where the caret goes after [`Editor::wrap_selection`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaretAfter {
    /// The wrapped text stays selected.
    KeepSelection,
    /// Lines and characters from the end of the inserted prefix; 0, 0 keeps the selection.
    Offset { lines: i32, columns: i32 },
    /// The start of the line after the wrapped text.
    NextLineStart,
}

/// A regular-expression replacement on the selection, for the user's own toolbar commands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegexEdit {
    pub pattern: String,
    /// `$1`, `$2` … name the groups.
    pub replacement: String,
    pub global: bool,
    pub case_insensitive: bool,
    pub multiline: bool,
}

/// A text tool of the toolbar, with the values the user gave (`docs/features/editing-toolbar.md`, X1–X15).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextTool {
    CopyPlainText,
    SmartSymbols,
    InsertBlankLines,
    RemoveBlankLines,
    SplitLines,
    MergeLines { separator: String },
    DedupeLines,
    AddWrap { prefix: String, suffix: String },
    NumberLines { start: i64, step: i64, separator: String },
    TrimLines,
    CompressSpaces,
    RemoveWhitespace,
    ListToTable,
    TableToList,
    ExtractBetween { open: String, close: String },
}

impl Editor {
    /// The window bounds of the selection's first line, for a toolbar that follows it. `None` without a selection
    /// or before the editor was drawn.
    pub fn selection_bounds(&self) -> Option<Bounds<Pixels>> {
        None
    }

    /// Puts `prefix` before and `suffix` after the selection (the current line without one), in one undo step.
    /// Returns false in the reading view or when nothing changed.
    pub fn wrap_selection(&mut self, _prefix: &str, _suffix: &str, _caret: CaretAfter, _cx: &mut Context<Self>) -> bool {
        false
    }

    /// Replaces in the selection (the whole note without one), in one undo step. The number of replacements, or the
    /// error of an invalid pattern.
    pub fn regex_replace_selection(&mut self, _edit: &RegexEdit, _cx: &mut Context<Self>) -> Result<usize, String> {
        Ok(0)
    }

    /// Runs a text tool on the selection (the scope each tool names in X1–X15), in one undo step; `CopyPlainText`
    /// writes the clipboard. Returns the number of lines changed, or a message for the user (X7 reports a count).
    pub fn run_text_tool(&mut self, _tool: &TextTool, _cx: &mut Context<Self>) -> Result<String, String> {
        Ok(String::new())
    }

    /// Applies a font colour (`Some("#RRGGBB")`) or a background colour to the selection as the toolbar writes it
    /// (HTML), or removes it with `None`, in one undo step.
    pub fn set_text_color(&mut self, _font: bool, _color: Option<&str>, _cx: &mut Context<Self>) -> bool {
        false
    }
}
