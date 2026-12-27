//! Editable SVG drawings and cached pictures of a whiteboard's file cards.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{Context, Entity, RenderImage, Task};
use image::{Frame, RgbaImage};
use olivin_canvas::{CanvasDoc, Drawing, NodeType};
use olivin_core::{VaultPath, Vec2};
use olivin_pdf::engine::{Document, OpenError};
use olivin_whiteboard::{Tool, WhiteboardView, pdf_page};

use super::{TabKind, Workspace, file_view, part_key};

fn render_page(bytes: Vec<u8>, page: usize, side: u32) -> Result<(Arc<RenderImage>, usize), String> {
    let pdf = Document::open(bytes, None).map_err(|error| match error {
        OpenError::Encrypted => "Password required".to_owned(),
        OpenError::Damaged(message) => message,
    })?;
    let mut rgba = pdf.thumbnail(page.saturating_sub(1), side)?;
    for pixel in rgba.pixels.chunks_exact_mut(4) {
        if let [r, _, b, _] = pixel {
            std::mem::swap(r, b); // gpui stores BGRA.
        }
    }
    let buffer = RgbaImage::from_raw(rgba.width, rgba.height, rgba.pixels).ok_or("Invalid PDF image")?;
    Ok((Arc::new(RenderImage::new([Frame::new(buffer)])), pdf.page_count()))
}

#[derive(Default)]
pub(super) struct Images(HashMap<String, State>);

enum State {
    // Dropping the task cancels delivery when a file changes or its last card goes away.
    Loading { _task: Task<()> },
    Loaded(Result<(Arc<RenderImage>, Option<usize>), String>),
}

impl Images {
    fn show(&self, board: &Entity<WhiteboardView>, cx: &mut Context<Workspace>) {
        let mut images = HashMap::new();
        let mut messages = HashMap::new();
        let mut pages = HashMap::new();
        for (key, state) in &self.0 {
            match state {
                State::Loaded(Ok((image, count))) => {
                    if let Some(count) = count {
                        pages.insert(key.clone(), *count);
                    }
                    images.insert(key.clone(), image.clone());
                }
                State::Loaded(Err(message)) => {
                    messages.insert(key.clone(), message.clone());
                }
                State::Loading { .. } => {
                    messages.insert(key.clone(), "Loading…".into());
                }
            }
        }
        board.update(cx, |board, cx| {
            board.set_file_images(images, cx);
            board.set_file_image_status(messages, pages, cx);
        });
    }
}

/// Compare the model and card size, not the serialisation: moving a card
/// must not rewrite a file with different whitespace or rounded points.
#[derive(Debug)]
pub(super) struct SavedDrawing {
    path: VaultPath,
    drawing: Drawing,
    size: Vec2,
    text: String,
}

pub(super) type Drawings = HashMap<String, Rc<SavedDrawing>>;

