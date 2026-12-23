//! Present the Markdown of a note as slides without changing its tab.

use std::ops::Range;

use gpui::{AnyElement, Context, Entity, Focusable, Modifiers, Subscription, Window, div, prelude::*, px};
use olivin_core::VaultPath;
use olivin_editor::{Editor, Mode, layout::PADDING};
use olivin_markdown::{LineKind, syntax};
use olivin_ui::{FONT_UI_SMALL, IconName, theme, tooltip};

use super::{Target, Workspace};
use crate::{chrome_icon_button, embeds, named};

pub(crate) fn split(text: &str) -> Vec<&str> {
    let mut slides = Vec::new();
    let mut slide: Option<Range<usize>> = None;
    for line in syntax(text).lines {
        let source = text.get(line.range.clone()).unwrap_or_default().trim();
        match line.kind {
            LineKind::FrontMatterEdge | LineKind::FrontMatter => {}
            LineKind::Rule if source.chars().all(|c| c == '-' || c.is_whitespace()) => {
                slides.extend(slide.take().and_then(|range| text.get(range)));
            }
            _ if !source.is_empty() => {
                slide.get_or_insert_with(|| line.range.clone()).end = line.range.end;
            }
            _ => {}
        }
    }
    slides.extend(slide.and_then(|range| text.get(range)));
    slides
}

pub(super) struct Slides {
    origin: VaultPath,
    texts: Vec<String>,
    index: usize,
    pub(super) editor: Entity<Editor>,
    _keys: Subscription,
    #[cfg(test)]
    embeds: Vec<(olivin_core::Link, olivin_editor::Embed)>,
}

#[derive(Clone, Copy)]
enum Move {
    Previous,
    Next,
    First,
    Last,
}

impl Slides {
    fn target(&self, movement: Move) -> usize {
        let last = self.texts.len().saturating_sub(1);
        match movement {
            Move::Previous => self.index.saturating_sub(1),
            Move::Next => (self.index + 1).min(last),
            Move::First => 0,
            Move::Last => last,
        }
    }

    fn count(&self) -> String {
        let current = if self.texts.is_empty() { 0 } else { self.index + 1 };
        format!("{current} / {}", self.texts.len())
    }
}

impl Workspace {
    pub(crate) fn start_slides(&mut self, origin: Option<VaultPath>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((origin, source)) = origin.and_then(|path| self.open_editor(&path).cloned().map(|view| (path, view)))
        else {
            self.report("No note is open", cx);
            return;
        };
        let texts = split(source.read(cx).text()).into_iter().map(str::to_owned).collect();
        if let Some(index) = self.index_of(&Target::File(origin.clone()))
            && self.active != Some(index)
        {
            self.activate(index, window, cx);
        }
        self.preview_close(cx);
        let editor = cx.new(|cx| {
            let mut editor = Editor::new(String::new(), cx);
            editor.set_code_font(self.code_family(), cx);
            editor.set_mode(Mode::Reading, cx);
            editor.set_scale(1.5, cx);
            editor.set_center_vertically(true, cx);
            editor
        });
        let owner = window.window_handle();
        let workspace = cx.weak_entity();
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() != owner {
                return;
            }
            // Keep window shortcuts from reaching the workspace during the presentation.
            cx.stop_propagation();
            let modifiers = Modifiers { function: false, ..event.keystroke.modifiers };
            if !modifiers.modified() {
                workspace.update(cx, |this, cx| this.slide_key(&event.keystroke.key, window, cx)).ok();
            }
        });
        window.focus(&editor.focus_handle(cx));
        self.slides = Some(Slides {
            origin,
            texts,
            index: 0,
            editor,
            _keys: keys,
            #[cfg(test)]
            embeds: Vec::new(),
        });
        self.show_slide(cx);
    }

    fn slide_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let movement = match key {
            "right" | "down" | "space" | "pagedown" => Move::Next,
            "left" | "up" | "pageup" => Move::Previous,
            "home" => Move::First,
            "end" => Move::Last,
            "escape" => return self.end_slides(window, cx),
            _ => return,
        };
        self.move_slide(movement, cx);
    }

    fn move_slide(&mut self, movement: Move, cx: &mut Context<Self>) {
        let Some(slides) = &mut self.slides else { return };
        let index = slides.target(movement);
        if index != slides.index {
            slides.index = index;
            self.show_slide(cx);
        }
    }

    fn show_slide(&mut self, cx: &mut Context<Self>) {
        let Some(slides) = &self.slides else { return };
        let editor = slides.editor.clone();
        let text = slides.texts.get(slides.index).cloned().unwrap_or_default();
        editor.update(cx, |editor, cx| {
            editor.set_text(text, cx);
            editor.set_scroll_top(0., cx);
        });
        let resolved = embeds::resolve(&self.session, &slides.origin, editor.read(cx).embeds(), |path| {
            self.note_text(path, cx).ok()
        });
        #[cfg(test)]
        if let Some(slides) = &mut self.slides {
            slides.embeds.clone_from(&resolved);
        }
        editor.update(cx, |editor, cx| editor.set_embeds(resolved, cx));
        self.sync_web_pictures(cx);
        cx.notify();
    }

    fn end_slides(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.slides.take().is_some() {
            self.sync_web_pictures(cx);
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    pub(super) fn slides_element(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let slides = self.slides.as_ref()?;
        let colors = theme(cx);
        let button = |id, icon, enabled| {
            let color = if enabled { colors.text_muted } else { colors.text_faint };
            chrome_icon_button(id, icon, colors, color, color).size(px(28.))
        };
        let arrow = |id, icon, movement, cx: &Context<Self>| {
            let enabled = slides.target(movement) != slides.index;
            button(id, icon, enabled).when(enabled, |button| {
                button.on_click(cx.listener(move |this, _, _, cx| this.move_slide(movement, cx)))
            })
        };
        let surface = || div().absolute().inset(px(48. - PADDING));
        Some(
            named(div().relative().size_full().bg(colors.background).occlude(), "slides")
                .child(
                    surface()
                        .overflow_hidden()
                        .when_some(self.text_family(), |body, family| body.font_family(family))
                        .child(slides.editor.clone()),
                )
                // Reading editors can tick tasks and follow footnotes. Slides only take the wheel.
                .child(surface().block_mouse_except_scroll())
                .child(
                    button("slides-close", IconName::Close, true)
                        .absolute()
                        .top(px(16.))
                        .right(px(16.))
                        .tooltip(tooltip("End the presentation"))
                        .on_click(cx.listener(|this, _, window, cx| this.end_slides(window, cx))),
                )
                .child(
                    div()
                        .absolute()
                        .bottom(px(16.))
                        .right(px(16.))
                        .flex()
                        .gap(px(4.))
                        .child(arrow("slides-previous", IconName::ChevronLeft, Move::Previous, cx))
                        .child(arrow("slides-next", IconName::ChevronRight, Move::Next, cx)),
                )
                .child(
                    named(div().absolute().bottom(px(16.)).left(px(16.)), "slides-count")
                        .text_size(FONT_UI_SMALL)
                        .text_color(colors.text_faint)
                        .child(slides.count()),
                )
                .into_any_element(),
        )
    }

    #[cfg(test)]
    pub(crate) fn slides_for_test(&self) -> Option<(Entity<Editor>, String)> {
        self.slides.as_ref().map(|slides| (slides.editor.clone(), slides.count()))
    }

    #[cfg(test)]
    pub(crate) fn slide_embeds_for_test(&self) -> Option<&[(olivin_core::Link, olivin_editor::Embed)]> {
        self.slides.as_ref().map(|slides| slides.embeds.as_slice())
    }
}
