//! Tasks in the app (`docs/contracts.md`, "Stage 15: tasks", "olivin: the task index and the wiring"): the task
//! index, `tasks` fences, commands, the task views as tabs, timers and reminders. Declared by the orchestrator with
//! stub bodies; the tasks app worker fills it, adds files of its own beside it, and keeps the signatures.

use chrono::{Local, Utc};
use gpui::{AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, Window, div, prelude::*};
use olivin_task_view::{
    ColorBy, TaskEvent,
    board::{Field, Layout, TaskBoard},
    calendar::{Layer, Mode, TaskCalendar},
    matrix::Matrix,
    results::ResultsView,
};
#[path = "task_caldav.rs"]
mod caldav;
#[path = "task_clock.rs"]
mod clock;
#[cfg(test)]
#[path = "task_tab_tests.rs"]
mod task_tab_tests;
use olivin_core::VaultPath;

use super::{TabKind, Target, Workspace};
use olivin_tasks::{Dialect, notes};
#[path = "task_embed.rs"]
mod embed;
#[path = "task_events.rs"]
mod events;
#[path = "task_index.rs"]
pub(super) mod index;
#[path = "task_ics.rs"]
mod subscriptions;
#[cfg(test)]
#[path = "task_index_tests.rs"]
mod task_index_tests;
use crate::commands::Command;

#[path = "agent_api_tasks.rs"]
pub(super) mod api;
#[path = "task_archive.rs"]
mod archive;
#[path = "task_blocks.rs"]
mod blocks;
#[path = "task_calendars.rs"]
pub(crate) mod calendars;
#[path = "task_commands.rs"]
mod commands;
#[path = "task_http.rs"]
pub(crate) mod http;
#[path = "task_search.rs"]
pub(super) mod search;
#[path = "task_webhooks.rs"]
pub(crate) mod webhooks;
use commands::Operation;
use olivin_tasks::{Priority, line::DateField};
pub(crate) mod actions {
    #[derive(Debug, Clone, PartialEq, gpui::Action)]
    #[action(namespace = olivin, no_json)]
    pub struct TaskCommand(pub(super) super::Operation);
    gpui::actions!(
        olivin,
        [
            OpenTasks,
            OpenTaskCalendar,
            OpenMiniCalendar,
            OpenTaskBoard,
            OpenTaskMatrix,
            OpenAgenda,
            OpenPomodoro,
            OpenTaskStats,
            SyncCalDav,
            SetCalDavPassword,
            ShowCalendarAccounts,
            SendTasksToCalendar,
            ShowWebhooks,
            CopyApiToken,
            NewApiToken
        ]
    );
}

