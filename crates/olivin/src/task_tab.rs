//! Tasks in the app (`docs/contracts.md`, "Stage 15: tasks", "olivin: the task index and the wiring"): the task
//! index, `tasks` fences, commands, the task views as tabs, timers and reminders. Declared by the orchestrator with
//! stub bodies; the tasks app worker fills it, adds files of its own beside it, and keeps the signatures.

use gpui::{AnyElement, App, Context, Div, FocusHandle, Window, div, prelude::*};
use olivin_core::VaultPath;

use super::{Target, Workspace};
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

/// The view behind a task tab. Declared; the worker fills it.
pub(crate) struct TaskTab {}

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
    pub(super) fn start_tasks(&mut self, _cx: &mut Context<Self>) {}

    /// Files changed in the vault (one batch of the watcher; `rescan` after a full rescan).
    pub(super) fn tasks_changed(&mut self, _paths: &[VaultPath], _rescan: bool, _cx: &mut Context<Self>) {}

    /// The view for a task tab; `None` when it cannot be made.
    pub(super) fn build_task_tab(
        &mut self,
        _kind: Kind,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<TaskTab> {
        None
    }

    /// Subscribes to the events of a task tab.
    pub(super) fn connect_task_tab(&self, _tab: &TaskTab, _window: &mut Window, _cx: &mut Context<Self>) {}
}

/// The body of a task tab.
pub(super) fn document(_tab: &TaskTab, _cx: &App) -> AnyElement {
    div().into_any_element()
}

/// What a task tab focuses.
pub(super) fn focus(_tab: &TaskTab, cx: &mut App) -> FocusHandle {
    cx.focus_handle()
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
