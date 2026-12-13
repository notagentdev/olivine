//! EPUB file tabs, quoted passages and per-vault reading positions.

use std::collections::BTreeMap;

use gpui::{ClipboardItem, Context, Entity, Window, prelude::*};
use olivin_core::{Link, LinkKind, VaultPath};
use olivin_epub::Book;
use olivin_epub_view::{EpubEvent, EpubView, LineWidth, Options};
use olivin_vault::Vault;
use percent_encoding::percent_decode_str;
use reqwest::Url;
use serde::{Deserialize, Serialize};

use super::file_view::FileView;
use super::{TabKind, Workspace};

#[cfg(test)]
#[path = "epub_tab_tests.rs"]
mod epub_tab_tests;

pub(super) fn is_epub(path: &VaultPath) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("epub"))
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "LineWidth")]
enum Width {
    Narrow,
    Normal,
    Wide,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Position {
    chapter: usize,
    offset: usize,
    scale: f32,
    #[serde(with = "Width")]
    width: LineWidth,
}

impl Default for Position {
    fn default() -> Self {
        let options = Options::default();
        Self { chapter: 0, offset: 0, scale: options.scale, width: options.width }
    }
}

type Books = BTreeMap<VaultPath, Position>;

pub(super) struct Positions {
    books: Books,
    writes: async_channel::Sender<Books>,
}

impl Positions {
    pub(super) fn load(vault: &Vault, cx: &mut Context<Workspace>) -> Self {
        let (writes, queue) = async_channel::bounded::<Books>(1);
        let Some(file) = VaultPath::new(".olivin/epub.json") else { return Self { books: Books::new(), writes } };
        let books =
            vault.read_bytes(&file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        let root = vault.root().to_owned();
        // A single writer, with only the latest snapshot waiting while a write is in flight.
        cx.spawn(async move |this, cx| {
            while let Ok(books) = queue.recv().await {
                let (root, file) = (root.clone(), file.clone());
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        let bytes = serde_json::to_vec(&books).map_err(|e| e.to_string())?;
                        Vault::open(root).and_then(|vault| vault.write_bytes(&file, &bytes)).map_err(|e| e.to_string())
                    })
                    .await;
                if let Err(error) = result {
                    let _ = this.update(cx, |ws, cx| ws.report(format!("Cannot save EPUB positions: {error}"), cx));
                }
            }
        })
        .detach();
        Self { books, writes }
    }
}

#[derive(Default)]
pub(super) struct Reader {
    pub(super) view: Option<Entity<EpubView>>,
    pending: Option<String>,
    quotes: Vec<(usize, String)>,
    position: Position,
}

impl gpui::EventEmitter<EpubEvent> for FileView {}
impl gpui::EventEmitter<Position> for FileView {}

impl Reader {
    pub(super) fn open(&mut self, book: Book, path: &VaultPath, window: &mut Window, cx: &mut Context<FileView>) {
        let Position { chapter, offset, scale, width } = self.position;
        let options = Options { file: path.as_str().to_owned(), scale, width };
        let view = cx.new(|cx| {
            let mut reader = EpubView::new(book, options, window, cx);
            reader.set_highlights(self.quotes.clone(), cx);
            reader.set_position(chapter, offset, cx);
            if let Some(fragment) = self.pending.take() {
                reader.open_fragment(&fragment, cx);
            }
            reader
        });
        cx.subscribe(&view, |file, view, event: &EpubEvent, cx| {
            if file.epub.view.as_ref() == Some(&view) {
                cx.emit(event.clone());
            }
        })
        .detach();
        // Resizing the text or column need not move the top line.
        cx.observe(&view, |file, view, cx| {
            let options = view.read(cx).options();
            let position = &mut file.epub.position;
            if file.epub.view.as_ref() == Some(&view)
                && (position.scale, position.width) != (options.scale, options.width)
            {
                position.scale = options.scale;
                position.width = options.width;
                cx.emit(*position);
            }
        })
        .detach();
        self.view = Some(view);
    }
}

