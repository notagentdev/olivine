//! What the editing toolbar of the app needs from the editor (`docs/contracts.md`, "Stage 14: editing toolbar").

use crate::{
    Editor,
    format::{self, Change, Cmd, line},
    reading,
};
use gpui::{Bounds, ClipboardItem, Context, Pixels, px};
use olivin_core::Edit;
use regex::RegexBuilder;
use std::ops::Range;

#[cfg(test)]
mod tests;
mod tools;
pub(crate) use tools::plain;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Brush {
    Command(Cmd),
    Callout(String),
    Color(bool, String),
    Wrap(String, String, CaretAfter),
    Regex(RegexEdit),
}

pub(crate) fn valid_color(color: &str) -> bool {
    color.strip_prefix('#').is_some_and(|hex| matches!(hex.len(), 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn replacement(range: Range<usize>, text: String) -> Change {
    Change { select: range.start..range.start + text.len(), edit: Edit { range, text } }
}

fn offset(text: &str, at: usize, lines: i32, columns: i32) -> usize {
    let here = line(text, at);
    let column = text.get(here.start..at).unwrap_or_default().chars().count().saturating_add_signed(columns as isize);
    let mut target = here;
    for _ in 0..lines.unsigned_abs() {
        if lines < 0 && target.start > 0 {
            target = line(text, target.start - 1);
        } else if lines > 0
            && let Some(n) = text.get(target.end..).and_then(|s| s.find('\n'))
        {
            target = line(text, target.end + n + 1);
        } else {
            break;
        }
    }
    text.get(target.clone()).and_then(|s| s.char_indices().nth(column)).map_or(target.end, |(i, _)| target.start + i)
}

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
        let column = self.column.get();
        if column.size.width <= px(0.) {
            return None;
        }
        self.layout.borrow().selection_rects(self.buffer.selection()?, self.text_origin(column)).into_iter().next()
    }

    fn editable(&self) -> bool {
        !self.is_input() && !reading::on(self.mode)
    }

    pub(crate) fn change_at_carets(&mut self, mut make: impl FnMut(&str, &Range<usize>) -> Option<Change>) -> bool {
        if !self.editable() {
            return false;
        }
        self.at_carets(|editor, _, _| {
            let Some(Change { edit, select }) = make(editor.text(), &editor.selection()) else {
                return false;
            };
            if editor.text().get(edit.range.clone()) == Some(edit.text.as_str()) {
                return false;
            }
            let changed = editor.buffer.replace_range(edit.range, &edit.text);
            editor.buffer.select(select);
            changed
        })
    }

    fn apply_changes(
        &mut self,
        make: impl FnMut(&str, &Range<usize>) -> Option<Change>,
        cx: &mut Context<Self>,
    ) -> bool {
        let changed = self.change_at_carets(make);
        if changed {
            self.after_edit(true, cx);
        }
        changed
    }

    /// Puts `prefix` before and `suffix` after the selection (the current line without one), in one undo step.
    /// Returns false in the reading view or when nothing changed.
    pub fn wrap_selection(&mut self, prefix: &str, suffix: &str, caret: CaretAfter, cx: &mut Context<Self>) -> bool {
        let mut last_line = None;
        let changed = self.apply_changes(
            |text, sel| {
                let range = if sel.is_empty() {
                    let range = line(text, sel.start);
                    if last_line.replace(range.start) == Some(range.start) {
                        return None;
                    }
                    range
                } else {
                    sel.clone()
                };
                let mut change = replacement(range.clone(), format!("{prefix}{}{suffix}", text.get(range.clone())?));
                let start = range.start + prefix.len();
                change.select = match caret {
                    CaretAfter::KeepSelection | CaretAfter::Offset { lines: 0, columns: 0 } => {
                        start..range.end + prefix.len()
                    }
                    CaretAfter::Offset { lines, columns } => {
                        let at = offset(&change.edit.apply(text)?, start, lines, columns);
                        at..at
                    }
                    CaretAfter::NextLineStart => {
                        let end = change.select.end;
                        let next = if change.edit.text.ends_with('\n') {
                            end
                        } else if let Some(i) = text.get(range.end..)?.find('\n') {
                            end + i + 1
                        } else {
                            let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
                            change.edit.text.push_str(nl);
                            end + nl.len()
                        };
                        next..next
                    }
                };
                Some(change)
            },
            cx,
        );
        if changed {
            self.last_format = Some(Brush::Wrap(prefix.into(), suffix.into(), caret));
        }
        changed
    }

    /// Replaces in the selection (the whole note without one), in one undo step. The number of replacements, or the
    /// error of an invalid pattern.
    pub fn regex_replace_selection(&mut self, edit: &RegexEdit, cx: &mut Context<Self>) -> Result<usize, String> {
        if !self.editable() {
            return Ok(0);
        }
        let re = RegexBuilder::new(&edit.pattern)
            .case_insensitive(edit.case_insensitive)
            .multi_line(edit.multiline)
            .build()
            .map_err(|e| e.to_string())?;
        let mut count = 0;
        let whole = self.selections().iter().all(Range::is_empty);
        let mut done = false;
        let changed = self.apply_changes(
            |text, sel| {
                let range = if whole && !done {
                    done = true;
                    0..text.len()
                } else if sel.is_empty() {
                    return None;
                } else {
                    sel.clone()
                };
                let output =
                    re.replacen(text.get(range.clone())?, usize::from(!edit.global), |caps: &regex::Captures<'_>| {
                        count += 1;
                        let mut out = String::new();
                        caps.expand(&edit.replacement, &mut out);
                        out
                    });
                Some(replacement(range, output.into_owned()))
            },
            cx,
        );
        if changed {
            self.last_format = Some(Brush::Regex(edit.clone()));
        }
        Ok(count)
    }

    /// Runs a text tool on the selection (the scope each tool names in X1–X15), in one undo step; `CopyPlainText`
    /// writes the clipboard. Returns the number of lines changed, or a message for the user (X7 reports a count).
    pub fn run_text_tool(&mut self, tool: &TextTool, cx: &mut Context<Self>) -> Result<String, String> {
        if !self.editable() {
            return Err("The note is read-only".into());
        }
        let mut ranges = self.selections();
        ranges.retain(|r| !r.is_empty());
        if matches!(tool, TextTool::InsertBlankLines | TextTool::ExtractBetween { .. })
            || ranges.is_empty() && matches!(tool, TextTool::AddWrap { .. })
        {
            ranges.clear();
            ranges.push(0..self.text().len());
        } else if ranges.is_empty() && matches!(tool, TextTool::TableToList) {
            ranges = tools::table_range(self.text(), self.cursor()).into_iter().collect();
        }
        if ranges.is_empty() {
            return Err("Select text first".into());
        }
        let mut changes = Vec::new();
        let mut count = 0;
        for range in ranges {
            let input = self.text().get(range.clone()).ok_or("Invalid selection")?;
            let output = tools::transform(tool, input)?;
            if matches!(tool, TextTool::DedupeLines) {
                count += input.lines().count().saturating_sub(output.lines().count());
            } else if output != input {
                count += input.lines().count();
            }
            changes.push(replacement(range, output));
        }
        if matches!(tool, TextTool::CopyPlainText) {
            cx.write_to_clipboard(ClipboardItem::new_string(
                changes.into_iter().map(|c| c.edit.text).collect::<Vec<_>>().join("\n"),
            ));
            return Ok("Copied plain text".into());
        }
        self.apply_changes(
            |_, sel| {
                let range = &changes.last()?.edit.range;
                if range.start <= sel.start && sel.end <= range.end { changes.pop() } else { None }
            },
            cx,
        );
        Ok(if matches!(tool, TextTool::DedupeLines) {
            format!("Removed {count} duplicate lines")
        } else {
            count.to_string()
        })
    }

    /// Applies a font colour (`Some("#RRGGBB")`) or a background colour to the selection as the toolbar writes it
    /// (HTML), or removes it with `None`, in one undo step.
    pub fn set_text_color(&mut self, font: bool, color: Option<&str>, cx: &mut Context<Self>) -> bool {
        if color.is_some_and(|c| !valid_color(c)) {
            return false;
        }
        let changed = self.apply_changes(|text, sel| format::color_change(text, sel, font, color, true), cx);
        if changed && let Some(color) = color {
            self.last_format = Some(Brush::Color(font, color.into()));
        }
        changed
    }

    pub fn brush_active(&self) -> bool {
        self.brush.is_some()
    }

    pub fn color_brush(&self) -> Option<(bool, &str)> {
        match &self.brush {
            Some(Brush::Color(font, color)) => Some((*font, color)),
            _ => None,
        }
    }

    pub fn set_color_brush(&mut self, font: bool, color: Option<&str>, cx: &mut Context<Self>) -> bool {
        let Some(color) = color else {
            return self.cancel_brush(cx);
        };
        if !self.editable() || !valid_color(color) {
            return false;
        }
        self.brush = Some(Brush::Color(font, color.into()));
        cx.notify();
        true
    }

    pub(crate) fn cancel_brush(&mut self, cx: &mut Context<Self>) -> bool {
        if self.brush.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    pub(crate) fn toggle_brush(&mut self, cx: &mut Context<Self>) {
        if !self.editable() || self.cancel_brush(cx) {
            return;
        }
        self.brush = format::sample(self.text(), &self.selection()).or_else(|| self.last_format.clone());
        cx.notify();
    }

    pub(crate) fn paint_brush(&mut self, cx: &mut Context<Self>) {
        if !self.buffer.has_selection() {
            return;
        }
        match self.brush.clone() {
            Some(Brush::Color(font, color)) => {
                self.apply_changes(|text, sel| format::color_change(text, sel, font, Some(&color), false), cx);
            }
            Some(Brush::Command(cmd)) => {
                self.apply_changes(
                    |text, sel| {
                        if sel.is_empty() || format::sample(text, sel) == Some(Brush::Command(cmd)) {
                            return None;
                        }
                        cmd.apply(text, sel)
                    },
                    cx,
                );
            }
            Some(Brush::Callout(title)) => {
                self.apply_changes(
                    |text, sel| {
                        let mut change = Cmd::Block("callout").apply(text, sel)?;
                        change.edit.text = change.edit.text.replacen("[!note]", &title, 1);
                        change.select = change.select.start - 7 + title.len()..change.select.end - 7 + title.len();
                        Some(change)
                    },
                    cx,
                );
            }
            Some(Brush::Wrap(prefix, suffix, caret)) => {
                self.wrap_selection(&prefix, &suffix, caret, cx);
            }
            Some(Brush::Regex(edit)) => {
                let _ = self.regex_replace_selection(&edit, cx);
            }
            None => {}
        }
    }
}
