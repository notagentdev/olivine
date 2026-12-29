//! Audio files inside a note: `![[beep.wav]]`. Contract: `docs/contracts.md`.
//!
//! The bytes are read away from the window, then the embed shows the same [`WavControls`] an audio file tab
//! shows: one player and one look, wherever a note is. Nothing plays until the button is pressed, a note
//! pauses while the tab it is written in is not the one shown, and an embed that is replaced or dropped
//! silences its note.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{AnyElement, App, Context, Entity, Render, Window, div, prelude::*, px};
use olivin_core::{Link, VaultPath};
use olivin_editor::{Embed, HostView};
use olivin_ui::{FONT_UI_SMALL, IconName, RADIUS_M, icon, theme};
use olivin_vault::Vault;

use super::Workspace;
use super::file_view::is_audio;
use super::wav_controls::{Gate, WavControls};
use crate::named;
use crate::wav_player::{Decoded, decode_audio};

#[cfg(test)]
use super::wav_controls::Sound;

/// How tall the embed asks the editor to make it.
const LEAST_HEIGHT: f32 = 112.;
/// How many bytes of an audio file are read: just over the largest data chunk the player takes.
const MAX_BYTES: u64 = 65 << 20;
/// What an audio file too large to play says in place of its controls.
const TOO_LARGE: &str = "This audio file is too large to play";

/// An audio file a note shows: its name, and the controls of its note once the bytes are here.
pub(super) struct WavEmbed {
    name: String,
    playback: Playback,
    /// Counts the reads, so a read that arrives after a newer one is dropped.
    job: u64,
    release_registered: bool,
}

enum Playback {
    /// The bytes are still being read.
    Reading,
    Ready(Entity<WavControls>),
    /// Why the file could not become a note.
    Failed(String),
}

impl WavEmbed {
    /// An audio file of `name` whose bytes are still being read.
    pub(super) fn reading(name: String) -> Self {
        Self { name, playback: Playback::Reading, job: 0, release_registered: false }
    }

