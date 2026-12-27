//! What the app does for the cards of a board: the links, task boxes and edits in their Markdown, the embeds and web
//! pictures of the editors that draw them, a base, a PDF and a web page as the view of a card, and the native pages
//! that give way to menus. Contract: `docs/contracts.md`, "Whiteboards: Markdown in cards, group pictures, menus".

use std::collections::HashMap;

use gpui::{AnyView, AppContext, Context, Entity, Window};
use olivin_canvas::NodeType;
use olivin_core::{Link, LinkKind, VaultPath};
use olivin_editor::Embed;
use olivin_web_view::{WebView, WebViewEvent};
use olivin_whiteboard::{WhiteboardEvent, WhiteboardView, is_picture_url, pdf_page};

use super::base_tab::is_base;
use super::file_view::is_pdf;
use super::{TabKind, Workspace};
use crate::embeds::{self, Part};

/// Whether this system shows web pages in the window: Linux has no web view (Q01), nor has a test window.
const NATIVE_PAGES: bool = cfg!(all(any(target_os = "macos", target_os = "windows"), not(test)));

/// How a web card shows a page: the one it already shows, a new one, or none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    /// A page the card already shows stays, wherever it navigated to: the card is the place it was opened in, and
    /// showing it again after the cards in view changed would load the address of the card once more.
    Kept,
    /// A page for the address of the card.
    New,
    /// Nothing over the card.
    None,
}

/// How a web card shows its page, given whether it already has one, whether the host has web pages, and whether the
/// user allowed this address.
fn page_of(kept: bool, native: bool, allowed: bool) -> Page {
    if kept {
        Page::Kept
    } else if native && allowed {
        Page::New
    } else {
        Page::None
    }
}

/// The place in `source` a card that showed `before` writes to: the part it names, else the whole note, else the one
/// place where `before` stands as whole lines. Only a place that shows exactly `before` counts.
fn card_place(source: &str, heading: Option<&str>, before: &str) -> Option<Part> {
    let shows = |part: &Part| part.shown(source).is_some_and(|shown| shown == before);
    if let Some(part) = embeds::part(source, heading).filter(|part| shows(part)) {
        return Some(part);
    }
    if let Some(part) = embeds::part(source, None).filter(|part| shows(part)) {
        return Some(part);
    }
    if before.trim().is_empty() {
        return None;
    }
    let whole_lines = |start: usize| {
        let ahead = source.get(..start).is_some_and(|ahead| ahead.is_empty() || ahead.ends_with('\n'));
        let rest = source.get(start + before.len()..).unwrap_or_default();
        ahead && (before.ends_with('\n') || rest.is_empty() || rest.starts_with(['\r', '\n']))
    };
    let mut found = source.match_indices(before).map(|(start, _)| start).filter(|start| whole_lines(*start));
    let start = found.next()?;
    found.next().is_none().then(|| Part::new(start..start + before.len()))
}

