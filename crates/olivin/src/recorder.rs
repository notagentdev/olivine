//! Recording audio into a note: the microphone, the file it writes, the entry in the status box.
//!
//! A recording starts only on the user's gesture, the command "Record audio into the note", and
//! it needs an open note to belong to. While it runs, the status box shows how long it has been
//! going and two buttons: one stops it and saves the file as an attachment of its note, with a
//! link where the caret is; the other throws it away. The samples never reach the main thread:
//! the audio callback fills a bounded buffer, a thread of its own writes the file, and the app
//! only starts and stops.

#[cfg(test)]
#[path = "recorder_tests.rs"]
mod tests;

#[path = "recorder/capture.rs"]
mod capture;
#[path = "recorder/spool.rs"]
mod spool;
#[path = "recorder/wav.rs"]
mod wav;

use std::ops::Range;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use async_channel::Receiver;
use gpui::{AnyElement, Context, Div, Entity, Window, div, prelude::*, px};
use olivin_core::VaultPath;
use olivin_editor::Editor;
use olivin_index::NewLink;
use olivin_ui::{FONT_UI_SMALLER, IconName, icon_button, theme, tooltip};
use olivin_vault::{Vault, VaultEvent};
use tempfile::TempDir;

use super::{Tab, TabKind, Target, Workspace};
use crate::commands::Command;
use crate::named;
use capture::{Capture, Microphone, SampleSink};
use spool::SpoolEnd;
use wav::RecordFormat;

/// How often the status entry counts up its time.
const TICK: Duration = Duration::from_secs(1);

/// What the status says while the file is on its way into the vault.
const SAVING: &str = "Saving the recording…";

#[derive(Debug, Clone, PartialEq, gpui::Action)]
#[action(namespace = olivin, no_json)]
pub(crate) struct Record;

pub(crate) static COMMANDS: &[Command] =
    &[Command { id: "audio:record", title: "Record audio into the note", key: None, action: || Box::new(Record) }];

/// What went wrong with a recording, before it started or while it ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RecorderError {
    /// The system has no input device at all.
    NoInputDevice,
    /// The device speaks a sample format the app does not read.
    UnsupportedFormat(String),
    /// The device refused to open, or failed while it recorded.
    Device(String),
    /// The recording could not be written.
    Storage(String),
    /// A recording is already running.
    AlreadyRecording,
}

impl std::fmt::Display for RecorderError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RecorderError::NoInputDevice => write!(formatter, "there is no microphone"),
            RecorderError::UnsupportedFormat(format) => {
                write!(formatter, "the microphone speaks {format}, which is not supported")
            }
            RecorderError::Device(error) => write!(formatter, "the microphone failed: {error}"),
            RecorderError::Storage(error) => write!(formatter, "the recording could not be written: {error}"),
            RecorderError::AlreadyRecording => write!(formatter, "a recording is already running"),
        }
    }
}

/// A recording that has stopped and waits to be written into its vault.
pub(crate) struct Finished {
    file: PathBuf,
    folder: TempDir,
    note: VaultPath,
    end: Receiver<SpoolEnd>,
    problem: Option<String>,
    format: RecordFormat,
}

/// One recording in progress.
struct Session {
    sink: SampleSink,
    end: Receiver<SpoolEnd>,
    file: PathBuf,
    folder: TempDir,
    note: VaultPath,
    format: RecordFormat,
    started: Instant,
}

/// What the note held the moment the recording stopped: the link goes back there, or nowhere.
struct Insertion {
    editor: Entity<Editor>,
    note: VaultPath,
    selection: Range<usize>,
    text: String,
}

/// Where an insertion ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LinkResult {
    /// The link is in the note, in place of the selection the stop saw.
    Inserted,
    /// The note moved on, so the link was left out.
    Changed,
    /// The note is no longer open.
    Closed,
}

/// The recorder of an open window: one recording at a time, and the microphone it holds.
pub(crate) struct Recorder {
    capture: Box<dyn Capture>,
    session: Option<Session>,
}

impl Default for Recorder {
    fn default() -> Self {
        Recorder { capture: Box::new(Microphone::default()), session: None }
    }
}

impl Drop for Recorder {
    /// Closes the device and the writer, so nothing of a recording outlives the window.
    fn drop(&mut self) {
        self.capture.stop();
        if let Some(session) = self.session.take() {
            session.sink.close();
        }
    }
}

impl Recorder {
    /// Whether a recording is running.
    pub(crate) fn running(&self) -> bool {
        self.session.is_some()
    }

    /// How long the running recording has been going.
    pub(crate) fn elapsed(&self) -> Option<Duration> {
        self.session.as_ref().map(|session| session.started.elapsed())
    }

    /// What the device said went wrong, when it did.
    pub(crate) fn failure(&self) -> Option<String> {
        self.session.as_ref().and_then(|session| session.sink.failure())
    }

    /// The note the running recording belongs to.
    pub(crate) fn note(&self) -> Option<&VaultPath> {
        self.session.as_ref().map(|session| &session.note)
    }

    /// The samples the buffer had to drop because the writer was behind.
    pub(crate) fn dropped(&self) -> u64 {
        self.session.as_ref().map(|session| session.sink.dropped()).unwrap_or(0)
    }

