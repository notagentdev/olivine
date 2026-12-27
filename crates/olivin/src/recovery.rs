//! Vault-local recovery history stored outside the vault.

use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use async_channel::{Receiver, Sender, bounded, unbounded};
use gpui::{
    App, BoxShadow, ClipboardItem, Context, Div, Entity, EventEmitter, Focusable, Global, KeyBinding, MouseButton,
    ScrollHandle, ScrollStrategy, SharedString, Stateful, Subscription, UniformListScrollHandle, Window, actions,
    deferred, div, point, prelude::*, px, uniform_list,
};
use olivin_agents::{DiffLine, diff};
use olivin_canvas::CanvasDoc;
use olivin_core::{Edit, FileKind, VaultPath};
use olivin_editor::{Editor, EditorEvent};
use olivin_ui::{FONT_UI_SMALL, FONT_UI_SMALLER, Hue, IconName, RADIUS_M, RADIUS_S, Theme, icon, icon_button, theme};
use olivin_vault::{Snapshot, Snapshots, VaultError, VaultEvent, format, moment_at};

use crate::named;
use crate::settings_view::{HEIGHT, MARGIN, WIDTH};

use super::{Tab, TabKind, Target, Workspace};

const CONTEXT: &str = "FileRecovery";
const MONOSPACE: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else if cfg!(target_os = "windows") {
    "Consolas"
} else {
    "DejaVu Sans Mono"
};
/// Unchanged lines kept around each change, as in the agent diff.
const DIFF_CONTEXT: usize = 3;

actions!(recovery, [CloseRecovery]);

pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", CloseRecovery, Some(CONTEXT))]);
    let (send, receive) = unbounded::<Job>();
    // Preserve operation order even when a vault is closed and quickly reopened.
    cx.background_spawn(async move {
        while let Ok(job) = receive.recv().await {
            job();
        }
    })
    .detach();
    cx.set_global(SnapshotWorker(send));
}

/// The root has already been canonicalized by Vault::open. Use a fixed FNV-1a
/// hash of the OS path, including any non-Unicode bytes, across app launches.
pub(super) fn snapshot_folder(root: &Path) -> Option<PathBuf> {
    let id = root.as_os_str().as_encoded_bytes().iter().fold(0x6c62272e07bb014262b821756295c58d_u128, |hash, byte| {
        (hash ^ u128::from(*byte)).wrapping_mul(0x0000000001000000000000000000013b)
    });
    Some(dirs::data_dir()?.join("olivin").join("snapshots").join(format!("{id:032x}")))
}

type Job = Box<dyn FnOnce() + Send>;

struct SnapshotWorker(Sender<Job>);
impl Global for SnapshotWorker {}

#[derive(Clone)]
struct Queue {
    send: Sender<Job>,
    folder: Arc<PathBuf>,
}

impl Queue {
    fn new(folder: PathBuf, cx: &App) -> Option<Self> {
        Some(Self { send: cx.try_global::<SnapshotWorker>()?.0.clone(), folder: Arc::new(folder) })
    }

    fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Snapshots) -> Result<T, VaultError> + Send + 'static,
    ) -> Receiver<Result<T, VaultError>> {
        let (send, receive) = bounded(1);
        let folder = self.folder.clone();
        let _ = self.send.try_send(Box::new(move || {
            let _ = send.try_send(work(&Snapshots::open(folder.as_ref())));
        }));
        receive
    }
}

pub(super) struct Recovery {
    queue: Option<Queue>,
    pub(super) view: Option<Entity<RecoveryView>>,
    #[cfg(test)]
    now: Option<u64>,
}

impl Recovery {
    pub(super) fn new(root: &Path, cx: &App) -> Self {
        let folder = if cfg!(test) { None } else { snapshot_folder(root) };
        Self {
            queue: folder.and_then(|folder| Queue::new(folder, cx)),
            view: None,
            #[cfg(test)]
            now: None,
        }
    }

    pub(super) fn before_bulk_edit<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Snapshots, u64) -> T + Send + 'static,
    ) -> Option<Receiver<Result<T, VaultError>>> {
        let now = self.now();
        Some(self.queue.as_ref()?.run(move |store| Ok(work(store, now))))
    }

    pub(super) fn protect_outside_version(&self, path: &VaultPath, text: &str, _cx: &App) -> Result<(), String> {
        let unavailable = "cannot keep the version on disk: file recovery is unavailable";
        let queue = self.queue.as_ref().ok_or(unavailable)?;
        // `take_forced` says `false` for "already kept" too; only a kind that cannot be kept is a failure.
        let keeps = Snapshots::keeps(path, text);
        let (path, text, now) = (path.clone(), text.to_owned(), self.now());
        let receive = queue.run(move |store| store.take_forced(&path, &text, now));
        // Close, move and quit depend on a synchronous save result. Wait only
        // for an outside version, in order with the other recovery jobs.
        #[cfg(not(test))]
        let result = receive.recv_blocking();
        #[cfg(test)]
        let result = _cx.background_executor().block(receive.recv());
        let taken = result
            .map_err(|_| unavailable.to_owned())?
            .map_err(|error| format!("cannot keep the version on disk in file recovery: {error}"))?;
        if taken || keeps {
            Ok(())
        } else {
            Err("cannot keep the version on disk: no recovery snapshot was taken".to_owned())
        }
    }

    /// Keeps a version that has no text form, such as a PDF, before it is changed.
    pub(super) fn keep_bytes(&self, path: &VaultPath, bytes: &[u8], _cx: &App) -> Result<(), String> {
        let unavailable = "cannot keep the version on disk: file recovery is unavailable";
        let queue = self.queue.as_ref().ok_or(unavailable)?;
        let (path, bytes, now) = (path.clone(), bytes.to_vec(), self.now());
        let receive = queue.run(move |store| store.take_bytes(&path, &bytes, now));
        #[cfg(not(test))]
        let result = receive.recv_blocking();
        #[cfg(test)]
        let result = _cx.background_executor().block(receive.recv());
        result
            .map_err(|_| unavailable.to_owned())?
            .map(|_| ())
            .map_err(|error| format!("cannot keep the version on disk in file recovery: {error}"))
    }

    fn now(&self) -> u64 {
        #[cfg(test)]
        if let Some(now) = self.now {
            return now;
        }
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
    }
}

