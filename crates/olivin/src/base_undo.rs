//! Undo and redo of what was changed in a base.

use std::io;
use std::time::Instant;

use gpui::{EntityId, KeyDownEvent};
use olivin_core::Edit;
use olivin_vault::Trash;

use super::*;

/// Typing into one field, or dragging one column, within this time is one step.
const MERGE: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq)]
pub(in crate::workspace) enum Step {
    /// The text of a file; `None` is a file that is not there.
    Write {
        path: VaultPath,
        before: Option<String>,
        after: Option<String>,
    },
    /// The body of a `base` fence in a note; `ordinal` says which one.
    Block {
        path: VaultPath,
        ordinal: usize,
        before: String,
        after: String,
    },
    Move {
        from: VaultPath,
        to: VaultPath,
    },
}

impl Step {
    /// Whether the change leaves everything as it was.
    fn nothing(&self) -> bool {
        match self {
            Self::Write { before, after, .. } => before == after,
            Self::Block { before, after, .. } => before == after,
            Self::Move { .. } => false,
        }
    }

    /// Whether both changes are of the same thing, so one step keeps only the last text.
    fn same_as(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Write { path, .. }, Self::Write { path: other, .. }) => path == other,
            (Self::Block { path, ordinal, .. }, Self::Block { path: other_path, ordinal: other_ordinal, .. }) => {
                path == other_path && ordinal == other_ordinal
            }
            _ => false,
        }
    }

    /// Takes the text `newer` left, after a change of the same thing.
    fn end_with(&mut self, newer: Self) {
        match (self, newer) {
            (Self::Write { after, .. }, Self::Write { after: newer, .. }) => *after = newer,
            (Self::Block { after, .. }, Self::Block { after: newer, .. }) => *after = newer,
            _ => {}
        }
    }
}

#[derive(Default)]
pub(in crate::workspace) struct History {
    undo: Vec<Vec<Step>>,
    redo: Vec<Vec<Step>>,
    /// The last step still takes changes: they were made in the same update.
    open: bool,
    /// What the next change may be merged with.
    pub(in crate::workspace) merge: Option<String>,
    last: Option<(String, Instant)>,
}

impl History {
    /// Adds a change; `true` when it began a step that has to be closed later.
    fn record(&mut self, step: Step, now: Instant) -> bool {
        self.redo.clear();
        let key = self.merge.take();
        let merged = key.as_ref().is_some_and(|key| {
            self.last.as_ref().is_some_and(|(last, at)| last == key && now.duration_since(*at) < MERGE)
        });
        self.last = key.map(|key| (key, now));
        let began = !self.open && !merged;
        if began {
            self.undo.push(Vec::new());
            self.open = true;
        }
        let Some(steps) = self.undo.last_mut() else { return began };
        // Several changes of one thing in a step are one change: the first text and the last.
        if let Some(old) = steps.iter_mut().find(|old| old.same_as(&step)) {
            old.end_with(step);
        } else {
            steps.push(step);
        }
        began
    }
}