    /// Opens the microphone and starts writing a recording of `note`.
    fn start(&mut self, note: &VaultPath) -> Result<(), RecorderError> {
        if self.running() {
            return Err(RecorderError::AlreadyRecording);
        }
        let folder = tempfile::Builder::new()
            .prefix("olivine-recording-")
            .tempdir()
            .map_err(|error| RecorderError::Storage(error.to_string()))?;
        let file = folder.path().join(file_name());
        let sink = SampleSink::open();
        let format = self.capture.start(sink.clone())?;
        let end = match spool::start(file.clone(), format, sink.clone()) {
            Ok(end) => end,
            Err(error) => {
                self.capture.stop();
                return Err(error);
            }
        };
        self.session = Some(Session { sink, end, file, folder, note: note.clone(), format, started: Instant::now() });
        Ok(())
    }

    /// Stops the microphone and the writer, and hands over what it wrote.
    fn stop(&mut self) -> Option<Finished> {
        let session = self.session.take()?;
        self.capture.stop();
        session.sink.close();
        Some(Finished {
            file: session.file,
            folder: session.folder,
            note: session.note,
            end: session.end,
            problem: session.sink.failure(),
            format: session.format,
        })
    }

    /// Takes a test signal in the microphone's place.
    #[cfg(test)]
    fn use_capture(&mut self, capture: Box<dyn Capture>) {
        self.capture = capture;
    }
}

/// The name a recording gets in the vault: its date and time, without a colon, which Windows
/// does not allow. A name already taken is numbered by the vault.
fn file_name() -> String {
    format!("Recording {}.wav", chrono::Local::now().format("%Y-%m-%d %H.%M.%S"))
}

/// The time of the status entry: `Recording 01:07`.
fn elapsed_label(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs();
    format!("Recording {:02}:{:02}", seconds / 60, seconds % 60)
}