impl Workspace {
    fn snapshot_job<T: Send + 'static>(
        &self,
        action: &'static str,
        success: Option<&'static str>,
        work: impl FnOnce(&Snapshots) -> Result<T, VaultError> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(queue) = &self.recovery.queue else { return };
        let receive = queue.run(work);
        cx.spawn(async move |this, cx| {
            let message = match receive.recv().await {
                Ok(Ok(_)) => success.map(str::to_owned),
                Ok(Err(error)) => Some(format!("File recovery: cannot {action}: {error}")),
                Err(_) => None,
            };
            if let Some(message) = message {
                let _ = this.update(cx, |this, cx| this.report(message, cx));
            }
        })
        .detach();
    }

    pub(super) fn take_snapshot(&self, path: VaultPath, text: String, cx: &mut Context<Self>) {
        let config = &self.session.config().recovery;
        if config.on {
            let (now, every) = (self.recovery.now(), u64::from(config.every_minutes) * 60);
            self.snapshot_job("take a snapshot", None, move |store| store.take(&path, &text, now, every), cx);
        }
    }

    pub(super) fn prune_snapshots(&self, cx: &mut Context<Self>) {
        let (now, keep) = (self.recovery.now(), u64::from(self.session.config().recovery.keep_days) * 86_400);
        self.snapshot_job("prune snapshots", None, move |store| store.prune(now, keep), cx);
    }

    pub(super) fn move_snapshots(&self, from: &VaultPath, to: &VaultPath, cx: &mut Context<Self>) {
        let (from, to) = (from.clone(), to.clone());
        self.snapshot_job("move snapshots", None, move |store| store.moved(&from, &to), cx);
    }

    pub(super) fn clear_snapshots(&mut self, cx: &mut Context<Self>) {
        if self.recovery.queue.is_none() {
            self.report("Snapshots cleared", cx);
        } else {
            self.snapshot_job("clear snapshots", Some("Snapshots cleared"), Snapshots::clear, cx);
        }
    }

    pub(super) fn open_recovery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.recovery.view.is_some() {
            return;
        }
        self.settings_view = None;
        self.switcher = None;
        self.palette = None;
        let active = self.active.and_then(|index| self.tabs.get(index)).and_then(Tab::path).cloned();
        let queue = self.recovery.queue.clone();
        let view = cx.new(|cx| RecoveryView::new(queue, active, self.code_family(), cx));
        cx.subscribe_in(&view, window, |this, view, event: &RecoveryEvent, window, cx| {
            if this.recovery.view.as_ref() != Some(view) {
                return;
            }
            match event {
                RecoveryEvent::Close => this.close_recovery(window, cx),
                RecoveryEvent::Error(message) => this.report(format!("File recovery: {message}"), cx),
                RecoveryEvent::Restore(path, text) => {
                    this.restore_snapshot(view, path.clone(), text.clone(), window, cx)
                }
                RecoveryEvent::RestoreBytes(path, bytes) => {
                    this.restore_snapshot_bytes(view, path.clone(), bytes.clone(), window, cx)
                }
            }
        })
        .detach();
        window.focus(&view.read(cx).field.read(cx).focus_handle(cx));
        self.recovery.view = Some(view);
        cx.notify();
    }

    pub(super) fn refresh_recovery_font(&self, family: Option<SharedString>, cx: &mut Context<Self>) {
        if let Some(view) = &self.recovery.view {
            view.update(cx, |view, cx| {
                view.code_font = family;
                cx.notify();
            });
        }
    }

    fn close_recovery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.recovery.view = None;
        self.focus_active(window, cx);
        cx.notify();
    }

    fn recovery_source(&self, path: &VaultPath, cx: &App) -> Result<Option<String>, String> {
        let vault = self.session.vault();
        // An existing destination must still be inside the vault.
        match path.to_fs(vault.root()).canonicalize() {
            Ok(real) if !real.starts_with(vault.root()) => return Err(format!("{path} is outside the vault")),
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.to_string()),
            _ => {}
        }
        if let Some(tab) = self.index_of(&Target::File(path.clone())).and_then(|index| self.tabs.get(index))
            // Clean bases may have comments and formatting that the view does not retain.
            && (!matches!(tab.kind, TabKind::Base(_)) || tab.save.dirty)
            && let Some(text) = tab.document(cx)
        {
            return text.map(Some);
        }
        match self.note_text(path, cx) {
            Ok(text) => Ok(Some(text)),
            Err(VaultError::Io(error)) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    fn restore_snapshot(
        &mut self,
        view: &Entity<RecoveryView>,
        path: VaultPath,
        text: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if path.kind() == FileKind::Other && !super::base_tab::is_base(&path) && !Snapshots::keeps(&path, &text) {
            return self.report(format!("Cannot restore {path}: not a note, whiteboard or base"), cx);
        }
        if view.read(cx).restoring || !self.check_passage_source(&path, cx) {
            return;
        }
        let Some(queue) = &self.recovery.queue else { return };
        let before = match self.recovery_source(&path, cx) {
            Ok(before) => before,
            Err(error) => return self.report(format!("Cannot restore {path}: {error}"), cx),
        };
        view.update(cx, |view, cx| view.set_restoring(true, cx));
        let now = self.recovery.now();
        let source = before.clone();
        let target = path.clone();
        let receive = queue.run(move |store| protect_source(store, &target, source.as_deref(), now));
        let view = view.downgrade();
        cx.spawn_in(window, async move |this, cx| {
            let result = receive.recv().await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(view) = view.upgrade().filter(|view| this.recovery.view.as_ref() == Some(view)) else {
                    return;
                };
                view.update(cx, |view, cx| view.set_restoring(false, cx));
                match result {
                    Ok(Ok(())) => this.apply_snapshot(&path, &text, before, window, cx),
                    Ok(Err(error)) => this.report(format!("Cannot protect {path} before restoring: {error}"), cx),
                    Err(_) => this.report(format!("Cannot protect {path} before restoring"), cx),
                }
            });
        })
        .detach();
    }

    fn apply_snapshot(
        &mut self,
        path: &VaultPath,
        text: &str,
        before: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.check_passage_source(path, cx) {
            return;
        }
        match self.recovery_source(path, cx) {
            Ok(current) if before == current => {}
            Ok(_) => return self.report(format!("Cannot restore {path}: it changed during recovery"), cx),
            Err(error) => return self.report(format!("Cannot restore {path}: {error}"), cx),
        }
        let index = self.index_of(&Target::File(path.clone()));
        let tab = index.and_then(|index| self.tabs.get(index));
        if let Some(Tab { kind: TabKind::Note(editor), .. }) = tab {
            let len = editor.read(cx).text().len();
            if before.as_deref() != Some(text)
                && !editor.update(cx, |editor, cx| editor.edit(&Edit { range: 0..len, text: text.to_owned() }, cx))
            {
                return self.report(format!("Cannot restore {path}: invalid edit"), cx);
            }
        } else {
            let canvas = if path.kind() == FileKind::Canvas {
                match CanvasDoc::from_json(text) {
                    Ok(canvas) => Some(canvas),
                    Err(error) => return self.report(format!("Cannot restore {path}: {error}"), cx),
                }
            } else {
                None
            };
            let saved = if before.is_none() {
                self.session
                    .vault()
                    .create_new(path, text)
                    .map_err(Into::into)
                    .and_then(|()| self.session.apply(&VaultEvent::Changed(path.clone())))
            } else {
                self.session.save_file(path, text)
            };
            let change = match saved {
                Ok(change) => change,
                Err(error) => return self.report(format!("Cannot restore {path}: {error}"), cx),
            };
            self.wrote_file(path, text, cx);
            if let Some((index, canvas)) = index.zip(canvas) {
                self.set_board_doc(index, canvas, cx);
                self.set_save_base(&Target::File(path.clone()), text);
                self.update_save_state(&Target::File(path.clone()), |save| save.saved(true));
            } else if let Some(index) = index.filter(|_| super::base_tab::is_base(path)) {
                self.reload(index, path, text, cx);
                self.update_save_state(&Target::File(path.clone()), |save| save.saved(true));
            }
            self.take_passage_edits(path, cx);
            self.changed(change, cx);
        }
        self.close_recovery(window, cx);
        self.open_path(path, window, cx);
    }

    fn restore_snapshot_bytes(
        &mut self,
        view: &Entity<RecoveryView>,
        path: VaultPath,
        bytes: Arc<Vec<u8>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if view.read(cx).restoring {
            return;
        }
        let current = match self.session.vault().read_bytes(&path) {
            Ok(current) => Some(current),
            Err(VaultError::Io(error)) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return self.report(format!("Cannot restore {path}: {error}"), cx),
        };
        if current.as_deref() == Some(bytes.as_slice()) {
            self.close_recovery(window, cx);
            return self.open_path(&path, window, cx);
        }
        if let Some(current) = &current
            && let Err(error) = self.recovery.keep_bytes(&path, current, cx)
        {
            return self.report(format!("Cannot protect {path} before restoring: {error}"), cx);
        }
        let change = match self
            .session
            .vault()
            .write_bytes(&path, &bytes)
            .map_err(Into::into)
            .and_then(|()| self.session.apply(&VaultEvent::Changed(path.clone())))
        {
            Ok(change) => change,
            Err(error) => return self.report(format!("Cannot restore {path}: {error}"), cx),
        };
        self.reload_file_tabs(&path, cx);
        self.changed(change, cx);
        self.close_recovery(window, cx);
        self.open_path(&path, window, cx);
    }
}

