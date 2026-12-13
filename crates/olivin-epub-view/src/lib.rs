//! A continuous, read-only book. Offsets exposed to the host are chapter-relative Markdown bytes.
mod chrome;
#[cfg(test)]
mod tests;

use gpui::{App, Context, Entity, EventEmitter, FocusHandle, Focusable, Subscription, Window, prelude::*};
use olivin_editor::{Editor, EditorEvent, EditorOptions, Embed, Mode};
use olivin_epub::{Book, Hit};
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use std::ops::Range;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineWidth {
    Narrow,
    #[default]
    Normal,
    Wide,
}

#[derive(Clone, Debug)]
pub struct Options {
    /// Vault link target, including `.epub`.
    pub file: String,
    pub scale: f32,
    pub width: LineWidth,
}

impl Default for Options {
    fn default() -> Self {
        Self { file: "book.epub".into(), scale: 1., width: LineWidth::Normal }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EpubEvent {
    OpenLink(String),
    OpenExternal(String),
    Copy(String),
    PositionChanged { chapter: usize, offset: usize },
}

pub struct EpubView {
    book: Book,
    options: Options,
    body: Entity<Editor>,
    starts: Vec<usize>,
    position: (usize, usize),
    page: f32,
    sidebar: bool,
    contents: gpui::ScrollHandle,
    query: Entity<Editor>,
    finding: bool,
    hits: Vec<Hit>,
    current: usize,
    quotes: Vec<Hit>,
    linked: Option<Hit>,
    _keys: Subscription,
}

impl EventEmitter<EpubEvent> for EpubView {}
impl Focusable for EpubView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.body.focus_handle(cx)
    }
}

impl EpubView {
    pub fn new(book: Book, mut options: Options, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut text = String::new();
        let mut starts = Vec::new();
        for chapter in book.chapters() {
            if !starts.is_empty() {
                text.push_str("\n\n");
            }
            starts.push(text.len());
            text.push_str(&chapter.markdown);
        }
        let body = cx.new(|cx| {
            let mut editor = Editor::new(text, cx);
            editor.set_mode(Mode::Reading, cx);
            editor.set_options(EditorOptions { readable_line_length: false, ..Default::default() }, cx);
            editor.set_scale(options.scale, cx);
            options.scale = editor.scale();
            let mut seen = std::collections::HashSet::new();
            let pictures = editor
                .embeds()
                .into_iter()
                .filter(|link| seen.insert(link.target.clone()))
                .filter_map(|link| {
                    let bytes = book.resource(&link.target)?;
                    Some((link, Embed::ImageBytes(bytes.into())))
                })
                .collect();
            editor.set_embeds(pictures, cx);
            editor
        });
        cx.subscribe(&body, |v, _, event, cx| match event {
            EditorEvent::OpenLink(link) => {
                let mut target = link.target.clone();
                if let Some(heading) = &link.heading {
                    target.push('#');
                    target.push_str(heading);
                }
                if !v.open_fragment(&target, cx) {
                    cx.emit(EpubEvent::OpenLink(target));
                }
            }
            EditorEvent::OpenUrl(url)
                if url.starts_with("https://") || url.starts_with("http://") || url.starts_with("mailto:") =>
            {
                cx.emit(EpubEvent::OpenExternal(url.clone()))
            }
            _ => {}
        })
        .detach();
        let query = cx.new(|cx| Editor::single_line(String::new(), "Find in book", cx));
        cx.subscribe(&query, |v, _, event, cx| {
            if matches!(event, EditorEvent::Changed) {
                v.search(cx);
            }
        })
        .detach();
        let keys = chrome::keys(&body, &query, cx);
        Self {
            book,
            options,
            body,
            starts,
            position: (0, 0),
            page: 0.,
            sidebar: true,
            contents: gpui::ScrollHandle::new(),
            query,
            finding: false,
            hits: Vec::new(),
            current: 0,
            quotes: Vec::new(),
            linked: None,
            _keys: keys,
        }
    }

    pub fn options(&self) -> &Options {
        &self.options
    }

