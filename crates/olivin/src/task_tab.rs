//! Tasks in the app (`docs/contracts.md`, "Stage 15: tasks", "olivin: the task index and the wiring"): the task
//! index, `tasks` fences, commands, the task views as tabs, timers and reminders. Declared by the orchestrator with
//! stub bodies; the tasks app worker fills it, adds files of its own beside it, and keeps the signatures.

use chrono::{Local, Utc};
use gpui::{AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, Window, div, prelude::*};
use olivin_task_view::{
    TaskEvent,
    board::TaskBoard,
    calendar::{Mode, TaskCalendar},
    results::ResultsView,
};
#[path = "task_clock.rs"]
mod clock;
#[cfg(test)]
#[path = "task_tab_tests.rs"]
mod task_tab_tests;
use olivin_core::VaultPath;

use super::{TabKind, Target, Workspace};
use olivin_tasks::{Dialect, notes};
#[path = "task_events.rs"]
mod events;
#[path = "task_index.rs"]
pub(super) mod index;
#[cfg(test)]
#[path = "task_index_tests.rs"]
mod task_index_tests;
use crate::commands::Command;

mod actions {
    gpui::actions!(
        olivin,
        [OpenTasks, OpenTaskCalendar, OpenMiniCalendar, OpenTaskBoard, OpenAgenda, OpenPomodoro, OpenTaskStats]
    );
}

/// The commands of tasks and task notes. The worker adds the others here, with their actions in `actions`.
pub(crate) static COMMANDS: &[Command] = &[
    Command {
        id: "tasks:open-tasks",
        title: "Tasks: Open tasks view",
        key: None,
        action: || Box::new(actions::OpenTasks),
    },
    Command {
        id: "tasks:open-calendar",
        title: "Tasks: Open calendar",
        key: None,
        action: || Box::new(actions::OpenTaskCalendar),
    },
    Command {
        id: "tasks:open-mini-calendar",
        title: "Tasks: Open mini calendar",
        key: None,
        action: || Box::new(actions::OpenMiniCalendar),
    },
    Command {
        id: "tasks:open-board",
        title: "Tasks: Open task board",
        key: None,
        action: || Box::new(actions::OpenTaskBoard),
    },
    Command {
        id: "tasks:open-agenda",
        title: "Tasks: Open agenda",
        key: None,
        action: || Box::new(actions::OpenAgenda),
    },
    Command {
        id: "tasks:open-pomodoro",
        title: "Tasks: Open Pomodoro",
        key: None,
        action: || Box::new(actions::OpenPomodoro),
    },
    Command {
        id: "tasks:open-stats",
        title: "Tasks: Open statistics",
        key: None,
        action: || Box::new(actions::OpenTaskStats),
    },
];

/// Which task view a tab shows (V01).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    Tasks,
    Calendar,
    MiniCalendar,
    Kanban,
    Agenda,
    Pomodoro,
    Stats,
}

pub(crate) struct TaskTab {
    focus: FocusHandle,
    view: View,
}

enum View {
    Board(Entity<TaskBoard>),
    Calendar(Entity<TaskCalendar>),
    Results(Entity<ResultsView>, &'static str),
    Clock(Entity<clock::Clock>),
}

impl Workspace {
    /// The listeners of the actions of [`COMMANDS`] on the root of the workspace.
    pub(super) fn task_actions(root: Div, cx: &Context<Self>) -> Div {
        root.on_action(
            cx.listener(|this, _: &actions::OpenTasks, window, cx| this.open_task_view(Kind::Tasks, window, cx)),
        )
        .on_action(cx.listener(|this, _: &actions::OpenTaskCalendar, window, cx| {
            this.open_task_view(Kind::Calendar, window, cx)
        }))
        .on_action(cx.listener(|this, _: &actions::OpenMiniCalendar, window, cx| {
            this.open_task_view(Kind::MiniCalendar, window, cx)
        }))
        .on_action(
            cx.listener(|this, _: &actions::OpenTaskBoard, window, cx| this.open_task_view(Kind::Kanban, window, cx)),
        )
        .on_action(
            cx.listener(|this, _: &actions::OpenAgenda, window, cx| this.open_task_view(Kind::Agenda, window, cx)),
        )
        .on_action(
            cx.listener(|this, _: &actions::OpenPomodoro, window, cx| this.open_task_view(Kind::Pomodoro, window, cx)),
        )
        .on_action(
            cx.listener(|this, _: &actions::OpenTaskStats, window, cx| this.open_task_view(Kind::Stats, window, cx)),
        )
    }