fn protect_source(store: &Snapshots, path: &VaultPath, text: Option<&str>, mut now: u64) -> Result<(), VaultError> {
    let Some(text) = text else { return Ok(()) };
    // take(…, 0) uses second precision and would replace a snapshot taken in the same second.
    for snapshot in store.of(path)?.iter().rev() {
        if snapshot.taken == now {
            now = now.checked_add(1).ok_or_else(|| io::Error::other("no free snapshot time"))?;
        }
    }
    store.take(path, text, now, 0).map(|_| ())
}

/// A kept version, as the recovery view shows it: the text of a note, or the bytes of a PDF.
enum Kept {
    Text(String),
    Bytes(Vec<u8>),
}

struct SnapshotRow {
    snapshot: Snapshot,
    date: SharedString,
    size: SharedString,
}

impl From<Snapshot> for SnapshotRow {
    fn from(snapshot: Snapshot) -> Self {
        let date = format(&moment_at(snapshot.taken), "YYYY-MM-DD HH:mm").into();
        let size = if snapshot.bytes < 1024 {
            format!("{} B", snapshot.bytes)
        } else {
            format!("{} KB", snapshot.bytes.div_ceil(1024))
        };
        Self { snapshot, date, size: size.into() }
    }
}

/// The difference between two versions of the chosen note, older one first.
struct Changes {
    older: SharedString,
    newer: SharedString,
    lines: Vec<DiffLine>,
    added: usize,
    removed: usize,
}

/// Comparing the chosen version with one other version of the same note.
struct Compare {
    /// The other version; `None` until there is one to compare with.
    other: Option<u64>,
    changes: Option<Rc<Changes>>,
}

enum RecoveryEvent {
    Close,
    Error(String),
    Restore(VaultPath, SharedString),
    RestoreBytes(VaultPath, Arc<Vec<u8>>),
}

