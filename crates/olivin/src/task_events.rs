use super::super::{TabWrite, task_state::TaskState};
use super::{TabKind, Target, Workspace, index};
use chrono::Local;
use gpui::{AnyWindowHandle, App, Context, Entity, Window, prelude::*};
use olivin_core::{Edit, VaultPath};
use olivin_task_view::{TaskEvent, TaskRef, results::ResultsView};
use olivin_tasks::{TaskLine, TaskNote, line, notes, query};
use std::collections::BTreeMap;

impl TaskState {
    pub(in super::super) fn results(
        &self,
        source: &str,
        file: Option<(&VaultPath, &str)>,
        window: AnyWindowHandle,
        cx: &mut Context<Workspace>,
    ) -> Entity<ResultsView> {
        let mut defaults = self.defaults.clone();
        defaults.today = Local::now().date_naive();
        if let Some((path, text)) = file {
            defaults.file = Some(path.clone());
            defaults.properties = index::properties(text);
        }
        let (q, errors) = match query::parse(source, &defaults) {
            Ok(q) => (q, None),
            Err(errors) => (query::Query::default(), Some(errors)),
        };
        let results = q.run(&self.index.items, &self.query_context());
        let view = cx.new(|cx| {
            let mut view = ResultsView::new(results, q.layout, defaults.today, cx);
            view.configure(self.statuses.clone(), line::Postpone::default(), cx);
            if let Some(errors) = errors {
                view.set_errors(&errors, cx);
            }
            view
        });
        let workspace = cx.weak_entity();
        App::subscribe(cx, &view, move |_, event: &TaskEvent, cx| {
            let _ = window.update(cx, |_, window, cx| {
                let _ = workspace.update(cx, |this, cx| this.task_event(event.clone(), window, cx));
            });
        })
        .detach();
        view
    }

    pub(super) fn query_context(&self) -> query::Context<'static> {
        query::Context { statuses: self.statuses.clone(), ..Default::default() }
    }
}

fn replace_lines(text: &str, changes: &BTreeMap<usize, (String, String)>) -> Option<Edit> {
    let mut offset = 0;
    let mut edits = Vec::new();
    for (number, raw) in text.split_inclusive('\n').enumerate() {
        if let Some((expected, replacement)) = changes.get(&number) {
            let old = raw.trim_end_matches(['\r', '\n']);
            if old != expected {
                return None;
            }
            let newline = if raw.ends_with("\r\n") { "\r\n" } else { "\n" };
            let mut end = offset + old.len();
            if replacement.is_empty() {
                end = offset + raw.len();
            }
            edits.push(Edit { range: offset..end, text: replacement.replace('\n', newline) });
        }
        offset += raw.len();
    }
    if changes.len() != edits.len() {
        return None;
    }
    let start = edits.first()?.range.start;
    let range = start..edits.last()?.range.end;
    let mut result = text.get(range.clone())?.to_owned();
    for edit in edits.into_iter().rev() {
        result.replace_range(edit.range.start - start..edit.range.end - start, &edit.text);
    }
    Some(Edit { range, text: result })
}

impl Workspace {
    fn linked_dates(&self) -> bool {
        self.settings.as_ref().and_then(|(_, s)| s.tasks.get("date_format")?.as_str()) == Some("[[YYYY-MM-DD]]")
    }

