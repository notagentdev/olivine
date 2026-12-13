//! Move completed task blocks in the same guarded edit as the status change.
use std::{collections::BTreeMap, ops::Range};

use gpui::Context;
use olivin_core::{Edit, VaultPath};
use olivin_markdown::LineKind;
use olivin_tasks::{StatusType, line};

use super::super::TabWrite;
use super::{
    Workspace,
    events::{Changes, replace_lines},
    index::Index,
};

fn section(text: &str, heading: &str) -> Option<Range<usize>> {
    let mut start = None;
    for (number, row) in olivin_markdown::syntax(text).lines.iter().enumerate() {
        if matches!(row.kind, LineKind::Heading(1 | 2)) {
            if let Some(start) = start {
                return Some(start..number);
            }
            if text.get(row.range.clone())?.trim() == heading {
                start = Some(number);
            }
        }
    }
    Some(start?..text.lines().count())
}

fn insert(text: &str, heading: Option<&str>, moved: &[String]) -> Edit {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut at = text.len();
    let mut block = String::new();
    if let Some(heading) = heading {
        if let Some(range) = section(text, heading) {
            at = text.split_inclusive('\n').take(range.end).map(str::len).sum();
        } else {
            block.push_str(heading);
            block.push_str(newline);
        }
    }
    if at > 0 && !text.get(..at).is_some_and(|s| s.ends_with('\n')) {
        block.insert_str(0, newline);
    }
    block.push_str(&moved.join(newline));
    if at < text.len() || text.ends_with('\n') {
        block.push_str(newline);
    }
    Edit { range: at..at, text: block }
}

fn append_after_edit(text: &str, edit: Edit, heading: Option<&str>, moved: &[String]) -> Edit {
    let mut updated = text.to_owned();
    updated.replace_range(edit.range, &edit.text);
    let append = insert(&updated, heading, moved);
    updated.replace_range(append.range, &append.text);
    Edit { range: 0..text.len(), text: updated }
}

impl Workspace {
    pub(super) fn archive_done_tasks(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.active_note() else { return };
        self.apply_line_changes(BTreeMap::from([(path, Changes::new())]), true, cx);
    }

    pub(super) fn apply_line_changes(
        &mut self,
        grouped: BTreeMap<VaultPath, Changes>,
        all: bool,
        cx: &mut Context<Self>,
    ) {
        let target = self
            .settings
            .as_ref()
            .and_then(|(_, s)| s.tasks.get("archive_target")?.as_str())
            .unwrap_or_default()
            .trim();
        if all && target.is_empty() {
            return;
        }
        let heading = target.starts_with("## ").then_some(target);
        let destination =
            VaultPath::new(target).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("md")));
        let closed = |symbol| matches!(self.tasks.statuses.kind(symbol), StatusType::Done | StatusType::Cancelled);
        let mut planned = Vec::new();
        let mut moved = Vec::new();
        for (path, mut changes) in grouped {
            let Some(text) = self.task_source(&path, cx) else { return self.apply_task_edits(None, cx) };
            if !target.is_empty() && destination.as_ref() != Some(&path) {
                let mut index = Index {
                    dialect: self.tasks.index.dialect,
                    filter: self.tasks.index.filter.clone(),
                    ..Default::default()
                };
                index.add(&path, &text);
                let archived = heading.and_then(|h| section(&text, h));
                for item in index.items {
                    if archived.as_ref().is_some_and(|r| r.contains(&item.line)) {
                        continue;
                    }
                    if all {
                        if !closed(item.task.status) {
                            continue;
                        }
                        changes.insert(item.line, (item.markdown.clone(), String::new()));
                        moved.push(item.markdown);
                    } else {
                        let Some((_, replacement)) = changes.get_mut(&item.line) else { continue };
                        if closed(item.task.status) {
                            continue;
                        }
                        // Recurrence can place the open successor on either side of the completed task.
                        let (done, keep): (Vec<_>, Vec<_>) = replacement
                            .lines()
                            .partition(|s| line::parse(s, index.dialect, "").is_some_and(|t| closed(t.status)));
                        if done.is_empty() {
                            continue;
                        }
                        moved.extend(done.into_iter().map(str::to_owned));
                        *replacement = keep.join("\n");
                    }
                    for (n, raw) in item.continuation.into_iter().enumerate() {
                        changes.insert(item.line + n + 1, (raw.clone(), String::new()));
                        moved.push(raw);
                    }
                }
            }
            if changes.is_empty() {
                continue;
            }
            let Some(mut edit) = replace_lines(&text, &changes) else { return self.apply_task_edits(None, cx) };
            if heading.is_some() && !moved.is_empty() {
                edit = append_after_edit(&text, edit, heading, &moved);
                moved.clear();
            }
            planned.push((path, text, edit));
        }
        // Write the destination first; never delete from a source if the archive cannot be saved.
        if !moved.is_empty() {
            let Some(path) = destination else {
                return self.report("Use a Markdown note path or ## Heading for the archive", cx);
            };
            if let Some(i) = planned.iter().position(|(p, _, _)| p == &path) {
                let (_, text, edit) = planned.remove(i);
                let combined = append_after_edit(&text, edit, None, &moved);
                planned.insert(0, (path, text, combined));
            } else if let Some(text) = self.task_source(&path, cx) {
                let append = insert(&text, None, &moved);
                planned.insert(0, (path, text, append));
            } else {
                let text = moved.join("\n");
                if let Err(error) = self.session.vault().create_new(&path, &text) {
                    return self.report(format!("Cannot create {path}: {error}"), cx);
                }
                self.saved_document(path, text, TabWrite::Written, cx);
            }
        }
        self.apply_task_edits(Some(planned), cx);
    }
}

#[cfg(test)]
#[path = "task_archive_tests.rs"]
mod tests;
