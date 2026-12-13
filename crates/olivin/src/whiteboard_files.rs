//! Pictures of a whiteboard's file cards, cached for as long as the card is on the board.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{Context, Entity, RenderImage, Task};
use olivin_core::VaultPath;
use olivin_whiteboard::WhiteboardView;

use super::{TabKind, Workspace, card_parts, file_view, part_key};

#[derive(Default)]
pub(super) struct Images(HashMap<String, State>);

enum State {
    // Dropping the task cancels delivery when a file changes or its last card goes away.
    Loading { _task: Task<()> },
    Loaded(Result<Arc<RenderImage>, String>),
}

impl Images {
    fn show(&self, board: &Entity<WhiteboardView>, cx: &mut Context<Workspace>) {
        let mut images = HashMap::new();
        let mut messages = HashMap::new();
        for (key, state) in &self.0 {
            match state {
                State::Loaded(Ok(image)) => {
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
            board.set_image_messages(messages, cx);
        });
    }
}

impl Workspace {
    pub(super) fn show_file_images(&mut self, index: usize, again: &[VaultPath], cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(index) else { return };
        let TabKind::Canvas(board) = &tab.kind else { return };
        let wanted: HashMap<_, _> = card_parts(board.read(cx).doc())
            .into_iter()
            .filter_map(|(file, part)| {
                let path = VaultPath::new(&file)?;
                file_view::is_picture(&path).then(|| (part_key(&file, part.as_deref()), path))
            })
            .collect();
        let cache = &mut tab.file_images;
        let before = cache.0.len();
        cache.0.retain(|key, _| wanted.get(key).is_some_and(|path| !again.contains(path)));
        if before == cache.0.len() && before == wanted.len() {
            return;
        }
        for (key, path) in wanted {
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
                            file_view::load_card(&root, &path, |image| {
                                image.to_image_data(renderer).ok().filter(|image| image.frame_count() > 0)
                            })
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