    pub(super) fn task_event(&mut self, event: TaskEvent, window: &mut Window, cx: &mut Context<Self>) {
        let today = Local::now().date_naive();
        let statuses = &self.tasks.statuses;
        let options = &self.tasks.options;
        match event {
            TaskEvent::Open { path, line, new_tab } => {
                if new_tab {
                    self.open_menu_tab(&path, window, cx);
                } else {
                    self.open_path(&path, window, cx);
                }
                if let Some(n) = line
                    && let Some(tab) = self.tab_of(&Target::File(path)).and_then(|i| self.tabs.get(i))
                    && let TabKind::Note(editor) = &tab.kind
                {
                    editor.update(cx, |e, cx| {
                        let offset = e.text().split_inclusive('\n').take(n).map(str::len).sum();
                        e.move_to(offset, cx);
                    });
                }
            }
            TaskEvent::OpenSide(path) => self.open_file(&path, true, window, cx),
            TaskEvent::OpenWindow(path) => self.open_menu_tab(&path, window, cx),
            TaskEvent::EditNote(path, note)
                if self.tasks.dialog.is_none() && self.tasks.index.notes.get(&path) == Some(&note) =>
            {
                self.note_dialog(Some(path), note, window, cx)
            }
            TaskEvent::EditNote(path, note) => self.edit_task_notes(vec![(path, note)], cx),
            TaskEvent::EditNotes(edits) => self.edit_task_notes(edits, cx),
            TaskEvent::EditLines(edits) => {
                self.edit_task_lines(edits.into_iter().map(|(r, t)| (r, vec![t])).collect(), cx)
            }
            TaskEvent::Edit(r, task)
                if self.tasks.dialog.is_none()
                    && line::parse(&r.text, self.tasks.index.dialect, &self.tasks.index.filter).as_ref()
                        == Some(&task) =>
            {
                self.line_dialog(Some(r), task, window, cx)
            }
            TaskEvent::Edit(r, task) => self.edit_task_lines(vec![(r, vec![task])], cx),
            TaskEvent::Toggle(ref r) | TaskEvent::SetStatus(ref r, _) | TaskEvent::Postpone(ref r, _) => {
                let Some(task) = line::parse(&r.text, self.tasks.index.dialect, &self.tasks.index.filter) else {
                    return;
                };
                let changes = match event {
                    TaskEvent::SetStatus(_, symbol) => line::set_status(&task, symbol, statuses, today, options),
                    TaskEvent::Postpone(_, day) => {
                        let Some((field, _)) = line::postpone_target(&task, statuses, today, line::Postpone::default())
                        else {
                            return;
                        };
                        vec![line::change_date(&task, field, line::DateCommand::Set(day), statuses)]
                    }
                    _ => line::toggle(&task, statuses, today, options),
                };
                self.edit_task_lines(vec![(r.clone(), changes)], cx);
            }
            TaskEvent::Timer(path, start) => self.task_timer(path, start, cx),
            TaskEvent::CreateNote(note) if self.tasks.dialog.is_none() => self.note_dialog(None, note, window, cx),
            TaskEvent::CreateNote(note) => self.create_task_note(note, window, cx),
            TaskEvent::Create(task) => {
                if let Some(tab) = self.active.and_then(|i| self.tabs.get(i))
                    && let TabKind::Note(editor) = &tab.kind
                {
                    editor.update(cx, |e, cx| {
                        e.edit(
                            &Edit {
                                range: e.selection(),
                                text: line::write_formatted(&task, self.tasks.index.dialect, self.linked_dates()),
                            },
                            cx,
                        );
                    });
                }
            }
        }
    }

    pub(in crate::workspace) fn edit_task_lines(
        &mut self,
        edits: Vec<(TaskRef, Vec<TaskLine>)>,
        cx: &mut Context<Self>,
    ) {
        let mut grouped = BTreeMap::<_, BTreeMap<_, _>>::new();
        for (r, tasks) in edits {
            let dialect = line::dialect(&r.text, self.tasks.index.dialect);
            let text = tasks
                .iter()
                .map(|t| line::write_formatted(t, dialect, self.linked_dates()))
                .collect::<Vec<_>>()
                .join("\n");
            grouped.entry(r.path).or_default().insert(r.line, (r.text, text));
        }
        let planned = grouped
            .into_iter()
            .map(|(path, changes)| {
                let text = self.task_source(&path, cx)?;
                let edit = replace_lines(&text, &changes)?;
                Some((path, text, edit))
            })
            .collect();
        self.apply_task_edits(planned, cx);
    }

    pub(super) fn edit_task_notes(&mut self, edits: Vec<(VaultPath, TaskNote)>, cx: &mut Context<Self>) {
        let planned = edits
            .into_iter()
            .map(|(path, task)| {
                let text = self.task_source(&path, cx)?;
                let range = index::front(&text)?;
                let yaml = text.get(range.clone())?;
                let fields = &self.tasks.index.fields;
                let mut current = notes::read(yaml, fields);
                if current.title.is_empty() {
                    current.title = path.stem().into();
                }
                if self.tasks.index.notes.get(&path) != Some(&current) {
                    return None;
                }
                let updated = notes::write_named(&task, &path, fields, yaml);
                Some((path, text, Edit { range, text: updated }))
            })
            .collect();
        self.apply_task_edits(planned, cx);
    }

    fn apply_task_edits(&mut self, planned: Option<Vec<(VaultPath, String, Edit)>>, cx: &mut Context<Self>) {
        let Some(planned) = planned else { return self.report("Task changed; refresh and try again", cx) };
        for (path, mut text, edit) in planned {
            if let Some(tab) = self.tab_of(&Target::File(path.clone())).and_then(|i| self.tabs.get(i))
                && let TabKind::Note(editor) = &tab.kind
            {
                editor.update(cx, |editor, cx| editor.edit(&edit, cx));
                self.tasks_changed(&[path], false, cx);
            } else {
                let old = text.clone();
                text.replace_range(edit.range, &edit.text);
                if let Err(error) = self.session.vault().replace(&path, &old, &text) {
                    return self.report(format!("Cannot save {path}: {error}"), cx);
                }
                self.saved_document(path, text, TabWrite::Written, cx);
            }
        }
    }
}

#[cfg(test)]
#[path = "task_events_tests.rs"]
mod task_events_tests;
