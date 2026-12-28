//! The editing toolbar and commands shared by its three placements.
pub(crate) mod ai;
pub(crate) mod assistant;
mod config;
#[cfg(test)]
mod config_tests;
mod dialogs;
mod inline_completion;
mod rewrite_gate;
mod surface;
#[cfg(test)]
mod tests;
use super::*;
pub(crate) use config::*;
use gpui::{Pixels, Point};
use olivin_editor::host_toolbar::{CaretAfter, RegexEdit, TextTool};
use std::ops::Range;

#[derive(Default)]
pub(super) struct State {
    pub config: Config,
    pub note: bool,
    workspace: bool,
    pub dialog: Option<dialogs::Dialog>,
    pub assistant: assistant::Assistant,
    pub inline: inline_completion::Inline,
    menu: Option<surface::Menu>,
    areas: Rc<std::cell::RefCell<HashMap<GroupId, gpui::Bounds<Pixels>>>>,
    revealed: bool,
    hover: u64,
    middle: Option<Instant>,
    summon: Option<Point<Pixels>>,
}
impl Workspace {
    fn toolbar_editor(&self) -> Option<Entity<Editor>> {
        match &self.tabs.get(self.active?)?.kind {
            TabKind::Note(view) => Some(view.clone()),
            _ => None,
        }
    }
    pub(super) fn toolbar_focused(&self) -> bool {
        self.toolbar.workspace || (self.toolbar.note && self.note_shown())
    }
    pub(super) fn toolbar_changed(&mut self, view: Entity<Editor>, cx: &mut Context<Self>) {
        if self.toolbar_editor().as_ref() != Some(&view) {
            return;
        }
        self.toolbar.summon = None;
        cx.notify();
    }
    fn paint(&self, font: bool, cx: &mut Context<Self>) {
        if let Some(view) = self.toolbar_editor() {
            let config = &self.toolbar.config;
            let value = if font { &config.font } else { &config.background };
            view.update(cx, |v, cx| v.set_text_color(font, Some(value), cx));
        }
    }
    pub(super) fn toolbar_key(&mut self, event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if self.assistant_key(event, window, cx) {
            return;
        }
        if self.toolbar.dialog.is_some() && key.key == "enter" && key.modifiers.secondary() {
            self.submit_toolbar(window, cx);
        } else if key.key == "escape" && self.settings_view.is_none() {
            if self.toolbar.dialog.is_some() {
                self.dismiss_modal(window, cx);
            } else if self.toolbar.menu.take().is_none() && self.toolbar.summon.take().is_none() {
                if self.toolbar.note {
                    self.toolbar.note = false;
                } else {
                    return;
                }
            }
        } else {
            return;
        }
        cx.stop_propagation();
        window.prevent_default();
        cx.notify();
    }
    pub(crate) fn toolbar_command(&mut self, id: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.toolbar.menu = None;
        let config = &mut self.toolbar.config;
        match id {
            "toggle" => config.enabled = !config.enabled,
            "top" => config.top.enabled = !config.top.enabled,
            "following" => config.following.enabled = !config.following.enabled,
            "fixed" => config.fixed.enabled = !config.fixed.enabled,
            "note" => self.toolbar.note = self.note_shown() && !self.toolbar.note,
            "workspace" => self.toolbar.workspace = !self.toolbar.workspace,
            _ => {
                let Some(editor) = self.toolbar_editor() else {
                    return;
                };
                if editor.read(cx).mode() == Mode::Reading {
                    return;
                }
                use TextTool::*;
                use olivin_editor::{Copy, Cut, PastePlain, Redo, Undo};
                match id {
                    "undo" => window.dispatch_action(Box::new(Undo), cx),
                    "redo" => window.dispatch_action(Box::new(Redo), cx),
                    "copy" => window.dispatch_action(Box::new(Copy), cx),
                    "cut" => window.dispatch_action(Box::new(Cut), cx),
                    "paste" => window.dispatch_action(Box::new(PastePlain), cx),
                    "font" | "background" => self.paint(id == "font", cx),
                    "attach" => {
                        let Some(note) = self.active_note() else {
                            return;
                        };
                        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
                            files: true,
                            directories: false,
                            multiple: true,
                            prompt: Some("Attach files".into()),
                        });
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(paths))) = paths.await {
                                this.update(cx, |this, cx| this.dropped_attachments(&editor, &note, &paths, cx)).ok();
                            }
                        })
                        .detach();
                    }
                    "callout" | "link" | "merge" | "wrap" | "number" | "extract" => {
                        self.prompt_toolbar(id, editor, window, cx)
                    }
                    _ => self.text_tool(
                        match id {
                            "plain" => CopyPlainText,
                            "symbols" => SmartSymbols,
                            "blanks" => InsertBlankLines,
                            "remove-blanks" => RemoveBlankLines,
                            "split" => SplitLines,
                            "dedupe" => DedupeLines,
                            "trim" => TrimLines,
                            "compress" => CompressSpaces,
                            "whitespace" => RemoveWhitespace,
                            "to-table" => ListToTable,
                            "to-list" => TableToList,
                            _ => return,
                        },
                        cx,
                    ),
                }
                cx.notify();
                return;
            }
        }
        if !matches!(id, "note" | "workspace") {
            self.save_settings(cx);
        }
        cx.notify();
    }
    fn text_tool(&mut self, tool: TextTool, cx: &mut Context<Self>) {
        if let Some(editor) = self.toolbar_editor() {
            let message = editor.update(cx, |editor, cx| editor.run_text_tool(&tool, cx)).unwrap_or_else(|error| error);
            if !message.is_empty() {
                self.report(message, cx);
            }
        }
    }
    fn toolbar_run(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.toolbar.menu = None;
        if ai::action_of_id(id).is_some() {
            self.assistant_action(id, window, cx);
        } else if let Some(recipe) = self.toolbar.config.custom.iter().find(|r| r.button.id == id)
            && let Some(view) = self.toolbar_editor()
        {
            view.update(cx, |editor, cx| recipe.run(editor, cx));
        } else {
            self.run_command(id, window, cx);
        }
        cx.notify();
    }
}
impl Recipe {
    pub fn preview(&self, source: &str) -> Option<String> {
        if !self.regex {
            return Some(format!("{}{}{}", self.before, source, self.after));
        }
        if !regex::Regex::new(&self.condition).ok()?.is_match(source) {
            return None;
        }
        let pattern = self.pattern().ok()?;
        Some(pattern.replacen(source, usize::from(!self.global), self.after.as_str()).into_owned())
    }
    fn run(&self, editor: &mut Editor, cx: &mut Context<Editor>) {
        if editor.mode() == Mode::Reading {
            return;
        }
        let range = editor.selection();
        if range.is_empty() && (self.clipboard || self.regex) {
            let (range, source) = if self.clipboard {
                let Some(text) = clipboard_markdown(cx) else {
                    return;
                };
                (range, text)
            } else {
                let range = line(editor.text(), range.start);
                let source = editor.text().get(range.clone()).unwrap_or_default().to_owned();
                (range, source)
            };
            if let Some(text) = self.preview(&source) {
                editor.edit(&olivin_core::Edit { range, text }, cx);
            }
            return;
        }
        if self.regex {
            if regex::Regex::new(&self.condition)
                .is_ok_and(|r| r.is_match(editor.text().get(range).unwrap_or_default()))
            {
                let edit = RegexEdit {
                    pattern: self.before.clone(),
                    replacement: self.after.clone(),
                    global: self.global,
                    case_insensitive: self.insensitive,
                    multiline: self.multiline,
                };
                let _ = editor.regex_replace_selection(&edit, cx);
            }
        } else {
            let caret = if self.next {
                CaretAfter::NextLineStart
            } else if self.lines == 0 && self.columns == 0 {
                CaretAfter::KeepSelection
            } else {
                CaretAfter::Offset { lines: self.lines, columns: self.columns }
            };
            editor.wrap_selection(&self.before, &self.after, caret, cx);
        }
    }
}
fn clipboard_markdown(cx: &App) -> Option<String> {
    crate::html_paste(cx)
        .and_then(|read| read())
        .and_then(|html| htmd::convert(&html).ok())
        .or_else(|| cx.read_from_clipboard().and_then(|item| item.text()))
}
fn line(text: &str, cursor: usize) -> Range<usize> {
    let start = text.get(..cursor).and_then(|s| s.rfind('\n')).map_or(0, |i| i + 1);
    let end = text.get(cursor..).and_then(|s| s.find('\n')).map_or(text.len(), |i| i + cursor);
    start..end
}
