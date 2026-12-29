//! Present the Markdown of a note as slides without changing its tab.

use std::io::Write;
use std::ops::Range;

use gpui::{AnyElement, Context, Entity, Focusable, Modifiers, Subscription, Window, div, prelude::*, px};
use olivin_core::VaultPath;
use olivin_editor::{Editor, Mode, layout::PADDING};
use olivin_markdown::{LineKind, SpanKind, syntax};
use olivin_ui::{FONT_UI_SMALL, IconName, theme, tooltip};

use super::{Target, Workspace};
use crate::{chrome_icon_button, embeds, named};

fn commented_lines(text: &str, parsed: &olivin_markdown::Syntax) -> Vec<bool> {
    let mut inside = false;
    parsed
        .lines
        .iter()
        .map(|line| {
            let at_start = inside;
            if (inside
                || !matches!(
                    line.kind,
                    LineKind::Fence
                        | LineKind::Code
                        | LineKind::Html
                        | LineKind::FrontMatter
                        | LineKind::FrontMatterEdge
                ))
                && let Some(source) = text.get(line.range.clone())
            {
                for (offset, _) in source.match_indices("%%") {
                    let position = line.range.start + offset;
                    let in_code = parsed
                        .spans
                        .iter()
                        .any(|span| matches!(span.kind, SpanKind::Code) && span.range.contains(&position));
                    if inside || !in_code {
                        inside = !inside;
                    }
                }
            }
            at_start
        })
        .collect()
}

