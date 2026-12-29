//! Video files inside a note: `![[clip.avi]]`. Contract: `docs/contracts.md`.
//!
//! The bytes are read away from the window, then the embed shows the same [`VideoView`] a video file
//! tab shows: one player and one look, wherever a note is. Nothing plays until the button is pressed,
//! and a note pauses while the tab it is written in is not the one shown.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{AnyElement, App, Context, Entity, Render, Window, div, prelude::*, px};
use olivin_core::{Link, VaultPath};
use olivin_editor::{Embed, HostView};
use olivin_ui::{FONT_UI_SMALL, RADIUS_M, theme};

use super::Workspace;
use crate::named;
use crate::video::VideoView;

/// Whether the note the embed is written in is the one on screen. True means hidden.
pub(super) type Gate = Rc<dyn Fn(&App) -> bool>;

/// How tall the embed asks the editor to make it.
const LEAST_HEIGHT: f32 = 240.;
/// What a video file too large to play says in place of its player.
const TOO_LARGE: &str = "This video file is too large to play";
/// The ending of the video files the player takes.
const ENDING: &str = "avi";

/// A video file a note shows: its name, and the player of its note once the bytes are here.
pub(super) struct VideoEmbed {
    name: String,
    playback: Playback,
    /// Counts the reads, so a read that arrives after a newer one is dropped.
    job: u64,
    release_registered: bool,
    /// Whether the note this embed is written in is the one on screen. True means hidden.
    gate: Option<Gate>,
    /// A resolved vault path and its workspace, used only when the user requests the file tab.
    original: Option<(gpui::WeakEntity<Workspace>, VaultPath)>,
}

enum Playback {
    /// The bytes are still being read.
    Reading,
    Ready(Entity<VideoView>),
    /// Why the file could not become a note.
    Failed(String),
}

impl VideoEmbed {
    /// A video file of `name` whose bytes are still being read.
    pub(super) fn reading(name: String) -> Self {
        Self { name, playback: Playback::Reading, job: 0, release_registered: false, gate: None, original: None }
    }