impl Workspace {
    pub(super) fn connect_epub(&self, file: &Entity<FileView>, window: &mut Window, cx: &mut Context<Self>) {
        let path = &file.read(cx).path;
        if !is_epub(path) {
            return;
        }
        let saved = self.epub.books.get(path).copied().unwrap_or_default();
        file.update(cx, |file, _| file.epub.position = saved);
        self.update_epub_highlights(file, cx);
        cx.subscribe(file, |ws, file, position: &Position, cx| {
            ws.epub.books.insert(file.read(cx).path.clone(), *position);
            let _ = ws.epub.writes.force_send(ws.epub.books.clone());
        })
        .detach();
        cx.subscribe_in(file, window, |ws, file, event: &EpubEvent, window, cx| match event {
            EpubEvent::Copy(text) => cx.write_to_clipboard(ClipboardItem::new_string(text.clone())),
            EpubEvent::OpenExternal(url) => {
                if Url::parse(url).is_ok_and(|url| matches!(url.scheme(), "http" | "https" | "mailto")) {
                    ws.open_note_url(url, window, cx);
                }
            }
            EpubEvent::OpenLink(target) => {
                let (target, heading) = target
                    .split_once('#')
                    .map_or((target.as_str(), None), |(path, part)| (path, Some(part.to_owned())));
                if let Some(path) = ws.session.index().resolve(target, &file.read(cx).path).cloned() {
                    let link = Link {
                        target: target.to_owned(),
                        heading,
                        kind: LinkKind::Wiki,
                        alias: None,
                        embed: false,
                        range: 0..0,
                    };
                    ws.open_at_part(&path, &link, false, window, cx);
                }
            }
            EpubEvent::PositionChanged { chapter, offset } => file.update(cx, |file, cx| {
                file.epub.position.chapter = *chapter;
                file.epub.position.offset = *offset;
                cx.emit(file.epub.position);
            }),
        })
        .detach();
    }

    pub(super) fn open_epub_fragment(&self, path: &VaultPath, heading: Option<&str>, cx: &mut Context<Self>) {
        if let Some(heading) = heading
            && is_epub(path)
            && let Some(TabKind::File(file)) = self.active.and_then(|i| self.tabs.get(i)).map(|tab| &tab.kind)
            && &file.read(cx).path == path
        {
            file.update(cx, |file, cx| {
                if let Some(view) = &file.epub.view {
                    view.update(cx, |reader, cx| reader.open_fragment(heading, cx));
                } else {
                    file.epub.pending = Some(heading.to_owned());
                }
            });
        }
    }

    pub(super) fn refresh_epub_highlights(&self, cx: &mut Context<Self>) {
        for tab in &self.tabs {
            if let TabKind::File(file) = &tab.kind
                && is_epub(&file.read(cx).path)
            {
                self.update_epub_highlights(file, cx);
            }
        }
    }

    fn update_epub_highlights(&self, file: &Entity<FileView>, cx: &mut Context<Self>) {
        let index = self.session.index();
        let shown = file.read(cx);
        let mut quotes = Vec::new();
        for source in index.backlinks(&shown.path) {
            for link in index.links(source) {
                if let Some(quote) = link.heading.as_deref().and_then(quote)
                    && index.resolve(link.target.trim(), source) == Some(&shown.path)
                {
                    quotes.push(quote);
                }
            }
        }
        if shown.epub.quotes != quotes {
            file.update(cx, |file, cx| {
                if let Some(view) = &file.epub.view {
                    view.update(cx, |reader, cx| reader.set_highlights(quotes.clone(), cx));
                }
                file.epub.quotes = quotes;
            });
        }
    }
}

fn quote(heading: &str) -> Option<(usize, String)> {
    let mut fields = heading.split('&');
    let chapter = fields.next()?.strip_prefix("chapter=")?.parse().ok()?;
    let text = fields.find_map(|field| field.strip_prefix("text="))?;
    (!text.is_empty()).then(|| (chapter, percent_decode_str(text).decode_utf8_lossy().into_owned()))
}