/// How long the saved recording plays: `0:07`.
fn duration_label(duration: Duration) -> String {
    let seconds = duration.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Only discard the spool once the vault owns the recording. A failed writer may
/// still have put recoverable samples on disk without finalizing its WAV header.
fn save_recording(
    folder: TempDir,
    file: PathBuf,
    end: Option<SpoolEnd>,
    format: RecordFormat,
    root: &std::path::Path,
    note: &VaultPath,
    place: &olivin_vault::AttachmentPlace,
) -> Result<(VaultPath, Duration), String> {
    let save = || {
        let end = end.ok_or_else(|| "the recording stopped before it was written".to_string())?;
        if end.bytes == 0 {
            return Err(end.failure.unwrap_or_else(|| "the microphone sent no samples".to_string()));
        }
        let vault = Vault::open(root).map_err(|error| error.to_string())?;
        let path = vault.import_file(&file, note, place).map_err(|error| error.to_string())?;
        Ok((path, format.duration(end.bytes)))
    };
    save().map_err(|error| {
        if file.metadata().is_ok_and(|meta| meta.len() <= wav::HEADER as u64) {
            return error;
        }
        let _ = folder.keep();
        format!("{error}. Recovery file: {}", file.display())
    })
}

impl Workspace {
    pub(super) fn recorder_actions(root: Div, cx: &Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &Record, _window, cx| this.start_recording(cx)))
    }

    /// Starts recording into the note on screen, on the user's gesture.
    pub(super) fn start_recording(&mut self, cx: &mut Context<Self>) {
        if self.recorder.running() {
            self.report("A recording is already running", cx);
            return;
        }
        let Some(note) = self.active_note() else {
            self.report("Open a note to record into it", cx);
            return;
        };
        match self.recorder.start(&note) {
            Ok(()) => {
                self.tick_recording(cx);
                cx.notify();
            }
            Err(error) => self.report(format!("Recording: {error}"), cx),
        }
    }

    /// Keeps the status entry's time counting up while the recording runs.
    fn tick_recording(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if !this.update(cx, |workspace, cx| workspace.refresh_recording(cx)).unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Counts the time up, and ends the recording when the device gave up.
    fn refresh_recording(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.recorder.running() {
            return false;
        }
        if self.recorder.failure().is_some() {
            self.finish_recording(cx);
            return false;
        }
        cx.notify();
        true
    }

    /// Stops the recording and saves what it holds as an attachment of its note.
    pub(super) fn finish_recording(&mut self, cx: &mut Context<Self>) {
        let note = self.recorder.note().cloned();
        let insertion = note.as_ref().and_then(|note| self.insertion_for(note, &mut *cx));
        let Some(finished) = self.recorder.stop() else { return };
        let root = self.session.vault().root().to_path_buf();
        let place = self.session.config().attachments.clone();
        let Finished { file, folder, note, end, problem, format } = finished;
        self.report(SAVING, cx);
        cx.spawn(async move |this, cx| {
            let saved = cx
                .background_executor()
                .spawn(async move {
                    let end = end.recv().await.ok();
                    save_recording(folder, file, end, format, &root, &note, &place)
                })
                .await;
            this.update(cx, |workspace, cx| workspace.recorded(saved, insertion, problem, cx)).ok();
        })
        .detach();
    }

    /// Throws the recording away: the file goes with its temporary folder.
    pub(super) fn discard_recording(&mut self, cx: &mut Context<Self>) {
        let Some(Finished { folder, end, .. }) = self.recorder.stop() else { return };
        cx.background_executor()
            .spawn(async move {
                end.recv().await.ok();
                drop(folder);
            })
            .detach();
        self.report("Recording discarded", cx);
    }

    /// The end of the saving: the link goes into the note it was recorded for, when that note is
    /// still what it was; an insertion too old for that leaves the file without a link.
    fn recorded(
        &mut self,
        saved: Result<(VaultPath, Duration), String>,
        insertion: Option<Insertion>,
        problem: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.status.as_deref() == Some(SAVING) {
            self.status = None;
        }
        match saved {
            Ok((path, duration)) => {
                match self.session.apply(&VaultEvent::Changed(path.clone())) {
                    Ok(change) => self.changed(change, cx),
                    Err(error) => self.report(format!("{path}: {error}"), cx),
                }
                let when = duration_label(duration);
                let said = match insertion.map(|insertion| self.insert_link(insertion, &path, cx)) {
                    Some(LinkResult::Inserted) => format!("Recorded {path} ({when})"),
                    Some(LinkResult::Changed) => {
                        format!("Recorded {path} ({when}); the note changed, so its link was not inserted")
                    }
                    Some(LinkResult::Closed) | None => format!("Recorded {path} ({when})"),
                };
                self.report(said, cx);
            }
            Err(error) => {
                let reason = problem.map(|cause| format!("{cause}. ")).unwrap_or_default();
                self.report(format!("Recording failed: {reason}{error}"), cx);
                cx.notify();
                return;
            }
        }
        if let Some(problem) = problem {
            self.report(format!("Recording stopped: {problem}"), cx);
        }
        cx.notify();
    }

    /// What the note's editor holds now, so the link can be checked against it at the end.
    fn insertion_for(&self, note: &VaultPath, cx: &mut Context<Self>) -> Option<Insertion> {
        let editor = self.note_editor(note)?;
        let (selection, text) = editor.update(cx, |editor, _| (editor.selection(), editor.text().to_string()));
        Some(Insertion { editor, note: note.clone(), selection, text })
    }

    /// Puts the link where the caret was at the stop, when the note still holds what it held then.
    fn insert_link(&self, insertion: Insertion, path: &VaultPath, cx: &mut Context<Self>) -> LinkResult {
        let Insertion { editor, note, selection, text } = insertion;
        let open = self.note_editor(&note).map(|view| view.entity_id());
        if open != Some(editor.entity_id()) {
            return LinkResult::Closed;
        }
        let link = NewLink { embed: false, ..self.new_link() };
        let markup = self.session.index().link_markup(path, &note, &link);
        editor.update(cx, |editor, cx| {
            if editor.text() != text.as_str() || editor.selection() != selection {
                return LinkResult::Changed;
            }
            editor.insert(&markup, cx);
            LinkResult::Inserted
        })
    }

    /// The editor of `note`, whether it is on screen or behind another tab.
    fn note_editor(&self, note: &VaultPath) -> Option<Entity<Editor>> {
        let editor = |tab: &Tab| match (&tab.target, &tab.kind) {
            (Target::File(path), TabKind::Note(view)) if path == note => Some(view.clone()),
            _ => None,
        };
        self.active
            .and_then(|index| self.tabs.get(index))
            .and_then(editor)
            .or_else(|| self.tabs.iter().find_map(editor))
    }

    /// The status entry of a running recording: a red dot, its time, what it had to drop, and its
    /// two buttons.
    pub(super) fn recorder_status(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let elapsed = self.recorder.elapsed()?;
        let dropped = self.recorder.dropped();
        let colors = theme(cx).clone();
        Some(
            named(div(), "recorder")
                .flex_none()
                .flex()
                .items_center()
                .gap(px(4.))
                .text_size(FONT_UI_SMALLER)
                .child(div().flex_none().w(px(8.)).h(px(8.)).rounded_full().bg(colors.error))
                .child(
                    named(div(), "recorder-time")
                        .flex_none()
                        .text_color(colors.text_muted)
                        .child(elapsed_label(elapsed)),
                )
                .children((dropped > 0).then(|| {
                    named(div(), "recorder-dropped").flex_none().text_color(colors.warning).child("audio dropped")
                }))
                .child(
                    icon_button("recorder-stop", IconName::Save, cx)
                        .debug_selector(|| "recorder-stop".to_string())
                        .tooltip(tooltip("Stop the recording and save it"))
                        .on_click(cx.listener(|this, _, _: &mut Window, cx| this.finish_recording(cx))),
                )
                .child(
                    icon_button("recorder-discard", IconName::Trash, cx)
                        .debug_selector(|| "recorder-discard".to_string())
                        .tooltip(tooltip("Throw the recording away"))
                        .on_click(cx.listener(|this, _, _: &mut Window, cx| this.discard_recording(cx))),
                )
                .into_any_element(),
        )
    }
}