macro_rules! task_command {
    ($id:expr,$title:expr,$op:expr) => {
        Command {
            id: concat!("tasks:", $id),
            title: concat!("Tasks: ", $title),
            key: None,
            action: || Box::new(actions::TaskCommand($op)),
        }
    };
}
macro_rules! task_commands {
    ($($field:ident, $name:literal, $relative:literal, $offset:expr;)*) => {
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
        id: "tasks:open-matrix",
        title: "Tasks: Open Eisenhower matrix",
        key: None,
        action: || Box::new(actions::OpenTaskMatrix),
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
    task_command!("priority-highest","Set highest priority",Operation::Priority(Priority::Highest)),
    task_command!("priority-high","Set high priority",Operation::Priority(Priority::High)),
    task_command!("priority-medium","Set medium priority",Operation::Priority(Priority::Medium)),
    task_command!("priority-normal","Remove priority",Operation::Priority(Priority::Normal)),
    task_command!("priority-low","Set low priority",Operation::Priority(Priority::Low)),
    task_command!("priority-lowest","Set lowest priority",Operation::Priority(Priority::Lowest)),
    task_command!("priority-up","Raise priority",Operation::Raise),
    task_command!("priority-down","Lower priority",Operation::Lower),
    task_command!("edit","Create or edit task",Operation::Edit),
    task_command!("new-note","Create task note",Operation::CreateNote),
    task_command!("edit-note","Edit current task note",Operation::EditNote),
    task_command!("repair-note","Repair current task note",Operation::RepairNote),
    task_command!("preview-restore","Restore TaskNotes metadata from backup…",Operation::PreviewRestore),
    task_command!("generate-task-type","Generate TaskNotes type",Operation::GenerateType),
    task_command!("preview-upgrade","Preview metadata upgrade",Operation::PreviewUpgrade),
    task_command!("quick-search","Quick search",Operation::Search),
    Command { id: "tasks:sync-caldav", title: "Tasks: Sync with CalDAV", key: None, action: || Box::new(actions::SyncCalDav) },
    Command { id: "tasks:set-caldav-password", title: "Tasks: Set CalDAV password", key: None, action: || Box::new(actions::SetCalDavPassword) },
    Command { id: "tasks:calendar-accounts", title: "Tasks: Calendar accounts", key: None, action: || Box::new(actions::ShowCalendarAccounts) },
    Command { id: "tasks:send-to-calendar", title: "Tasks: Send tasks to calendar", key: None, action: || Box::new(actions::SendTasksToCalendar) },
    Command { id: "tasks:webhooks", title: "Tasks: Webhooks", key: None, action: || Box::new(actions::ShowWebhooks) },
    Command { id: "tasks:copy-api-token", title: "Tasks: Copy task API token", key: None, action: || Box::new(actions::CopyApiToken) },
    task_command!("export-ics","Export ICS now",Operation::Export),
    task_command!("refresh-ics","Refresh calendar subscriptions",Operation::Refresh),
    task_command!("timer","Start or stop task timer",Operation::Timer),
    task_command!("archive","Archive or restore task note",Operation::Archive),
    task_command!("check-collection","Check TaskNotes collection",Operation::CheckCollection),
    task_command!("archive-done","Move done tasks to the archive",Operation::ArchiveDone),
    task_command!("status","Cycle task note status",Operation::Status),
    task_command!("note-priority","Cycle task note priority",Operation::NotePriority),
    task_command!("note-due","Set task note due today",Operation::DueToday),
    task_command!("note-schedule","Schedule task note today",Operation::ScheduleToday),
    $(
    task_command!(concat!($name,"-today"),concat!("Set ",$name," date to today"),Operation::Set(DateField::$field,0,false)),
    task_command!(concat!($name,"-add-today"),concat!("Add missing ",$name," date today"),Operation::Set(DateField::$field,0,true)),
    task_command!(concat!($name,"-",$relative),concat!("Set ",$name," date to ",$relative),Operation::Set(DateField::$field,$offset,false)),
    task_command!(concat!($name,"-add-",$relative),concat!("Add missing ",$name," date ",$relative),Operation::Set(DateField::$field,$offset,true)),
    task_command!(concat!($name,"-previous-day"),concat!("Move ",$name," date back one day"),Operation::Shift(DateField::$field,-1)),
    task_command!(concat!($name,"-next-day"),concat!("Move ",$name," date forward one day"),Operation::Shift(DateField::$field,1)),
    task_command!(concat!($name,"-previous-week"),concat!("Move ",$name," date back one week"),Operation::Shift(DateField::$field,-7)),
    task_command!(concat!($name,"-next-week"),concat!("Move ",$name," date forward one week"),Operation::Shift(DateField::$field,7)),
    task_command!(concat!($name,"-remove"),concat!("Remove ",$name," date"),Operation::Remove(DateField::$field)),
    )*
];
    };
}
task_commands! {
    Created,"created","yesterday",-1;
    Start,"start","tomorrow",1;
    Scheduled,"scheduled","tomorrow",1;
    Due,"due","tomorrow",1;
    Done,"done","yesterday",-1;
    Cancelled,"cancelled","yesterday",-1;
}

