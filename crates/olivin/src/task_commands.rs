use super::{TabKind, Target, Workspace, index, search::Search};
use chrono::{Local, TimeDelta, Utc};
use gpui::{Context, DismissEvent, Entity, EventEmitter, Focusable, Render, Window, prelude::*};
use olivin_core::VaultPath;
use olivin_editor::{EditorEvent, SuggestKind};
use olivin_task_view::{TaskEvent, TaskRef, dialog::TaskDialog, note_dialog::TaskNoteDialog};
use olivin_tasks::{
    Priority, TaskLine, TaskNote,
    line::{self, DateCommand, DateField},
    notes, time,
};

#[path = "task_backup_apply.rs"]
mod task_backup_apply;
#[path = "task_backup_preview.rs"]
mod task_backup_preview;
#[path = "task_backup_restore.rs"]
mod task_backup_restore;
#[path = "task_backup_selection.rs"]
mod task_backup_selection;
#[path = "task_mdbase.rs"]
mod task_mdbase;
#[path = "task_mdbase_backup.rs"]
mod task_mdbase_backup;
#[path = "task_mdbase_repair.rs"]
mod task_mdbase_repair;
#[path = "task_repair_dialog.rs"]
mod task_repair_dialog;
#[path = "task_type_config.rs"]
mod task_type_config;
#[path = "task_type_create.rs"]
mod task_type_create;
#[path = "task_type_document.rs"]
mod task_type_document;
#[path = "task_type_fields.rs"]
mod task_type_fields;
#[path = "task_type_match.rs"]
mod task_type_match;
#[path = "task_type_path.rs"]
mod task_type_path;
#[path = "task_type_plan.rs"]
mod task_type_plan;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Operation {
    Priority(Priority),
    Raise,
    Lower,
    Set(DateField, i64, bool),
    Shift(DateField, i32),
    Remove(DateField),
    Edit,
    CreateNote,
    EditNote,
    Timer,
    Archive,
    Status,
    NotePriority,
    DueToday,
    ScheduleToday,
    Search,
    Export,
    Refresh,
    ArchiveDone,
    CheckCollection,
    GenerateType,
    RepairNote,
    PreviewUpgrade,
    PreviewRestore,
}

