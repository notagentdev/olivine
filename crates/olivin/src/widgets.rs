//! The widgets of the open vault: one document per file, shared by every tab and note that shows it.
//! Contract: `docs/contracts.md`, "Stage 22", "olivin (the app): the documents".

use std::cell::RefCell;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_channel::{Receiver, Sender, bounded, unbounded};
use gpui::{App, AppContext, Context, Entity, EntityId, Hsla, Task, WeakEntity, Window};
use olivin_core::VaultPath;
use olivin_ui::{Appearance, theme};
use olivin_vault::{Snapshot, Snapshots, Trash, VaultError};
use olivin_web_view::WidgetFrame;
use olivin_widgets::{DEFAULT_STATE, HTML_MAX, Look, Message, Op, States, state_path, widget_of_state};
use serde_json::Value;

use super::{TabKind, Workspace};
use crate::Change;

/// How long changes of the page collect before the state file is written.
const SAVE_AFTER: Duration = Duration::from_millis(500);
const ERRORS_MAX: usize = 20;
pub(super) const OLDER: &str = "This is an older version";

type Job = Box<dyn FnOnce(&Snapshots) + Send>;

/// What lies over the content of a widget's tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Overlay {
    /// The menu; `clear` once "Clear saved data" was clicked one time.
    Menu {
        clear: bool,
    },
    Errors,
}

#[derive(Default)]
pub(super) struct Widgets {
    docs: HashMap<VaultPath, Doc>,
    /// The overlay that is open, by the frame of its tab.
    pub(super) open: Option<(EntityId, Overlay)>,
    /// The look every frame has.
    look: RefCell<Option<Look>>,
    /// The ordered worker of the versions, made with the first job.
    versions: Option<Sender<Job>>,
    /// The widths of the tabs' bars as last painted, by frame.
    pub(super) widths: std::rc::Rc<RefCell<HashMap<EntityId, f32>>>,
    /// The internet: what the user answered and the requests.
    pub(super) net: super::widget_net::Net,
    #[cfg(test)]
    pub(super) writes: usize,
}

impl Widgets {
    /// Whether a menu or a list of a widget's tab lies over the content.
    pub(super) fn covers_content(&self) -> bool {
        self.open.is_some()
    }

    /// The document with the frame `id`, and its path.
    pub(super) fn doc_of(&self, id: EntityId) -> Option<(&VaultPath, &Doc)> {
        self.docs.iter().find(|(_, doc)| doc.joined(id).is_some())
    }

    /// A living frame of `path` on the state `state`.
    pub(super) fn joined_frame(&self, path: &VaultPath, state: &str) -> Option<Entity<WidgetFrame>> {
        let doc = self.docs.get(path)?;
        doc.frames.iter().filter(|joined| joined.state == state).find_map(|joined| joined.frame.upgrade())
    }

    /// The path, the state and the frame `id`.
    pub(super) fn frame_of(&self, id: EntityId) -> Option<(VaultPath, String, Entity<WidgetFrame>)> {
        let (path, doc) = self.doc_of(id)?;
        let joined = doc.joined(id)?;
        Some((path.clone(), joined.state.clone(), joined.frame.upgrade()?))
    }
}

pub(super) struct Doc {
    pub(super) html: String,
    /// The state file as it was last read or written; `None` while it is not there.
    disk: Option<String>,
    states: Result<States, String>,
    /// Changes not written yet, by state name.
    pending: Vec<(String, Vec<Op>)>,
    write: Option<Task<()>>,
    pub(super) errors: Vec<String>,
    frames: Vec<Joined>,
    /// Every version, the oldest first.
    pub(super) versions: Vec<Snapshot>,
}

struct Joined {
    frame: WeakEntity<WidgetFrame>,
    id: EntityId,
    state: String,
    /// The version it runs, `None` for the file.
    version: Option<usize>,
}

impl Doc {
    fn joined(&self, id: EntityId) -> Option<&Joined> {
        self.frames.iter().find(|joined| joined.id == id)
    }