impl Workspace {
    /// The events of a board that are about what its cards show.
    pub(super) fn board_card_event(
        &mut self,
        index: usize,
        event: &WhiteboardEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            WhiteboardEvent::OpenLink { card, link } => self.open_card_link(index, card, link, window, cx),
            WhiteboardEvent::NoteEdited { file, subpath, before, text } => {
                if let Err(error) = self.save_card_note(file, subpath.as_deref(), before, text, cx) {
                    self.report(error, cx);
                    // The text stays in the card, open again, so that nothing typed is lost.
                    if let Some(board) = self.board_of(index) {
                        board.update(cx, |board, cx| {
                            board.resume_note_edit(file, subpath.as_deref(), before, text, window, cx)
                        });
                    }
                }
            }
            WhiteboardEvent::CardsShown => self.show_board_cards(index, window, cx),
            WhiteboardEvent::ShowPage { id, url, always } => {
                if *always {
                    self.allow_board_page(url, cx);
                }
                self.show_board_page(index, id, url, window, cx);
            }
            WhiteboardEvent::LoadWebPicture { address, always } => self.load_web_picture(address, *always, cx),
            _ => {}
        }
    }

    fn board_of(&self, index: usize) -> Option<Entity<WhiteboardView>> {
        match &self.tabs.get(index)?.kind {
            TabKind::Canvas(board) => Some(board.clone()),
            _ => None,
        }
    }

    /// The note a link in the card `card` is read from: the note of a note card, else the board.
    pub(super) fn card_source(&self, index: usize, board: &WhiteboardView, card: &str) -> Option<VaultPath> {
        let note = board.doc().node(card).and_then(|node| match node.kind {
            NodeType::File => node.file.as_deref().and_then(VaultPath::new),
            _ => None,
        });
        note.or_else(|| self.tabs.get(index)?.path().cloned())
    }

    fn open_card_link(&mut self, index: usize, card: &str, link: &Link, window: &mut Window, cx: &mut Context<Self>) {
        let Some(board) = self.board_of(index) else { return };
        let Some(from) = self.card_source(index, board.read(cx), card) else { return };
        self.follow_note_link(&from, link, window, cx);
    }

    /// Writes what a note card changed into its note: the whole note, or the heading or block it shows. Only a place
    /// that shows exactly `before` is replaced; else the note keeps its text and the error says so.
    pub(super) fn save_card_note(
        &mut self,
        file: &str,
        subpath: Option<&str>,
        before: &str,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let path = VaultPath::new(file).ok_or_else(|| format!("cannot save {file}"))?;
        let source = self.note_text(&path, cx).map_err(|error| format!("cannot save {path}: {error}"))?;
        let heading = subpath.map(|subpath| subpath.trim().trim_start_matches('#'));
        let changed = || format!("Cannot save passage: {path} changed on disk");
        let part = card_place(&source, heading, before).ok_or_else(changed)?;
        if part.shown(&source).as_deref() == Some(text) {
            return Ok(());
        }
        self.replace_passage(&path, source, &part, text, cx).map(drop).ok_or_else(changed)
    }

    /// A note card that is open writes what it holds so far into its note, as every save of its board does. A text
    /// that cannot be saved stays in the open card, and the save of the board fails.
    pub(super) fn save_board_edit(&mut self, index: usize, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(board) = self.board_of(index) else { return Ok(()) };
        let Some((file, subpath, before, text)) = board.update(cx, |board, cx| board.unsaved_note_edit(cx)) else {
            return Ok(());
        };
        let saved = self.save_card_note(&file, subpath.as_deref(), &before, &text, cx);
        if saved.is_err() {
            board.update(cx, |board, _| board.keep_note_edit_before(before));
        }
        saved?;
        self.save_passages(cx);
        Ok(())
    }

    /// Remembers that a link card shows this page at once, from now on.
    fn allow_board_page(&mut self, url: &str, cx: &mut Context<Self>) {
        let Some((_, settings)) = &mut self.settings else { return };
        if !settings.board_pages.iter().any(|page| page == url) {
            settings.board_pages.push(url.to_owned());
            self.save_settings(cx);
        }
    }

    fn page_allowed(&self, url: &str) -> bool {
        self.settings.as_ref().is_some_and(|(_, settings)| settings.board_pages.iter().any(|page| page == url))
    }

    /// Makes the web page of the link card `id` its view.
    fn show_board_page(&mut self, index: usize, id: &str, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(board) = self.board_of(index) else { return };
        let mut views = board.read(cx).card_views().clone();
        if views.get(id).is_none_or(|view| view.clone().downcast::<WebView>().is_err()) {
            views.insert(id.to_owned(), self.board_page(&board, url, window, cx).into());
        }
        board.update(cx, |board, cx| board.set_card_views(views, cx));
        self.sync_board_pages(cx);
    }

    /// A native page for a card of `board`; its title becomes the title of the card.
    fn board_page(
        &mut self,
        board: &Entity<WhiteboardView>,
        url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<WebView> {
        let page = cx.new(|cx| WebView::new(url, window, cx));
        let target = board.downgrade();
        cx.subscribe(&page, move |_, page, event: &WebViewEvent, cx| {
            let WebViewEvent::Title(title) = event else { return };
            let address = page.read(cx).address().to_owned();
            let title = title.clone();
            let _ = target.update(cx, |board, cx| {
                let mut titles = board.web_titles().clone();
                titles.insert(address, title);
                board.set_web_titles(titles, cx);
            });
        })
        .detach();
        page
    }

    /// The cards in view changed: their editors get their embeds, a base, a PDF and an allowed web page their view,
    /// and the pictures from the web their answers.
    fn show_board_cards(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(board) = self.board_of(index) else { return };
        let Some(from) = self.tabs.get(index).and_then(|tab| tab.path()).cloned() else { return };
        board.update(cx, |board, cx| board.set_web_native(NATIVE_PAGES, cx));
        let editors = board.read(cx).card_editors();
        // The embeds of all editors, then one view of a base for each base card: one list, so the bases of this
        // tab are hosted together.
        let mut all: Vec<(Link, Embed)> = Vec::new();
        let mut counts = Vec::new();
        for (card, editor) in &editors {
            Self::set_host_languages(editor, cx);
            let source = self.card_source(index, board.read(cx), card).unwrap_or_else(|| from.clone());
            let links = editor.read(cx).embeds();
            let embeds = embeds::resolve(&self.session, &source, links, |path| self.note_text(path, cx).ok());
            counts.push(embeds.len());
            all.extend(embeds);
        }
        let (doc, shown) = {
            let board = board.read(cx);
            (board.doc().clone(), board.shown_cards().to_vec())
        };
        let mut base_cards = Vec::new();
        let mut views: HashMap<String, AnyView> = HashMap::new();
        for (ordinal, node) in doc.nodes.iter().enumerate().filter(|(_, node)| shown.contains(&node.id)) {
            match node.kind {
                NodeType::File => {
                    let Some(path) = node.file.as_deref().and_then(VaultPath::new) else { continue };
                    let part = node.subpath.as_deref().map(|part| part.trim().trim_start_matches('#').to_owned());
                    if is_base(&path) {
                        let link = Link {
                            kind: LinkKind::Wiki,
                            target: path.as_str().to_owned(),
                            heading: part.filter(|part| !part.is_empty()),
                            alias: None,
                            embed: true,
                            range: 0..0,
                        };
                        base_cards.push(node.id.clone());
                        all.push((link, Embed::File { name: path.file_name().to_owned() }));
                    } else if is_pdf(&path) && pdf_page(node).is_some() {
                        let host = Some((board.entity_id(), ordinal));
                        let file = self.hosted_pdf(path, part.as_deref().filter(|part| !part.is_empty()), host, cx);
                        views.insert(node.id.clone(), file.into());
                    }
                }
                NodeType::Link => {
                    let Some(url) = node.url.as_deref().filter(|url| !is_picture_url(url)) else { continue };
                    let kept = board.read(cx).card_views().get(&node.id).cloned();
                    let shown = kept.clone().and_then(|view| view.downcast::<WebView>().ok());
                    // A page already shown for the card stays, wherever it navigated to: the card is the place it was
                    // opened in, and showing the page again, after every card in view changed, would reload it.
                    let page = match page_of(shown.is_some(), NATIVE_PAGES, self.page_allowed(url)) {
                        Page::Kept => shown,
                        Page::New => Some(self.board_page(&board, url, window, cx)),
                        Page::None => None,
                    };
                    if let Some(page) = page {
                        views.insert(node.id.clone(), page.into());
                    }
                }
                NodeType::Text | NodeType::Group => {}
            }
        }
        self.refresh_base_embeds(index, &mut all, cx);
        self.refresh_kanban_embeds(index, &mut all, cx);
        // A web page stays while its card is on the board, also out of view.
        let kept: Vec<(String, AnyView)> = {
            let board = board.read(cx);
            board
                .card_views()
                .iter()
                .filter(|(id, view)| {
                    !views.contains_key(*id)
                        && doc.node(id).is_some()
                        && AnyView::clone(view).downcast::<WebView>().is_ok()
                })
                .map(|(id, view)| (id.clone(), view.clone()))
                .collect()
        };
        views.extend(kept);
        let cards = all.split_off(all.len() - base_cards.len());
        for (card, (_, answer)) in base_cards.into_iter().zip(cards) {
            if let Embed::View(host) = answer {
                views.insert(card, host.view);
            }
        }
        let mut rest = all.into_iter();
        for ((card, editor), count) in editors.into_iter().zip(counts) {
            let mut embeds: Vec<(Link, Embed)> = rest.by_ref().take(count).collect();
            for (ordinal, (link, answer)) in embeds.iter_mut().enumerate() {
                let source = self.card_source(index, board.read(cx), &card).unwrap_or_else(|| from.clone());
                let Some(path) = self.session.index().resolve(link.target.trim(), &source).filter(|path| is_pdf(path))
                else {
                    continue;
                };
                let heading = link.heading.as_deref();
                let file = self.hosted_pdf(path.clone(), heading, Some((editor.entity_id(), ordinal)), cx);
                *answer = Embed::View(olivin_editor::HostView {
                    view: file.into(),
                    height: gpui::px(embeds::pdf_height(heading)),
                    fit: None,
                });
            }
            editor.update(cx, |editor, cx| {
                editor.set_code_font(self.code_family(), cx);
                editor.set_embeds(embeds, cx);
            });
        }
        board.update(cx, |board, cx| board.set_card_views(views, cx));
        self.refresh_base_blocks(index, cx);
        self.refresh_pdf_highlights(cx);
        self.sync_web_pictures(cx);
        self.sync_board_pages(cx);
    }

    /// Every native page of a card shows where its card is, while its board is the tab shown and the card is in
    /// view, and gives way to a menu or a panel over it.
    pub(super) fn sync_board_pages(&self, cx: &mut Context<Self>) {
        let mut covered = None;
        for (index, tab) in self.tabs.iter().enumerate() {
            let TabKind::Canvas(board) = &tab.kind else { continue };
            let (pages, panels): (Vec<(bool, Entity<WebView>)>, bool) = {
                let board = board.read(cx);
                let pages = board
                    .card_views()
                    .iter()
                    .filter_map(|(id, view)| {
                        Some((board.shown_cards().contains(id), view.clone().downcast::<WebView>().ok()?))
                    })
                    .collect();
                (pages, board.panels_shown())
            };
            if pages.is_empty() {
                continue;
            }
            let shown = self.tab_is_shown(index, tab);
            let covered = *covered.get_or_insert_with(|| self.content_covered(cx)) || panels;
            for (in_view, page) in pages {
                page.update(cx, |page, cx| page.set_placed(shown && in_view, covered, cx));
            }
        }
    }
}

#[cfg(test)]
#[path = "board_cards_tests.rs"]
mod tests;