    /// Reads `path` of the vault at `root` for `gate`, and shows its player when the bytes are here.
    pub(super) fn open(&mut self, path: VaultPath, root: PathBuf, gate: Gate, cx: &mut Context<Self>) {
        if !self.release_registered {
            self.release_registered = true;
            cx.on_release(|this, cx| this.stop(cx)).detach();
        }
        self.stop(cx);
        self.playback = Playback::Reading;
        cx.notify();
        self.job += 1;
        let job = self.job;
        self.gate = Some(gate);
        cx.spawn(async move |this, cx| {
            let bytes = cx.background_executor().spawn(async move { read(&root, &path) }).await;
            this.update(cx, |this, cx| {
                if this.job == job {
                    match bytes {
                        Ok(bytes) => {
                            let player = this.player(bytes, cx);
                            this.playback = Playback::Ready(player);
                        }
                        Err(trouble) => this.playback = Playback::Failed(trouble),
                    }
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn stop(&mut self, cx: &mut App) {
        if let Playback::Ready(player) = &self.playback {
            player.update(cx, |player, cx| player.set_visible(false, cx));
        }
    }

    /// The player of `bytes`, hidden while the gate says the note is not the one shown.
    fn player(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) -> Entity<VideoView> {
        let name = self.name.clone();
        let player = cx.new(|cx| VideoView::new(name, bytes, cx));
        let Some(gate) = self.gate.clone() else { return player };
        let hidden = gate(cx);
        player.update(cx, |player, _| player.set_hidden_gate(gate));
        if hidden {
            player.update(cx, |player, cx| player.set_visible(false, cx));
        }
        player
    }

    /// What went wrong, when the file could not become a note.
    #[cfg(test)]
    pub(super) fn trouble_for_test(&self) -> Option<&str> {
        match &self.playback {
            Playback::Failed(trouble) => Some(trouble),
            Playback::Reading | Playback::Ready(_) => None,
        }
    }

    /// The player of the video, when it is ready.
    #[cfg(test)]
    pub(super) fn player_for_test(&self) -> Option<Entity<VideoView>> {
        match &self.playback {
            Playback::Ready(player) => Some(player.clone()),
            Playback::Reading | Playback::Failed(_) => None,
        }
    }

    /// One beat: a note that is no longer shown pauses its player.
    fn beat(&mut self, cx: &mut Context<Self>) {
        let Some(gate) = self.gate.clone() else { return };
        let hidden = gate(cx);
        if let Playback::Ready(player) = &self.playback {
            let player = player.clone();
            player.update(cx, |player, cx| player.set_visible(!hidden, cx));
        }
    }
}

impl Render for VideoEmbed {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.beat(cx);
        let colors = theme(cx);
        let (surface, border, muted, error) = (colors.surface, colors.border, colors.text_muted, colors.error);
        let body: AnyElement = match &self.playback {
            Playback::Reading => named(div().text_size(FONT_UI_SMALL).text_color(muted), "video-embed-reading")
                .child("Reading the video…")
                .into_any_element(),
            Playback::Ready(player) => div().w_full().child(player.clone()).into_any_element(),
            Playback::Failed(trouble) => {
                named(div().max_w(px(340.)).text_size(FONT_UI_SMALL).text_color(error), "video-embed-error")
                    .child(trouble.clone())
                    .into_any_element()
            }
        };
        let open = self.original.as_ref().map(|(workspace, path)| {
            let workspace = workspace.clone();
            let path = path.clone();
            named(
                div().cursor_pointer().text_size(FONT_UI_SMALL).text_color(colors.text).child("Open video file"),
                "video-embed-open-file",
            )
            .on_click(move |_, window, cx| {
                if let Some(workspace) = workspace.upgrade() {
                    workspace.update(cx, |workspace, cx| workspace.open_path(&path, window, cx));
                }
            })
        });
        named(div(), "video-embed")
            .w_full()
            .flex()
            .flex_col()
            .gap_2()
            .p(px(8.))
            .border_1()
            .border_color(border)
            .rounded(RADIUS_M)
            .bg(surface)
            .children(open)
            .child(body)
    }
}

impl Workspace {
    /// The video files a note shows in place of their name.
    ///
    /// Only a link the note writes as a plain file is a video of its own: a heading stays as it is.
    pub(super) fn refresh_video_embeds(&self, index: usize, embeds: &mut [(Link, Embed)], cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(index) else { return };
        let Some(from) = tab.path().cloned() else { return };
        let super::TabKind::Note(editor) = &tab.kind else { return };
        let editor_id = editor.entity_id();
        let root = self.session.vault().root().to_path_buf();
        for (link, answer) in embeds.iter_mut() {
            if !matches!(answer, Embed::File { .. }) {
                continue;
            }
            if link.heading.as_deref().is_some_and(|heading| !heading.trim().is_empty()) {
                continue;
            }
            let Some(path) =
                self.session.index().resolve(link.target.trim(), &from).filter(|path| is_video(path)).cloned()
            else {
                continue;
            };
            // Find the editor again: tab indices change when tabs are moved or closed.
            let workspace = cx.weak_entity();
            let gate: Gate = Rc::new(move |app: &App| {
                let Some(workspace) = workspace.upgrade() else { return true };
                editor_is_hidden(workspace.read(app), editor_id)
            });
            let name = path.file_name().to_owned();
            let original_workspace = cx.weak_entity();
            let view = cx.new(|_| VideoEmbed::reading(name));
            view.update(cx, |embed, cx| {
                embed.original = Some((original_workspace, path.clone()));
                embed.open(path, root.clone(), gate, cx);
            });
            *answer =
                Embed::View(HostView { view: view.into(), height: px(LEAST_HEIGHT), fit: Some(px(LEAST_HEIGHT)) });
        }
    }
}

/// Whether the original editor is absent from every visible document surface.
pub(super) fn editor_is_hidden(workspace: &Workspace, editor_id: gpui::EntityId) -> bool {
    let Some((index, tab)) = workspace
        .tabs
        .iter()
        .enumerate()
        .find(|(_, tab)| matches!(&tab.kind, super::TabKind::Note(editor) if editor.entity_id() == editor_id))
    else {
        return true;
    };
    if tab.detached.is_some() {
        return true;
    }
    if workspace.is_docked_index(index) {
        return !workspace.dock_shown(super::Side::Right);
    }
    !workspace.tab_is_shown(index, tab)
}

/// Whether `path` names a video file the player takes.
fn is_video(path: &VaultPath) -> bool {
    path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case(ENDING))
}

/// The bytes of the video at `path`, or why they cannot be played.
fn read(root: &Path, path: &VaultPath) -> Result<Vec<u8>, String> {
    crate::video::read::read(root, path).map_err(|error| match error {
        crate::video::read::ReadError::TooLarge => TOO_LARGE.to_owned(),
        crate::video::read::ReadError::Io(error) => format!("this video file cannot be read: {error}"),
    })
}

#[cfg(test)]
#[path = "video_embed_tests.rs"]
mod video_embed_tests;
