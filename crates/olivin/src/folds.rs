//! The folds of the notes, kept in `<vault>/.olivin/folds.json`:
//! `{"notes": {"<vault path>": [{"at": 120, "line": "## Heading"}]}}`.
//!
//! The whole file is held as JSON, so keys this version does not know are written back.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use gpui::Context;
use olivin_core::VaultPath;
use serde_json::{Map, Value};

use super::{AUTOSAVE, TabKind, Workspace, below};

#[path = "table_widths.rs"]
pub(super) mod table_widths;

/// What the vault keeps about folds, and whether a write is waiting. The widths of table columns are kept the same way,
/// in a file of their own.
pub(super) struct Folds {
    file: PathBuf,
    json: Map<String, Value>,
    /// Bumped by every change, so a timer can tell it was overtaken.
    generation: u64,
    dirty: bool,
    /// The generation last written: of two writes the older never lands after the newer.
    written: Arc<Mutex<u64>>,
}

/// A write that can run on any thread.
pub(super) struct Write {
    file: PathBuf,
    bytes: Vec<u8>,
    generation: u64,
    written: Arc<Mutex<u64>>,
}

impl Write {
    pub(super) fn run(self) -> std::io::Result<()> {
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        if *written >= self.generation {
            return Ok(());
        }
        if let Some(folder) = self.file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let temporary = self.file.with_extension("json.tmp");
        std::fs::write(&temporary, &self.bytes).and_then(|()| std::fs::rename(&temporary, &self.file)).inspect_err(
            |_| {
                let _ = std::fs::remove_file(&temporary);
            },
        )?;
        *written = self.generation;
        Ok(())
    }
}

impl Folds {
    /// Reads the file `name` of the vault at `root`: a missing or broken file means nothing is kept.
    pub(super) fn load(root: &Path, name: &str) -> Self {
        let file = root.join(".olivin").join(name);
        let json = match std::fs::read(&file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()) {
            Some(Value::Object(json)) => json,
            _ => Map::new(),
        };
        Self { file, json, generation: 0, dirty: false, written: Arc::new(Mutex::new(0)) }
    }

    fn notes(&self) -> Option<&Map<String, Value>> {
        self.json.get("notes")?.as_object()
    }

    fn notes_mut(&mut self) -> Option<&mut Map<String, Value>> {
        let notes = self.json.entry("notes").or_insert_with(|| Value::Object(Map::new()));
        if !notes.is_object() {
            *notes = Value::Object(Map::new());
        }
        notes.as_object_mut()
    }

    /// The entries of a note: the offset and the text of each folded line.
    fn entries(&self, path: &VaultPath) -> Vec<(usize, String)> {
        let entries = self.notes().and_then(|notes| notes.get(path.as_str())).and_then(Value::as_array);
        entries
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let at = usize::try_from(entry.get("at")?.as_u64()?).ok()?;
                Some((at, entry.get("line")?.as_str()?.to_owned()))
            })
            .collect()
    }

    /// Where the folds of the note `path` with the text `text` are now. A note with
    /// no entry is not scanned.
    pub(super) fn offsets(&self, path: &VaultPath, text: &str) -> Vec<usize> {
        self.entries(path).into_iter().filter_map(|(at, line)| resolve(text, at, &line)).collect()
    }

    /// Makes `lines` the entries of `path`; whether that changed anything. Keys of an
    /// entry the app does not know stay with the entry.
    pub(super) fn set(&mut self, path: &VaultPath, lines: Vec<(usize, String)>) -> bool {
        let Some(notes) = self.notes_mut() else { return false };
        let old = notes.get(path.as_str()).and_then(Value::as_array).cloned().unwrap_or_default();
        let same = |entry: &&Value, at: usize, line: &str| {
            entry.get("line").and_then(Value::as_str) == Some(line) && entry.get("at") == Some(&Value::from(at))
        };
        let entries: Vec<Value> = lines
            .into_iter()
            .map(|(at, line)| {
                let mut entry = old
                    .iter()
                    .find(|entry| same(entry, at, &line))
                    .or_else(|| old.iter().find(|entry| entry.get("line").and_then(Value::as_str) == Some(&line)))
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                entry.insert("at".into(), at.into());
                entry.insert("line".into(), line.into());
                Value::Object(entry)
            })
            .collect();
        if entries == old {
            return false;
        }
        if entries.is_empty() {
            notes.remove(path.as_str());
        } else {
            notes.insert(path.as_str().to_owned(), Value::Array(entries));
        }
        true
    }

    /// Moves the entries of the file or folder `from` to `to`; whether any moved.
    pub(super) fn moved(&mut self, from: &VaultPath, to: &VaultPath) -> bool {
        let Some(notes) = self.notes_mut() else { return false };
        let keys: Vec<_> =
            notes.keys().filter_map(|key| VaultPath::new(key).filter(|path| below(path, from))).collect();
        for key in &keys {
            let rest = key.as_str().get(from.as_str().len()..).unwrap_or_default();
            if let (Some(entries), Some(target)) = (notes.remove(key.as_str()), VaultPath::new(&format!("{to}{rest}")))
            {
                notes.insert(target.as_str().to_owned(), entries);
            }
        }
        !keys.is_empty()
    }

    /// Removes the entries of the file or folder `path`; whether there were any.
    pub(super) fn removed(&mut self, path: &VaultPath) -> bool {
        let Some(notes) = self.notes_mut() else { return false };
        let before = notes.len();
        notes.retain(|key, _| !VaultPath::new(key).is_some_and(|key| below(&key, path)));
        notes.len() != before
    }

    /// The write of what the file should hold now, when it is not written yet.
    pub(super) fn write(&self) -> Option<Write> {
        let bytes = serde_json::to_vec_pretty(&self.json).ok().filter(|_| self.dirty)?;
        Some(Write { file: self.file.clone(), bytes, generation: self.generation, written: self.written.clone() })
    }
}

