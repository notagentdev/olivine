//! The preview of an import: what every chosen file becomes, and one question.

use std::path::PathBuf;

use gpui::{
    Context, Div, EventEmitter, FocusHandle, Hsla, IntoElement, Render, ScrollHandle, Stateful, Window, div,
    prelude::*, px,
};
use olivin_ui::{FONT_UI_MEDIUM, FONT_UI_SMALL, FONT_UI_SMALLER, RADIUS_L, RADIUS_S, Theme, theme};

use super::{Imported, Skip, file_label};
use crate::modal;
use crate::named;
use crate::switcher::{DismissSwitcher, OpenMarked, SelectNext, SelectPrevious};

/// How many lines of a converted note the preview shows.
const PREVIEW_LINES: usize = 16;
/// How long a line of the preview may be before it is cut.
const PREVIEW_CHARS: usize = 110;
/// How tall the preview is.
const PREVIEW_HEIGHT: f32 = 132.;
const PAD: f32 = 12.;
const ROW_HEIGHT: f32 = 24.;

/// What the preview says under its title.
const DETAIL: &str = "Each file becomes a new note at the top of the vault, numbered when its name is taken. \
                      Nothing that is already in the vault is replaced.";
const HINTS: &str = "↑↓ a note, ↵ import, esc cancel";

/// The answer of the preview.
pub(super) enum ImportEvent {
    /// Write the notes.
    Import,
    /// Write nothing.
    Dismiss,
}

impl EventEmitter<ImportEvent> for ImportDialog {}

/// The files an import would write, the ones it skips, and the text of one of them.
pub(super) struct ImportDialog {
    imports: Vec<Imported>,
    skipped: Vec<(PathBuf, Skip)>,
    pub(super) focus: FocusHandle,
    marked: usize,
    scroll: ScrollHandle,
}

impl ImportDialog {
    pub(super) fn new(imports: Vec<Imported>, skipped: Vec<(PathBuf, Skip)>, cx: &mut Context<Self>) -> Self {
        Self { imports, skipped, focus: cx.focus_handle(), marked: 0, scroll: ScrollHandle::new() }
    }

    pub(super) fn imports(&self) -> &[Imported] {
        &self.imports
    }

    pub(super) fn skipped(&self) -> &[(PathBuf, Skip)] {
        &self.skipped
    }

    #[cfg(test)]
    pub(super) fn marked(&self) -> usize {
        self.marked
    }

    /// The lines of the marked note, as the preview shows them.
    pub(super) fn preview(&self) -> Vec<String> {
        let Some(import) = self.imports.get(self.marked) else { return Vec::new() };
        let mut lines: Vec<String> = import
            .text
            .lines()
            .take(PREVIEW_LINES)
            .map(|line| {
                if line.chars().count() > PREVIEW_CHARS {
                    let mut cut: String = line.chars().take(PREVIEW_CHARS).collect();
                    cut.push('…');
                    cut
                } else {
                    line.to_string()
                }
            })
            .collect();
        if import.text.lines().count() > PREVIEW_LINES {
            lines.push("…".to_string());
        }
        lines
    }

    fn title(&self) -> String {
        match self.imports.len() {
            1 => "Import 1 note?".to_string(),
            count => format!("Import {count} notes?"),
        }
    }

    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.imports.len() {
            return;
        }
        self.marked = index;
        cx.notify();
    }

    /// Moves the mark to the next or the previous note, and to no other.
    fn step(&mut self, down: bool, cx: &mut Context<Self>) {
        let last = self.imports.len().saturating_sub(1);
        if self.imports.is_empty() {
            return;
        }
        self.marked = if down { (self.marked + 1).min(last) } else { self.marked.saturating_sub(1) };
        self.scroll.scroll_to_item(self.marked);
        cx.notify();
    }

    fn row(&self, index: usize, colors: &Theme, panel: &gpui::WeakEntity<Self>) -> Stateful<Div> {
        let selector = format!("import-row-{index}");
        let Some(import) = self.imports.get(index) else { return named(div(), selector) };
        let marked = index == self.marked;
        let hover = colors.surface_hover;
        let name = format!("{}.md", import.name);
        let kind = import.format.label();
        let source = file_label(&import.source);
        let panel = panel.clone();
        named(div().h(px(ROW_HEIGHT)).px(px(PAD)).flex().items_center().gap_2().rounded(RADIUS_S), selector)
            .when(marked, |row| row.bg(hover))
            .hover(move |style| style.bg(hover))
            .child(div().flex_1().truncate().text_color(colors.text).child(name))
            .child(div().text_size(FONT_UI_SMALLER).text_color(colors.text_faint).child(kind))
            .child(div().text_size(FONT_UI_SMALLER).text_color(colors.text_faint).truncate().child(source))
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                panel.update(cx, |dialog, cx| dialog.choose(index, cx)).ok();
            })
    }
}