impl Workspace {
    pub(super) fn task_command(&mut self, op: Operation, window: &mut Window, cx: &mut Context<Self>) {
        let today = Local::now().date_naive();
        match op {
            Operation::Export => return self.export_tasks(true, cx),
            Operation::Refresh => return self.refresh_feeds(cx),
            Operation::ArchiveDone => return self.archive_done_tasks(cx),
            Operation::GenerateType => return self.preview_task_type(window, cx),
            Operation::CheckCollection => return self.check_task_mdbase(cx),
            Operation::PreviewRestore => return self.preview_task_mdbase_restore(window, cx),
            Operation::PreviewUpgrade => return self.preview_task_mdbase_upgrade(window, cx),
            Operation::RepairNote => return self.repair_task_note(window, cx),
            Operation::Search => {
                let search = cx.new(|cx| Search::new(self, cx));
                self.show_task_dialog(search, window, cx);
                return;
            }
            Operation::CreateNote => return self.note_dialog(None, TaskNote::default(), window, cx),
            Operation::EditNote
            | Operation::Timer
            | Operation::Archive
            | Operation::Status
            | Operation::NotePriority
            | Operation::DueToday
            | Operation::ScheduleToday => {
                let Some(path) = self.active_note() else { return };
                let Some(mut note) = self.tasks.index.notes.get(&path).cloned() else {
                    return self.report("Open a task note first", cx);
                };
                match op {
                    Operation::Timer => {
                        return self.task_timer(path, !note.time_entries.iter().any(|e| e.end.is_none()), cx);
                    }
                    Operation::Archive => note.archived = !note.archived,
                    Operation::DueToday => note.due = Some(today.to_string()),
                    Operation::ScheduleToday => note.scheduled = Some(today.to_string()),
                    Operation::NotePriority => {
                        let priorities = notes::priorities();
                        if let Some(next) =
                            notes::next_status(&priorities, &note.priority).or_else(|| priorities.first())
                        {
                            note.priority.clone_from(&next.value);
                        }
                    }
                    Operation::Status => {
                        if let Some(next) = notes::next_status(&notes::statuses(), &note.status) {
                            note.status.clone_from(&next.value);
                        }
                    }
                    _ => return self.note_dialog(Some(path), note, window, cx),
                }
                self.edit_task_notes(vec![(path, note)], cx);
                return;
            }
            _ => (),
        }
        let Some(path) = self.active_note() else { return };
        let Some(tab) = self.active.and_then(|i| self.tabs.get(i)) else { return };
        let TabKind::Note(editor) = &tab.kind else { return };
        let selection = editor.read(cx).selection();
        let text = editor.read(cx).text();
        let mut current = index::Index {
            dialect: self.tasks.index.dialect,
            filter: self.tasks.index.filter.clone(),
            ..Default::default()
        };
        current.add(&path, text);
        let mut items = current.items.into_iter().peekable();
        let mut edits = Vec::new();
        let mut offset = 0;
        for (number, raw) in text.split_inclusive('\n').enumerate() {
            let start = offset;
            offset += raw.len();
            let Some(item) = items.next_if(|i| i.line == number) else { continue };
            if offset <= selection.start || start > selection.end || (!selection.is_empty() && start == selection.end) {
                continue;
            }
            let r = TaskRef { path: path.clone(), line: number, text: item.markdown };
            let task = &item.task;
            let statuses = &self.tasks.statuses;
            let changed = match op {
                Operation::Edit => return self.line_dialog(Some(r), item.task, window, cx),
                Operation::Raise => line::priority_up(task),
                Operation::Lower => line::priority_down(task),
                Operation::Priority(p) => line::set_priority(task, p),
                Operation::Set(field, days, add) => {
                    let Some(day) = today.checked_add_signed(TimeDelta::days(days)) else { continue };
                    line::change_date(
                        task,
                        field,
                        if add { DateCommand::Add(day) } else { DateCommand::Set(day) },
                        statuses,
                    )
                }
                Operation::Shift(field, days) => line::change_date(task, field, DateCommand::Shift(days), statuses),
                Operation::Remove(field) => line::change_date(task, field, DateCommand::Remove, statuses),
                _ => continue,
            };
            if changed != *task {
                edits.push((r, vec![changed]));
            }
        }
        if op == Operation::Edit {
            let task = line::create(
                text.get(selection).unwrap_or_default(),
                &self.tasks.index.filter,
                today,
                &self.tasks.options,
            );
            self.line_dialog(None, task, window, cx);
        } else if !edits.is_empty() {
            self.edit_task_lines(edits, cx);
        }
    }

    pub(super) fn task_timer(&mut self, path: VaultPath, start: bool, cx: &mut Context<Self>) {
        let Some(mut note) = self.tasks.index.notes.get(&path).cloned() else { return };
        let changed = if start { time::start(&mut note, Utc::now()) } else { time::stop(&mut note, Utc::now()) };
        if changed {
            self.edit_task_notes(vec![(path, note)], cx);
        }
    }

    pub(super) fn line_dialog(
        &mut self,
        r: Option<TaskRef>,
        task: TaskLine,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let from = r.as_ref().map(|source| source.path.clone()).or_else(|| self.active_note());
        let view = cx.new(|cx| {
            let mut view = TaskDialog::new(r, task, &self.tasks.statuses, Local::now().date_naive(), cx);
            view.options = self.tasks.options;
            view.set_candidates(
                self.tasks
                    .index
                    .items
                    .iter()
                    .map(|i| (TaskRef { path: i.path.clone(), line: i.line, text: i.markdown.clone() }, i.task.clone()))
                    .collect(),
                cx,
            );
            view
        });
        if let (Some(from), Some(editor)) = (from, view.read(cx).description_editor().cloned()) {
            cx.subscribe(&editor, move |this, editor, event, cx| {
                let EditorEvent::Suggest(Some(request)) = event else { return };
                if !matches!(request.kind, SuggestKind::Link | SuggestKind::Tag) {
                    return;
                }
                let recent: Vec<_> = this.history.recent().filter_map(Target::path).cloned().collect();
                let mut suggestions = std::mem::take(&mut this.suggestions);
                let rows = suggestions.answer(&this.session, &from, request, &recent, this.new_link(), |path| {
                    this.note_text(path, cx).ok()
                });
                this.suggestions = suggestions;
                editor.update(cx, |editor, cx| editor.set_suggestions(request, rows, cx));
            })
            .detach();
        }
        self.show_task_dialog(view, window, cx);
    }