    /// The state the frame `id` shows.
    pub(super) fn state_of(&self, id: EntityId) -> Option<&str> {
        self.joined(id).map(|joined| joined.state.as_str())
    }

    /// The version the frame `id` runs, `None` for the file.
    pub(super) fn version_of(&self, id: EntityId) -> Option<usize> {
        self.joined(id).and_then(|joined| joined.version)
    }

    /// What a frame on the file runs: the widget, or a sentence why not.
    fn shown_html(&self, path: &VaultPath) -> String {
        match &self.states {
            Err(error) => sentence(&format!(
                "{error}. The widget runs again when its file {}.json is repaired.",
                path.file_name()
            )),
            Ok(_) if self.html.len() > HTML_MAX => sentence("This widget is larger than 2 MB and is not run."),
            Ok(_) => self.html.clone(),
        }
    }

    fn value(&self, name: &str) -> Value {
        self.states.as_ref().map(|states| states.get(name)).unwrap_or_default()
    }

    /// Hands `value` to every frame on the state `name`.
    fn post_state(&self, name: &str, value: &Value, cx: &mut App) {
        for joined in self.frames.iter().filter(|joined| joined.state == name) {
            if let Some(frame) = joined.frame.upgrade() {
                frame.update(cx, |frame, cx| frame.set_state(value.clone(), cx));
            }
        }
    }

    /// The state file holds `text` now: the changes that wait go on top of it.
    fn reread(&mut self, path: &VaultPath, text: Option<String>, cx: &mut App) {
        let was_broken = self.states.is_err();
        self.states = States::parse(text.as_deref().unwrap_or_default()).map(|mut states| {
            for (name, ops) in &self.pending {
                // A change that no longer fits the new text is dropped.
                let _ = states.change(name, ops);
            }
            states
        });
        self.disk = text;
        if was_broken || self.states.is_err() {
            self.open_frames(path, cx);
        }
        if self.states.is_ok() {
            for joined in &self.frames {
                let value = self.value(&joined.state);
                if let Some(frame) = joined.frame.upgrade() {
                    frame.update(cx, |frame, cx| frame.set_state(value, cx));
                }
            }
        }
    }

    /// Every frame on the file runs what the file says now.
    fn open_frames(&self, path: &VaultPath, cx: &mut App) {
        let html = self.shown_html(path);
        for joined in self.frames.iter().filter(|joined| joined.version.is_none()) {
            if let Some(frame) = joined.frame.upgrade() {
                frame.update(cx, |frame, cx| frame.open(&html, cx));
            }
        }
    }
}

/// A page that says `text`.
fn sentence(text: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!("<!doctype html><p>{text}</p>")
}