/// A button of the question: the filled accent for the one that writes the notes.
fn button(id: &'static str, label: &'static str, colors: &Theme, primary: bool) -> Stateful<Div> {
    let (background, text, hover): (Hsla, Hsla, Hsla) = if primary {
        (colors.accent, colors.on_accent, colors.accent_hover)
    } else {
        (colors.control, colors.text, colors.control_hover)
    };
    named(
        div()
            .h(px(28.))
            .px(px(PAD))
            .flex()
            .items_center()
            .rounded(RADIUS_S)
            .bg(background)
            .text_color(text)
            .cursor_pointer(),
        id,
    )
    .hover(move |style| style.bg(hover))
    .child(label)
}

impl Render for ImportDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme(cx).clone();
        let width = f32::from(window.viewport_size().width - px(32.)).min(modal::WIDTH);
        let height = f32::from(window.viewport_size().height - px(32.)).min(480.);
        let entity = cx.entity().downgrade();
        let title = self.title();
        let preview = self.preview();
        let rows = (0..self.imports.len()).map(|index| self.row(index, &colors, &entity));
        let skipped: Vec<Stateful<Div>> = self
            .skipped
            .iter()
            .enumerate()
            .map(|(index, (path, skip))| {
                named(
                    div()
                        .px(px(PAD))
                        .py(px(2.))
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_size(FONT_UI_SMALLER)
                        .text_color(colors.text_muted),
                    format!("import-skip-{index}"),
                )
                .child(div().truncate().child(file_label(path)))
                .child(div().text_color(colors.text_faint).child(skip.reason()))
            })
            .collect();
        named(div().flex().flex_col().w(px(width)).h(px(height)).overflow_hidden(), "import-notes")
            .track_focus(&self.focus)
            .key_context(crate::switcher::CONTEXT)
            .bg(colors.background)
            .text_color(colors.text)
            .text_size(FONT_UI_SMALL)
            .border_1()
            .border_color(colors.border)
            .rounded(RADIUS_L)
            .child(named(
                div().px(px(PAD)).pt(px(PAD)).pb_1().text_size(FONT_UI_MEDIUM).child(title),
                "import-notes-title",
            ))
            .child(div().px(px(PAD)).pb_2().text_size(FONT_UI_SMALLER).text_color(colors.text_muted).child(DETAIL))
            .child(
                named(
                    div()
                        .flex()
                        .flex_col()
                        .mx(px(PAD))
                        .mb_2()
                        .h(px(PREVIEW_HEIGHT))
                        .overflow_hidden()
                        .rounded(RADIUS_S)
                        .bg(colors.surface)
                        .p(px(8.))
                        .text_size(FONT_UI_SMALLER)
                        .text_color(colors.text),
                    "import-preview",
                )
                .children(preview.into_iter().map(|line| div().h(px(13.)).child(line))),
            )
            .children(skipped)
            .child(
                named(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h(px(0.))
                        .px(px(4.))
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll),
                    "import-rows",
                )
                .children(rows),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px(px(PAD))
                    .py(px(8.))
                    .border_t_1()
                    .border_color(colors.border)
                    .text_size(FONT_UI_SMALLER)
                    .text_color(colors.text_faint)
                    .child(div().flex_1().child(HINTS))
                    .child(
                        button("import-cancel", "Cancel", &colors, false)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(ImportEvent::Dismiss))),
                    )
                    .child(
                        button("import-confirm", "Import", &colors, true)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(ImportEvent::Import))),
                    ),
            )
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.step(true, cx)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.step(false, cx)))
            .on_action(cx.listener(|_, _: &OpenMarked, _, cx| cx.emit(ImportEvent::Import)))
            .on_action(cx.listener(|_, _: &DismissSwitcher, _, cx| cx.emit(ImportEvent::Dismiss)))
    }
}
