//! Rename an indexed property without reserializing the note.

use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{Context, Entity, EventEmitter, IntoElement, Render, Window, prelude::*};
use olivin_core::{Edit, FileKind, VaultPath};
use olivin_markdown::{properties, rename_property};
use olivin_vault::{Snapshots, Vault, VaultEvent};

use crate::modal::{Modal, ModalChrome};
use crate::switcher::{DismissSwitcher, OpenMarked};

use super::{TabKind, Target, Workspace};

const RENAMING: &str = "Renaming property…";
const BUSY: &str = "A property rename is already in progress";

type Written = Arc<Mutex<HashSet<VaultPath>>>;

#[derive(Default)]
pub(super) struct PropertyRename {
    pub(super) dialog: Option<Entity<RenameDialog>>,
    written: Option<Written>,
    previous_status: Option<String>,
    #[cfg(test)]
    tests: TestHooks,
}

pub(super) struct RenameDialog {
    modal: Modal<()>,
    from: String,
    notes: u32,
}

enum DialogEvent {
    Input,
    Submit,
    Dismiss,
}

impl EventEmitter<DialogEvent> for RenameDialog {}

impl Render for RenameDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.modal
            .render_with(
                ModalChrome {
                    name: "property-rename",
                    footer: vec![format!("↵ to rename in {} notes", self.notes)],
                    question: None,
                },
                |_| DialogEvent::Submit,
                |line, _, _| line,
                window,
                cx,
            )
            .on_action(cx.listener(|_, _: &OpenMarked, _, cx| cx.emit(DialogEvent::Submit)))
            .on_action(cx.listener(|_, _: &DismissSwitcher, _, cx| cx.emit(DialogEvent::Dismiss)))
    }
}

struct Work {
    root: PathBuf,
    paths: Vec<VaultPath>,
    open: HashSet<VaultPath>,
    from: String,
    to: String,
    written: Written,
    #[cfg(test)]
    tests: TestHooks,
}

enum Job {
    WithRecovery(async_channel::Receiver<Result<Intake, olivin_vault::VaultError>>),
    Plain(gpui::Task<Intake>),
}

struct OpenEdit {
    path: VaultPath,
    text: String,
    edit: Edit,
}

enum Renamed {
    /// The file on disk was written: the text it now holds.
    Disk(String),
    Open(OpenEdit),
    Unchanged,
}

struct Intake {
    from: String,
    to: String,
    disk: VecDeque<(VaultPath, String)>,
    open: VecDeque<OpenEdit>,
    changed: usize,
    skipped: usize,
    failed: bool,
    batch: usize,
    background: Duration,
}

fn key_edit(text: &str, from: &str, to: &str, folded_to: &str) -> Option<Edit> {
    let props = properties(text);
    let mut sources = props.iter().filter(|prop| prop.key.to_lowercase() == from);
    let old = sources.next()?;
    if old.key == to
        || sources.next().is_some()
        || props.iter().any(|prop| prop.key != old.key && prop.key.to_lowercase() == folded_to)
    {
        return None;
    }
    let edit = rename_property(text, &old.key, to)?;
    (text.get(edit.range.clone())? != edit.text).then_some(edit)
}

impl Work {
    fn read(&self, vault: &Vault, path: &VaultPath) -> Option<String> {
        #[cfg(test)]
        self.tests.reads.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let file = path.to_fs(vault.root());
        if file.canonicalize().ok()? != file || !file.is_file() {
            return None;
        }
        vault.read(path).ok()
    }

    fn write(&self, vault: &Vault, path: &VaultPath, text: &str) -> bool {
        #[cfg(test)]
        if let Some(write) = self.tests.write {
            return write(vault, path, text);
        }
        vault.write(path, text).is_ok()
    }

    fn rename(
        &self,
        vault: &Vault,
        path: &VaultPath,
        from: &str,
        to: &str,
        snapshot: Option<(&Snapshots, u64)>,
    ) -> Option<Renamed> {
        if path.kind() != FileKind::Note {
            return None;
        }
        let mut text = self.read(vault, path)?;
        for _ in 0..2 {
            let Some(edit) = key_edit(&text, from, &self.to, to) else { return Some(Renamed::Unchanged) };
            if let Some((store, now)) = snapshot {
                store.take_forced(path, &text, now).ok()?;
            }
            if self.open.contains(path) {
                return Some(Renamed::Open(OpenEdit { path: path.clone(), text, edit }));
            }
            let current = self.read(vault, path)?;
            if current == text {
                let renamed = edit.apply(&text)?;
                if self.write(vault, path, &renamed) {
                    if let Ok(mut written) = self.written.lock() {
                        written.insert(path.clone());
                    }
                    return Some(Renamed::Disk(renamed));
                }
                return None;
            }
            text = current;
        }
        None
    }