fn css(color: Hsla) -> String {
    format!("hsla({:.1}, {:.1}%, {:.1}%, {:.3})", color.h * 360., color.s * 100., color.l * 100., color.a)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

/// `<data folder>/olivin/widget-versions/<vault id>`, beside the snapshots; in tests beside the vault.
fn versions_folder(root: &Path) -> Option<PathBuf> {
    if cfg!(test) {
        return Some(root.parent()?.join("widget-versions"));
    }
    let snapshots = super::recovery::snapshot_folder(root)?;
    Some(snapshots.parent()?.parent()?.join("widget-versions").join(snapshots.file_name()?))
}

impl Workspace {
    /// A frame of the widget `path` with its state `state`, joined to the document: it follows the file, the state
    /// and the theme, and its messages are handled. The caller keeps the entity and places it; dropping it ends it,
    /// unless it runs in the background. That frame is given out while no other tab or note has it, else a new one.
    pub(super) fn widget_frame(
        &mut self,
        path: &VaultPath,
        state: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<WidgetFrame> {
        if let Some(frame) = self.take_background_frame(path, state) {
            return frame;
        }
        let frame = cx.new(|cx| WidgetFrame::new(window, cx));
        let id = frame.entity_id();
        self.load_widget_internet();
        if !self.widgets.docs.contains_key(path) {
            let doc = self.read_widget(path);
            let html = doc.html.clone();
            self.widgets.docs.insert(path.clone(), doc);
            self.keep_widget_version(path, html, cx);
        }
        self.post_widget_look(cx);
        let look = self.widgets.look.borrow().clone().unwrap_or_default();
        if let Some(doc) = self.widgets.docs.get_mut(path) {
            doc.frames.push(Joined { frame: frame.downgrade(), id, state: state.to_owned(), version: None });
            let (html, value) = (doc.shown_html(path), doc.value(state));
            frame.update(cx, |frame, cx| {
                frame.set_look(look, cx);
                frame.open(&html, cx);
                frame.set_state(value, cx);
            });
        }
        cx.subscribe_in(&frame, window, Self::widget_message).detach();
        cx.observe_release(&frame, move |this, _, cx| this.widget_frame_gone(id, cx)).detach();
        frame
    }

    fn read_widget(&self, path: &VaultPath) -> Doc {
        let html = self.session.vault().read(path).unwrap_or_default();
        let (disk, states) = match state_path(path).map(|state| self.read_state(&state)) {
            Some(Ok(disk)) => {
                let states = States::parse(disk.as_deref().unwrap_or_default());
                (disk, states)
            }
            // A file that cannot be read is never written over.
            Some(Err(error)) => (None, Err(error)),
            None => (None, Ok(States::default())),
        };
        Doc {
            html,
            disk,
            states,
            pending: Vec::new(),
            write: None,
            errors: Vec::new(),
            frames: Vec::new(),
            versions: Vec::new(),
        }
    }

    /// The text of a state file; `None` when it is not there.
    fn read_state(&self, path: &VaultPath) -> Result<Option<String>, String> {
        match self.session.vault().read(path) {
            Ok(text) => Ok(Some(text)),
            Err(VaultError::Io(error)) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(format!("The saved data cannot be read: {error}")),
        }
    }

    fn widget_frame_gone(&mut self, id: EntityId, cx: &mut Context<Self>) {
        if self.widgets.open.is_some_and(|(open, _)| open == id) {
            self.widgets.open = None;
        }
        self.widgets.widths.borrow_mut().remove(&id);
        self.widget_requests_end(id, cx);
        let Some(path) = self.widgets.doc_of(id).map(|(path, _)| path.clone()) else { return };
        let last = self.widgets.docs.get_mut(&path).is_some_and(|doc| {
            doc.frames.retain(|joined| joined.id != id);
            doc.frames.is_empty()
        });
        if last {
            self.write_widget(&path, cx);
            self.widgets.docs.remove(&path);
        }
    }

    fn widget_message(
        &mut self,
        frame: &Entity<WidgetFrame>,
        message: &Message,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = frame.entity_id();
        let Some((path, joined)) = self.widgets.doc_of(id).and_then(|(path, doc)| {
            let joined = doc.joined(id)?;
            Some((path.clone(), (joined.state.clone(), joined.version)))
        }) else {
            return;
        };
        let (state, version) = joined;
        match message {
            Message::Change { id: change, ops } => {
                let result =
                    if version.is_some() { Err(OLDER.to_owned()) } else { self.change_widget(&path, &state, ops, cx) };
                frame.update(cx, |frame, cx| frame.settle(*change, result, cx));
            }
            Message::Send { id: send, value } => {
                let result = if self.agents_ready() {
                    self.ask_agent(&format!("From the widget {}:\n{value}", path.stem()), window, cx);
                    Ok(())
                } else {
                    Err("No agent is on".to_owned())
                };
                frame.update(cx, |frame, cx| frame.settle(*send, result, cx));
            }
            Message::Error { text } if version.is_none() => {
                if let Some(doc) = self.widgets.docs.get_mut(&path)
                    && doc.errors.len() < ERRORS_MAX
                    && !doc.errors.contains(text)
                {
                    doc.errors.push(text.clone());
                    cx.notify();
                }
            }
            Message::Wheel { dx, dy } => self.scroll_widget_host(frame, *dx, *dy, cx),
            // An older version uses the same answer: it counts for the widget.
            Message::Fetch { id: fetch, request } => self.widget_fetch(&path, frame, *fetch, request, cx),
            Message::Alert { id: alert_id, alert } => {
                let result =
                    if version.is_some() { Err(OLDER.to_owned()) } else { self.widget_alert(&path, &state, alert, cx) };
                frame.update(cx, |frame, cx| frame.settle(*alert_id, result, cx));
            }
            Message::Background { id: asked, on } if version.is_none() => {
                self.widget_background(&path, &state, frame, *asked, *on, cx);
            }
            Message::Background { id: asked, .. } => {
                frame.update(cx, |frame, cx| frame.settle(*asked, Err(OLDER.to_owned()), cx));
            }
            _ => {}
        }
    }

    /// Applies `ops` to the state `name`, shows it in every frame on it, and writes it within 500 ms.
    pub(super) fn change_widget(
        &mut self,
        path: &VaultPath,
        name: &str,
        ops: &[Op],
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let doc = self.widgets.docs.get_mut(path).ok_or("The widget is not open")?;
        let states = doc.states.as_mut().map_err(|error| error.clone())?;
        states.change(name, ops)?;
        let value = states.get(name);
        doc.pending.push((name.to_owned(), ops.to_vec()));
        doc.post_state(name, &value, cx);
        if doc.write.is_none() {
            let path = path.clone();
            doc.write = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SAVE_AFTER).await;
                let _ = this.update(cx, |this, cx| this.write_widget(&path, cx));
            }));
        }
        Ok(())
    }

    /// Writes the state of `path` if changes wait; a state file that changed on disk takes them on top.
    fn write_widget(&mut self, path: &VaultPath, cx: &mut Context<Self>) {
        let Some(file) = state_path(path) else { return };
        let disk = self.read_state(&file);
        let Some(doc) = self.widgets.docs.get_mut(path) else { return };
        doc.write = None;
        if doc.pending.is_empty() {
            return;
        }
        match disk {
            Ok(text) if text != doc.disk => doc.reread(path, text, cx),
            Ok(_) => {}
            Err(error) => return self.report(error, cx),
        }
        // A broken state file is never written over.
        let Ok(states) = &doc.states else { return };
        let text = states.to_text();
        match self.session.save_file(&file, &text) {
            Ok(change) => {
                doc.disk = Some(text);
                doc.pending.clear();
                #[cfg(test)]
                {
                    self.widgets.writes += 1;
                }
                self.changed(change, cx);
            }
            Err(error) => self.report(format!("cannot save {file}: {error}"), cx),
        }
    }

    /// Clears the state `default` of `path` and writes it at once.
    pub(super) fn clear_widget(&mut self, path: &VaultPath, cx: &mut Context<Self>) {
        let Some(doc) = self.widgets.docs.get(path) else { return };
        let keys = doc.value(DEFAULT_STATE).as_object().map(|state| state.keys().cloned().collect::<Vec<_>>());
        let ops: Vec<Op> = keys.unwrap_or_default().into_iter().map(|key| Op::Delete { delete: vec![key] }).collect();
        if let Err(error) = self.change_widget(path, DEFAULT_STATE, &ops, cx) {
            return self.report(error, cx);
        }
        self.write_widget(path, cx);
    }

    /// What the widget hit since its last change, the first 20 lines, each once.
    pub(super) fn widget_errors(&self, path: &VaultPath) -> Vec<String> {
        self.widgets.docs.get(path).map(|doc| doc.errors.clone()).unwrap_or_default()
    }

    /// A living frame of the widget, the one in the active tab first.
    pub(super) fn widget_frame_of(&self, path: &VaultPath, _cx: &App) -> Option<Entity<WidgetFrame>> {
        let doc = self.widgets.docs.get(path)?;
        let active = self.active.and_then(|index| self.tabs.get(index)).and_then(|tab| match &tab.kind {
            TabKind::Widget(widget) if tab.path() == Some(path) => Some(widget.frame.clone()),
            _ => None,
        });
        active.or_else(|| doc.frames.iter().find_map(|joined| joined.frame.upgrade()))
    }

    /// Files of the vault changed (`Workspace::changed`): their documents are read again.
    pub(super) fn widgets_changed(&mut self, paths: &[VaultPath], cx: &mut Context<Self>) {
        for path in paths {
            if self.widgets.docs.contains_key(path) {
                self.widget_file_changed(path, cx);
            } else if let Some(widget) = widget_of_state(path)
                && self.widgets.docs.contains_key(&widget)
            {
                let Ok(text) = self.read_state(path) else { continue };
                let Some(doc) = self.widgets.docs.get_mut(&widget) else { continue };
                // The app's own write comes back the same.
                if text != doc.disk {
                    doc.reread(&widget, text, cx);
                    cx.notify();
                }
            }
        }
    }

    fn widget_file_changed(&mut self, path: &VaultPath, cx: &mut Context<Self>) {
        let Ok(html) = self.session.vault().read(path) else { return };
        let Some(doc) = self.widgets.docs.get_mut(path) else { return };
        if doc.html == html {
            return;
        }
        doc.html.clone_from(&html);
        doc.errors.clear();
        doc.open_frames(path, cx);
        self.keep_widget_version(path, html, cx);
        cx.notify();
    }

    /// A widget moved from `from` to `to`, or a folder with widgets.
    pub(super) fn widgets_moved(&mut self, moves: &[(VaultPath, VaultPath)], cx: &mut Context<Self>) {
        if moves.iter().any(|(from, _)| olivin_widgets::is_widget(from)) {
            self.widget_internet_moved(moves, cx);
            self.widget_alerts_moved(moves, cx);
            self.widget_background_moved(moves, cx);
        }
        for (from, to) in moves.iter().filter(|(from, _)| olivin_widgets::is_widget(from)) {
            if let Some(doc) = self.widgets.docs.remove(from) {
                self.widgets.docs.insert(to.clone(), doc);
            }
            let (old, new) = (from.clone(), to.clone());
            let receive = self.versions_job(
                move |store| {
                    store.moved(&old, &new)?;
                    store.of(&new)
                },
                cx,
            );
            self.widget_versions_arrive(to.clone(), receive, cx);
            // The state file of a widget moved alone; a folder took it along.
            if let (Some(state_from), Some(state_to)) = (state_path(from), state_path(to))
                && !moves.iter().any(|(old, _)| *old == state_from)
                && self.session.entries().iter().any(|entry| entry.path == state_from)
            {
                match self.session.rename(&state_from, &state_to) {
                    Ok(renamed) => self.changed(renamed.change, cx),
                    Err(error) => self.report(format!("cannot move {state_from}: {error}"), cx),
                }
            }
        }
    }

    /// Refuses to move the widget `from` to `to` while a state file is in the way, before anything moved.
    pub(super) fn widget_move_free(&self, from: &VaultPath, to: &VaultPath, action: &str) -> Result<(), String> {
        let (Some(_), Some(state_to)) = (state_path(from), state_path(to)) else { return Ok(()) };
        if state_to.to_fs(self.session.vault().root()).try_exists().unwrap_or(true) {
            return Err(format!("cannot {action} {from}: {state_to} is in the way"));
        }
        Ok(())
    }

    /// The widget `path` was deleted: its state file goes the same way, into `change`.
    pub(super) fn delete_widget_state(
        &mut self,
        path: &VaultPath,
        trash: Trash,
        change: &mut Change,
        cx: &mut Context<Self>,
    ) {
        self.widget_internet_deleted(path, cx);
        self.widget_alerts_deleted(path, cx);
        self.widget_background_deleted(path, cx);
        let Some(state) = state_path(path) else { return };
        if !self.session.entries().iter().any(|entry| entry.path == state) {
            return;
        }
        match self.session.delete_as(&state, trash) {
            Ok(more) => {
                change.entries |= more.entries;
                change.graph |= more.graph;
                change.paths.extend(more.paths);
            }
            Err(error) => self.report(format!("cannot delete {state}: {error}"), cx),
        }
    }

    /// Writes every state that is not on disk yet.
    pub(super) fn flush_widgets(&mut self, cx: &mut Context<Self>) {
        let waiting: Vec<VaultPath> =
            self.widgets.docs.iter().filter(|(_, doc)| !doc.pending.is_empty()).map(|(path, _)| path.clone()).collect();
        for path in waiting {
            self.write_widget(&path, cx);
        }
    }

    /// The frames in shown tabs and shown notes may be seen while nothing covers the content.
    pub(super) fn sync_widget_visibility(&self, covered: bool, cx: &mut Context<Self>) {
        self.post_widget_look(cx);
        for (index, tab) in self.tabs.iter().enumerate() {
            let placed = self.tab_is_shown(index, tab);
            if let TabKind::Widget(widget) = &tab.kind {
                widget.frame.update(cx, |frame, cx| frame.set_placed(placed, covered, cx));
            }
            for frame in tab.note_widgets.frames() {
                frame.update(cx, |frame, cx| frame.set_placed(placed, covered, cx));
            }
        }
    }

    /// The colours of the theme as CSS and the font of the interface.
    fn widget_look(&self, cx: &App) -> Look {
        let theme = theme(cx);
        Look {
            dark: theme.appearance == Appearance::Dark,
            background: css(theme.background),
            surface: css(theme.surface),
            control: css(theme.control),
            border: css(theme.border),
            text: css(theme.text),
            text_muted: css(theme.text_muted),
            accent: css(theme.accent),
            error: css(theme.error),
            font: self.interface_family().map(|family| family.to_string()).unwrap_or_default(),
        }
    }

    /// Gives every frame the look when it changed.
    fn post_widget_look(&self, cx: &mut Context<Self>) {
        let look = self.widget_look(cx);
        if self.widgets.look.borrow().as_ref() == Some(&look) {
            return;
        }
        for frame in self.widgets.docs.values().flat_map(|doc| &doc.frames).filter_map(|joined| joined.frame.upgrade())
        {
            frame.update(cx, |frame, cx| frame.set_look(look.clone(), cx));
        }
        self.widgets.look.replace(Some(look));
    }

    /// Runs `work` on the store of the versions, off the main thread, after the jobs before it.
    fn versions_job<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&Snapshots) -> Result<T, VaultError> + Send + 'static,
        cx: &mut Context<Self>,
    ) -> Option<Receiver<Result<T, VaultError>>> {
        if self.widgets.versions.is_none() {
            let folder = versions_folder(self.session.vault().root())?;
            let (send, receive) = unbounded::<Job>();
            cx.background_spawn(async move {
                let store = Snapshots::open(folder);
                while let Ok(job) = receive.recv().await {
                    job(&store);
                }
            })
            .detach();
            self.widgets.versions = Some(send);
        }
        let (send, receive) = bounded(1);
        let job: Job = Box::new(move |store| {
            let _ = send.try_send(work(store));
        });
        self.widgets.versions.as_ref()?.try_send(job).ok()?;
        Some(receive)
    }

    /// Keeps `html` as the newest version of `path`; the same text twice in a row is one version.
    fn keep_widget_version(&mut self, path: &VaultPath, html: String, cx: &mut Context<Self>) {
        let at = path.clone();
        let receive = self.versions_job(
            move |store| {
                store.take_forced(&at, &html, now())?;
                store.of(&at)
            },
            cx,
        );
        self.widget_versions_arrive(path.clone(), receive, cx);
    }

    fn widget_versions_arrive(
        &mut self,
        path: VaultPath,
        receive: Option<Receiver<Result<Vec<Snapshot>, VaultError>>>,
        cx: &mut Context<Self>,
    ) {
        let Some(receive) = receive else { return };
        cx.spawn(async move |this, cx| {
            let Ok(result) = receive.recv().await else { return };
            let _ = this.update(cx, |this, cx| match result {
                Ok(mut versions) => {
                    versions.reverse();
                    if let Some(doc) = this.widgets.docs.get_mut(&path) {
                        doc.versions = versions;
                        cx.notify();
                    }
                }
                Err(error) => this.report(format!("Widget versions: {error}"), cx),
            });
        })
        .detach();
    }

    /// The frame of a tab runs the version `to` (counted from 0, the oldest), or the file for `None` and the newest.
    pub(super) fn show_widget_version(
        &mut self,
        frame: &Entity<WidgetFrame>,
        to: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let id = frame.entity_id();
        let Some(path) = self.widgets.doc_of(id).map(|(path, _)| path.clone()) else { return };
        let Some(doc) = self.widgets.docs.get_mut(&path) else { return };
        let newest = doc.versions.len().checked_sub(1);
        let to = to.filter(|version| Some(*version) != newest);
        let snapshot = to.and_then(|version| doc.versions.get(version).cloned());
        if let Some(joined) = doc.frames.iter_mut().find(|joined| joined.id == id) {
            joined.version = to.filter(|_| snapshot.is_some());
        }
        cx.notify();
        let Some(snapshot) = snapshot else {
            let html = doc.shown_html(&path);
            return frame.update(cx, |frame, cx| frame.open(&html, cx));
        };
        let Some(receive) = self.versions_job(move |store| store.text(&snapshot), cx) else { return };
        let frame = frame.downgrade();
        cx.spawn(async move |this, cx| {
            let Ok(result) = receive.recv().await else { return };
            let _ = this.update(cx, |this, cx| match result {
                Ok(text) => {
                    let still = this.widgets.doc_of(id).is_some_and(|(_, doc)| doc.version_of(id) == to);
                    if let (true, Some(frame)) = (still, frame.upgrade()) {
                        frame.update(cx, |frame, cx| frame.open(&text, cx));
                    }
                }
                Err(error) => this.report(format!("Widget versions: {error}"), cx),
            });
        })
        .detach();
    }

    /// Writes the older version the frame runs to the file, as the newest version.
    pub(super) fn restore_widget_version(&mut self, frame: &Entity<WidgetFrame>, cx: &mut Context<Self>) {
        let id = frame.entity_id();
        let Some((path, snapshot)) = self
            .widgets
            .doc_of(id)
            .and_then(|(path, doc)| Some((path.clone(), doc.versions.get(doc.version_of(id)?)?.clone())))
        else {
            return;
        };
        let Some(receive) = self.versions_job(move |store| store.text(&snapshot), cx) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(result) = receive.recv().await else { return };
            let _ = this.update(cx, |this, cx| {
                let text = match result {
                    Ok(text) => text,
                    Err(error) => return this.report(format!("Widget versions: {error}"), cx),
                };
                if let Some(joined) = this
                    .widgets
                    .docs
                    .get_mut(&path)
                    .and_then(|doc| doc.frames.iter_mut().find(|joined| joined.id == id))
                {
                    joined.version = None;
                }
                match this.session.save_file(&path, &text) {
                    Ok(change) => this.changed(change, cx),
                    Err(error) => this.report(format!("cannot restore {path}: {error}"), cx),
                }
            });
        })
        .detach();
    }

    #[cfg(test)]
    pub(super) fn widget_doc(&self, path: &VaultPath) -> Option<&Doc> {
        self.widgets.docs.get(path)
    }
}

#[cfg(test)]
#[path = "widgets_tests.rs"]
mod tests;
