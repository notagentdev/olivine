//! Rename a property, or one of its values, in every note; change the kind of
//! a property; and take any of those back in one step.
//!
//! A note open in a tab is changed through its editor, so the whole change is
//! one step of its own undo. Every other note is read, changed and written
//! again one at a time off the main thread, with a new read just before the
//! write, so a note that changed on disk in between is left alone.
//!
//! Contract: `docs/contracts.md`, "olivin (the app): a property renamed in
//! every note".

use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{Context, Entity, EventEmitter, IntoElement, Render, Window, prelude::*};
use olivin_core::{Edit, FileKind, VaultPath};
use olivin_index::SearchIndex;
use olivin_markdown::{PropertyValue, properties, rename_property, set_property};
use olivin_vault::{Snapshots, Vault, VaultEvent};

use crate::modal::{Modal, ModalChrome};
use crate::switcher::{DismissSwitcher, OpenMarked};
use crate::workspace::property_kind::{Kind, convert, holds};

use super::{TabKind, Target, Workspace};

const RENAMING: &str = "Renaming property…";
const RENAMING_VALUE: &str = "Renaming a property value…";
const CHANGING: &str = "Changing a property kind…";
const UNDOING: &str = "Undoing the last property change…";
const BUSY: &str = "A property change is already in progress";
/// The most text an undo step keeps, in bytes.
const UNDO_LIMIT: usize = 8 << 20;

type Written = Arc<Mutex<HashSet<VaultPath>>>;

#[derive(Default)]
pub(super) struct PropertyRename {
    pub(super) dialog: Option<Entity<RenameDialog>>,
    written: Option<Written>,
    previous_status: Option<String>,
    /// What the last change wrote, note by note, for the one-step undo.
    undo: Option<Vec<UndoEntry>>,
    #[cfg(test)]
    tests: TestHooks,
}

pub(super) struct RenameDialog {
    modal: Modal<()>,
    /// What the dialog renames.
    renaming: Renaming,
}

#[derive(Clone)]
enum Renaming {
    /// A key, in the notes the index lists for it.
    Key { key: String, notes: u32 },
    /// One value of a key.
    Value { key: String, from: String },
}

enum DialogEvent {
    Input,
    Submit,
    Dismiss,
}

impl EventEmitter<DialogEvent> for RenameDialog {}

impl Render for RenameDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let footer = match &self.renaming {
            Renaming::Key { notes, .. } => format!("↵ to rename in {notes} notes"),
            Renaming::Value { .. } => "↵ to rename this value".to_owned(),
        };
        self.modal
            .render_with(
                ModalChrome { name: "property-rename", footer: vec![footer], question: None },
                |_| DialogEvent::Submit,
                |line, _, _| line,
                window,
                cx,
            )
            .on_action(cx.listener(|_, _: &OpenMarked, _, cx| cx.emit(DialogEvent::Submit)))
            .on_action(cx.listener(|_, _: &DismissSwitcher, _, cx| cx.emit(DialogEvent::Dismiss)))
    }
}

/// A change of the properties of every note it is given.
#[derive(Clone)]
enum Bulk {
    /// The key `from` becomes `to`.
    Key { from: String, to: String },
    /// The value `from` of the property `key` becomes `to`.
    Value { key: String, from: String, to: String },
    /// Every value of the property `key` becomes one of kind `to`.
    Kind { key: String, to: Kind },
}

/// The text of one note before and after a change.
#[derive(Clone)]
struct UndoEntry {
    path: VaultPath,
    before: String,
    after: String,
}

/// What a job does to the notes it is given.
enum Change {
    Bulk(Bulk),
    /// Put back what a change wrote, in the notes that still hold it.
    Undo(Vec<UndoEntry>),
}

/// What a change does to one note.
enum Step {
    /// The change of that note's text.
    Edit(Edit),
    /// Nothing to do, and the note is left as it is.
    Unchanged,
    /// The note never held what the change is about.
    Absent,
}

impl Change {
    fn transactional(&self) -> bool {
        !matches!(self, Self::Bulk(Bulk::Key { .. }))
    }

