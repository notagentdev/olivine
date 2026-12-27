//! What a card shows beyond plain text: its Markdown drawn by an editor in Reading view, the views the host gives
//! for bases, PDFs and web pages, web pictures, and the wheel that scrolls the text of the selected card.
//! Contract: `docs/contracts.md`, "Whiteboards: Markdown in cards, group pictures, menus".
//!
//! One editor per text card and note card in view, at a zoom at which its text can be read. It is made when the
//! card comes into view and dropped when it leaves, so a board of any size keeps only what the view shows.

use std::collections::HashMap;

use gpui::{
    AnyElement, AnyView, ClickEvent, Context, DispatchPhase, Entity, MouseButton, MouseMoveEvent, ObjectFit,
    ScrollWheelEvent, Subscription, Window, div, img, prelude::*, px,
};
use olivin_canvas::{Node, NodeType};
use olivin_core::{Rect, Vec2};
use olivin_editor::{Editor, EditorEvent, Mode, WebPicture};
use olivin_ui::{FONT_TEXT, FONT_UI_SMALL, RADIUS_S, Theme};

use crate::{
    CARD_BORDER, CARD_PADDING, FONT_SIZE, LINE_HEIGHT, WhiteboardEvent, WhiteboardView, cards, pdf_page, shapes,
};