impl Workspace {
    pub(super) fn load_drawings(&self, doc: &mut CanvasDoc) -> Drawings {
        let mut saved = Drawings::new();
        for node in &doc.nodes {
            if node.kind != NodeType::File {
                continue;
            }
            let Some(path) = node.file.as_deref().and_then(VaultPath::new) else { continue };
            if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("svg")) {
                continue;
            }
            let Ok(text) = self.session.vault().read(&path) else { continue };
            let Some(drawing) = Drawing::from_svg(&text) else { continue };
            doc.drawings.insert(node.id.clone(), drawing.clone());
            saved.insert(node.id.clone(), Rc::new(SavedDrawing { path, drawing, size: node.rect().size(), text }));
        }
        saved
    }

    pub(super) fn mirror_board(&mut self, index: usize, source: &Entity<WhiteboardView>, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(index) else { return };
        let peers = self
            .tabs
            .iter()
            .enumerate()
            .filter_map(|(other, peer)| match &peer.kind {
                TabKind::Canvas(view) if other != index && peer.target == tab.target => Some((other, view.clone())),
                _ => None,
            })
            .collect::<Vec<_>>();
        for (other, view) in peers {
            let revision = source.read(cx).revision(cx);
            view.update(cx, |view, cx| view.apply_revision(revision, cx));
            self.show_file_texts(other, &[], cx);
            self.show_file_images(other, &[], cx);
        }
    }

    pub(super) fn set_board_doc(&mut self, index: usize, mut doc: CanvasDoc, cx: &mut Context<Self>) {
        let saved = self.load_drawings(&mut doc);
        let Some(tab) = self.tabs.get_mut(index) else { return };
        let TabKind::Canvas(board) = &tab.kind else { return };
        tab.save.drawings = saved;
        let board = board.clone();
        board.update(cx, |board, cx| board.set_doc(doc, cx));
        self.mirror_board(index, &board, cx);
        self.update_other_save_states(index);
        self.show_file_texts(index, &[], cx);
        self.show_file_images(index, &[], cx);
    }

    pub(super) fn save_drawings(&mut self, index: usize, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(tab) = self.tabs.get(index) else { return Ok(()) };
        let TabKind::Canvas(board) = &tab.kind else { return Ok(()) };
        let board = board.clone();
        let doc = board.read(cx).doc();
        let mut pending = Vec::new();
        for node in &doc.nodes {
            let Some(drawing) = doc.drawings.get(&node.id) else { continue };
            let Some(path) = node.file.as_deref().and_then(VaultPath::new) else { continue };
            let size = node.rect().size();
            let saved = tab.save.drawings.get(&node.id).filter(|old| old.path == path);
            if saved.is_some_and(|old| old.size == size && old.drawing == *drawing) {
                continue;
            }
            let text = drawing.to_svg(size);
            let state = SavedDrawing { path, drawing: drawing.clone(), size, text };
            pending.push((node.id.clone(), saved.cloned(), state));
        }
        for (id, old, state) in pending {
            let result = self
                .write_tab(&state.path, old.as_ref().map(|old| old.text.as_str()), &state.text, cx)
                .map_err(|error| format!("cannot save {}: {error}", state.path))?;
            self.saved_document(state.path.clone(), state.text.clone(), result, cx);
            if let Some(tab) = self.tabs.get_mut(index) {
                tab.save.drawings.insert(id, Rc::new(state));
            }
        }
        Ok(())
    }

    pub(super) fn board_tool(&self, tool: Tool, cx: &mut Context<Self>) {
        if let Some(view) = self.board_in_front() {
            view.update(cx, |view, cx| view.set_tool(tool, cx));
        }
    }

    pub(super) fn show_file_images(&mut self, index: usize, again: &[VaultPath], cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(index) else { return };
        let TabKind::Canvas(board) = &tab.kind else { return };
        let mut wanted = HashMap::new();
        let doc = board.read(cx).doc();
        for node in &doc.nodes {
            // The picture of a file card, and the background picture of a group.
            let (file, card) = match node.kind {
                NodeType::File if !doc.drawings.contains_key(&node.id) => (node.file.as_deref(), true),
                NodeType::Group => (node.background_picture(), false),
                _ => (None, false),
            };
            let Some(file) = file else { continue };
            let Some(path) = VaultPath::new(file) else { continue };
            let page = if card { pdf_page(node) } else { None };
            if page.is_none() && !file_view::is_picture(&path) {
                continue;
            }
            let part = node.subpath.as_deref().map(str::trim).filter(|s| !s.is_empty() && card);
            let side = node.width.max(node.height).clamp(1, 4096) as u32;
            let (_, _, largest) = wanted.entry(part_key(file, part)).or_insert((path, page, side));
            *largest = (*largest).max(side);
        }
        let cache = &mut tab.file_images;
        let before = cache.0.len();
        cache.0.retain(|key, _| wanted.get(key).is_some_and(|(path, _, _)| !again.contains(path)));
        if before == cache.0.len() && before == wanted.len() {
            return;
        }
        for (key, (path, page, side)) in wanted {
            if cache.0.contains_key(&key) {
                continue;
            }
            let root = self.session.vault().root().to_owned();
            let renderer = cx.svg_renderer();
            let target = board.downgrade();
            let request = key.clone();
            let task = cx.spawn(async move |this, cx| {
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            file_view::load_card(
                                &root,
                                &path,
                                |image| image.to_image_data(renderer).ok().filter(|image| image.frame_count() > 0),
                                |bytes| render_page(bytes, page.unwrap_or(1), side),
                            )
                        }))
                        .unwrap_or_else(|_| Err(file_view::CANNOT_READ.into()))
                    })
                    .await;
                this.update(cx, |this, cx| {
                    let Some(board) = target.upgrade() else { return };
                    let Some(tab) =
                        this.tabs.iter_mut().find(|tab| matches!(&tab.kind, TabKind::Canvas(view) if view == &board))
                    else {
                        return;
                    };
                    tab.file_images.0.insert(request, State::Loaded(result));
                    tab.file_images.show(&board, cx);
                })
                .ok();
            });
            cache.0.insert(key, State::Loading { _task: task });
        }
        cache.show(board, cx);
    }
}

#[cfg(test)]
#[path = "whiteboard_files_tests.rs"]
mod tests;