pub(crate) struct RecoveryView {
    queue: Option<Queue>,
    field: Entity<Editor>,
    notes: Arc<Vec<VaultPath>>,
    visible: Rc<Vec<usize>>,
    selected: Option<VaultPath>,
    snapshots: Rc<Vec<SnapshotRow>>,
    taken: Option<u64>,
    text: Option<SharedString>,
    bytes: Option<Arc<Vec<u8>>>,
    code_font: Option<SharedString>,
    loading: bool,
    restoring: bool,
    compare: Option<Compare>,
    selection_job: usize,
    filter_job: usize,
    compare_job: usize,
    note_scroll: UniformListScrollHandle,
    snapshot_scroll: UniformListScrollHandle,
    text_scroll: ScrollHandle,
    diff_scroll: UniformListScrollHandle,
    _changed: Subscription,
}

impl EventEmitter<RecoveryEvent> for RecoveryView {}

impl RecoveryView {
    fn new(
        queue: Option<Queue>,
        active: Option<VaultPath>,
        code_font: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = cx.new(|cx| Editor::single_line(String::new(), "Filter notes…", cx));
        let changed = cx.subscribe(&field, |view: &mut Self, _, event: &EditorEvent, cx| {
            if matches!(event, EditorEvent::Changed) {
                view.filter(cx);
            }
        });
        if let Some(queue) = &queue {
            let receive = queue.run(move |store| {
                let notes = store.notes()?;
                let selected =
                    active.filter(|path| notes.binary_search(path).is_ok()).or_else(|| notes.first().cloned());
                Ok((notes, selected))
            });
            cx.spawn(async move |this, cx| {
                let Ok(result) = receive.recv().await else { return };
                let _ = this.update(cx, |this, cx| {
                    this.loading = false;
                    match result {
                        Ok((notes, selected)) => {
                            this.notes = Arc::new(notes);
                            if let Some(path) = selected {
                                this.select_note(path, cx);
                            }
                            this.filter(cx);
                        }
                        Err(error) => cx.emit(RecoveryEvent::Error(format!("cannot list notes: {error}"))),
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        Self {
            loading: queue.is_some(),
            queue,
            field,
            notes: Arc::default(),
            visible: Rc::default(),
            selected: None,
            snapshots: Rc::default(),
            taken: None,
            text: None,
            bytes: None,
            code_font,
            restoring: false,
            compare: None,
            selection_job: 0,
            filter_job: 0,
            compare_job: 0,
            note_scroll: UniformListScrollHandle::new(),
            snapshot_scroll: UniformListScrollHandle::new(),
            text_scroll: ScrollHandle::new(),
            diff_scroll: UniformListScrollHandle::new(),
            _changed: changed,
        }
    }

    fn filter(&mut self, cx: &mut Context<Self>) {
        let query = self.field.read(cx).text().trim().to_lowercase();
        let notes = self.notes.clone();
        self.filter_job += 1;
        let job = self.filter_job;
        let task = cx.background_spawn(async move {
            notes
                .iter()
                .enumerate()
                .filter_map(|(index, path)| {
                    (query.is_empty() || path.stem().to_lowercase().contains(&query)).then_some(index)
                })
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let visible = task.await;
            let _ = this.update(cx, |this, cx| {
                if job == this.filter_job {
                    let selected = this.selected.as_ref().and_then(|path| this.notes.binary_search(path).ok());
                    let index = selected.and_then(|selected| visible.binary_search(&selected).ok()).unwrap_or(0);
                    this.visible = Rc::new(visible);
                    this.note_scroll.scroll_to_item(index, ScrollStrategy::Center);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn select_note(&mut self, path: VaultPath, cx: &mut Context<Self>) {
        let Some(queue) = &self.queue else { return };
        if self.restoring || self.selected.as_ref() == Some(&path) {
            return;
        }
        self.selected = Some(path.clone());
        self.snapshots = Rc::default();
        self.snapshot_scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.taken = None;
        self.text = None;
        self.bytes = None;
        self.compare = None;
        self.compare_job += 1;
        self.selection_job += 1;
        let job = self.selection_job;
        let receive = queue.run(move |store| Ok(store.of(&path)?.into_iter().map(SnapshotRow::from).collect()));
        cx.spawn(async move |this, cx| {
            let Ok(result) = receive.recv().await else { return };
            let _ = this.update(cx, |this, cx| {
                if job != this.selection_job {
                    return;
                }
                match result {
                    Ok(rows) => {
                        this.snapshots = Rc::new(rows);
                        if let Some(row) = this.snapshots.first() {
                            this.select_snapshot(row.snapshot.clone(), cx);
                        }
                    }
                    Err(error) => cx.emit(RecoveryEvent::Error(format!("cannot list snapshots: {error}"))),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn select_snapshot(&mut self, snapshot: Snapshot, cx: &mut Context<Self>) {
        let Some(queue) = &self.queue else { return };
        if self.restoring || self.selected.as_ref() != Some(&snapshot.path) {
            return;
        }
        self.taken = Some(snapshot.taken);
        self.text = None;
        self.bytes = None;
        self.text_scroll.set_offset(point(px(0.), px(0.)));
        self.selection_job += 1;
        let job = self.selection_job;
        // A PDF has no text to show, so its version is kept and restored as bytes.
        let keep_bytes = super::file_view::is_pdf(&snapshot.path);
        let receive = queue.run(move |store| {
            if keep_bytes { Ok(Kept::Bytes(store.bytes(&snapshot)?)) } else { Ok(Kept::Text(store.text(&snapshot)?)) }
        });
        cx.spawn(async move |this, cx| {
            let Ok(result) = receive.recv().await else { return };
            let _ = this.update(cx, |this, cx| {
                if job != this.selection_job {
                    return;
                }
                match result {
                    Ok(Kept::Text(text)) => this.text = Some(text.into()),
                    Ok(Kept::Bytes(bytes)) => this.bytes = Some(Arc::new(bytes)),
                    Err(error) => cx.emit(RecoveryEvent::Error(format!("cannot read snapshot: {error}"))),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// A click on a version: the other side of a comparison, or the previewed version.
    fn pick_snapshot(&mut self, snapshot: Snapshot, cx: &mut Context<Self>) {
        if self.compare.is_some() {
            self.choose_other(snapshot.taken, cx);
        } else {
            self.select_snapshot(snapshot, cx);
        }
    }

    /// Starts comparing with the neighbour of the chosen version, or stops comparing.
    fn toggle_compare(&mut self, cx: &mut Context<Self>) {
        if self.restoring {
            return;
        }
        if self.compare.is_some() {
            self.compare = None;
            self.compare_job += 1;
            cx.notify();
            return;
        }
        if self.text.is_none() || self.snapshots.len() < 2 {
            return;
        }
        self.compare = Some(Compare { other: None, changes: None });
        let neighbour = self.taken.and_then(|chosen| {
            let index = self.snapshots.iter().position(|row| row.snapshot.taken == chosen)?;
            index
                .checked_add(1)
                .and_then(|next| self.snapshots.get(next))
                .or_else(|| index.checked_sub(1).and_then(|previous| self.snapshots.get(previous)))
                .map(|row| row.snapshot.taken)
        });
        match neighbour {
            Some(taken) => self.choose_other(taken, cx),
            None => cx.notify(),
        }
    }

    /// Compares the chosen version with `taken`, whichever of the two is older.
    fn choose_other(&mut self, taken: u64, cx: &mut Context<Self>) {
        if self.restoring || self.compare.is_none() || self.taken == Some(taken) {
            return;
        }
        if let Some(compare) = self.compare.as_mut() {
            compare.other = Some(taken);
            compare.changes = None;
        }
        self.diff_scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.load_compare(cx);
        cx.notify();
    }

    /// Reads both versions in the worker and diffs them, older to newer.
    fn load_compare(&mut self, cx: &mut Context<Self>) {
        let Some(queue) = &self.queue else { return };
        let Some(other) = self.compare.as_ref().and_then(|compare| compare.other) else { return };
        let Some(chosen) = self.taken else { return };
        let (older, newer) = (chosen.min(other), chosen.max(other));
        let Some(older_row) = self.snapshots.iter().find(|row| row.snapshot.taken == older) else { return };
        let Some(newer_row) = self.snapshots.iter().find(|row| row.snapshot.taken == newer) else { return };
        let (older_snapshot, newer_snapshot) = (older_row.snapshot.clone(), newer_row.snapshot.clone());
        let (older_date, newer_date) = (older_row.date.clone(), newer_row.date.clone());
        self.compare_job += 1;
        let job = self.compare_job;
        let receive = queue.run(move |store| -> Result<(String, String), VaultError> {
            let older_text = store.text(&older_snapshot)?;
            let newer_text = store.text(&newer_snapshot)?;
            Ok((older_text, newer_text))
        });
        cx.spawn(async move |this, cx| {
            let Ok(result) = receive.recv().await else { return };
            let result = match result {
                Ok((older, newer)) => Ok(cx
                    .background_executor()
                    .spawn(async move {
                        let lines = diff(&older, &newer, DIFF_CONTEXT);
                        let (added, removed) = change_counts(&lines);
                        (lines, added, removed)
                    })
                    .await),
                Err(error) => Err(error),
            };
            let _ = this.update(cx, |this, cx| {
                if job != this.compare_job {
                    return;
                }
                match result {
                    Ok((lines, added, removed)) => {
                        let changes = Changes { older: older_date, newer: newer_date, lines, added, removed };
                        this.compare = Some(Compare { other: Some(other), changes: Some(Rc::new(changes)) });
                    }
                    Err(error) => cx.emit(RecoveryEvent::Error(format!("cannot read a version to compare: {error}"))),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn set_restoring(&mut self, restoring: bool, cx: &mut Context<Self>) {
        self.restoring = restoring;
        cx.notify();
    }

    fn notes_list(&self, theme: &Theme, cx: &Context<Self>) -> impl IntoElement {
        let (notes, visible, selected) = (self.notes.clone(), self.visible.clone(), self.selected.clone());
        let (theme, view) = (theme.clone(), cx.weak_entity());
        uniform_list("recovery-notes", visible.len(), move |range: Range<usize>, _, _| {
            range
                .filter_map(|index| {
                    let path = notes.get(*visible.get(index)?)?.clone();
                    let view = view.clone();
                    let name = path.stem().to_owned();
                    let icon_name =
                        if path.kind() == FileKind::Canvas { IconName::CircuitBoard } else { IconName::File };
                    Some(
                        row(format!("recovery-note-{path}"), selected.as_ref() == Some(&path), &theme)
                            .child(icon(icon_name).size(px(14.)).text_color(theme.text_faint))
                            .child(div().truncate().child(name))
                            .on_click(move |_, _, cx| {
                                let _ = view.update(cx, |view, cx| view.select_note(path.clone(), cx));
                            }),
                    )
                })
                .collect()
        })
        .track_scroll(self.note_scroll.clone())
        .h_full()
    }

    fn snapshots_list(&self, theme: &Theme, cx: &Context<Self>) -> impl IntoElement {
        let (snapshots, taken) = (self.snapshots.clone(), self.taken);
        let other = self.compare.as_ref().and_then(|compare| compare.other);
        let (theme, view) = (theme.clone(), cx.weak_entity());
        uniform_list("recovery-snapshots", snapshots.len(), move |range: Range<usize>, _, _| {
            range
                .filter_map(|index| {
                    let row_data = snapshots.get(index)?;
                    let snapshot = row_data.snapshot.clone();
                    let view = view.clone();
                    Some(
                        row(format!("recovery-time-{}", snapshot.taken), taken == Some(snapshot.taken), &theme)
                            .when(other == Some(snapshot.taken), |row| row.bg(theme.control))
                            .child(row_data.date.clone())
                            .child(
                                div()
                                    .text_size(FONT_UI_SMALLER)
                                    .text_color(theme.text_faint)
                                    .child(row_data.size.clone()),
                            )
                            .on_click(move |_, _, cx| {
                                let _ = view.update(cx, |view, cx| view.pick_snapshot(snapshot.clone(), cx));
                            }),
                    )
                })
                .collect()
        })
        .track_scroll(self.snapshot_scroll.clone())
        .h_full()
    }

    fn preview(&self) -> Div {
        div()
            .relative()
            .flex_1()
            .min_w(px(0.))
            .overflow_hidden()
            .child(
                named(div(), "recovery-preview")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.text_scroll)
                    .p(px(16.))
                    .pr(px(40.))
                    .font_family(self.code_font.clone().unwrap_or_else(|| MONOSPACE.into()))
                    .children(self.text.clone()),
            )
            .child(olivin_ui::scrollbar("recovery-preview-bar", gpui::Axis::Vertical, &self.text_scroll))
    }

    fn diff_view(&self, theme: &Theme) -> Div {
        let changes = self.compare.as_ref().and_then(|compare| compare.changes.clone());
        let Some(changes) = changes else {
            return div().relative().flex().flex_col().flex_1().min_w(px(0.)).overflow_hidden().child(
                named(div(), "recovery-compare-hint")
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .text_color(theme.text_faint)
                    .child("Pick another version to compare"),
            );
        };
        let view = div().relative().flex().flex_col().flex_1().min_w(px(0.)).overflow_hidden().child(
            named(div(), "recovery-diff-header")
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .px(px(12.))
                .py(px(6.))
                .text_size(FONT_UI_SMALLER)
                .text_color(theme.text_muted)
                .child(div().text_color(theme.text_faint).child("older"))
                .child(changes.older.clone())
                .child(div().text_color(theme.text_faint).child("\u{2192}"))
                .child(div().text_color(theme.text_faint).child("newer"))
                .child(changes.newer.clone())
                .child(div().flex_1())
                .child(div().text_color(theme.success).child(format!("+{}", changes.added)))
                .child(div().text_color(theme.error).child(format!("\u{2212}{}", changes.removed))),
        );
        if changes.added == 0 && changes.removed == 0 {
            return view.child(
                named(div(), "recovery-versions-equal")
                    .flex_1()
                    .px(px(12.))
                    .py(px(8.))
                    .text_color(theme.text_faint)
                    .child("These versions are the same"),
            );
        }
        view.child(
            named(div(), "recovery-diff-view")
                .relative()
                .flex_1()
                .overflow_hidden()
                .font_family(self.code_font.clone().unwrap_or_else(|| MONOSPACE.into()))
                .text_size(px(12.))
                .child(self.diff_list(theme))
                .child(olivin_ui::scrollbar("recovery-diff-bar", gpui::Axis::Vertical, &self.diff_scroll)),
        )
    }

    fn diff_list(&self, theme: &Theme) -> impl IntoElement {
        let changes = self.compare.as_ref().and_then(|compare| compare.changes.clone());
        let count = changes.as_ref().map_or(0, |changes| changes.lines.len());
        let (theme, scroll) = (theme.clone(), self.diff_scroll.clone());
        uniform_list("recovery-diff", count, move |range: Range<usize>, _, _| {
            range
                .filter_map(|index| {
                    let changes = changes.clone()?;
                    let line = changes.lines.get(index)?;
                    let row = div().h(px(18.)).px(px(8.)).whitespace_nowrap().overflow_hidden();
                    Some(match line {
                        DiffLine::Same(text) => row.child(format!("  {text}")),
                        DiffLine::Added(text) => row.bg(theme.hue(Hue::Green).opacity(0.13)).child(format!("+ {text}")),
                        DiffLine::Removed(text) => {
                            row.bg(theme.hue(Hue::Red).opacity(0.13)).child(format!("\u{2212} {text}"))
                        }
                        DiffLine::Gap(lines) => {
                            row.text_color(theme.text_faint).child(format!("\u{2026} {lines} lines"))
                        }
                    })
                })
                .collect()
        })
        .track_scroll(scroll)
        .h_full()
    }
}

fn change_counts(lines: &[DiffLine]) -> (usize, usize) {
    lines.iter().fold((0, 0), |(added, removed), line| match line {
        DiffLine::Added(_) => (added + 1, removed),
        DiffLine::Removed(_) => (added, removed + 1),
        _ => (added, removed),
    })
}

fn row(id: String, selected: bool, theme: &Theme) -> Stateful<Div> {
    named(div(), id)
        .flex()
        .items_center()
        .h(px(28.))
        .gap_2()
        .px(px(8.))
        .cursor_pointer()
        .whitespace_nowrap()
        .when(selected, |row| row.bg(theme.surface_hover))
        .hover(|row| row.bg(theme.surface_hover))
}

fn button(id: &str, label: &'static str, enabled: bool, theme: &Theme) -> Stateful<Div> {
    named(div(), id)
        .px(px(10.))
        .py(px(4.))
        .rounded(RADIUS_S)
        .bg(theme.control)
        .whitespace_nowrap()
        .when(enabled, |button| button.cursor_pointer().hover(|style| style.bg(theme.control_hover)))
        .text_color(if enabled { theme.text } else { theme.text_faint })
        .child(label)
}

impl Render for RecoveryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let viewport = window.viewport_size();
        let width = f32::from(viewport.width - px(2. * MARGIN)).clamp(0., WIDTH);
        let height = f32::from(viewport.height - px(2. * MARGIN)).clamp(0., HEIGHT);
        let field_focused = self.field.read(cx).focus_handle(cx).is_focused(window);
        let has_text = self.text.is_some();
        let has_bytes = self.bytes.is_some();
        let ready = (has_text || has_bytes) && !self.restoring;
        let comparing = self.compare.is_some();
        let can_compare = !self.restoring && (comparing || (has_text && self.snapshots.len() > 1));
        let close = |_: &mut Self, _: &_, _: &mut Window, cx: &mut Context<Self>| cx.emit(RecoveryEvent::Close);
        let mut panel = named(div(), "file-recovery")
            .key_context(CONTEXT)
            .on_action(cx.listener(|_, _: &CloseRecovery, _, cx| cx.emit(RecoveryEvent::Close)))
            .occlude()
            .relative()
            .flex()
            .w(px(width))
            .h(px(height))
            .bg(theme.surface)
            .text_color(theme.text)
            .text_size(FONT_UI_SMALL)
            .border_1()
            .border_color(theme.border)
            .rounded(RADIUS_M)
            .overflow_hidden()
            .shadow(vec![BoxShadow {
                color: theme.shadow,
                offset: point(px(0.), px(8.)),
                blur_radius: px(24.),
                spread_radius: px(0.),
            }]);
        if self.notes.is_empty() && !self.loading {
            panel = panel.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(named(div(), "recovery-empty").text_color(theme.text_faint).child("No snapshots yet")),
            );
        }
        panel = panel
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(px(240_f32.min(width * 0.4)))
                    .border_r_1()
                    .border_color(theme.border)
                    .child(
                        div().p(px(8.)).child(
                            named(div(), "recovery-filter")
                                .flex()
                                .items_center()
                                .h(px(30.))
                                .px(px(8.))
                                .rounded(RADIUS_S)
                                .bg(theme.background)
                                .border_1()
                                .border_color(if field_focused { theme.accent } else { theme.border })
                                .child(self.field.clone()),
                        ),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .overflow_hidden()
                            .child(self.notes_list(&theme, cx))
                            .child(olivin_ui::scrollbar("recovery-notes-bar", gpui::Axis::Vertical, &self.note_scroll)),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(200_f32.min(width / 3.)))
                    .border_r_1()
                    .border_color(theme.border)
                    .relative()
                    .child(self.snapshots_list(&theme, cx))
                    .child(olivin_ui::scrollbar("recovery-snapshots-bar", gpui::Axis::Vertical, &self.snapshot_scroll)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .child(if self.compare.is_some() { self.diff_view(&theme) } else { self.preview() })
                    .child(
                        div()
                            .h(px(44.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_end()
                            .px(px(12.))
                            .gap_2()
                            .border_t_1()
                            .border_color(theme.border)
                            .child(
                                button(
                                    "recovery-compare",
                                    if comparing { "Stop comparing" } else { "Compare" },
                                    can_compare,
                                    &theme,
                                )
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_compare(cx))),
                            )
                            .child(button("recovery-copy", "Copy", has_text, &theme).on_click(cx.listener(
                                |this, _, _, cx| {
                                    if let Some(text) = &this.text {
                                        cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
                                    }
                                },
                            )))
                            .child(button("recovery-restore", "Restore", ready, &theme).on_click(cx.listener(
                                |this, _, _, cx| {
                                    if this.restoring {
                                        return;
                                    }
                                    let Some(path) = this.selected.clone() else { return };
                                    if let Some(text) = this.text.clone() {
                                        cx.emit(RecoveryEvent::Restore(path, text));
                                    } else if let Some(bytes) = this.bytes.clone() {
                                        cx.emit(RecoveryEvent::RestoreBytes(path, bytes));
                                    }
                                },
                            ))),
                    ),
            )
            .child(
                icon_button("recovery-close", IconName::Close, cx)
                    .debug_selector(|| "recovery-close".to_owned())
                    .absolute()
                    .top(px(12.))
                    .right(px(12.))
                    .on_click(cx.listener(close)),
            );
        deferred(
            div()
                .absolute()
                .inset_0()
                .child(
                    named(div(), "recovery-scrim")
                        .absolute()
                        .inset_0()
                        .bg(theme.scrim)
                        .occlude()
                        .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.emit(RecoveryEvent::Close))),
                )
                .child(div().absolute().inset_0().flex().items_center().justify_center().child(panel)),
        )
    }
}

#[cfg(test)]
impl Workspace {
    pub(crate) fn set_snapshot_folder(&mut self, folder: PathBuf, now: u64, cx: &mut Context<Self>) {
        self.recovery.queue = Queue::new(folder, cx);
        self.set_snapshot_time(now);
        self.prune_snapshots(cx);
    }

    pub(crate) fn set_snapshot_time(&mut self, now: u64) {
        self.recovery.now = Some(now);
    }

    pub(crate) fn recovery_for_test(&self) -> Option<&Entity<RecoveryView>> {
        self.recovery.view.as_ref()
    }
}

#[cfg(test)]
impl RecoveryView {
    pub(crate) fn notes_for_test(&self) -> Vec<VaultPath> {
        self.visible.iter().filter_map(|index| self.notes.get(*index).cloned()).collect()
    }

    pub(crate) fn snapshots_for_test(&self) -> Vec<(u64, SharedString, SharedString)> {
        self.snapshots.iter().map(|row| (row.snapshot.taken, row.date.clone(), row.size.clone())).collect()
    }

    pub(crate) fn selection_for_test(&self) -> (Option<&VaultPath>, Option<&str>) {
        (self.selected.as_ref(), self.text.as_ref().map(AsRef::as_ref))
    }

    pub(crate) fn bytes_for_test(&self) -> Option<&[u8]> {
        self.bytes.as_deref().map(Vec::as_slice)
    }

    pub(crate) fn text_for_test(&self) -> Option<String> {
        self.text.as_ref().map(ToString::to_string)
    }

    pub(crate) fn preview_offset_for_test(&self) -> gpui::Pixels {
        self.text_scroll.offset().y
    }

    pub(crate) fn comparing_for_test(&self) -> bool {
        self.compare.is_some()
    }

    pub(crate) fn compare_other_for_test(&self) -> Option<u64> {
        self.compare.as_ref().and_then(|compare| compare.other)
    }

    pub(crate) fn compare_for_test(&self) -> Option<(SharedString, SharedString, Vec<String>)> {
        let changes = self.compare.as_ref()?.changes.as_ref()?;
        let lines = changes
            .lines
            .iter()
            .map(|line| match line {
                DiffLine::Same(text) => format!("  {text}"),
                DiffLine::Added(text) => format!("+ {text}"),
                DiffLine::Removed(text) => format!("\u{2212} {text}"),
                DiffLine::Gap(count) => format!("\u{2026} {count} lines"),
            })
            .collect();
        Some((changes.older.clone(), changes.newer.clone(), lines))
    }

    pub(crate) fn diff_counts_for_test(&self) -> Option<(usize, usize)> {
        self.compare.as_ref()?.changes.as_ref().map(|changes| (changes.added, changes.removed))
    }

    pub(crate) fn diff_offset_for_test(&self) -> gpui::Pixels {
        self.diff_scroll.0.borrow().base_handle.offset().y
    }

    pub(crate) fn diff_is_scrollable_for_test(&self) -> bool {
        self.diff_scroll.is_scrollable()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_tests::{Fixture, click, disk, opening, path, repaint, start, workspace};

    #[test]
    fn the_snapshot_location_keeps_the_same_vault_id_across_launches() {
        let expected =
            dirs::data_dir().map(|dir| dir.join("olivin").join("snapshots").join("e027b3896c83d94f70816f62377334a7"));
        assert_eq!(snapshot_folder(Path::new("vault")), expected);
    }

    #[gpui::test]
    fn restore_rechecks_the_destination_after_protecting_it(cx: &mut gpui::TestAppContext) {
        let fixture = Fixture::new(&[("a.md", "updated"), ("other.xyz", "other")]);
        let (root, cx) = start(cx, &fixture, opening(&fixture));
        let ws = workspace(cx, &root);
        ws.update_in(cx, |ws, window, cx| {
            ws.clear_snapshots(cx);
            assert_eq!(ws.status.as_deref(), Some("Snapshots cleared"));
            ws.open_recovery(window, cx);
            let view = ws.recovery.view.clone().unwrap();
            ws.open_recovery(window, cx);
            assert_eq!(ws.recovery.view.as_ref(), Some(&view));
            ws.refresh_recovery_font(Some("Test font".into()), cx);
            assert_eq!(view.read(cx).code_font.as_ref().map(|font| font.as_ref()), Some("Test font"));
            ws.restore_snapshot(&view, path("other.xyz"), "old".into(), window, cx);
            assert_eq!(ws.status.as_deref(), Some("Cannot restore other.xyz: not a note, whiteboard or base"));
            ws.apply_snapshot(&path("a.md"), "old", Some("previous".into()), window, cx);
            assert_eq!(ws.status.as_deref(), Some("Cannot restore a.md: it changed during recovery"));
            assert!(ws.recovery.view.is_some());
        });
        assert_eq!(disk(&fixture, "a.md"), "updated");
        assert_eq!(disk(&fixture, "other.xyz"), "other");
    }

    #[gpui::test]
    fn a_pdf_snapshot_shows_its_date_and_size_and_restores_its_bytes(cx: &mut gpui::TestAppContext) {
        let fixture = Fixture::new(&[("a.md", "note")]);
        let pdf = fixture.root.join("book.pdf");
        std::fs::write(&pdf, b"%PDF-1.4 changed").unwrap();
        let (root, cx) = start(cx, &fixture, opening(&fixture));
        let ws = workspace(cx, &root);
        let old = b"%PDF-1.4 old".to_vec();
        ws.update_in(cx, |ws, window, cx| {
            ws.set_snapshot_folder(fixture.dir.path().join("copies"), 42, cx);
            ws.recovery.keep_bytes(&path("book.pdf"), &old, cx).expect("a PDF version is kept");
            ws.open_recovery(window, cx);
        });
        repaint(cx);
        let view = cx.read(|app| ws.read(app).recovery.view.clone()).expect("the recovery view is open");
        let shown = cx.read(|app| view.read(app).snapshots_for_test());
        assert_eq!(shown.len(), 1, "the snapshot of the PDF is listed");
        assert_eq!(shown.first().map(|(taken, _, _)| *taken), Some(42));
        assert_eq!(
            shown.first().map(|(_, date, _)| date.to_string()),
            Some(format(&moment_at(42), "YYYY-MM-DD HH:mm"))
        );
        assert_eq!(shown.first().map(|(_, _, size)| size.to_string()), Some("12 B".to_owned()));
        assert_eq!(cx.read(|app| view.read(app).bytes_for_test().map(<[u8]>::len)), Some(12));
        assert_eq!(cx.read(|app| view.read(app).text_for_test()), None, "a PDF has no text to preview");

        click(cx, "recovery-restore");
        assert_eq!(std::fs::read(&pdf).unwrap(), old, "the bytes of the snapshot are back in the file");
        assert!(!view.read_with(cx, |view, _| view.restoring));
        assert!(cx.read(|app| ws.read(app).recovery.view.is_none()), "restoring closes the dialog");
        // The version that was on disk is kept, so the restore itself can be undone.
        let snapshots = Snapshots::open(fixture.dir.path().join("copies"));
        let kept: Vec<_> = snapshots.of(&path("book.pdf")).expect("the kept versions");
        assert_eq!(kept.len(), 2, "the restored-over version is kept too");
        assert_eq!(snapshots.bytes(&kept[0]).expect("the newer version"), b"%PDF-1.4 changed");
    }

    #[gpui::test]
    fn unreadable_recovery_source_prevents_restore(cx: &mut gpui::TestAppContext) {
        let fixture = Fixture::new(&[("note.md", "original")]);
        let (root, cx) = start(cx, &fixture, opening(&fixture));
        let ws = workspace(cx, &root);
        std::fs::write(fixture.root.join("note.md"), [0xff]).unwrap();
        ws.update_in(cx, |ws, window, cx| {
            ws.set_snapshot_folder(fixture.dir.path().join("copies"), 42, cx);
            ws.open_recovery(window, cx);
            let view = ws.recovery.view.clone().unwrap();
            ws.restore_snapshot(&view, path("note.md"), "old".into(), window, cx);
            assert!(ws.status.take().unwrap().starts_with("Cannot restore note.md:"));
            ws.apply_snapshot(&path("note.md"), "old", None, window, cx);
            assert!(ws.status.as_deref().unwrap().starts_with("Cannot restore note.md:"));
            assert!(!view.read(cx).restoring);
        });
        assert_eq!(std::fs::read(fixture.root.join("note.md")).unwrap(), [0xff]);
    }
}
