//! Time blocks in daily notes (H07): what the calendar draws, moves, sizes, changes and deletes stands in the
//! `timeblocks` of the daily note of its day. One change is one step of undo, also when it leaves one note and enters
//! another; a missing daily note is made from its template, and is never read as a note without blocks.
use super::super::{TabWrite, task_state::Step};
use super::{TabKind, Target, Workspace, index};
use chrono::{Datelike, NaiveDate, Utc};
use gpui::Context;
use olivin_core::{Edit, VaultPath};
use olivin_tasks::{blocks, time::TimeBlock};
use olivin_vault::{Date, Moment, Trash, daily_note_date, daily_note_path, fill};
use std::collections::BTreeMap;

/// The edit that turns `before` into `after`: only the part between their common start and end.
fn diff(before: &str, after: &str) -> Edit {
    let start = before
        .char_indices()
        .zip(after.chars())
        .take_while(|((_, a), b)| a == b)
        .last()
        .map_or(0, |((i, a), _)| i + a.len_utf8());
    let tail = before
        .get(start..)
        .unwrap_or_default()
        .chars()
        .rev()
        .zip(after.get(start..).unwrap_or_default().chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum::<usize>();
    let end = before.len() - tail;
    Edit { range: start..end, text: after.get(start..after.len() - tail).unwrap_or_default().to_owned() }
}

/// `text` with its front matter changed by `edit`; a note without front matter gets one when something is written.
fn with_front(text: &str, edit: impl FnOnce(&str) -> Option<String>) -> Option<String> {
    match index::front(text) {
        Some(range) => {
            let yaml = edit(text.get(range.clone())?)?;
            let mut out = text.to_owned();
            out.replace_range(range, &yaml);
            Some(out)
        }
        None => {
            let yaml = edit("")?;
            Some(if yaml.is_empty() { text.to_owned() } else { format!("---\n{yaml}---\n{text}") })
        }
    }
}

fn yaml(text: &str) -> &str {
    index::front(text).and_then(|r| text.get(r)).unwrap_or_default()
}

impl Workspace {
    /// Whether time blocks are on (Settings, Task notes: off by default, as in TaskNotes).
    pub(super) fn blocks_on(&self) -> bool {
        self.settings.as_ref().and_then(|(_, s)| s.task_notes.get("timeblocks")?.as_bool()).unwrap_or(false)
    }

    /// Whether the calendar shows the layer of time blocks when it opens.
    pub(super) fn blocks_shown(&self) -> bool {
        self.blocks_on()
            && self.settings.as_ref().and_then(|(_, s)| s.task_notes.get("timeblocks_shown")?.as_bool()).unwrap_or(true)
    }

    /// Every block of the vault, for the calendar.
    pub(super) fn time_blocks(&self) -> Vec<TimeBlock> {
        if !self.blocks_on() {
            return vec![];
        }
        self.tasks.blocks.values().flatten().cloned().collect()
    }

    fn daily_path(&self, day: NaiveDate) -> Option<VaultPath> {
        let date = Date { year: day.year(), month: day.month() as u8, day: day.day() as u8 };
        daily_note_path(&self.session.config().daily, date)
    }

    /// Reads the blocks of `path` when it is a daily note; `text` is `None` for a note that is gone.
    pub(super) fn index_blocks(&mut self, path: &VaultPath, text: Option<&str>) {
        let Some(date) = daily_note_date(&self.session.config().daily, path) else { return };
        let Some(day) = NaiveDate::from_ymd_opt(date.year, u32::from(date.month), u32::from(date.day)) else { return };
        let found = text
            .and_then(|t| t.get(index::front(t)?))
            .map(|yaml| blocks::read(yaml, day, self.tasks.zone))
            .unwrap_or_default();
        if found.is_empty() {
            self.tasks.blocks.remove(path);
        } else {
            self.tasks.blocks.insert(path.clone(), found);
        }
    }

    /// The text of a new daily note of `day`: its template filled in, or nothing.
    fn daily_template(&self, path: &VaultPath, day: NaiveDate) -> Result<String, String> {
        let config = self.session.config();
        let Some(template) = &config.daily.template else { return Ok(String::new()) };
        let text = self.session.vault().read(template).map_err(|e| format!("{template}: {e}"))?;
        let moment = Moment {
            date: Date { year: day.year(), month: day.month() as u8, day: day.day() as u8 },
            hour: 0,
            minute: 0,
            second: 0,
        };
        Ok(fill(&text, path.stem(), &moment, &config.templates))
    }

    /// Writes one change of a block: `previous` leaves its note, `block` enters the note of its day. `Ok` with the
    /// block as written (a new one gets its id).
    pub(super) fn write_block(
        &mut self,
        previous: Option<&TimeBlock>,
        block: Option<TimeBlock>,
        cx: &mut Context<Self>,
    ) -> Result<Option<TimeBlock>, String> {
        if !self.blocks_on() {
            return Err("Turn on time blocks in Task notes".into());
        }
        let zone = self.tasks.zone;
        let block = block.map(|mut b| {
            if b.id.is_empty() {
                b.id = blocks::new_id(Utc::now());
            }
            b
        });
        if let Some(b) = &block
            && blocks::encode(b, zone).is_none()
        {
            return Err("A time block needs a title and must end on its own day".into());
        }
        let from = previous.map(|p| blocks::day(p, zone));
        let to = block.as_ref().map(|b| blocks::day(b, zone));
        // Per note: its text before, its text after, and whether this change makes the note.
        let mut notes: BTreeMap<VaultPath, (String, String, bool)> = BTreeMap::new();
        let mut base = None;
        // The note the block leaves (or stays in) first: it brings the keys Olivine does not know.
        for (day, leaves) in [(from, true), (to, false)] {
            let Some(day) = day else { continue };
            if !leaves && from == to {
                continue;
            }
            let path = self.daily_path(day).ok_or("Invalid daily note path")?;
            let (before, now, made) = match notes.remove(&path) {
                Some(seen) => seen,
                None => match self.task_source(&path, cx) {
                    Some(text) => (text.clone(), text, false),
                    None if leaves && previous.is_some() => {
                        return Err(format!("{path} is missing; its blocks stay as they are"));
                    }
                    None => {
                        let text = self.daily_template(&path, day)?;
                        (text.clone(), text, true)
                    }
                },
            };
            let old = previous.filter(|_| leaves);
            let new = block.as_ref().filter(|_| !leaves || from == to);
            if let Some(p) = old {
                base = blocks::raw(yaml(&now), day, p, zone);
            }
            let after = with_front(&now, |front| blocks::change(front, day, old, new, base.as_ref(), zone))
                .ok_or_else(|| format!("The time block changed, or {path} cannot take it; refresh and try again"))?;
            notes.insert(path, (before, after, made));
        }
        let step: Step = notes.into_iter().map(|(path, (before, after, made))| (path, before, after, made)).collect();
        self.put_texts(&step, false, cx)?;
        self.tasks.block_undo.push(step);
        self.tasks.block_redo.clear();
        Ok(block)
    }

    /// Writes each note of `step` from its text before to its text after (`back`: the other way), the way a task edit
    /// is written. All or none: a note that changed stops it before the first write, and a failed write puts the
    /// notes already written back.
    fn put_texts(&mut self, step: &Step, back: bool, cx: &mut Context<Self>) -> Result<(), String> {
        let mut writes = vec![];
        for (path, before, after, made) in step {
            let (from, to) = if back { (after, before) } else { (before, after) };
            // Only the first write of a note that was made here may find it missing.
            let new = *made && !back;
            match self.task_source(path, cx) {
                Some(now) if now == *from && !new => {}
                None if new => {}
                _ => return Err(format!("{path} changed; refresh and try again")),
            }
            writes.push((path, from, to, new));
        }
        for (i, (path, from, to, new)) in writes.iter().enumerate() {
            let Err(error) = self.put_text(path, from, to, *new, cx) else { continue };
            let mut left = vec![];
            for (path, from, to, new) in writes.iter().take(i).rev() {
                let undone = if *new {
                    // The note was made by this change: it goes again.
                    self.session.vault().delete_as(path, Trash::Permanent).map_err(|e| e.to_string()).map(|()| {
                        self.tasks_changed(std::slice::from_ref(path), false, cx);
                    })
                } else {
                    self.put_text(path, to, from, false, cx)
                };
                if undone.is_err() {
                    left.push(path.to_string());
                }
            }
            return Err(if left.is_empty() {
                format!("{error}; nothing was changed")
            } else {
                format!("{error}; {} could not be put back", left.join(", "))
            });
        }
        Ok(())
    }

    fn put_text(
        &mut self,
        path: &VaultPath,
        before: &str,
        after: &str,
        new: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if before == after && !new {
            return Ok(());
        }
        if let Some(tab) = self.tab_of(&Target::File(path.clone())).and_then(|i| self.tabs.get(i))
            && let TabKind::Note(editor) = &tab.kind
        {
            let edit = diff(before, after);
            editor.update(cx, |editor, cx| editor.edit(&edit, cx));
            self.tasks_changed(std::slice::from_ref(path), false, cx);
            return Ok(());
        }
        let vault = self.session.vault();
        if new { vault.create_new(path, after) } else { vault.replace(path, before, after) }
            .map_err(|e| format!("Cannot save {path}: {e}"))?;
        self.wrote_file(path, after, cx);
        self.saved_document(path.clone(), after.to_owned(), TabWrite::Written, cx);
        self.tasks_changed(std::slice::from_ref(path), false, cx);
        Ok(())
    }

    /// Undoes (or redoes) the last change of time blocks, in every note it touched. A step that cannot be written
    /// stays on its list.
    pub(super) fn undo_blocks(&mut self, redo: bool, cx: &mut Context<Self>) {
        let taken = if redo { self.tasks.block_redo.last() } else { self.tasks.block_undo.last() };
        let Some(mut step) = taken.cloned() else { return self.report("Nothing to undo in time blocks", cx) };
        // A note made by the change is there now: redo writes over its template.
        for entry in &mut step {
            entry.3 = false;
        }
        if let Err(e) = self.put_texts(&step, !redo, cx) {
            return self.report(e, cx);
        }
        let (from, to) = if redo {
            (&mut self.tasks.block_redo, &mut self.tasks.block_undo)
        } else {
            (&mut self.tasks.block_undo, &mut self.tasks.block_redo)
        };
        if let Some(step) = from.pop() {
            to.push(step);
        }
    }
}

#[cfg(test)]
#[path = "task_blocks_tests.rs"]
mod tests;