    fn relative(&self, index: usize) -> (usize, usize) {
        let chapter = self.starts.partition_point(|start| *start <= index).saturating_sub(1);
        (chapter, index.saturating_sub(self.starts.get(chapter).copied().unwrap_or_default()))
    }

    pub fn set_position(&mut self, chapter: usize, offset: usize, cx: &mut Context<Self>) {
        if let Some((&start, item)) = self.starts.get(chapter).zip(self.book.chapters().get(chapter)) {
            self.body.update(cx, |body, cx| body.scroll_to_offset(start + offset.min(item.markdown.len()), cx));
        }
    }

    fn quote(&self, chapter: usize, text: &str) -> Option<Hit> {
        let range = self.book.chapters().get(chapter)?.first_match(text)?;
        Some(Hit { chapter, range })
    }

    /// Accept either `#chapter=…` or the heading part of a parsed vault link.
    pub fn open_fragment(&mut self, fragment: &str, cx: &mut Context<Self>) -> bool {
        let mut fields = fragment.trim_start_matches('#').split('&');
        let Some(chapter) = fields.next().and_then(|f| f.strip_prefix("chapter=")?.parse::<usize>().ok()) else {
            return false;
        };
        let Some(item) = self.book.chapters().get(chapter) else { return false };
        self.linked = None;
        let mut offset = 0;
        for (key, value) in fields.filter_map(|field| field.split_once('=')) {
            let value = percent_decode_str(value).decode_utf8_lossy();
            match key {
                "anchor" => offset = item.anchor(&value).unwrap_or_default(),
                "text" => {
                    self.linked = self.quote(chapter, &value);
                    offset = self.linked.as_ref().map_or(0, |hit| hit.range.start);
                }
                _ => {}
            }
        }
        self.mark(cx);
        self.set_position(chapter, offset, cx);
        true
    }

    pub fn set_highlights(&mut self, quotes: Vec<(usize, String)>, cx: &mut Context<Self>) {
        self.quotes = quotes.into_iter().filter_map(|(chapter, text)| self.quote(chapter, &text)).collect();
        self.mark(cx);
    }

    fn mark(&self, cx: &mut Context<Self>) {
        let ranges = self
            .quotes
            .iter()
            .chain(&self.linked)
            .chain(&self.hits)
            .filter_map(|hit| {
                let start = self.starts.get(hit.chapter)?;
                Some(start + hit.range.start..start + hit.range.end)
            })
            .collect();
        self.body.update(cx, |editor, cx| editor.set_highlights(ranges, cx));
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        self.hits = if self.finding { self.book.find(self.query.read(cx).text(), false) } else { Vec::new() };
        self.mark(cx);
        self.show_hit(0, cx);
    }

    fn show_hit(&mut self, index: usize, cx: &mut Context<Self>) {
        self.current = index.checked_rem(self.hits.len()).unwrap_or_default();
        if let Some(hit) = self.hits.get(self.current) {
            self.set_position(hit.chapter, hit.range.start, cx);
        }
        cx.notify();
    }

    fn selected(&self, range: Range<usize>, link: bool) -> Option<String> {
        let mut parts = Vec::new();
        for (chapter, (item, &start)) in self.book.chapters().iter().zip(&self.starts).enumerate() {
            if start >= range.end {
                break;
            }
            if start + item.markdown.len() <= range.start {
                continue;
            }
            let text = item.selected_text(range.start.saturating_sub(start)..range.end - start);
            if text.trim().is_empty() {
                continue;
            }
            if link {
                let first = text.trim().lines().next()?;
                let end = first.match_indices(char::is_whitespace).nth(8).map_or(first.len(), |(i, _)| i);
                let words = utf8_percent_encode(first.get(..end)?, NON_ALPHANUMERIC);
                return Some(format!("[[{}#chapter={chapter}&text={words}]]", self.options.file));
            }
            parts.push(text);
        }
        (!parts.is_empty()).then(|| parts.join("\n\n"))
    }

    fn copy(&self, link: bool, cx: &mut Context<Self>) {
        if let Some(text) = self.selected(self.body.read(cx).selection(), link) {
            cx.emit(EpubEvent::Copy(text));
        }
    }
}