pub(crate) fn split(text: &str) -> Vec<&str> {
    let mut slides = Vec::new();
    let mut slide: Option<Range<usize>> = None;
    let parsed = syntax(text);
    let comments = commented_lines(text, &parsed);
    for (line, in_comment) in parsed.lines.iter().zip(comments) {
        let source = text.get(line.range.clone()).unwrap_or_default().trim();
        match line.kind {
            LineKind::FrontMatterEdge | LineKind::FrontMatter => {}
            LineKind::Rule if !in_comment && source.chars().all(|c| c == '-' || c.is_whitespace()) => {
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

// Only a standalone marker starts the private part. An example in a code fence stays on screen.
fn speaker_parts(text: &str) -> (&str, &str) {
    let parsed = syntax(text);
    let comments = commented_lines(text, &parsed);
    for (line, in_comment) in parsed.lines.iter().zip(comments) {
        if !in_comment
            && line.kind == LineKind::Text
            && line.prefix.is_empty()
            && let Some(marker) = text.get(line.range.clone())
            && (marker.trim() == "???" || marker.trim().eq_ignore_ascii_case("note:"))
            && let (Some(body), Some(notes)) = (text.get(..line.range.start), text.get(line.range.end..))
        {
            return (body.trim_end(), notes.trim());
        }
    }
    (text, "")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    Classic,
    Frame,
    Spotlight,
}

impl Style {
    fn next(self) -> Self {
        match self {
            Self::Classic => Self::Frame,
            Self::Frame => Self::Spotlight,
            Self::Spotlight => Self::Classic,
        }
    }

    fn scale(self) -> f32 {
        match self {
            Self::Classic => 1.5,
            Self::Frame => 1.35,
            Self::Spotlight => 1.8,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Frame => "Frame",
            Self::Spotlight => "Spotlight",
        }
    }
}

fn export_html(texts: &[String], style: Style) -> String {
    use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd, html};
    let mut html = format!(
        r#"<!doctype html>
<html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'">
<title>Olivine slides</title>
<style>
html {{ scroll-snap-type:y proximity; color-scheme:light dark; font:{}em system-ui,sans-serif }}
body {{ margin:0 }}
section {{ box-sizing:border-box; min-height:100vh; display:grid; align-items:center;
padding:6vmin; scroll-snap-align:start; break-before:page; overflow-wrap:anywhere }}
article {{ min-width:0 }}
pre {{ white-space:pre-wrap }}
td,th {{ border:1px solid; padding:.25em }}
.Frame section {{ border:1vmin solid Highlight }}
.Spotlight section {{ border-inline-start:3vmin solid Highlight }}
@media print {{ section {{ min-height:0 }} section:first-child {{ break-before:auto }} }}
</style></head><body class="{}">"#,
        style.scale(),
        style.name()
    );
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    for text in texts {
        // Keep labels and alt text. A saved deck must never run note HTML or fetch a remote resource.
        let events = Parser::new_ext(text, options).filter_map(|event| match event {
            Event::Html(source) | Event::InlineHtml(source) => Some(Event::Text(source)),
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) | Event::End(TagEnd::Link | TagEnd::Image) => None,
            other => Some(other),
        });
        html.push_str("<section><article>");
        html::push_html(&mut html, events);
        html.push_str("</article></section>");
    }
    html.push_str("</body></html>");
    html
}

pub(super) struct Slides {
    origin: VaultPath,
    texts: Vec<String>,
    notes: Vec<String>,
    show_notes: bool,
    style: Style,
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
        let (texts, notes) = split(source.read(cx).text())
            .into_iter()
            .map(speaker_parts)
            .map(|(body, notes)| (body.to_owned(), notes.to_owned()))
            .unzip();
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
            notes,
            show_notes: false,
            style: Style::Classic,
            index: 0,
            editor,
            _keys: keys,
            #[cfg(test)]
            embeds: Vec::new(),
        });
        self.show_slide(cx);
    }

    fn export_slides(&self, cx: &mut Context<Self>) {
        let Some(slides) = &self.slides else { return };
        let root = self.vault_root();
        let folder = slides.origin.parent().map_or_else(|| root.to_path_buf(), |parent| parent.to_fs(root));
        let chosen = cx.prompt_for_new_path(&folder, Some(&format!("{}.html", slides.origin.stem())));
        let texts = slides.texts.clone();
        let style = slides.style;
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = chosen.await else { return };
            let written = executor
                .spawn(async move {
                    let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(&folder))?;
                    file.write_all(export_html(&texts, style).as_bytes())?;
                    file.persist(&path).map_err(|error| error.error)?;
                    Ok::<_, std::io::Error>(())
                })
                .await;
            if let Err(error) = written {
                let _ = this.update(cx, |this, cx| this.report(format!("Could not export slides: {error}"), cx));
            }
        })
        .detach();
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
        let style = slides.style;
        let notes = slides.notes.get(slides.index).map_or("", String::as_str);
        let surface = || {
            div().absolute().inset(px(48. - PADDING)).when(slides.show_notes, |view| view.bottom(gpui::relative(0.32)))
        };
        Some(
            named(div().relative().size_full().bg(colors.background).occlude(), "slides")
                .when(style == Style::Frame, |slide| slide.border_4().border_color(colors.accent).bg(colors.surface))
                .when(style == Style::Spotlight, |slide| slide.border_l_8().border_color(colors.accent))
                .child(
                    surface()
                        .overflow_hidden()
                        .when_some(self.text_family(), |body, family| body.font_family(family))
                        .child(slides.editor.clone()),
                )
                // Reading editors can tick tasks and follow footnotes. Slides only take the wheel.
                .child(surface().block_mouse_except_scroll())
                .when(slides.show_notes, |slide| {
                    slide.child(
                        named(
                            div().absolute().top(gpui::relative(0.69)).bottom(px(52.)).left(px(24.)).right(px(24.)),
                            "slides-notes-panel",
                        )
                        .bg(colors.surface)
                        .rounded_md()
                        .p(px(12.))
                        .overflow_y_scroll()
                        .text_color(colors.text)
                        .child(if notes.is_empty() {
                            "Start speaker notes with ??? on a separate line.".to_owned()
                        } else {
                            notes.to_owned()
                        }),
                    )
                })
                .child(
                    div()
                        .absolute()
                        .bottom(px(16.))
                        .left(px(84.))
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .child(
                            button("slides-style", IconName::Paintcan, true)
                                .tooltip(tooltip("Change slide theme"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(slides) = &mut this.slides {
                                        slides.style = slides.style.next();
                                        let scale = slides.style.scale();
                                        slides.editor.update(cx, |editor, cx| editor.set_scale(scale, cx));
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(div().text_size(FONT_UI_SMALL).text_color(colors.text_muted).child(style.name()))
                        .child(
                            button("slides-notes", IconName::Notebook, true)
                                .tooltip(tooltip("Show or hide speaker notes"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(slides) = &mut this.slides {
                                        slides.show_notes = !slides.show_notes;
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            button("slides-export", IconName::Save, true)
                                .tooltip(tooltip("Export HTML without speaker notes"))
                                .on_click(cx.listener(|this, _, _, cx| this.export_slides(cx))),
                        ),
                )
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
    pub(crate) fn speaker_notes_for_test(&self) -> Option<&str> {
        let slides = self.slides.as_ref().filter(|slides| slides.show_notes)?;
        slides.notes.get(slides.index).map(String::as_str)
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