/// Which task view a tab shows (V01).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    Tasks,
    Calendar,
    MiniCalendar,
    Kanban,
    Matrix,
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
    Matrix(Entity<Matrix>),
    Calendar(Entity<TaskCalendar>),
    Results(Entity<ResultsView>, &'static str),
    Clock(Entity<clock::Clock>),
}

/// The name of the time zone of the system. A test on Windows does without: the crate keeps a COM object for good, but
/// the test platform of gpui ends COM after each test, and the next use of the object crashes the test program. The app
/// ends COM only when it quits.
fn system_zone() -> Option<String> {
    if cfg!(all(test, windows)) { None } else { iana_time_zone::get_timezone().ok() }
}

impl Workspace {
    /// The listeners of the actions of [`COMMANDS`] on the root of the workspace.
    pub(super) fn task_actions(root: Div, cx: &Context<Self>) -> Div {
        root.on_action(
            cx.listener(|this, action: &actions::TaskCommand, window, cx| this.task_command(action.0, window, cx)),
        )
        .on_action(cx.listener(|this, _: &actions::SyncCalDav, _, cx| this.sync_caldav(true, cx)))
        .on_action(cx.listener(|this, _: &actions::SetCalDavPassword, window, cx| this.caldav_password(window, cx)))
        .on_action(
            cx.listener(|this, _: &actions::ShowCalendarAccounts, window, cx| this.show_calendar_accounts(window, cx)),
        )
        .on_action(cx.listener(|this, _: &actions::SendTasksToCalendar, _, cx| this.export_to_calendar(cx)))
        .on_action(cx.listener(|this, _: &actions::ShowWebhooks, window, cx| this.show_webhooks(window, cx)))
        .on_action(cx.listener(|this, _: &actions::CopyApiToken, _, cx| this.copy_http_token(false, cx)))
        .on_action(cx.listener(|this, _: &actions::NewApiToken, _, cx| this.copy_http_token(true, cx)))
        .on_action(cx.listener(|this, _: &actions::OpenTasks, window, cx| this.open_task_view(Kind::Tasks, window, cx)))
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
            cx.listener(|this, _: &actions::OpenTaskMatrix, window, cx| this.open_task_view(Kind::Matrix, window, cx)),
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
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
                if this.update(cx, |this, cx| this.task_tick(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn task_tick(&mut self, cx: &mut Context<Self>) {
        let now = chrono::Utc::now();
        let state = &mut self.tasks;
        let since = state.last_tick.replace(now).unwrap_or(now - chrono::TimeDelta::hours(24));
        let delivery = olivin_tasks::time::catch_up(
            state.index.notes.iter().map(|(p, n)| (p.as_str(), n)),
            &notes::statuses(),
            state.zone,
            since,
            now,
            &mut state.seen,
        );
        let completed = self.pomodoro_tick(now, cx);
        self.announce_reminders(&delivery, now, cx);
        if !completed && let Some(notice) = delivery.notices.first() {
            self.report(
                if delivery.grouped {
                    format!("{} task reminders", delivery.notices.len())
                } else {
                    format!("Reminder: {}", notice.task)
                },
                cx,
            );
        }
        self.sync_http(cx);
        self.calendar_tick(cx);
        self.export_tasks(false, cx);
        self.sync_caldav(false, cx);
        if self.tasks.status().is_some() || completed {
            self.refresh_clocks(cx);
            cx.notify();
        }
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
                system_zone().and_then(|name| name.parse().ok()).unwrap_or_default(),
            );
        }
        let mut before = Vec::new();
        let paths = if rescan {
            state.index = index::Index::default();
            state.blocks.clear();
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
                state.options.stamp_time = lines.get("stamp_time").and_then(|v| v.as_bool()).unwrap_or_default();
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
            self.session.file_paths().to_vec()
        } else {
            let removed: std::collections::HashSet<_> = paths.iter().collect();
            before = paths.iter().map(|p| (p.clone(), state.index.notes.get(p).cloned())).collect();
            state.index.items.retain(|i| !removed.contains(&i.path));
            state.index.notes.retain(|p, _| !removed.contains(p));
            paths.to_vec()
        };
        for path in paths.iter().filter(|p| p.kind() == olivin_core::FileKind::Note) {
            let text = self.task_source(path, cx);
            self.index_blocks(path, text.as_deref());
            if let Some(text) = text {
                self.tasks.index.add(path, &text);
            }
        }
        self.tasks.calendars.changed = true;
        self.announce_task_changes(before, cx);
        self.tasks.statuses.add_unknown(self.tasks.index.items.iter().map(|i| i.task.status));
        self.refresh_task_tabs(cx);
        if rescan {
            for index in 0..self.tabs.len() {
                self.connect_note_tasks(index, cx);
            }
            self.refresh_feeds(cx);
        }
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
        Some(self.task_view(kind, None, window, cx))
    }

    fn task_view(
        &self,
        kind: Kind,
        embed: Option<&[(Field, String)]>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> TaskTab {
        let today = Local::now().date_naive();
        let filtered_notes = || {
            let mut notes = self.task_notes();
            if let Some(filters) = embed {
                notes.retain(|(_, note)| filters.iter().all(|(field, value)| field.matches(note, value)));
            }
            notes
        };
        let mut focus = cx.focus_handle();
        let view = match (kind, embed) {
            (Kind::Kanban, _) => {
                let board = cx.new(|cx| {
                    let mut board = TaskBoard::new(self.task_notes(), today, cx);
                    board.options.color_by = self.task_color_by();
                    self.task_board_sizes(&mut board.options);
                    if let Some(filters) = embed {
                        board.options.layout = Layout::Kanban;
                        board.options.filters = filters.to_vec();
                        board.fit = true;
                    }
                    board
                });
                focus = board.focus_handle(cx);
                View::Board(board)
            }
            (Kind::Matrix, _) => {
                let matrix = cx.new(|cx| {
                    let mut matrix = Matrix::new(filtered_notes(), today, self.task_color_by(), cx);
                    matrix.open_on_click = embed.is_some();
                    matrix
                });
                focus = matrix.focus_handle(cx);
                View::Matrix(matrix)
            }
            (Kind::Tasks, _) | (Kind::Agenda, None) => {
                let query = if kind == Kind::Agenda { "not done\nhas due date\ngroup by due\nsort by due" } else { "" };
                View::Results(self.tasks.results(query, None, window.window_handle(), cx), query)
            }
            (Kind::Calendar | Kind::MiniCalendar | Kind::Agenda, _) => {
                let calendar = cx.new(|cx| {
                    let mut calendar = TaskCalendar::new(Utc::now(), self.tasks.zone, cx);
                    calendar.open_on_click = embed.is_some();
                    calendar.mode = match kind {
                        Kind::MiniCalendar => Mode::Mini,
                        Kind::Agenda => Mode::Agenda,
                        _ => Mode::Month,
                    };
                    calendar.options.first_weekday = self.task_week_start();
                    calendar.options.color_by = self.task_color_by();
                    calendar.options.hour_height = self.task_size("hour_height", calendar.options.hour_height);
                    calendar.options.custom_days = self.task_size("custom_days", calendar.options.custom_days);
                    let feeds = if embed.is_some() { vec![] } else { self.calendar_feeds() };
                    if embed.is_none() {
                        let (calendars, events) = self.remote_editing();
                        calendar.set_remote(calendars, events, cx);
                    }
                    if !self.blocks_shown() {
                        calendar.options.hidden.insert(Layer::Blocks);
                    }
                    let blocks = if embed.is_some() { vec![] } else { self.time_blocks() };
                    calendar.set(filtered_notes(), feeds, blocks, cx);
                    calendar
                });
                focus = calendar.focus_handle(cx);
                View::Calendar(calendar)
            }
            (Kind::Pomodoro | Kind::Stats, _) => {
                let workspace = cx.weak_entity();
                View::Clock(cx.new(|_| clock::Clock { workspace, stats: kind == Kind::Stats }))
            }
        };
        TaskTab { focus, view }
    }

    fn task_note_setting(&self, key: &str) -> &str {
        self.settings
            .as_ref()
            .and_then(|(_, s)| s.task_notes.get(key))
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .trim()
    }

    fn task_color_by(&self) -> ColorBy {
        match self.task_note_setting("color_by") {
            "project" => ColorBy::Project,
            "context" => ColorBy::Context,
            _ => ColorBy::None,
        }
    }

    /// A size the user wrote in the settings; `default` when there is none.
    fn task_size(&self, key: &str, default: u16) -> u16 {
        self.task_note_setting(key).parse().ok().filter(|size| *size > 0).unwrap_or(default)
    }

    fn task_board_sizes(&self, options: &mut olivin_task_view::board::Options) {
        let usual = olivin_task_view::board::Options::default();
        options.width = self.task_size("column_width", usual.width);
        options.lane_height = self.task_size("lane_height", usual.lane_height);
    }

    fn task_week_start(&self) -> chrono::Weekday {
        self.task_note_setting("week_start").parse().unwrap_or(chrono::Weekday::Mon)
    }

    fn task_notes(&self) -> Vec<(VaultPath, olivin_tasks::TaskNote)> {
        self.tasks.index.notes.iter().map(|(p, n)| (p.clone(), n.clone())).collect()
    }

    /// The subscriptions and the events of the connected calendars.
    fn calendar_feeds(&self) -> Vec<olivin_tasks::ics::Event> {
        let mut feeds = self.tasks.feeds.clone();
        feeds.extend(self.remote_feeds());
        feeds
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
                View::Board(board) => board.update(cx, |b, cx| {
                    b.options.color_by = self.task_color_by();
                    self.task_board_sizes(&mut b.options);
                    b.set_notes(self.task_notes(), today, cx);
                }),
                View::Matrix(matrix) => matrix.update(cx, |m, cx| {
                    m.set_notes(self.task_notes(), today, self.task_color_by(), cx);
                }),
                View::Calendar(calendar) => calendar.update(cx, |c, cx| {
                    c.options.first_weekday = self.task_week_start();
                    c.options.color_by = self.task_color_by();
                    c.options.hour_height =
                        self.task_size("hour_height", olivin_task_view::calendar::Options::default().hour_height);
                    let (calendars, events) = self.remote_editing();
                    c.set_remote(calendars, events, cx);
                    c.set(self.task_notes(), self.calendar_feeds(), self.time_blocks(), cx)
                }),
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
            View::Matrix(view) => cx
                .subscribe_in(view, window, |this, _, event: &TaskEvent, window, cx| {
                    this.task_event(event.clone(), window, cx)
                })
                .detach(),
            View::Board(view) => cx
                .subscribe_in(view, window, |this, _, event: &TaskEvent, window, cx| {
                    this.task_event(event.clone(), window, cx)
                })
                .detach(),
            View::Calendar(view) => {
                cx.subscribe_in(view, window, |this, _, event: &TaskEvent, window, cx| {
                    this.task_event(event.clone(), window, cx)
                })
                .detach();
                cx.subscribe_in(view, window, |this, _, event, window, cx| this.calendar_event(event, window, cx))
                    .detach();
            }
            _ => (),
        }
    }
}

/// The body of a task tab.
pub(super) fn document(tab: &TaskTab, _cx: &App) -> AnyElement {
    match &tab.view {
        View::Board(view) => view.clone().into_any_element(),
        View::Matrix(view) => view.clone().into_any_element(),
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
        Kind::Matrix => "Eisenhower matrix",
        Kind::Agenda => "Agenda",
        Kind::Pomodoro => "Pomodoro",
        Kind::Stats => "Task statistics",
    }
    .to_string()
}
