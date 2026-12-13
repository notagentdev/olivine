//! The state of tasks in the workspace: the task index, timers, reminders, the Pomodoro, the dialogs over the
//! window (`docs/contracts.md`, "Stage 15", "olivin: the task index and the wiring"). Declared by the orchestrator
//! with stub bodies; the tasks app worker fills it and keeps the signatures.

use chrono::{DateTime, Utc};
use gpui::{AnyElement, App, Context, IntoElement, Window};

use super::Workspace;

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
    pub(super) zone: chrono_tz::Tz,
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
}