    fn status(&self) -> &'static str {
        match self {
            Self::Bulk(Bulk::Key { .. }) => RENAMING,
            Self::Bulk(Bulk::Value { .. }) => RENAMING_VALUE,
            Self::Bulk(Bulk::Kind { .. }) => CHANGING,
            Self::Undo(_) => UNDOING,
        }
    }

    fn message(&self, changed: usize) -> String {
        match self {
            Self::Bulk(Bulk::Key { from, to }) => format!("Renamed \"{from}\" to \"{to}\" in {changed} notes"),
            Self::Bulk(Bulk::Value { key, from, to }) => {
                format!("Renamed the value \"{from}\" of \"{key}\" to \"{to}\" in {changed} notes")
            }
            Self::Bulk(Bulk::Kind { key, to }) => format!("Changed \"{key}\" to {} in {changed} notes", to.label()),
            Self::Undo(_) => format!("Undid the last property change in {changed} notes"),
        }
    }

    /// Whether the change only touches the case of a name: it then says
    /// nothing when it found nothing to do.
    fn same_ignoring_case(&self) -> bool {
        match self {
            Self::Bulk(Bulk::Key { from, to }) => from.to_lowercase() == to.to_lowercase(),
            Self::Bulk(Bulk::Value { from, to, .. }) => from.to_lowercase() == to.to_lowercase(),
            Self::Bulk(Bulk::Kind { .. }) | Self::Undo(_) => false,
        }
    }

    /// The notes the change looks at.
    fn paths(&self, index: &SearchIndex) -> Vec<VaultPath> {
        let key = match self {
            Self::Bulk(Bulk::Key { from, .. }) => from,
            Self::Bulk(Bulk::Value { key, .. }) | Self::Bulk(Bulk::Kind { key, .. }) => key,
            Self::Undo(entries) => return entries.iter().map(|entry| entry.path.clone()).collect(),
        };
        index.with_property(key)
    }

    fn edit(&self, path: &VaultPath, text: &str) -> Step {
        match self {
            Self::Bulk(bulk) => bulk.edit(text),
            Self::Undo(entries) => {
                let Some(entry) = entries.iter().find(|entry| entry.path == *path) else { return Step::Unchanged };
                // The text of the note is not what the change left: someone
                // wrote to it since, and that is theirs.
                if text != entry.after {
                    return Step::Unchanged;
                }
                Step::Edit(Edit { range: 0..text.len(), text: entry.before.clone() })
            }
        }
    }
}

impl Bulk {
    fn edit(&self, text: &str) -> Step {
        match self {
            Self::Key { from, to } => key_edit(text, &from.to_lowercase(), to, &to.to_lowercase()),
            Self::Value { key, from, to } => value_edit(text, key, from, to),
            Self::Kind { key, to } => kind_edit(text, key, *to),
        }
    }
}

struct Work {
    root: PathBuf,
    paths: Vec<VaultPath>,
    open: HashSet<VaultPath>,
    change: Change,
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
    after: String,
    edit: Edit,
}

enum Renamed {
    /// The file on disk was written.
    Disk(UndoEntry),
    Open(OpenEdit),
    Unchanged,
    /// The note never held what the change is about.
    Absent,
}

struct Intake {
    change: Change,
    disk: VecDeque<UndoEntry>,
    open: VecDeque<OpenEdit>,
    /// What was written, for the undo step.
    undo: Vec<UndoEntry>,
    changed: usize,
    skipped: usize,
    failed: bool,
    batch: usize,
    background: Duration,
}

fn key_edit(text: &str, from: &str, to: &str, folded_to: &str) -> Step {
    let props = properties(text);
    let mut sources = props.iter().filter(|prop| prop.key.to_lowercase() == *from);
    let Some(old) = sources.next() else { return Step::Unchanged };
    if old.key == to
        || sources.next().is_some()
        || props.iter().any(|prop| prop.key != old.key && prop.key.to_lowercase() == *folded_to)
    {
        return Step::Unchanged;
    }
    let Some(edit) = rename_property(text, &old.key, to) else { return Step::Unchanged };
    changed(text, edit)
}

