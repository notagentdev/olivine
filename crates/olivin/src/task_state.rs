//! The state of tasks in the workspace: the task index, timers, reminders, the Pomodoro, the dialogs over the
//! window (`docs/contracts.md`, "Stage 15", "olivin: the task index and the wiring"). Declared by the orchestrator
//! with stub bodies; the tasks app worker fills it and keeps the signatures.

use chrono::{DateTime, Utc};
use gpui::{AnyElement, App, Context, Entity, IntoElement, Window};
use olivin_editor::{Editor, SuggestKind, SuggestRequest, Suggestion};
use olivin_task_view::TaskRef;
use olivin_tasks::line;

use super::{TabKind, Workspace, task_tab::index::Index};

/// One change of time blocks: each note with its text before and after, and whether the change made the note.
pub(super) type Step = Vec<(olivin_core::VaultPath, String, String, bool)>;

/// Everything of tasks the workspace keeps. Declared; the worker fills it.
#[derive(Default)]
pub(crate) struct TaskState {
    pub(super) index: super::task_tab::index::Index,
    pub(super) statuses: olivin_tasks::StatusSet,
    pub(super) options: olivin_tasks::line::Settings,
    pub(super) defaults: olivin_tasks::query::Defaults,
    pub(super) pomodoro: olivin_tasks::time::Pomodoro,
    pub(super) history: olivin_tasks::time::History,
    pub(super) dialog: Option<gpui::AnyView>,
    pub(super) seen: std::collections::HashSet<olivin_tasks::time::Notice>,
    pub(super) last_tick: Option<DateTime<Utc>>,
    pub(super) feeds: Vec<olivin_tasks::ics::Event>,
    pub(super) feed_generation: u64,
    pub(super) last_export: Option<DateTime<Utc>>,
    pub(super) last_caldav: Option<DateTime<Utc>>,
    pub(super) caldav_running: bool,
    pub(super) zone: chrono_tz::Tz,
    pub(super) blocks: std::collections::BTreeMap<olivin_core::VaultPath, Vec<olivin_tasks::time::TimeBlock>>,
    pub(super) block_undo: Vec<Step>,
    pub(super) block_redo: Vec<Step>,
    /// The task note the Pomodoro tracks time on, and the lengths to take back after a session of its own length.
    pub(super) pomodoro_task: Option<olivin_core::VaultPath>,
    pub(super) pomodoro_usual: Option<olivin_tasks::time::Intervals>,
    pub(super) webhooks: super::task_tab::webhooks::Webhooks,
    pub(super) calendars: super::task_tab::calendars::CalendarState,
    pub(super) http: Option<super::task_tab::http::Host>,
    /// The port the server could not take, so it is not tried every second.
    pub(super) http_failed: Option<u16>,
}

impl TaskState {
    /// The entry of the status bar (a running timer or Pomodoro), if any.
    pub(crate) fn status(&self) -> Option<String> {
        if let Some(end) = self.pomodoro.finish {
            let left = (end - Utc::now()).num_seconds().max(0);
            return Some(format!("{:?} {}:{:02}", self.pomodoro.phase, left / 60, left % 60));
        }
        self.index.notes.values().find_map(|note| {
            note.time_entries
                .iter()
                .find(|e| e.end.is_none())
                .and_then(|e| e.start.parse::<DateTime<Utc>>().ok())
                .map(|start| format!("{} · {} min", note.title, (Utc::now() - start).num_minutes()))
        })
    }
}

impl Workspace {
    /// What tasks draw over the window (the task dialog, the task note dialog, notices), if anything.
    pub(super) fn task_overlay(&self, _window: &mut Window, _cx: &mut Context<Self>) -> Option<AnyElement> {
        self.tasks.dialog.clone().map(IntoElement::into_any_element)
    }

    /// The entry of tasks in the status bar.
    pub(super) fn task_status(&self, _cx: &App) -> Option<String> {
        self.tasks.status()
    }

    pub(super) fn connect_note_tasks(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(TabKind::Note(editor)) = self.tabs.get(index).map(|tab| &tab.kind) else { return };
        let statuses = self.tasks.statuses.statuses.iter().map(|s| (s.symbol, s.name.clone())).collect();
        let on = self.settings.as_ref().and_then(|(_, s)| s.tasks.get("suggestions")?.as_bool()).unwrap_or(true);
        editor.update(cx, |editor, cx| {
            editor.set_task_statuses(statuses, cx);
            editor.set_task_suggestions(on, cx);
        });
    }

    pub(super) fn task_status_chosen(&mut self, index: usize, line: usize, symbol: char, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(index) else { return };
        let (TabKind::Note(editor), Some(path)) = (&tab.kind, tab.path()) else { return };
        // Recheck the live buffer, including Markdown exclusions, just like a task command.
        let mut current =
            Index { dialect: self.tasks.index.dialect, filter: self.tasks.index.filter.clone(), ..Default::default() };
        current.add(path, editor.read(cx).text());
        let Some(item) = current.items.into_iter().find(|item| item.line == line) else { return };
        let target = TaskRef { path: item.path, line, text: item.markdown };
        let changes = line::set_status(
            &item.task,
            symbol,
            &self.tasks.statuses,
            chrono::Local::now().date_naive(),
            &self.tasks.options,
        );
        self.edit_task_lines(vec![(target, changes)], cx);
    }

    pub(super) fn answer_task_suggestions(
        &mut self,
        view: &Entity<Editor>,
        request: &SuggestRequest,
        cx: &mut Context<Self>,
    ) {
        let SuggestKind::Task { line } = &request.kind else { return };
        let rows = self.task_suggestions(line, &request.query);
        view.update(cx, |editor, cx| editor.set_suggestions(request, rows, cx));
    }

    fn task_suggestions(&self, text: &str, query: &str) -> Vec<Suggestion> {
        let index = &self.tasks.index;
        let Some(task) = line::parse(text, index.dialect, &index.filter) else { return Vec::new() };
        let limit = |key: &str, default| {
            self.settings
                .as_ref()
                .and_then(|(_, s)| usize::try_from(s.tasks.get(key)?.as_u64()?).ok())
                .unwrap_or(default)
        };
        line::suggestions(&task, index.dialect, query, limit("suggest_min", 1), limit("suggest_max", 10))
            .into_iter()
            .map(|insert| Suggestion { label: insert.clone(), detail: None, insert, whole: None })
            .collect()
    }
}

#[cfg(test)]
#[path = "task_state_tests.rs"]
mod task_state_tests;