/// Below this zoom a card's text is too small to read: the plain blocks are drawn, and no editor is kept.
pub const READABLE_ZOOM: f32 = 0.5;
/// The width of the scroll bar of a card, in view pixels.
const SCROLL_BAR: f32 = 4.0;
/// The height of a button of a card, in view pixels.
const BUTTON: f32 = 24.0;
/// The endings of an address that names a picture.
const PICTURES: [&str; 9] = [".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".bmp", ".avif", ".ico"];

/// The editor that draws one card.
pub(crate) struct Reader {
    pub(crate) editor: Entity<Editor>,
    /// The Markdown it was given, to tell a new text from its own edit.
    source: String,
    _events: Subscription,
}

/// What the views over the cards know beside the document: given by the host.
#[derive(Default)]
pub(crate) struct Hosted {
    /// Views of bases, PDFs and web pages, by card.
    pub(crate) views: HashMap<String, AnyView>,
    /// The address each web card had when it got its view: a card with another one now does not show that page.
    addresses: HashMap<String, String>,
    /// The answers for the web pictures of link cards, by address.
    pub(crate) pictures: HashMap<String, WebPicture>,
    /// "Load pictures from the web" is on: a picture without an answer is on its way.
    pub(crate) pictures_on: bool,
    /// The system has a web view: a web card can show its page.
    pub(crate) native: bool,
    /// The titles of web pages, by address, for a card without its page.
    pub(crate) titles: HashMap<String, String>,
}

/// Whether `url` names a picture, by the end of its path.
pub fn is_picture_url(url: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or(url).to_ascii_lowercase();
    PICTURES.iter().any(|end| path.ends_with(end))
}

/// Whether `text` holds Markdown: then an editor draws it in Reading view. Plain words that fit look the same either
/// way, so the board draws them itself and a board of plain cards keeps no editor.
///
/// shortcut: a look for the characters Markdown starts with; a sentence with a `*` of its own takes the editor too.
pub(crate) fn has_markup(text: &str) -> bool {
    text.contains(['#', '*', '_', '[', '`', '$', '|', '>', '<', '!', '~', '='])
        || text.contains("://")
        || text.contains("www.")
        || text.lines().any(|line| {
            let line = line.trim_start();
            line.starts_with("- ")
                || line.starts_with("+ ")
                || line.trim_end() == "---"
                || line.split_once(". ").is_some_and(|(n, _)| n.parse::<u32>().is_ok())
        })
}

/// Whether `text` may be higher than a card with the text area `size`, so that it has to scroll. Counts every
/// character as wide as the font is high: a text near the limit takes the editor, none that is too long goes without.
fn may_overflow(text: &str, size: Vec2) -> bool {
    let width = (size.x - 2.0 * CARD_PADDING).max(FONT_SIZE);
    let lines: f32 = text.lines().map(|line| (line.chars().count() as f32 * FONT_SIZE / width).ceil().max(1.0)).sum();
    lines * FONT_SIZE * LINE_HEIGHT > size.y - 2.0 * CARD_PADDING
}

impl WhiteboardView {
    /// The editors of the cards in view, by card: the host resolves their embeds and pictures.
    pub fn card_editors(&self) -> Vec<(String, Entity<Editor>)> {
        let mut editors: Vec<_> = self.readers.iter().map(|(id, reader)| (id.clone(), reader.editor.clone())).collect();
        editors.sort_by(|a, b| a.0.cmp(&b.0));
        editors
    }

    /// The file and web cards drawn at a readable zoom in the last frame: those the host gives a view.
    pub fn shown_cards(&self) -> &[String] {
        &self.shown
    }

    /// Views for cards: a base, a PDF, a web page. A view stands over its card while the card is in view at a zoom
    /// at which it can be read, and moves and scales with the board.
    pub fn set_card_views(&mut self, views: HashMap<String, AnyView>, cx: &mut Context<Self>) {
        self.hosted.addresses =
            views.keys().filter_map(|id| Some((id.clone(), self.doc.node(id)?.url.clone()?))).collect();
        self.hosted.views = views;
        cx.notify();
    }

    /// The views the host gave for cards, by card.
    pub fn card_views(&self) -> &HashMap<String, AnyView> {
        &self.hosted.views
    }

    /// The titles of web pages the host knows, by address.
    pub fn web_titles(&self) -> &HashMap<String, String> {
        &self.hosted.titles
    }

    /// Whether the system shows web pages: without, a web card has its title, its address and "Open in browser".
    pub fn set_web_native(&mut self, native: bool, cx: &mut Context<Self>) {
        if self.hosted.native != native {
            self.hosted.native = native;
            cx.notify();
        }
    }

    /// The titles of web pages, by address.
    pub fn set_web_titles(&mut self, titles: HashMap<String, String>, cx: &mut Context<Self>) {
        self.hosted.titles = titles;
        cx.notify();
    }

    /// The addresses of the web pictures of link cards, in the order of the document, each once.
    pub fn web_pictures(&self) -> Vec<String> {
        let mut addresses: Vec<String> = Vec::new();
        for node in &self.doc.nodes {
            if let Some(url) = node.url.as_deref().filter(|url| node.kind == NodeType::Link && is_picture_url(url))
                && !addresses.iter().any(|known| known == url)
            {
                addresses.push(url.to_owned());
            }
        }
        addresses
    }

    /// The answers of the host for [`Self::web_pictures`]; an address without one is a box with buttons.
    pub fn set_web_pictures(&mut self, answers: Vec<(String, WebPicture)>, cx: &mut Context<Self>) {
        let answers: HashMap<_, _> = answers.into_iter().collect();
        if self.hosted.pictures != answers {
            self.hosted.pictures = answers;
            cx.notify();
        }
    }

    /// Whether "Load pictures from the web" is on.
    pub fn set_web_pictures_on(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.hosted.pictures_on != on {
            self.hosted.pictures_on = on;
            cx.notify();
        }
    }

    /// Whether the web card `node` has a layer of its own over it this frame: a picture, a page without a web view,
    /// or the buttons of the selected card.
    pub(crate) fn web_covered(&self, node: &Node) -> bool {
        let Some(url) = node.url.as_deref().filter(|_| node.kind == NodeType::Link) else { return false };
        self.shown.contains(&node.id)
            && !self.hosted.views.contains_key(&node.id)
            && (is_picture_url(url) || !self.hosted.native || self.selected.contains(&node.id))
    }

    /// The Markdown the card `node` shows through an editor, if it shows one now.
    fn reader_text(&self, node: &Node) -> Option<String> {
        let shows = |text: &str| has_markup(text) || may_overflow(text, Self::text_world(node).size());
        match node.kind {
            // A shape card that centres its text is painted by the board, centred; an editor over it would put the
            // text in a corner and out of the shape.
            NodeType::Text if !self.doc.drawings.contains_key(&node.id) && !node.centered() => {
                let text = node.text.as_deref().unwrap_or_default();
                shows(text).then(|| text.to_owned())
            }
            NodeType::File => {
                let file = node.file.as_deref()?;
                let key = cards::text_key(file, node.subpath.as_deref());
                if self.file_images.contains_key(key.as_ref()) || pdf_page(node).is_some() {
                    return None;
                }
                self.file_texts.borrow().get(key.as_ref()).filter(|text| shows(text)).cloned()
            }
            NodeType::Text | NodeType::Link | NodeType::Group => None,
        }
    }

    /// The part of a card that holds its text, on the board.
    fn text_world(node: &Node) -> Rect {
        if node.kind == NodeType::Text && node.centered() {
            shapes::text_area(node.shape(), node.rect(), 1.0)
        } else {
            node.rect()
        }
    }

    /// The area of a card the editor or the view over it takes, in view pixels.
    pub(crate) fn inner_area(&self, node: &Node, padding: f32) -> Rect {
        let camera = self.camera();
        let viewport = self.viewport();
        let world = Self::text_world(node);
        let min = camera.world_to_view(world.min, viewport) + Vec2::new(padding, padding);
        let max = camera.world_to_view(world.max, viewport) - Vec2::new(padding, padding);
        Rect::new(min, Vec2::new(max.x.max(min.x), max.y.max(min.y)))
    }

    /// Makes an editor for every card in view that shows Markdown and drops those of the cards that left it. Tells
    /// the host when the cards in view changed, so it resolves embeds and gives views.
    pub(crate) fn sync_readers(&mut self, cx: &mut Context<Self>) {
        let viewport = self.viewport();
        let camera = self.camera.get();
        let editing = self.edit.as_ref().map(|editing| editing.edit.id.clone());
        let mut wanted: Vec<(String, String)> = Vec::new();
        let mut shown: Vec<String> = Vec::new();
        if let Some(camera) = camera.filter(|camera| camera.zoom >= READABLE_ZOOM && viewport.x > 0.0) {
            let visible = camera.visible_world(viewport);
            for node in &self.doc.nodes {
                if node.hidden() || !visible.intersects(node.rect()) || editing.as_deref() == Some(node.id.as_str()) {
                    continue;
                }
                if matches!(node.kind, NodeType::File | NodeType::Link) && !self.doc.drawings.contains_key(&node.id) {
                    shown.push(node.id.clone());
                }
                if let Some(text) = self.reader_text(node) {
                    wanted.push((node.id.clone(), text));
                }
            }
        }
        let before = self.readers.len();
        self.readers.retain(|id, _| wanted.iter().any(|(want, _)| want == id));
        let mut changed = self.readers.len() != before || shown != self.shown;
        // Also after an undo, a redo and a file that changed on disk: the host is asked for the page of the address now.
        let doc = &self.doc;
        let old = self
            .hosted
            .addresses
            .extract_if(|id, address| doc.node(id).is_none_or(|node| node.url.as_ref() != Some(&*address)));
        for (id, _) in old {
            changed |= self.hosted.views.remove(&id).is_some();
        }
        let scale = camera.map_or(1.0, |camera| camera.zoom) * FONT_SIZE / f32::from(FONT_TEXT);
        for (id, text) in wanted {
            if let Some(reader) = self.readers.get_mut(&id) {
                if reader.source != text {
                    reader.source = text.clone();
                    reader.editor.update(cx, |editor, cx| editor.set_text(text, cx));
                    // `set_text` drops the host views and does not say so.
                    changed = true;
                }
                reader.editor.update(cx, |editor, cx| editor.set_scale(scale, cx));
                continue;
            }
            let editor = cx.new(|cx| {
                let mut editor = Editor::new(text.clone(), cx);
                editor.set_mode(Mode::Reading, cx);
                editor.set_bare(true, cx);
                editor.set_scale(scale, cx);
                editor
            });
            let card = id.clone();
            let events = cx.subscribe(&editor, move |view, editor, event: &EditorEvent, cx| {
                view.reader_event(&card, &editor, event, cx);
            });
            self.readers.insert(id, Reader { editor, source: text, _events: events });
            changed = true;
        }
        self.shown = shown;
        if changed {
            cx.emit(WhiteboardEvent::CardsShown);
        }
    }

    /// What an editor over a card tells: a task box set, a link followed, embeds that changed.
    fn reader_event(&mut self, card: &str, editor: &Entity<Editor>, event: &EditorEvent, cx: &mut Context<Self>) {
        match event {
            EditorEvent::Changed => {
                let text = editor.read(cx).text().to_owned();
                self.reader_changed(card, text, cx);
            }
            EditorEvent::OpenLink(link) => {
                cx.emit(WhiteboardEvent::OpenLink { card: card.to_owned(), link: link.clone() });
            }
            EditorEvent::OpenUrl(url) => cx.emit(WhiteboardEvent::OpenUrl(url.clone())),
            EditorEvent::LoadWebPicture { address, always_host } => {
                cx.emit(WhiteboardEvent::LoadWebPicture { address: address.clone(), always: *always_host });
            }
            EditorEvent::EmbedsChanged | EditorEvent::HostBlocksChanged => cx.emit(WhiteboardEvent::CardsShown),
            _ => {}
        }
    }

    /// The text of the card `card` changed in its editor, by a click on a task box: one undo step for a text
    /// card, a save of the note for a note card. A read-only board takes the change back.
    fn reader_changed(&mut self, card: &str, text: String, cx: &mut Context<Self>) {
        let Some(node) = self.doc.node(card).cloned() else { return };
        let Some(reader) = self.readers.get_mut(card) else { return };
        if reader.source == text {
            return;
        }
        if self.settings.read_only {
            let source = reader.source.clone();
            reader.editor.update(cx, |editor, cx| editor.set_text(source, cx));
            cx.emit(WhiteboardEvent::CardsShown);
            return;
        }
        let before = std::mem::replace(&mut reader.source, text.clone());
        match node.kind {
            NodeType::Text => {
                let before = self.doc.clone();
                if self.doc.set_text(card, &text) {
                    self.history.record(&before);
                    cx.emit(WhiteboardEvent::Changed);
                }
            }
            NodeType::File => {
                let Some(file) = node.file.clone() else { return };
                let key = cards::text_key(&file, node.subpath.as_deref()).into_owned();
                self.file_texts.borrow_mut().insert(key, text.clone());
                cx.emit(WhiteboardEvent::NoteEdited { file, subpath: node.subpath.clone(), before, text });
            }
            NodeType::Link | NodeType::Group => {}
        }
        cx.notify();
    }

    /// The reader card under the view point `view`, if any.
    fn reader_at(&self, view: Vec2) -> Option<String> {
        let world = self.camera().view_to_world(view, self.viewport());
        let node = self.doc.node_at(world)?;
        (self.readers.contains_key(&node.id) || self.hosted.views.contains_key(&node.id)).then(|| node.id.clone())
    }

    /// Whether the wheel at `view` scrolls the text of the card there instead of the board: over the one selected
    /// card that shows Markdown or a view, without a key that zooms.
    pub(crate) fn wheel_scrolls_card(&self, event: &ScrollWheelEvent) -> bool {
        if event.modifiers.secondary() || self.space {
            return false;
        }
        self.reader_at(self.view_at(event.position)).is_some_and(|id| self.selected.contains(&id))
    }

    /// Runs before the editors over the cards see the event: a wheel over a card that is not selected moves the
    /// board and stops there, a move while the board drags moves the drag and selects no text in the card.
    pub(crate) fn capture_events(view: gpui::WeakEntity<Self>, window: &mut Window) {
        let wheel = view.clone();
        window.on_mouse_event(move |event: &ScrollWheelEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture {
                return;
            }
            let _ = wheel.update(cx, |view, cx| {
                let over = view.reader_at(view.view_at(event.position)).is_some();
                if over && !view.wheel_scrolls_card(event) {
                    view.on_scroll_wheel(event, window, cx);
                    cx.stop_propagation();
                }
            });
        });
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture {
                return;
            }
            let _ = view.update(cx, |view, cx| {
                if view.drag.is_some() && !view.readers.is_empty() {
                    view.on_mouse_move(event, window, cx);
                    cx.stop_propagation();
                }
            });
        });
    }

    /// The editors, the host views, the web pictures and the buttons of the web cards, each over its card, with the
    /// index of that card in the document: the board paints the cards before it under it and those after it over it.
    pub(crate) fn card_layers(&self, palette: &Theme, cx: &mut Context<Self>) -> Vec<(usize, AnyElement)> {
        let mut layers = Vec::new();
        let zoom = self.camera().zoom;
        let place = |area: Rect| {
            div().absolute().left(px(area.min.x)).top(px(area.min.y)).w(px(area.width())).h(px(area.height()))
        };
        for (index, node) in self.doc.nodes.iter().enumerate() {
            if let Some(reader) = self.readers.get(&node.id) {
                let area = self.inner_area(node, CARD_PADDING * zoom);
                if area.width() < 1.0 || area.height() < 1.0 {
                    continue;
                }
                let mut layer = place(area).overflow_hidden().child(reader.editor.clone());
                if let Some(bar) = scroll_bar(&reader.editor, area, palette, cx) {
                    layer = layer.child(bar);
                }
                layers.push((index, layer.debug_selector(move || "card-reader".to_owned()).into_any_element()));
                continue;
            }
            if !self.shown.contains(&node.id) {
                continue;
            }
            if let Some(view) = self.hosted.views.get(&node.id) {
                let area = self.inner_area(node, CARD_BORDER);
                let id = node.id.clone();
                layers.push((
                    index,
                    place(area)
                        .overflow_hidden()
                        .child(view.clone())
                        .debug_selector(move || format!("card-view-{id}"))
                        .into_any_element(),
                ));
                continue;
            }
            if node.kind == NodeType::Link
                && let Some(url) = node.url.clone()
            {
                let area = self.inner_area(node, CARD_BORDER);
                if let Some(layer) = self.web_layer(node, url, palette, cx) {
                    layers.push((index, place(area).overflow_hidden().child(layer).into_any_element()));
                }
            }
        }
        layers
    }

    /// What a web card without a view shows over itself: its picture, the buttons of a picture not loaded, or for
    /// a page the buttons that show it.
    fn web_layer(&self, node: &Node, url: String, palette: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let column = || div().size_full().flex().flex_col().items_center().justify_center().gap_1().p_1();
        let note = |text: String| div().text_size(FONT_UI_SMALL).text_color(palette.text_muted).child(text);
        if is_picture_url(&url) {
            return Some(match self.hosted.pictures.get(&url) {
                Some(WebPicture::File(path)) => {
                    img(path.clone()).size_full().object_fit(ObjectFit::Contain).into_any_element()
                }
                Some(WebPicture::Failed(reason)) => {
                    column().child(note(url.clone())).child(note(reason.clone())).into_any_element()
                }
                None if self.hosted.pictures_on => column().child(note("Loading…".to_owned())).into_any_element(),
                None => {
                    let host = cards::host(&url).to_owned();
                    column()
                        .child(note(url.clone()))
                        .child(self.card_button("web-picture-load", "Load this picture", palette, cx, {
                            let address = url.clone();
                            move |_, cx| {
                                cx.emit(WhiteboardEvent::LoadWebPicture { address: address.clone(), always: false })
                            }
                        }))
                        .child(self.card_button("web-picture-always", &format!("Always from {host}"), palette, cx, {
                            move |_, cx| cx.emit(WhiteboardEvent::LoadWebPicture { address: url.clone(), always: true })
                        }))
                        .into_any_element()
                }
            });
        }
        let id = node.id.clone();
        if !self.hosted.native {
            let title = self.hosted.titles.get(&url).cloned().unwrap_or_else(|| cards::host(&url).to_owned());
            return Some(
                column()
                    .child(div().text_size(FONT_UI_SMALL).text_color(palette.text).child(title))
                    .child(note(url.clone()))
                    .child(self.card_button("web-open-browser", "Open in browser", palette, cx, move |_, cx| {
                        cx.emit(WhiteboardEvent::OpenUrl(url.clone()))
                    }))
                    .into_any_element(),
            );
        }
        if !self.selected.contains(&id) {
            return None;
        }
        let always = (id.clone(), url.clone());
        Some(
            column()
                .child(note(url.clone()))
                .child(self.card_button("web-page-show", "Show this page", palette, cx, move |_, cx| {
                    cx.emit(WhiteboardEvent::ShowPage { id: id.clone(), url: url.clone(), always: false })
                }))
                .child(self.card_button("web-page-always", "Always show this page", palette, cx, move |_, cx| {
                    cx.emit(WhiteboardEvent::ShowPage { id: always.0.clone(), url: always.1.clone(), always: true })
                }))
                .into_any_element(),
        )
    }

    /// A button of a card, debug-named, whose press does not reach the board.
    fn card_button(
        &self,
        id: &'static str,
        label: &str,
        palette: &Theme,
        cx: &mut Context<Self>,
        action: impl Fn(&mut WhiteboardView, &mut Context<WhiteboardView>) + 'static,
    ) -> AnyElement {
        div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .h(px(BUTTON))
            .px_2()
            .flex()
            .items_center()
            .rounded(RADIUS_S)
            .bg(palette.control)
            .border_1()
            .border_color(palette.border)
            .text_size(FONT_UI_SMALL)
            .text_color(palette.text)
            .hover(|style| style.bg(palette.surface_hover))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| action(view, cx)))
            .child(label.to_owned())
            .into_any_element()
    }
}

/// The bar at the right of a card whose text is longer than the card, with its thumb where the text stands.
fn scroll_bar(
    editor: &Entity<Editor>,
    area: Rect,
    palette: &Theme,
    cx: &Context<WhiteboardView>,
) -> Option<AnyElement> {
    let editor = editor.read(cx);
    let content = f32::from(editor.content_height()?);
    let height = area.height();
    if content <= height + 0.5 {
        return None;
    }
    let thumb = (height * height / content).max(BUTTON / 2.0).min(height);
    let top = (editor.scroll_top() / (content - height)).clamp(0.0, 1.0) * (height - thumb);
    Some(
        div()
            .absolute()
            .right(px(0.0))
            .top(px(top))
            .w(px(SCROLL_BAR))
            .h(px(thumb))
            .rounded(px(SCROLL_BAR / 2.0))
            .bg(palette.text_faint)
            .debug_selector(|| "card-scroll-bar".to_owned())
            .into_any_element(),
    )
}
