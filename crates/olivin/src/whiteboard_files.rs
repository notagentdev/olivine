//! Pictures of a whiteboard's file cards, cached for as long as the card is on the board.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{Context, Entity, RenderImage, Task};
use image::{Frame, RgbaImage};
use olivin_canvas::NodeType;
use olivin_core::VaultPath;
use olivin_pdf::engine::{Document, OpenError};
use olivin_whiteboard::{WhiteboardView, pdf_page};

use super::{TabKind, Workspace, file_view, part_key};

fn render_page(bytes: Vec<u8>, page: usize, side: u32) -> Result<(Arc<RenderImage>, usize), String> {
    let pdf = Document::open(bytes, None).map_err(|error| match error {
        OpenError::Encrypted => "Password required".to_owned(),
        OpenError::Damaged(message) => message,
        OpenError::TooLarge => "PDF too large".to_owned(),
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

impl Workspace {
    pub(super) fn show_file_images(&mut self, index: usize, again: &[VaultPath], cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(index) else { return };
        let TabKind::Canvas(board) = &tab.kind else { return };
        let mut wanted = HashMap::new();
        for node in &board.read(cx).doc().nodes {
            if node.kind != NodeType::File {
                continue;
            }
            let Some(file) = &node.file else { continue };
            let Some(path) = VaultPath::new(file) else { continue };
            let page = pdf_page(node);
            if page.is_none() && !file_view::is_picture(&path) {
                continue;
            }
            let part = node.subpath.as_deref().map(str::trim).filter(|s| !s.is_empty());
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