#[test]
fn failed_fold_write_cleans_up_and_a_late_write_cannot_replace_newer_folds() {
    let dir = tempfile::tempdir().unwrap();
    let mut folds = Folds::load(dir.path(), "folds.json");
    folds.json.insert("notes".into(), Value::Null);
    let path = VaultPath::new("a.md").unwrap();
    assert!(folds.set(&path, vec![(0, "A".into())]));
    assert!(!folds.set(&path, vec![(0, "A".into())]));
    folds.dirty = true;
    folds.generation = 1;
    let old = folds.write().unwrap();
    assert!(folds.set(&path, vec![(0, "B".into())]));
    folds.generation = 2;
    std::fs::create_dir_all(&folds.file).unwrap();
    folds.write().unwrap().run().unwrap_err();
    assert!(!folds.file.with_extension("json.tmp").exists());
    std::fs::remove_dir(&folds.file).unwrap();
    folds.write().unwrap().run().unwrap();
    old.run().unwrap();
    assert_eq!(Folds::load(dir.path(), "folds.json").offsets(&path, "B"), [0]);
}

/// The text of the line that starts at `at`, if one does.
pub(super) fn line_at(text: &str, at: usize) -> Option<&str> {
    if at != 0 && text.as_bytes().get(at.checked_sub(1)?) != Some(&b'\n') {
        return None;
    }
    Some(text.get(at..)?.split('\n').next().unwrap_or_default().trim_end_matches('\r'))
}

/// The start of the line an entry stands for: at `at` when it still has the text
/// `line`, else the one line with that text, else none.
fn resolve(text: &str, at: usize, line: &str) -> Option<usize> {
    if line_at(text, at) == Some(line) {
        return Some(at);
    }
    let mut found = None;
    let mut start = 0;
    for candidate in text.split('\n') {
        if candidate.trim_end_matches('\r') == line && found.replace(start).is_some() {
            return None;
        }
        start += candidate.len() + 1;
    }
    found
}

/// One of the files that keep something by the path of a note.
type Store = fn(&mut Workspace) -> &mut Folds;

const STORES: [Store; 2] = [folds, tables];

fn folds(workspace: &mut Workspace) -> &mut Folds {
    &mut workspace.folds
}

fn tables(workspace: &mut Workspace) -> &mut Folds {
    &mut workspace.tables
}

impl Workspace {
    /// The editor of tab `index` folded or unfolded, or an edit moved a fold.
    pub(super) fn folds_changed(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(index) else { return };
        let (Some(path), TabKind::Note(editor)) = (tab.path(), &tab.kind) else { return };
        let editor = editor.read(cx);
        let text = editor.text();
        let lines = editor.folds().into_iter().filter_map(|at| Some((at, line_at(text, at)?.to_owned()))).collect();
        if self.folds.set(path, lines) {
            self.store_touched(folds, cx);
        }
    }

    /// A file or folder was renamed or moved in the app.
    pub(super) fn folds_moved(&mut self, from: &VaultPath, to: &VaultPath, cx: &mut Context<Self>) {
        for store in STORES {
            if store(self).moved(from, to) {
                self.store_touched(store, cx);
            }
        }
    }

    /// A file or folder was deleted in the app.
    pub(super) fn folds_removed(&mut self, path: &VaultPath, cx: &mut Context<Self>) {
        for store in STORES {
            if store(self).removed(path) {
                self.store_touched(store, cx);
            }
        }
    }

    /// Writes the file a second after the last change, off the main thread.
    fn store_touched(&mut self, store: Store, cx: &mut Context<Self>) {
        let kept = store(self);
        kept.generation += 1;
        kept.dirty = true;
        let generation = kept.generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AUTOSAVE).await;
            let write = this.update(cx, |this, _| {
                let kept = store(this);
                kept.write().filter(|_| kept.generation == generation)
            });
            let Some(write) = write.ok().flatten() else { return };
            let result = cx.background_executor().spawn(async move { write.run() }).await;
            this.update(cx, |this, cx| this.store_written(store, generation, result, cx)).ok();
        })
        .detach();
    }

    /// A write of `generation` ended: the file is up to date unless a change came meanwhile.
    fn store_written(&mut self, store: Store, generation: u64, result: std::io::Result<()>, cx: &mut Context<Self>) {
        let kept = store(self);
        match result {
            Ok(()) => kept.dirty &= kept.generation != generation,
            Err(error) => {
                let file = kept.file.display().to_string();
                self.report(format!("cannot save {file}: {error}"), cx);
            }
        }
    }

    /// Writes what is waiting now: the app is leaving the vault.
    pub(super) fn flush_folds(&mut self, cx: &mut Context<Self>) {
        for store in STORES {
            if let Some(write) = store(self).write() {
                let generation = store(self).generation;
                self.store_written(store, generation, write.run(), cx);
            }
        }
    }
}