    /// Shows the tab of a task view, opening it when it is not open (V01).
    pub(super) fn open_task_view(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        let target = Target::Tasks(kind);
        if let Some(index) = self.tab_of(&target) {
            return self.activate(index, window, cx);
        }
        if let Some((view, save)) = self.build_view(&target, false, window, cx) {
            self.push_tab(target, view, save, self.groups.focused(), window, cx);
        }
    }

    /// Called once when the vault opens: build the index, start timers and reminders.
    pub(super) fn start_tasks(&mut self, cx: &mut Context<Self>) {
        self.tasks_changed(&[], true, cx);
    }

    fn task_source(&self, path: &VaultPath, cx: &App) -> Option<String> {
        if let Some(tab) = self.tab_of(&Target::File(path.clone())).and_then(|i| self.tabs.get(i))
            && let TabKind::Note(editor) = &tab.kind
        {
            return Some(editor.read(cx).text().to_owned());
        }
        self.session.vault().read(path).ok()
    }

    /// Files changed in the vault (one batch of the watcher; `rescan` after a full rescan).
    pub(super) fn tasks_changed(&mut self, paths: &[VaultPath], rescan: bool, cx: &mut Context<Self>) {
        let state = &mut self.tasks;
        if rescan {
            let zone = self.settings.as_ref().and_then(|(_, s)| s.task_notes.get("timezone")).and_then(|v| v.as_str());
            state.zone = olivin_tasks::time::zone(
                None,
                zone,
                iana_time_zone::get_timezone().ok().and_then(|name| name.parse().ok()).unwrap_or_default(),
            );
        }
        let paths = if rescan {
            state.index = index::Index::default();
            if let Some((_, settings)) = &self.settings {
                let lines = &settings.tasks;
                let notes = &settings.task_notes;
                if lines.get("dataview").and_then(|v| v.as_bool()) == Some(true) {
                    state.index.dialect = Dialect::Dataview;
                }
                state.index.filter = lines.get("filter").and_then(|v| v.as_str()).unwrap_or_default().into();
                state.defaults.global = lines.get("query").and_then(|v| v.as_str()).unwrap_or_default().into();
                state.defaults.count_at_top = lines.get("count_at_top").and_then(|v| v.as_bool()).unwrap_or_default();
                state.options.stamp_created = lines.get("stamp_created").and_then(|v| v.as_bool()).unwrap_or_default();
                state.options.stamp_done = lines.get("stamp_done").and_then(|v| v.as_bool()).unwrap_or(true);
                state.options.stamp_cancelled = lines.get("stamp_cancelled").and_then(|v| v.as_bool()).unwrap_or(true);
                state.options.successor_below =
                    lines.get("successor_below").and_then(|v| v.as_bool()).unwrap_or_default();
                state.options.remove_scheduled =
                    lines.get("remove_scheduled").and_then(|v| v.as_bool()).unwrap_or_default();
                state.index.identifier =
                    if let Some(key) = notes.get("property").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                        notes::Identifier::Property {
                            key: key.into(),
                            value: notes.get("value").and_then(|v| v.as_str()).unwrap_or_default().into(),
                        }
                    } else {
                        notes::Identifier::Tag(
                            notes.get("tag").and_then(|v| v.as_str()).unwrap_or("task").trim_start_matches('#').into(),
                        )
                    };
            }
            self.session.file_paths()
        } else {
            let removed: std::collections::HashSet<_> = paths.iter().collect();
            state.index.items.retain(|i| !removed.contains(&i.path));
            state.index.notes.retain(|p, _| !removed.contains(p));
            paths
        };
        for path in paths.iter().filter(|p| p.kind() == olivin_core::FileKind::Note) {
            if let Some(text) = self.task_source(path, cx) {
                self.tasks.index.add(path, &text);
            }
        }
        self.tasks.statuses.add_unknown(self.tasks.index.items.iter().map(|i| i.task.status));
        self.refresh_task_tabs(cx);
        let hosts: Vec<_> =
            self.tabs.iter().enumerate().filter_map(|(i, tab)| tab.note_bases.has_tasks.then_some(i)).collect();
        for host in hosts {
            self.refresh_base_blocks(host, cx);
        }
    }

