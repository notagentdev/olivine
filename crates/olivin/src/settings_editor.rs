//! The settings page "Editor".

use gpui::{Context, Div, div, prelude::*};
use olivin_editor::Mode;

use super::{Item, SettingsEvent, SettingsView, button_group};
use crate::named;
use crate::settings::{MAX_INDENT_WIDTH, MIN_INDENT_WIDTH};

impl SettingsView {
    #[cfg(test)]
    pub(crate) fn editor_rows_for_test(&self, cx: &mut Context<Self>) -> Vec<&'static str> {
        self.editor_items(cx)
            .into_iter()
            .filter_map(|item| match item {
                Item::Row { key, .. } => Some(key),
                _ => None,
            })
            .collect()
    }

    pub(super) fn editor_items(&self, cx: &mut Context<Self>) -> Vec<Item> {
        let mode = self.editor_mode;
        let buttons = vec![
            self.button(
                "settings-mode-live",
                "Live Preview",
                mode == Mode::LivePreview,
                |this, _, cx| this.set_mode(Mode::LivePreview, cx),
                cx,
            ),
            self.button(
                "settings-mode-source",
                "Source",
                mode == Mode::Source,
                |this, _, cx| this.set_mode(Mode::Source, cx),
                cx,
            ),
            self.button(
                "settings-mode-reading",
                "Reading",
                mode == Mode::Reading,
                |this, _, cx| this.set_mode(Mode::Reading, cx),
                cx,
            ),
        ];
        let properties =
            [("settings-properties-source", "Source", false), ("settings-properties-hidden", "Hidden", true)]
                .into_iter()
                .map(|(key, label, hidden)| {
                    self.button(
                        key,
                        label,
                        self.properties_hidden == hidden,
                        move |_, _, cx| cx.emit(SettingsEvent::PropertiesHidden(hidden)),
                        cx,
                    )
                })
                .collect();
        vec![
            Item::row(
                "focus-new-tabs",
                "Always focus new tabs",
                "Switch to a new tab when you choose Open in new tab.",
                self.switch(
                    "settings-focus-new-tabs",
                    self.focus_new_tabs,
                    |this, _, cx| {
                        this.focus_new_tabs = !this.focus_new_tabs;
                        cx.emit(SettingsEvent::FocusNewTabs(this.focus_new_tabs));
                        cx.notify();
                    },
                    cx,
                ),
            ),
            Item::row(
                "mode-in-status",
                "Show editing mode in status bar",
                "Show the current editing mode and switch modes from the status bar.",
                self.switch(
                    "settings-mode-in-status",
                    self.mode_in_status,
                    |this, _, cx| {
                        this.mode_in_status = !this.mode_in_status;
                        cx.emit(SettingsEvent::ModeInStatus(this.mode_in_status));
                        cx.notify();
                    },
                    cx,
                ),
            ),
            Item::row(
                "inline-title",
                "Inline title",
                "Show the file name as an editable title above the note.",
                self.switch(
                    "settings-inline-title",
                    self.inline_title,
                    |this, _, cx| {
                        this.inline_title = !this.inline_title;
                        cx.emit(SettingsEvent::InlineTitle(this.inline_title));
                        cx.notify();
                    },
                    cx,
                ),
            ),
            Item::row(
                "default-editing-mode",
                "Default editing mode",
                "How notes open: Live Preview hides the Markdown, Source shows all of it.",
                button_group(buttons),
            ),
            Item::row(
                "linked-mentions",
                "Linked mentions in the note",
                "Show the blocks that link to a note below its text.",
                self.switch("settings-mentions", self.mentions_in_note, |this, _, cx| this.toggle_mentions(cx), cx),
            ),
            Item::row(
                "page-preview",
                "Page preview",
                "Show what a link leads to when the pointer rests on it (in Live Preview and Source with the secondary key down).",
                self.switch("settings-page-preview", self.page_preview, |this, _, cx| this.toggle_page_preview(cx), cx),
            ),
            Item::row(
                "readable-line-length",
                "Readable line length",
                "Keep the text column narrow even in a wide window.",
                self.editor_switch("settings-readable-line-length", |o| &mut o.readable_line_length, cx),
            ),
            Item::row(
                "strict-line-breaks",
                "Strict line breaks",
                "Strict line breaks: read a single line break as a line of its own. Off: the Reading view joins the lines of a paragraph.",
                self.switch(
                    "settings-strict-line-breaks",
                    self.strict_line_breaks,
                    |this, _, cx| {
                        this.strict_line_breaks = !this.strict_line_breaks;
                        cx.emit(SettingsEvent::StrictLineBreaks(this.strict_line_breaks));
                        cx.notify();
                    },
                    cx,
                ),
            ),
            Item::row(
                "line-numbers",
                "Show line numbers",
                "Number the source lines to the left of the text while editing.",
                self.editor_switch("settings-line-numbers", |o| &mut o.line_numbers, cx),
            ),
            Item::row(
                "indentation-guides",
                "Show indentation guides",
                "Draw a vertical line from each parent item to its nested items.",
                self.editor_switch("settings-indentation-guides", |o| &mut o.indentation_guides, cx),
            ),
            Item::row(
                "pair-brackets",
                "Auto-pair brackets",
                "Close brackets and quotes as you type or wrap selected text in them.",
                self.editor_switch("settings-pair-brackets", |o| &mut o.pair_brackets, cx),
            ),
            Item::row(
                "pair-markdown",
                "Auto-pair Markdown syntax",
                "Wrap selected text in Markdown marks and close backticks as you type.",
                self.editor_switch("settings-pair-markdown", |o| &mut o.pair_markdown, cx),
            ),
            Item::row(
                "properties-in-document",
                "Properties in document",
                "Choose how the properties at the top of a note are shown. \"Hidden\" keeps them out of the document; the properties panel still shows them.",
                button_group(properties),
            ),
            Item::row(
                "fold-headings",
                "Fold heading",
                "Fold the text under a heading.",
                self.editor_switch("settings-fold-headings", |o| &mut o.fold_headings, cx),
            ),
            Item::row(
                "fold-indent",
                "Fold indent",
                "Fold the items under a list item.",
                self.editor_switch("settings-fold-indent", |o| &mut o.fold_indent, cx),
            ),
            Item::row(
                "smart-lists",
                "Smart lists",
                "Continue a list at Enter and keep the numbers of an ordered list right.",
                self.editor_switch("settings-smart-lists", |o| &mut o.smart_lists, cx),
            ),
            Item::row(
                "indent-with-tabs",
                "Indent using tabs",
                "Tab puts a tab character. Off: four spaces.",
                self.editor_switch("settings-indent-with-tabs", |o| &mut o.indent_with_tabs, cx),
            ),
            Item::row(
                "indent-visual-width",
                "Indent visual width",
                "Indent visual width: the number of spaces a tab character is drawn as.",
                self.indent_stepper(cx),
            ),
            Item::row(
                "convert-pasted-html",
                "Convert pasted HTML to Markdown",
                "A paste of HTML from a web page goes into the note as Markdown. Hold Shift with the paste key to paste the plain text.",
                self.switch(
                    "settings-convert-pasted-html",
                    self.convert_pasted_html,
                    |this, _, cx| {
                        this.convert_pasted_html = !this.convert_pasted_html;
                        cx.emit(SettingsEvent::ConvertPastedHtml(this.convert_pasted_html));
                        cx.notify();
                    },
                    cx,
                ),
            ),
            Item::row(
                "vim-keys",
                "Vim key bindings",
                "Move and edit in notes with the modal keys of Vim.",
                self.switch(
                    "settings-vim-keys",
                    self.vim_keys,
                    |this, _, cx| {
                        this.vim_keys = !this.vim_keys;
                        cx.emit(SettingsEvent::VimKeys(this.vim_keys));
                        cx.notify();
                    },
                    cx,
                ),
            ),
        ]
    }

    fn indent_stepper(&self, cx: &mut Context<Self>) -> Div {
        let less = self.indent_visual_width.saturating_sub(1).max(MIN_INDENT_WIDTH);
        let more = (self.indent_visual_width + 1).min(MAX_INDENT_WIDTH);
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(self.button(
                "settings-indent-width-less",
                "−",
                false,
                move |_, _, cx| cx.emit(SettingsEvent::IndentVisualWidth(less)),
                cx,
            ))
            .child(named(div(), "settings-indent-width-value").child(self.indent_visual_width.to_string()))
            .child(self.button(
                "settings-indent-width-more",
                "+",
                false,
                move |_, _, cx| cx.emit(SettingsEvent::IndentVisualWidth(more)),
                cx,
            ))
    }
}
