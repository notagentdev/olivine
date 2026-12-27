//! The widths the user gave to the columns of tables, kept in `<vault>/.olivin/tables.json`:
//! `{"notes": {"<vault path>": [{"header": ["Name", "Age"], "widths": [120.0, null]}]}}`.
//! Markdown has no place for them. The file is held and written as that of the folds.

use gpui::{Context, Entity};
use olivin_core::VaultPath;
use olivin_editor::{Editor, PassageSource, TableWidths};
use serde_json::{Map, Value};

use super::super::Tab;
use super::{Folds, TabKind, Workspace, tables as kept};

pub(in crate::workspace) const FILE: &str = "tables.json";

/// The widths kept for the tables of the note `path`.
pub(in crate::workspace) fn of(store: &Folds, path: &VaultPath) -> Vec<TableWidths> {
    let entries = store.notes().and_then(|notes| notes.get(path.as_str())).and_then(Value::as_array);
    entries
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let header = entry.get("header")?.as_array()?;
            let widths = entry.get("widths")?.as_array()?;
            Some(TableWidths {
                header: header.iter().map(|cell| Some(cell.as_str()?.to_owned())).collect::<Option<_>>()?,
                widths: widths.iter().map(|width| width.as_f64().map(|width| width as f32)).collect(),
            })
        })
        .collect()
}

/// Makes `tables` the entries of `path`; whether that changed anything.
fn set(store: &mut Folds, path: &VaultPath, tables: &[TableWidths]) -> bool {
    if of(store, path) == tables {
        return false;
    }
    let Some(notes) = store.notes_mut() else { return false };
    if tables.is_empty() {
        return notes.remove(path.as_str()).is_some();
    }
    let entries = tables.iter().map(|table| {
        let mut entry = Map::new();
        entry.insert("header".into(), table.header.clone().into());
        entry.insert("widths".into(), table.widths.clone().into());
        Value::Object(entry)
    });
    notes.insert(path.as_str().to_owned(), entries.collect());
    true
}

impl Workspace {
    /// The user sized a column in the note of tab `index`: kept, and shown in every view of the note.
    pub(in crate::workspace) fn table_widths_changed(
        &mut self,
        index: usize,
        tables: &[TableWidths],
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self.tabs.get(index).and_then(|tab| tab.path()).cloned() else { return };
        self.keep_table_widths(&path, Some(index), tables, cx);
    }

    /// The user sized a column in a note that the note of tab `index` shows a passage of: kept for that note.
    pub(in crate::workspace) fn passage_table_widths_changed(
        &mut self,
        index: usize,
        view: &Entity<Editor>,
        from: &PassageSource,
        tables: &[TableWidths],
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self.link_origin(index, view, Some(from), cx) else { return };
        self.keep_table_widths(&path, None, tables, cx);
    }

    /// Keeps the widths of `path` and hands them to every view of it, but for tab `told`, which has them.
    fn keep_table_widths(
        &mut self,
        path: &VaultPath,
        told: Option<usize>,
        tables: &[TableWidths],
        cx: &mut Context<Self>,
    ) {
        let changed = set(&mut self.tables, path, tables);
        let mut views = Vec::new();
        for (other, tab) in self.tabs.iter().enumerate() {
            if let TabKind::Note(editor) = &tab.kind {
                if Some(other) != told && tab.path() == Some(path) {
                    editor.update(cx, |editor, cx| editor.set_table_widths(tables.to_vec(), cx));
                }
                views.push(editor.clone());
            }
        }
        for view in views {
            self.give_passage_widths(&view, cx);
        }
        if changed {
            self.store_touched(kept, cx);
        }
    }

    /// Hands the editor of a tab the kept widths of every note it shows a passage of.
    pub(in crate::workspace) fn give_passage_widths(&self, view: &Entity<Editor>, cx: &mut Context<Self>) {
        let note = |tab: &Tab| matches!(&tab.kind, TabKind::Note(editor) if editor.entity_id() == view.entity_id());
        let Some(index) = self.tabs.iter().position(note) else { return };
        let editor = view.read(cx);
        let embeds = editor.embeds().into_iter().map(PassageSource::Embed);
        let mentions = self.mention_ids(view).into_iter().map(PassageSource::Mention);
        let widths = embeds
            .chain(mentions)
            .filter_map(|source| {
                let path = self.link_origin(index, view, Some(&source), cx)?;
                Some((source, of(&self.tables, &path)))
            })
            .collect();
        view.update(cx, |editor, cx| editor.set_passage_table_widths(widths, cx));
    }
}