fn value_edit(text: &str, key: &str, from: &str, to: &str) -> Step {
    let key = key.to_lowercase();
    let Some(property) = properties(text).into_iter().find(|property| property.key.to_lowercase() == key) else {
        return Step::Absent;
    };
    let Some(renamed) = renamed_value(&property.value, from, to) else { return Step::Absent };
    changed(text, set_property(text, &property.key, &renamed))
}

fn kind_edit(text: &str, key: &str, to: Kind) -> Step {
    let key = key.to_lowercase();
    let Some(property) = properties(text).into_iter().find(|property| property.key.to_lowercase() == key) else {
        return Step::Unchanged;
    };
    if Kind::of(&property.value) == Some(to) {
        return Step::Absent;
    }
    let Some(converted) = convert(&property.value, to) else { return Step::Unchanged };
    changed(text, set_property(text, &property.key, &converted))
}

/// `edit` of `text`, or that it changes nothing.
fn changed(text: &str, edit: Edit) -> Step {
    if text.get(edit.range.clone()) == Some(edit.text.as_str()) { Step::Unchanged } else { Step::Edit(edit) }
}

/// The value `from` of `value` as `to`, when the kind can hold it.
fn renamed_value(value: &PropertyValue, from: &str, to: &str) -> Option<PropertyValue> {
    let renamed = match value {
        PropertyValue::Text(text) if text == from => PropertyValue::Text(to.to_owned()),
        PropertyValue::Date(text) if text == from => PropertyValue::Date(to.to_owned()),
        PropertyValue::DateTime(text) if text == from => PropertyValue::DateTime(to.to_owned()),
        PropertyValue::Number(number) if number.to_string() == from => {
            PropertyValue::Number(to.trim().parse::<f64>().ok().filter(|number| number.is_finite())?)
        }
        PropertyValue::Checkbox(on) if on.to_string() == from => match to.trim() {
            "true" => PropertyValue::Checkbox(true),
            "false" => PropertyValue::Checkbox(false),
            _ => return None,
        },
        PropertyValue::List(items) => {
            if !items.iter().any(|item| item == from) {
                return None;
            }
            let renamed = items.iter().map(|item| if item == from { to.to_owned() } else { item.clone() });
            PropertyValue::List(renamed.collect())
        }
        _ => return None,
    };
    holds(&renamed).then_some(renamed)
}

/// The record an undo needs, when the text it keeps fits the budget.
fn undo_record(entries: Vec<UndoEntry>) -> Option<Vec<UndoEntry>> {
    let bytes: usize = entries.iter().map(|entry| entry.before.len().saturating_add(entry.after.len())).sum();
    (bytes <= UNDO_LIMIT).then_some(entries)
}

/// Only reverse our own write. In particular a replacement, a symlink or
/// a subsequent external edit must survive a failed transaction.
fn restore_entry(vault: &Vault, entry: &UndoEntry) -> bool {
    checked_version(vault, &entry.path, &entry.after)
        .is_some_and(|version| vault.replace_read(version, &entry.before).is_ok())
}