impl Workspace {
    /// Notes a change made in the base `id`.
    pub(in crate::workspace) fn record_base_change(&mut self, id: EntityId, step: Step, cx: &mut Context<Self>) {
        if step.nothing() {
            return;
        }
        let now = cx.background_executor().now();
        let Some(base) = self.base_mut(id) else { return };
        if base.history.record(step, now) {
            // Everything the same update changes is queued before this runs.
            let this = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = this.update(cx, |this, _| {
                    if let Some(base) = this.base_mut(id) {
                        base.history.open = false;
                    }
                });
            });
        }
    }

    /// `secondary-z` and `secondary-shift-z` on a base. `true` when the key was one of them.
    pub(in crate::workspace) fn base_undo_key(
        &mut self,
        id: EntityId,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let modifiers = event.keystroke.modifiers;
        if !modifiers.secondary() || modifiers.alt || !event.keystroke.key.eq_ignore_ascii_case("z") {
            return false;
        }
        self.step_base(id, !modifiers.shift, window, cx);
        true
    }

    pub(in crate::workspace) fn step_base(
        &mut self,
        id: EntityId,
        undo: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(base) = self.base_mut(id) else { return };
        let history = &mut base.history;
        history.open = false;
        history.last = None;
        let Some(mut steps) = (if undo { history.undo.pop() } else { history.redo.pop() }) else { return };
        if undo {
            steps.reverse();
        }
        let mut done = Vec::new();
        let mut refused = Vec::new();
        for step in steps {
            match self.apply_step(&step, undo, window, cx) {
                Ok(()) => done.push(step),
                Err(reason) => refused.push(reason),
            }
        }
        if undo {
            done.reverse();
        }
        if !done.is_empty()
            && let Some(base) = self.base_mut(id)
        {
            let history = &mut base.history;
            if undo { history.redo.push(done) } else { history.undo.push(done) }
        }
        if !refused.is_empty() {
            let word = if undo { "undone" } else { "redone" };
            self.report(format!("not {word}: {}", refused.join("; ")), cx);
        }
        cx.notify();
    }

    fn apply_step(
        &mut self,
        step: &Step,
        undo: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        match step {
            Step::Move { from, to } => {
                let (now, then) = if undo { (to, from) } else { (from, to) };
                let has = |path: &VaultPath| self.session.entries().iter().any(|entry| &entry.path == path);
                if !has(now) || has(then) {
                    return Err(format!("{now} changed since"));
                }
                self.relocate_result(now, then, "move", cx).map(|_| ())
            }
            Step::Block { path, ordinal, before, after } => {
                let (expected, wanted) = if undo { (after, before) } else { (before, after) };
                let Some(editor) = self.open_editor(path).cloned() else {
                    return Err(format!("{path} changed since"));
                };
                let block = editor
                    .read(cx)
                    .host_blocks()
                    .into_iter()
                    .filter(|block| block.language == "base")
                    .nth(*ordinal)
                    .filter(|block| &block.text == expected)
                    .ok_or_else(|| format!("{path} changed since"))?;
                // A text written in an empty block needs the line break its fence takes away.
                let text =
                    if block.range.is_empty() && !wanted.is_empty() { format!("{wanted}\n") } else { wanted.clone() };
                if text == block.text {
                    return Ok(());
                }
                let edit = Edit { range: block.range, text };
                if !editor.update(cx, |editor, cx| editor.edit(&edit, cx)) {
                    return Err(format!("{path} changed since"));
                }
                // The editor's change tells the tab, which reads the block again and queries it.
                Ok(())
            }
            Step::Write { path, before, after } => {
                let (expected, wanted) = if undo { (after, before) } else { (before, after) };
                let current = self.base_file_text(path, cx)?;
                if &current != expected {
                    return Err(format!("{path} changed since"));
                }
                match wanted {
                    None => self.delete_with_result(path, Trash::Vault, window, cx),
                    Some(text) => self.put_base_text(path, current.as_deref(), text, cx),
                }
            }
        }
    }

    /// The text of a file as it is now: of its editor when one is open.
    pub(in crate::workspace) fn base_file_text(&self, path: &VaultPath, cx: &App) -> Result<Option<String>, String> {
        if let Some(editor) = self.open_editor(path) {
            return Ok(Some(editor.read(cx).text().to_owned()));
        }
        match self.session.vault().read(path) {
            Ok(text) => Ok(Some(text)),
            Err(VaultError::Io(error)) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(format!("{path}: {error}")),
        }
    }

    fn put_base_text(
        &mut self,
        path: &VaultPath,
        current: Option<&str>,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if let Some(editor) = self.open_editor(path).cloned() {
            editor.update(cx, |editor, cx| {
                let edit = Edit { range: 0..editor.text().len(), text: text.to_owned() };
                editor.edit(&edit, cx);
            });
            return Ok(());
        }
        let result = self.write_tab(path, current, text, cx).map_err(|error| format!("cannot save {path}: {error}"))?;
        if super::is_base(path) {
            let target = Target::File(path.clone());
            self.set_save_base(&target, text);
            self.update_save_state(&target, |save| save.saved(true));
            self.saved_document(path.clone(), text.to_owned(), result, cx);
            self.reload_base(path, text, cx);
        } else {
            self.saved_document(path.clone(), text.to_owned(), result, cx);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "base_undo_tests.rs"]
mod base_undo_tests;