    /// The view for a task tab; `None` when it cannot be made.
    pub(super) fn build_task_tab(
        &mut self,
        kind: Kind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<TaskTab> {
        let today = Local::now().date_naive();
        let mut focus = cx.focus_handle();
        let view = match kind {
            Kind::Kanban => {
                let board = cx.new(|cx| TaskBoard::new(self.task_notes(), today, cx));
                focus = board.focus_handle(cx);
                View::Board(board)
            }
            Kind::Calendar | Kind::MiniCalendar => {
                let calendar = cx.new(|cx| {
                    let mut calendar = TaskCalendar::new(Utc::now(), self.tasks.zone, cx);
                    if kind == Kind::MiniCalendar {
                        calendar.mode = Mode::Mini;
                    }
                    calendar.set(self.task_notes(), vec![], vec![], cx);
                    calendar
                });
                focus = calendar.focus_handle(cx);
                View::Calendar(calendar)
            }
            Kind::Tasks | Kind::Agenda => {
                let query = if kind == Kind::Agenda { "not done\nhas due date\ngroup by due\nsort by due" } else { "" };
                View::Results(self.tasks.results(query, None, window.window_handle(), cx), query)
            }
            Kind::Pomodoro | Kind::Stats => {
                let workspace = cx.weak_entity();
                View::Clock(cx.new(|_| clock::Clock { workspace, stats: kind == Kind::Stats }))
            }
        };
        Some(TaskTab { focus, view })
    }

    fn task_notes(&self) -> Vec<(VaultPath, olivin_tasks::TaskNote)> {
        self.tasks.index.notes.iter().map(|(p, n)| (p.clone(), n.clone())).collect()
    }

    fn refresh_clocks(&self, cx: &mut Context<Self>) {
        for tab in &self.tabs {
            if let TabKind::Tasks(TaskTab { view: View::Clock(clock), .. }) = &tab.kind {
                clock.update(cx, |_, cx| cx.notify());
            }
        }
        cx.notify();
    }

    fn refresh_task_tabs(&self, cx: &mut Context<Self>) {
        let today = Local::now().date_naive();
        for tab in &self.tabs {
            let TabKind::Tasks(tab) = &tab.kind else { continue };
            match &tab.view {
                View::Board(board) => board.update(cx, |b, cx| b.set_notes(self.task_notes(), today, cx)),
                View::Calendar(calendar) => calendar.update(cx, |c, cx| c.set(self.task_notes(), vec![], vec![], cx)),
                View::Results(view, source) => view.update(cx, |v, cx| {
                    let defaults = olivin_tasks::query::Defaults { today, ..self.tasks.defaults.clone() };
                    match olivin_tasks::query::parse(source, &defaults) {
                        Ok(q) => v.set_results(
                            q.run(&self.tasks.index.items, &self.tasks.query_context()),
                            q.layout,
                            today,
                            cx,
                        ),
                        Err(errors) => v.set_errors(&errors, cx),
                    }
                }),
                View::Clock(_) => (),
            }
        }
    }

    pub(super) fn connect_task_tab(&self, tab: &TaskTab, window: &mut Window, cx: &mut Context<Self>) {
        match &tab.view {
            View::Board(view) => cx
                .subscribe_in(view, window, |this, _, event: &TaskEvent, window, cx| {
                    this.task_event(event.clone(), window, cx)
                })
                .detach(),
            View::Calendar(view) => cx
                .subscribe_in(view, window, |this, _, event: &TaskEvent, window, cx| {
                    this.task_event(event.clone(), window, cx)
                })
                .detach(),
            _ => (),
        }
    }
}

/// The body of a task tab.
pub(super) fn document(tab: &TaskTab, _cx: &App) -> AnyElement {
    match &tab.view {
        View::Board(view) => view.clone().into_any_element(),
        View::Calendar(view) => view.clone().into_any_element(),
        View::Results(view, _) => div().size_full().track_focus(&tab.focus).child(view.clone()).into_any_element(),
        View::Clock(view) => div().size_full().track_focus(&tab.focus).child(view.clone()).into_any_element(),
    }
}

/// What a task tab focuses.
pub(super) fn focus(tab: &TaskTab, _cx: &mut App) -> FocusHandle {
    tab.focus.clone()
}

/// The title of a task tab.
pub(super) fn title(kind: Kind) -> String {
    match kind {
        Kind::Tasks => "Tasks",
        Kind::Calendar => "Calendar",
        Kind::MiniCalendar => "Mini calendar",
        Kind::Kanban => "Task board",
        Kind::Agenda => "Agenda",
        Kind::Pomodoro => "Pomodoro",
        Kind::Stats => "Task statistics",
    }
    .to_string()
}