fn checked_version(vault: &Vault, path: &VaultPath, expected: &str) -> Option<olivin_vault::ReadVersion> {
    let file = path.to_fs(vault.root());
    if file.canonicalize().ok()? != file || !file.is_file() {
        return None;
    }
    let version = vault.read_for_replace(path).ok()?;
    (version.text() == expected).then_some(version)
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

    fn commit_edit(&self, vault: &Vault, path: &VaultPath, before: &str, after: &str) -> bool {
        let Some(version) = checked_version(vault, path, before) else {
            return false;
        };
        #[cfg(test)]
        if let Some(write) = self.tests.write {
            return write(vault, path, after);
        }
        vault.replace_read(version, after).is_ok()
    }

    fn rename(&self, vault: &Vault, path: &VaultPath, snapshot: Option<(&Snapshots, u64)>) -> Option<Renamed> {
        if path.kind() != FileKind::Note {
            return None;
        }
        let mut text = self.read(vault, path)?;
        for _ in 0..2 {
            let edit = match self.change.edit(path, &text) {
                Step::Edit(edit) => edit,
                Step::Unchanged => return Some(Renamed::Unchanged),
                Step::Absent => return Some(Renamed::Absent),
            };
            if let Some((store, now)) = snapshot {
                store.take_forced(path, &text, now).ok()?;
            }
            if self.change.transactional() || self.open.contains(path) {
                let after = edit.apply(&text)?;
                return Some(Renamed::Open(OpenEdit { path: path.clone(), text, after, edit }));
            }
            let current = self.read(vault, path)?;
            if current == text {
                let after = edit.apply(&text)?;
                if self.write(vault, path, &after) {
                    if let Ok(mut written) = self.written.lock() {
                        written.insert(path.clone());
                    }
                    return Some(Renamed::Disk(UndoEntry { path: path.clone(), before: text, after }));
                }
                return None;
            }
            text = current;
        }
        None
    }

    fn run(self, snapshot: Option<(&Snapshots, u64)>) -> Intake {
        let start = Instant::now();
        let mut disk = VecDeque::new();
        let mut open = VecDeque::new();
        let mut skipped = 0;
        let mut failed = false;
        let vault = Vault::open(&self.root).ok();
        let mut planned = Vec::new();
        // Keep the original text of every participating note until the batch
        // commits. A late change must never become the new input of an undo.
        for path in &self.paths {
            match vault.as_ref().and_then(|vault| self.rename(vault, path, snapshot)) {
                Some(Renamed::Open(edit)) if self.open.contains(path) => open.push_back(edit),
                Some(Renamed::Open(edit)) => planned.push(edit),
                Some(Renamed::Disk(entry)) => disk.push_back(entry),
                Some(Renamed::Absent) => {}
                Some(Renamed::Unchanged) => {
                    skipped += 1;
                    failed |= matches!(self.change, Change::Undo(_));
                }
                None => {
                    failed = true;
                    skipped += 1;
                }
            }
        }
        if self.change.transactional() {
            if !failed && let Some(vault) = &vault {
                for edit in planned {
                    let OpenEdit { path, text, after, .. } = edit;
                    if !self.commit_edit(vault, &path, &text, &after) {
                        failed = true;
                        break;
                    }
                    if let Ok(mut written) = self.written.lock() {
                        written.insert(path.clone());
                    }
                    disk.push_back(UndoEntry { path, before: text, after });
                }
            }
            if failed {
                open.clear();
                if let Some(vault) = &vault {
                    disk.retain(|entry| !restore_entry(vault, entry));
                }
                skipped = self.paths.len().saturating_sub(disk.len());
            }
        }
        Intake {
            change: self.change,
            disk,
            open,
            undo: Vec::new(),
            changed: 0,
            skipped,
            failed,
            batch: 8,
            background: start.elapsed(),
        }
    }
}

impl Workspace {
    /// Asks for the new name of the property `key`, which `notes` notes hold.
    pub(super) fn rename_property_dialog(
        &mut self,
        key: &str,
        notes: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let renaming = Renaming::Key { key: key.to_owned(), notes };
        self.rename_dialog(renaming, key, "Property name", window, cx);
    }

    /// Asks for the new text of the value `from` of the property `key`.
    pub(super) fn rename_value_dialog(&mut self, key: &str, from: &str, window: &mut Window, cx: &mut Context<Self>) {
        let renaming = Renaming::Value { key: key.to_owned(), from: from.to_owned() };
        self.rename_dialog(renaming, from, "Value", window, cx);
    }

    fn rename_dialog(
        &mut self,
        renaming: Renaming,
        text: &str,
        placeholder: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.property_rename.written.is_some() {
            return self.report(BUSY, cx);
        }
        self.dismiss_modal(window, cx);
        let text = text.to_owned();
        let dialog = cx.new(|cx| {
            let modal = Modal::with_text(text, placeholder, |_| DialogEvent::Input, cx);
            modal.select_all(cx);
            RenameDialog { modal, renaming }
        });
        cx.subscribe_in(&dialog, window, |this, dialog, event, window, cx| match event {
            DialogEvent::Input => {}
            DialogEvent::Dismiss => this.dismiss_modal(window, cx),
            DialogEvent::Submit => {
                let dialog = dialog.read(cx);
                let renaming = dialog.renaming.clone();
                let to = dialog.modal.query(cx);
                this.submit_property_rename(renaming, to, window, cx);
            }
        })
        .detach();
        window.focus(&dialog.read(cx).modal.focus_handle(cx));
        self.property_rename.dialog = Some(dialog);
        cx.notify();
    }