    /// Reads `path` of the vault at `root` for `gate`, and shows its controls when the bytes are here.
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
        cx.spawn(async move |this, cx| {
            let audio = cx.background_executor().spawn(async move { read(&root, &path) }).await;
            this.update(cx, |this, cx| {
                if this.job == job {
                    this.playback = match audio {
                        Ok(audio) => Playback::Ready(controls(audio, gate, cx)),
                        Err(trouble) => Playback::Failed(trouble),
                    };
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn stop(&mut self, cx: &mut App) {
        if let Playback::Ready(controls) = &self.playback {
            controls.update(cx, |controls, cx| {
                controls.pause_when(Rc::new(|_| true));
                controls.stop(cx);
            });
        }
    }

    /// What went wrong, when the file could not become a note.
    #[cfg(test)]
    pub(super) fn trouble_for_test(&self) -> Option<&str> {
        match &self.playback {
            Playback::Failed(trouble) => Some(trouble),
            Playback::Reading | Playback::Ready(_) => None,
        }
    }

    /// An embed of `name` whose note is `bytes`, opened by `opener` and hidden while `gate` says so.
    #[cfg(test)]
    pub(super) fn shown(
        name: &str,
        bytes: &[u8],
        gate: Gate,
        opener: impl FnOnce(&[u8]) -> Result<Box<dyn Sound>, String>,
        cx: &mut Context<Self>,
    ) -> Self {
        let playback = Playback::Ready(controls_with(bytes, opener, gate, cx));
        Self { name: name.to_owned(), playback, job: 0, release_registered: false }
    }
}

impl Render for WavEmbed {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme(cx);
        let (surface, border, text, muted, error) =
            (colors.surface, colors.border, colors.text, colors.text_muted, colors.error);
        let bar = div()
            .h(px(18.))
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .text_size(FONT_UI_SMALL)
            .child(icon(IconName::FileMedia).size(px(14.)).text_color(muted))
            .child(named(div().text_color(text), "wav-embed-name").child(self.name.clone()));
        let body: AnyElement = match &self.playback {
            Playback::Reading => named(div().text_size(FONT_UI_SMALL).text_color(muted), "wav-embed-reading")
                .child("Reading the note…")
                .into_any_element(),
            Playback::Ready(controls) => {
                div().w_full().flex().justify_center().child(controls.clone()).into_any_element()
            }
            Playback::Failed(trouble) => {
                named(div().max_w(px(340.)).text_size(FONT_UI_SMALL).text_color(error), "wav-embed-error")
                    .child(trouble.clone())
                    .into_any_element()
            }
        };
        named(div(), "wav-embed")
            .w_full()
            .flex()
            .flex_col()
            .gap_2()
            .p(px(8.))
            .border_1()
            .border_color(border)
            .rounded(RADIUS_M)
            .bg(surface)
            .child(bar)
            .child(body)
    }
}

impl Workspace {
    /// The audio files a note shows in place of their name.
    ///
    /// Only a link the note writes as a plain file is a note of its own: a heading, or a picture, stays as it is.
    pub(super) fn refresh_wav_embeds(&self, index: usize, embeds: &mut [(Link, Embed)], cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(index) else { return };
        let Some(from) = tab.path().cloned() else { return };
        let super::TabKind::Note(editor) = &tab.kind else { return };
        let editor_id = editor.entity_id();
        let root = self.session.vault().root().to_path_buf();
        for (link, answer) in embeds.iter_mut() {
            if !matches!(*answer, Embed::File { .. }) {
                continue;
            }
            if link.heading.as_deref().is_some_and(|heading| !heading.trim().is_empty()) {
                continue;
            }
            let Some(path) =
                self.session.index().resolve(link.target.trim(), &from).filter(|path| is_audio(path)).cloned()
            else {
                continue;
            };
            // The editor can move between tabs and remain visible in an unfocused split or dock.
            let workspace = cx.weak_entity();
            let gate: Gate = Rc::new(move |app: &App| match workspace.upgrade() {
                Some(workspace) => super::video_embed::editor_is_hidden(workspace.read(app), editor_id),
                None => true,
            });
            let name = path.file_name().to_owned();
            let view = cx.new(|_| WavEmbed::reading(name));
            view.update(cx, |embed, cx| embed.open(path, root.clone(), gate, cx));
            *answer =
                Embed::View(HostView { view: view.into(), height: px(LEAST_HEIGHT), fit: Some(px(LEAST_HEIGHT)) });
        }
    }
}

/// The decoded audio at `path`, or why it cannot be played.
fn read(root: &Path, path: &VaultPath) -> Result<Decoded, String> {
    if let Ok(metadata) = path.to_fs(root).metadata()
        && metadata.len() > MAX_BYTES
    {
        return Err(TOO_LARGE.to_owned());
    }
    Vault::open(root)
        .and_then(|vault| vault.read_bytes(path))
        .map_err(|error| format!("this audio file cannot be read: {error}"))
        .and_then(|bytes| decode_audio(&bytes))
}

/// The controls of decoded audio, hidden while `gate` says so.
fn controls(audio: Decoded, gate: Gate, cx: &mut Context<WavEmbed>) -> Entity<WavControls> {
    let controls = cx.new(|_| WavControls::new(Ok(audio)));
    controls.update(cx, |controls, _| controls.pause_when(gate));
    controls
}

/// The controls of `bytes`, opened by `opener` and hidden while `gate` says so: a test only.
#[cfg(test)]
fn controls_with(
    bytes: &[u8],
    opener: impl FnOnce(&[u8]) -> Result<Box<dyn Sound>, String>,
    gate: Gate,
    cx: &mut Context<WavEmbed>,
) -> Entity<WavControls> {
    let controls = cx.new(|_| WavControls::open(bytes, opener));
    controls.update(cx, |controls, _| controls.pause_when(gate));
    controls
}

#[cfg(test)]
#[path = "wav_embed_tests.rs"]
mod wav_embed_tests;