    fn run(self, snapshot: Option<(&Snapshots, u64)>) -> Intake {
        let start = Instant::now();
        let (from, to) = (self.from.to_lowercase(), self.to.to_lowercase());
        let mut disk = VecDeque::new();
        let mut open = VecDeque::new();
        let mut failed = false;
        let vault = Vault::open(&self.root).ok();
        for path in &self.paths {
            match vault.as_ref().and_then(|vault| self.rename(vault, path, &from, &to, snapshot)) {
                Some(Renamed::Open(edit)) => open.push_back(edit),
                Some(Renamed::Disk(text)) => disk.push_back((path.clone(), text)),
                Some(Renamed::Unchanged) => {}
                None => failed = true,
            }
        }
        let skipped = self.paths.len() - disk.len() - open.len();
        Intake {
            from: self.from,
            to: self.to,
            disk,
            open,
            changed: 0,
            skipped,
            failed,
            batch: 8,
            background: start.elapsed(),
        }
    }
}

impl Workspace {
    pub(super) fn rename_property_dialog(
        &mut self,
        key: &str,
        notes: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.property_rename.written.is_some() {
            return self.report(BUSY, cx);
        }
        self.dismiss_modal(window, cx);
        let dialog = cx.new(|cx| {
            let modal = Modal::with_text(key.to_owned(), "Property name", |_| DialogEvent::Input, cx);
            modal.select_all(cx);
            RenameDialog { modal, from: key.to_owned(), notes }
        });
        cx.subscribe_in(&dialog, window, |this, dialog, event, window, cx| match event {
            DialogEvent::Input => {}
            DialogEvent::Dismiss => this.dismiss_modal(window, cx),
            DialogEvent::Submit => {
                let dialog = dialog.read(cx);
                this.start_property_rename(dialog.from.clone(), dialog.modal.query(cx), window, cx);
            }
        })
        .detach();
        window.focus(&dialog.read(cx).modal.focus_handle(cx));
        self.property_rename.dialog = Some(dialog);
        cx.notify();
    }

    fn start_property_rename(&mut self, from: String, to: String, window: &mut Window, cx: &mut Context<Self>) {
        let to = to.trim().to_owned();
        if to.is_empty() || to == from {
            return;
        }
        if self.property_rename.written.is_some() {
            return self.report(BUSY, cx);
        }
        if !self.save_before_leaving(cx) || self.tabs.iter().any(|tab| tab.save.dirty) {
            return;
        }
        if from.to_lowercase() != to.to_lowercase() {
            self.dismiss_modal(window, cx);
        }
        let written = Written::default();
        let work = Work {
            root: self.session.vault().root().to_owned(),
            paths: self.session.search_index().with_property(&from),
            open: self
                .tabs
                .iter()
                .filter(|tab| matches!(tab.kind, TabKind::Note(_)))
                .filter_map(|tab| tab.path().cloned())
                .collect(),
            from,
            to,
            written: written.clone(),
            #[cfg(test)]
            tests: self.property_rename.tests.clone(),
        };
        self.property_rename.written = Some(written);
        self.property_rename.previous_status = self.status.take();
        self.report(RENAMING, cx);
        #[cfg(test)]
        let hold = self.property_rename.tests.hold.take();
        let this = cx.weak_entity();
        window
            .spawn(cx, async move |cx| {
                #[cfg(test)]
                if let Some(hold) = hold {
                    let _ = hold.recv().await;
                }
                // Queue with ordinary snapshots so they cannot race a forced copy.
                let job = cx
                    .update(|_, cx| {
                        this.update(cx, |this, cx| {
                            if this.session.config().recovery.on {
                                this.recovery
                                    .before_bulk_edit(move |store, now| work.run(Some((store, now))))
                                    .map(Job::WithRecovery)
                            } else {
                                Some(Job::Plain(cx.background_spawn(async move { work.run(None) })))
                            }
                        })
                        .ok()
                        .flatten()
                    })
                    .ok()
                    .flatten();
                let result = match job {
                    Some(Job::WithRecovery(job)) => job.recv().await.ok().and_then(Result::ok),
                    Some(Job::Plain(job)) => Some(job.await),
                    None => None,
                };
                cx.update(|window, cx| {
                    this.update(cx, |this, cx| {
                        if let Some(result) = result {
                            this.take_property_rename(result, window, cx);
                        } else {
                            this.property_rename.written = None;
                            this.property_rename.previous_status = None;
                            this.report("Cannot rename property: file recovery is unavailable", cx);
                        }
                    })
                })
                .ok();
            })
            .detach();
    }

    pub(super) fn apply_watched_events(&mut self, mut events: Vec<VaultEvent>, cx: &mut Context<Self>) {
        if let Some(written) = &self.property_rename.written
            && let Ok(written) = written.lock()
        {
            events.retain(|event| !matches!(event, VaultEvent::Changed(path) if written.contains(path)));
        }
        if !events.is_empty() {
            self.apply_events(events, cx);
        }
    }