    pub(super) fn note_dialog(
        &mut self,
        path: Option<VaultPath>,
        mut task: TaskNote,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if path.is_none() {
            if task.status.is_empty() {
                task.status = "open".into();
            }
            if let notes::Identifier::Tag(tag) = &self.tasks.index.identifier
                && !task.tags.contains(tag)
            {
                task.tags.push(tag.clone());
            }
        }
        let first_weekday = self.task_week_start();
        let view = cx.new(|cx| {
            let mut dialog = TaskNoteDialog::new(
                path,
                task,
                &self.tasks.index.fields,
                &Default::default(),
                Local::now().date_naive(),
                cx,
            );
            dialog.first_weekday = first_weekday;
            dialog
        });
        self.show_task_dialog(view, window, cx);
    }

    fn show_task_dialog<V: Render + Focusable + EventEmitter<TaskEvent> + EventEmitter<DismissEvent> + 'static>(
        &mut self,
        view: Entity<V>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.subscribe_in(&view, window, |this, _, _: &DismissEvent, window, cx| this.close_task_dialog(window, cx))
            .detach();
        cx.subscribe_in(&view, window, |this, _, event: &TaskEvent, window, cx| {
            this.task_event(event.clone(), window, cx);
            this.close_task_dialog(window, cx);
        })
        .detach();
        window.focus(&view.focus_handle(cx));
        self.tasks.dialog = Some(view.into());
        cx.notify();
    }

    fn close_task_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tasks.dialog = None;
        self.focus_active(window, cx);
        cx.notify();
    }

    pub(super) fn create_task_note(&mut self, task: TaskNote, window: &mut Window, cx: &mut Context<Self>) {
        let details = self
            .tasks
            .dialog
            .as_ref()
            .and_then(|d| d.clone().downcast::<TaskNoteDialog>().ok())
            .map(|d| d.read(cx).details().to_owned())
            .unwrap_or_default();
        match self.new_task_note(task, &details, cx) {
            Ok(path) => self.open_path(&path, window, cx),
            Err(error) => self.report(error, cx),
        }
    }

    /// Writes a new task note into the folder of the setting.
    pub(super) fn new_task_note(
        &mut self,
        mut task: TaskNote,
        details: &str,
        cx: &mut Context<Self>,
    ) -> Result<VaultPath, String> {
        match &self.tasks.index.identifier {
            notes::Identifier::Tag(tag) => {
                if !task.tags.contains(tag) {
                    task.tags.push(tag.clone());
                }
            }
            notes::Identifier::Property { key, value } => {
                task.extra.insert(key.clone(), value.clone().into());
            }
        }
        let folder = self
            .settings
            .as_ref()
            .and_then(|(_, s)| s.task_notes.get("folder"))
            .and_then(|v| v.as_str())
            .and_then(VaultPath::new);
        let title = task.title.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "-");
        let stem = if title.trim().is_empty() { "Task" } else { title.trim() };
        let yaml = notes::write(&task, &self.tasks.index.fields, "");
        let text = format!("---\n{yaml}---\n{details}");
        let (path, change) = self
            .session
            .create_numbered(folder.as_ref(), stem, "md", &text)
            .map_err(|error| format!("Cannot create task note: {error}"))?;
        self.wrote_file(&path, &text, cx);
        self.changed(change, cx);
        self.tasks_changed(std::slice::from_ref(&path), false, cx);
        Ok(path)
    }
}