    fn submit_property_rename(&mut self, renaming: Renaming, to: String, window: &mut Window, cx: &mut Context<Self>) {
        let to = to.trim().to_owned();
        let bulk = match renaming {
            Renaming::Key { key, .. } => {
                if to.is_empty() || to == key {
                    return;
                }
                Bulk::Key { from: key, to }
            }
            Renaming::Value { key, from } => {
                if to.is_empty() || to == from {
                    return;
                }
                Bulk::Value { key, from, to }
            }
        };
        self.start_property_change(Change::Bulk(bulk), window, cx);
    }

    /// Changes every value of the property `key` to the kind `to`.
    pub(super) fn change_property_kind(&mut self, key: &str, to: Kind, window: &mut Window, cx: &mut Context<Self>) {
        self.start_property_change(Change::Bulk(Bulk::Kind { key: key.to_owned(), to }), window, cx);
    }

    /// Puts back what the last change wrote, in the notes that still hold it.
    pub(super) fn undo_property_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.property_rename.written.is_some() {
            return self.report(BUSY, cx);
        }
        let Some(entries) = self.property_rename.undo.clone() else {
            return self.report("Nothing to undo", cx);
        };
        self.start_property_change(Change::Undo(entries), window, cx);
    }

    fn start_property_change(&mut self, change: Change, window: &mut Window, cx: &mut Context<Self>) {
        if self.property_rename.written.is_some() {
            return self.report(BUSY, cx);
        }
        if !self.save_before_leaving(cx) || self.tabs.iter().any(|tab| tab.save.dirty) {
            return;
        }
        // The dialog of a case only rename stays open: it is still the same
        // name, and the user may want to see what happened.
        if !change.same_ignoring_case() {
            self.dismiss_modal(window, cx);
        }
        let paths = change.paths(self.session.search_index());
        let status = change.status();
        let written = Written::default();
        let work = Work {
            root: self.session.vault().root().to_owned(),
            paths,
            open: self
                .tabs
                .iter()
                .filter(|tab| matches!(tab.kind, TabKind::Note(_)))
                .filter_map(|tab| tab.path().cloned())
                .collect(),
            change,
            written: written.clone(),
            #[cfg(test)]
            tests: self.property_rename.tests.clone(),
        };
        self.property_rename.written = Some(written);
        self.property_rename.previous_status = self.status.take();
        self.report(status, cx);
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
                for entry in &batch {
                    written.remove(&entry.path);
                }
            }
            // Olivine wrote these itself: every open conversation is told before the text goes.
            for entry in &batch {
                self.wrote_file(&entry.path, &entry.after, cx);
            }
            self.apply_events(batch.iter().map(|entry| VaultEvent::Changed(entry.path.clone())).collect(), cx);
            result.changed += take;
            result.undo.extend(batch);
        } else if let Some(open) = result.open.pop_front() {
            if self.edit_open_property(&open, cx) {
                let this = cx.weak_entity();
                // The editor's Changed event must mark the tab dirty before its normal save.
                window.defer(cx, move |window, cx| {
                    this.update(cx, |this, cx| {
                        let saved = this.index_of(&Target::File(open.path.clone())).is_some_and(|index| {
                            // A user or the watcher may have advanced the note since the
                            // editor emitted Changed. Never save a later edit as this batch.
                            if result.change.transactional()
                                && (!this
                                    .open_editor(&open.path)
                                    .is_some_and(|editor| editor.read(cx).text() == open.after)
                                    || checked_version(this.session.vault(), &open.path, &open.text).is_none())
                            {
                                return false;
                            }
                            this.save(index, cx);
                            this.tabs.get(index).is_some_and(|tab| !tab.save.dirty)
                                && (!result.change.transactional()
                                    || this.session.vault().read(&open.path).is_ok_and(|text| text == open.after))
                        });
                        if saved {
                            result.changed += 1;
                            result.undo.push(UndoEntry {
                                path: open.path.clone(),
                                before: open.text.clone(),
                                after: open.after.clone(),
                            });
                        } else {
                            result.skipped += 1;
                            result.failed = true;
                            if result.change.transactional() {
                                if let Some(editor) = this.open_editor(&open.path)
                                    && editor.read(cx).text() == open.after
                                {
                                    let revert = Edit { range: 0..open.after.len(), text: open.text };
                                    editor.update(cx, |editor, cx| editor.edit(&revert, cx));
                                }
                                this.rollback_property_change(result, window, cx);
                                return;
                            }
                        }
                        this.next_property_rename_frame(result, start, window, cx);
                    })
                    .ok();
                });
                return;
            }
            result.skipped += 1;
            result.failed = true;
            if result.change.transactional() {
                self.rollback_property_change(result, window, cx);
                return;
            }
        }
        let elapsed = start.elapsed().as_micros().max(1);
        result.batch = usize::try_from((take as u128 * 4_000) / elapsed).unwrap_or(1).clamp(1, 32);
        self.next_property_rename_frame(result, start, window, cx);
    }

    // A tab may have become dirty while the background phase ran. Refresh
    // restored notes through the same conflict-aware path as file watcher events.
    fn rollback_property_change(&mut self, mut result: Intake, window: &mut Window, cx: &mut Context<Self>) {
        result.skipped += result.open.len();
        result.open.clear();
        let root = self.session.vault().root().to_owned();
        let this = cx.weak_entity();
        window
            .spawn(cx, async move |cx| {
                let (result, changes) = cx
                    .background_executor()
                    .spawn(async move {
                        let mut changes = Vec::new();
                        if let Ok(vault) = Vault::open(root) {
                            result.undo.retain(|entry| {
                                changes.push(VaultEvent::Changed(entry.path.clone()));
                                !restore_entry(&vault, entry)
                            });
                            result.skipped += result.changed.saturating_sub(result.undo.len());
                            result.changed = result.undo.len();
                        }
                        (result, changes)
                    })
                    .await;
                cx.update(|window, cx| {
                    this.update(cx, |this, cx| {
                        this.apply_events(changes, cx);
                        this.next_property_rename_frame(result, Instant::now(), window, cx);
                    })
                })
                .ok();
            })
            .detach();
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
        // An undo takes the previous step away with it: there is one step to
        // take back, never a chain.
        match &result.change {
            Change::Bulk(_) if !result.undo.is_empty() => {
                self.property_rename.undo = undo_record(result.undo);
            }
            Change::Bulk(_) => {}
            // A step that put nothing back keeps its record, so it can be
            // asked again once the notes it needs are as it wrote them.
            Change::Undo(entries) if result.failed && result.changed > 0 => {
                let pending = entries.iter().filter(|old| !result.undo.iter().any(|entry| entry.path == old.path));
                self.property_rename.undo = undo_record(pending.cloned().collect());
            }
            Change::Undo(_) if result.failed || result.changed == 0 => {}
            Change::Undo(_) => self.property_rename.undo = None,
        }
        #[cfg(test)]
        {
            self.property_rename.tests.background = result.background;
        }
        if std::env::var_os("OLIVIN_PERF").is_some() {
            eprintln!("olivin perf: property change in {:?}", result.background);
        }
        let previous = self.property_rename.previous_status.take();
        if result.change.same_ignoring_case() {
            let quiet = result.changed == 0 && !result.failed;
            if quiet {
                let ours =
                    matches!(self.status.as_deref(), Some(RENAMING | RENAMING_VALUE | CHANGING | UNDOING | BUSY));
                if ours {
                    self.status = previous;
                    cx.notify();
                }
                return;
            }
            if result.changed > 0 && self.property_rename.dialog.is_some() {
                self.dismiss_modal(window, cx);
            }
        }
        let mut message = result.change.message(result.changed);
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
        let (sender, receiver) = async_channel::unbounded();
        self.property_rename.tests.hold = Some(receiver);
        sender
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

    /// What the next undo would put back, note by note.
    pub(crate) fn property_undo_for_test(&self) -> Option<Vec<(String, String)>> {
        self.property_rename
            .undo
            .as_ref()
            .map(|entries| entries.iter().map(|entry| (entry.path.as_str().to_owned(), entry.after.clone())).collect())
    }
}