    fn take_property_rename(&mut self, mut result: Intake, window: &mut Window, cx: &mut Context<Self>) {
        let start = Instant::now();
        let take = result.batch.min(result.disk.len());
        if take > 0 {
            let batch: Vec<_> = result.disk.drain(..take).collect();
            if let Some(written) = &self.property_rename.written
                && let Ok(mut written) = written.lock()
            {
                for (path, _) in &batch {
                    written.remove(path);
                }
            }
            // Olivine wrote these itself: every open conversation is told before the text goes.
            for (path, text) in &batch {
                self.wrote_file(path, text, cx);
            }
            self.apply_events(batch.into_iter().map(|(path, _)| VaultEvent::Changed(path)).collect(), cx);
            result.changed += take;
        } else if let Some(open) = result.open.pop_front() {
            if self.edit_open_property(&open, cx) {
                let this = cx.weak_entity();
                // The editor's Changed event must mark the tab dirty before its normal save.
                window.defer(cx, move |window, cx| {
                    this.update(cx, |this, cx| {
                        let saved = this.index_of(&Target::File(open.path)).is_some_and(|index| {
                            this.save(index, cx);
                            this.tabs.get(index).is_some_and(|tab| !tab.save.dirty)
                        });
                        if saved {
                            result.changed += 1;
                        } else {
                            result.skipped += 1;
                            result.failed = true;
                        }
                        this.next_property_rename_frame(result, start, window, cx);
                    })
                    .ok();
                });
                return;
            }
            result.skipped += 1;
            result.failed = true;
        }
        let elapsed = start.elapsed().as_micros().max(1);
        result.batch = usize::try_from((take as u128 * 4_000) / elapsed).unwrap_or(1).clamp(1, 32);
        self.next_property_rename_frame(result, start, window, cx);
    }

    fn edit_open_property(&mut self, open: &OpenEdit, cx: &mut Context<Self>) -> bool {
        let Some(view) = self.open_editor(&open.path) else { return false };
        let vault = self.session.vault();
        if view.read(cx).text() != open.text || !vault.read(&open.path).is_ok_and(|text| text == open.text) {
            return false;
        }
        view.update(cx, |view, cx| view.edit(&open.edit, cx))
    }

    fn next_property_rename_frame(
        &mut self,
        result: Intake,
        start: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(test)]
        {
            let tests = &mut self.property_rename.tests;
            tests.longest = tests.longest.max(start.elapsed());
        }
        let _ = start;
        if !result.disk.is_empty() || !result.open.is_empty() {
            let this = cx.weak_entity();
            // The test platform does not drive the display link.
            if cfg!(test) {
                window
                    .spawn(cx, async move |cx| {
                        cx.background_executor().timer(Duration::from_millis(16)).await;
                        cx.update(|window, cx| {
                            this.update(cx, |this, cx| this.take_property_rename(result, window, cx))
                        })
                        .ok();
                    })
                    .detach();
            } else {
                window.on_next_frame(move |window, cx| {
                    this.update(cx, |this, cx| this.take_property_rename(result, window, cx)).ok();
                });
            }
            return;
        }
        self.property_rename.written = None;
        #[cfg(test)]
        {
            self.property_rename.tests.background = result.background;
        }
        if std::env::var_os("OLIVIN_PERF").is_some() {
            eprintln!("olivin perf: property rename in {:?}", result.background);
        }
        let previous = self.property_rename.previous_status.take();
        if result.from.to_lowercase() == result.to.to_lowercase() {
            if result.changed == 0 && !result.failed {
                if matches!(self.status.as_deref(), Some(RENAMING | BUSY)) {
                    self.status = previous;
                    cx.notify();
                }
                return;
            }
            if result.changed > 0 && self.property_rename.dialog.is_some() {
                self.dismiss_modal(window, cx);
            }
        }
        let mut message = format!("Renamed \"{}\" to \"{}\" in {} notes", result.from, result.to, result.changed);
        if result.skipped > 0 {
            message.push_str(&format!("; {} notes left as they are", result.skipped));
        }
        self.report(message, cx);
    }
}

#[cfg(test)]
type TestWrite = fn(&Vault, &VaultPath, &str) -> bool;

#[cfg(test)]
#[derive(Clone, Default)]
struct TestHooks {
    hold: Option<async_channel::Receiver<()>>,
    write: Option<TestWrite>,
    reads: Arc<std::sync::atomic::AtomicUsize>,
    background: Duration,
    longest: Duration,
}

#[cfg(test)]
impl Workspace {
    pub(crate) fn property_rename_open_for_test(&self) -> bool {
        self.property_rename.dialog.is_some()
    }

    pub(crate) fn property_rename_running_for_test(&self) -> bool {
        self.property_rename.written.is_some()
    }

    pub(crate) fn property_rename_hold_for_test(&mut self) -> async_channel::Sender<()> {
        let (send, receive) = async_channel::bounded(1);
        self.property_rename.tests.hold = Some(receive);
        send
    }

    pub(crate) fn property_rename_write_for_test(&mut self, write: fn(&Vault, &VaultPath, &str) -> bool) {
        self.property_rename.tests.write = Some(write);
    }

    pub(crate) fn property_rename_reads_for_test(&self) -> usize {
        self.property_rename.tests.reads.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) fn property_rename_timing_for_test(&self) -> (Duration, Duration) {
        (self.property_rename.tests.background, self.property_rename.tests.longest)
    }
}
