//! The methods `tasks.*` of the agent API (F51, X04, X06), also behind the HTTP server: each write goes the way a click
//! goes. Field names and result forms are TaskNotes'.
use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, Days, Local, NaiveDate, SecondsFormat, TimeDelta, Utc};
use gpui::{Context, Window};
use olivin_agent_api::{ApiError, Call, ErrorCode};
use olivin_core::VaultPath;
use olivin_tasks::{
    TaskNote, capture, filter, ics, notes, query,
    time::{self, Phase, Session},
};
use serde_json::{Map, Value, json};

use super::{Workspace, index};

/// What can be done with the Pomodoro, by the buttons, the API and the command line.
pub(in crate::workspace) enum PomodoroAction {
    /// A task to track the time on, and minutes for this session only.
    Start(Option<VaultPath>, Option<u32>),
    Pause,
    Resume,
    Stop,
    Reset,
    Break {
        long: bool,
    },
}

pub(super) type Result<T> = std::result::Result<T, ApiError>;

fn invalid(message: impl Into<String>) -> ApiError {
    ApiError::new(ErrorCode::InvalidParams, message)
}
fn failed(message: impl Into<String>) -> ApiError {
    ApiError::new(ErrorCode::Failed, message)
}
fn missing(message: impl Into<String>) -> ApiError {
    ApiError::new(ErrorCode::NotFound, message)
}
fn conflict(message: impl Into<String>) -> ApiError {
    ApiError::new(ErrorCode::Conflict, message)
}

/// The fields of `note` as TaskNotes names them.
pub(super) fn task_json(path: &VaultPath, note: &TaskNote) -> Map<String, Value> {
    let mut out = notes::encode(note, &notes::FieldMap::default());
    for (key, value) in [
        ("id", Value::from(path.as_str())),
        ("path", path.as_str().into()),
        ("title", note.title.clone().into()),
        ("status", note.status.clone().into()),
        ("priority", note.priority.clone().into()),
        ("archived", note.archived.into()),
    ] {
        out.insert(key.into(), value);
    }
    out
}

/// `note` with the fields of `changes`; `null` or an empty value clears one.
fn merged(note: &TaskNote, changes: &Value) -> Result<TaskNote> {
    let changes = changes.as_object().ok_or_else(|| invalid("The task is an object of fields"))?;
    let map = notes::FieldMap::default();
    let mut yaml = notes::write(note, &map, "");
    let custom = changes.get("customProperties").and_then(Value::as_object);
    for (key, value) in changes.iter().chain(custom.into_iter().flatten()) {
        if matches!(key.as_str(), "id" | "path" | "details" | "customProperties") {
            continue;
        }
        let empty = value.is_null() || value.as_str() == Some("") || value.as_array().is_some_and(Vec::is_empty);
        yaml = notes::set_property(&yaml, key, (!empty).then(|| value.clone()))
            .ok_or_else(|| invalid(format!("Cannot write the field {key}")))?;
    }
    Ok(notes::read(&yaml, &map))
}

fn now_text(now: DateTime<Utc>) -> String {
    now.to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn day(text: &str) -> Result<NaiveDate> {
    text.get(..10)
        .and_then(|d| d.parse().ok())
        .ok_or_else(|| invalid(format!("\"{text}\" is no day, write YYYY-MM-DD")))
}

/// The name a link of a task field points at, without brackets, alias, folder and extension.
fn link_name(link: &str) -> &str {
    let inner = link.trim().trim_start_matches("[[").trim_end_matches("]]");
    let inner = inner.split(['|', '#']).next().unwrap_or(inner);
    let inner = match inner.split_once("](") {
        Some((_, target)) => target.trim_end_matches(')'),
        None => inner,
    };
    let inner = inner.rsplit('/').next().unwrap_or(inner);
    inner.strip_suffix(".md").unwrap_or(inner)
}

fn points_at(link: &str, path: &VaultPath) -> bool {
    link_name(link).eq_ignore_ascii_case(path.stem())
}

fn session_json(s: &Session) -> Value {
    json!({
        "type": match s.phase { Phase::Focus => "work", Phase::Short => "short-break", Phase::Long => "long-break" },
        "startTime": now_text(s.start),
        "endTime": now_text(s.end),
        "minutes": s.elapsed.num_minutes(),
        "completed": s.completed,
    })
}

fn entries_json(note: &TaskNote) -> Vec<Value> {
    note.time_entries
        .iter()
        .map(|e| json!({"startTime": e.start, "endTime": e.end, "description": e.description}))
        .collect()
}

fn active(note: &TaskNote) -> Option<&olivin_tasks::model::TimeEntry> {
    note.time_entries.iter().find(|e| e.end.is_none())
}

/// The time of the entries of `note` that began on a day from `first` to `last`.
fn tracked(note: &TaskNote, first: NaiveDate, last: NaiveDate, zone: chrono_tz::Tz, now: DateTime<Utc>) -> TimeDelta {
    let parse = |s: &str| s.parse::<DateTime<Utc>>().ok();
    note.time_entries
        .iter()
        .filter_map(|e| {
            let start = parse(&e.start)?;
            let end = e.end.as_deref().and_then(parse).unwrap_or(now);
            let on = start.with_timezone(&zone).date_naive();
            (first..=last).contains(&on).then(|| (end - start).max(TimeDelta::zero()))
        })
        .sum()
}

impl Workspace {
    /// Answers a `tasks.*` method.
    pub(in crate::workspace) fn api_task(
        &mut self,
        call: &Call,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value> {
        let name = call.method().name;
        match name.strip_prefix("tasks.").unwrap_or(name) {
            "list" => Ok(self.api_task_list(call)),
            "query" => self.api_task_query(call),
            "get" => {
                let (path, note) = self.wanted_task(call)?;
                let mut out = self.related_json(call, &path, &note);
                let text = self.task_source(&path, cx).ok_or_else(|| missing("The file is gone"))?;
                let details = index::front(&text)
                    .and_then(|r| text.get(r.end..))
                    .and_then(|rest| rest.split_once('\n'))
                    .map_or("", |(_, body)| body);
                out.insert("details".into(), details.into());
                Ok(out.into())
            }
            "create" => {
                let fields = call.json("task").cloned().unwrap_or_default();
                let note = merged(&TaskNote::default(), &fields)?;
                let details = fields.get("details").and_then(Value::as_str).unwrap_or_default().to_owned();
                self.api_create(note, &details, cx)
            }
            "capture" => {
                let text = call.text("text").unwrap_or_default();
                let mut captured = self.captured(text);
                if call.flag("literal") {
                    captured.task = TaskNote { title: text.trim().into(), ..Default::default() };
                    captured.details.clear();
                }
                let note = match call.json("task") {
                    Some(fields) => merged(&captured.task, fields)?,
                    None => captured.task,
                };
                let details = call.json("task").and_then(|f| f.get("details")?.as_str()).unwrap_or(&captured.details);
                self.api_create(note, &details.to_owned(), cx)
            }
            "parse" => Ok(self.api_parse(call.text("text").unwrap_or_default())),
            "update" => {
                let (path, note) = self.wanted_task(call)?;
                let fields = call.json("task").cloned().unwrap_or_default();
                let updated = merged(&note, &fields)?;
                self.api_update(&path, &note, updated, fields.get("details").and_then(Value::as_str), cx)
            }
            "delete" => {
                let (path, _) = self.wanted_task(call)?;
                self.api_files_delete(call, window, cx)?;
                self.tasks_changed(std::slice::from_ref(&path), false, cx);
                Ok(json!({"deleted": path.as_str()}))
            }
            "toggle" => {
                let (path, note) = self.wanted_task(call)?;
                let statuses = notes::statuses();
                let current = if note.status.is_empty() { "open" } else { &note.status };
                let next = notes::next_status(&statuses, current).ok_or_else(|| failed("Unknown status"))?;
                let mut updated = note.clone();
                updated.status.clone_from(&next.value);
                updated.completed_date = next.completed.then(|| Local::now().date_naive().to_string());
                self.api_save(&path, &note, updated, cx)
            }
            "archive" => {
                let (path, note) = self.wanted_task(call)?;
                let updated = TaskNote { archived: !note.archived, ..note.clone() };
                self.api_save(&path, &note, updated, cx)
            }
            "complete" => {
                let (path, note) = self.wanted_task(call)?;
                let date = match call.text("date") {
                    Some(text) => day(text)?,
                    None => Local::now().date_naive(),
                };
                let mut updated = note.clone();
                if note.recurrence.is_some() {
                    let date = date.to_string();
                    updated.skipped_instances.retain(|d| *d != date);
                    if !updated.complete_instances.contains(&date) {
                        updated.complete_instances.push(date);
                    }
                } else if !notes::complete(&mut updated, date, &notes::statuses()) {
                    return Err(failed("No status completes a task"));
                }
                self.api_save(&path, &note, updated, cx)
            }
            "materialize" => {
                let (path, note) = self.wanted_task(call)?;
                let date = day(call.text("date").ok_or_else(|| invalid("A date is needed"))?)?.to_string();
                if note.recurrence.is_none() {
                    return Err(failed("The task does not recur"));
                }
                let link = notes::link(&path, false);
                let known = self.tasks.index.notes.iter().find(|(_, n)| {
                    n.extra.get("recurrence_parent").and_then(Value::as_str) == Some(&link)
                        && n.extra.get("occurrence_date").and_then(Value::as_str) == Some(&date)
                });
                if let Some((known, n)) = known {
                    return Ok(task_json(known, n).into());
                }
                let mut occurrence = TaskNote {
                    recurrence: None,
                    recurrence_anchor: None,
                    complete_instances: vec![],
                    skipped_instances: vec![],
                    time_entries: vec![],
                    scheduled: Some(date.clone()),
                    status: "open".into(),
                    ..note
                };
                occurrence.extra.insert("recurrence_parent".into(), link.into());
                occurrence.extra.insert("occurrence_date".into(), date.into());
                self.api_create(occurrence, "", cx)
            }
            "relations" => {
                let (path, note) = self.wanted_task(call)?;
                Ok(self.related_json(call, &path, &note).into())
            }
            "start" => {
                let (path, note) = self.wanted_task(call)?;
                let mut updated = note.clone();
                if !time::start(&mut updated, Utc::now()) {
                    return Err(conflict("Time tracking runs already"));
                }
                if let Some(entry) = updated.time_entries.iter_mut().find(|e| e.end.is_none()) {
                    entry.description = call.text("description").map(str::to_owned);
                }
                self.api_save(&path, &note, updated, cx)
            }
            "stop" => {
                let (path, note) = match call.text("path") {
                    Some(_) => self.wanted_task(call)?,
                    None => {
                        let mut running = self
                            .tasks
                            .index
                            .notes
                            .iter()
                            .filter(|(p, n)| active(n).is_some() && call.may_read(p.as_str()));
                        match (running.next(), running.next()) {
                            (Some((p, n)), None) => (p.clone(), n.clone()),
                            (None, _) => return Err(conflict("No time tracking runs")),
                            _ => return Err(conflict("More than one task is tracked: name one with path")),
                        }
                    }
                };
                if call.decide(name, Some(path.as_str())) != olivin_agent_api::Decision::Allow {
                    return Err(call.refusal(name, Some(path.as_str())));
                }
                let mut updated = note.clone();
                if !time::stop(&mut updated, Utc::now()) {
                    return Err(conflict("No time tracking runs on this task"));
                }
                self.api_save(&path, &note, updated, cx)
            }
            "status" => match call.text("path") {
                Some(_) => {
                    let (path, note) = self.wanted_task(call)?;
                    Ok(json!({
                        "path": path.as_str(),
                        "title": note.title,
                        "totalMinutes": time::total(&note).num_minutes(),
                        "active": active(&note).map(|e| json!({"startTime": e.start, "description": e.description})),
                        "entries": entries_json(&note),
                    }))
                }
                None => {
                    let sessions: Vec<Value> = self
                        .readable_tasks(call)
                        .filter_map(|(path, note)| {
                            let entry = active(note)?;
                            Some(json!({"path": path.as_str(), "title": note.title, "startTime": entry.start,
                                "description": entry.description}))
                        })
                        .collect();
                    Ok(json!({"activeSessions": sessions}))
                }
            },
            "summary" => self.api_time_summary(call),
            "pomodoro_start" => {
                let task = match call.text("path") {
                    Some(_) => Some(self.wanted_task(call)?.0),
                    None => None,
                };
                let minutes = match call.integer("duration") {
                    Some(n) => {
                        Some(u32::try_from(n).ok().filter(|n| *n > 0).ok_or_else(|| invalid("Duration is minutes"))?)
                    }
                    None => None,
                };
                self.api_pomodoro(PomodoroAction::Start(task, minutes), cx)
            }
            "pomodoro_pause" => self.api_pomodoro(PomodoroAction::Pause, cx),
            "pomodoro_resume" => self.api_pomodoro(PomodoroAction::Resume, cx),
            "pomodoro_stop" => self.api_pomodoro(PomodoroAction::Stop, cx),
            "pomodoro_break" => self.api_pomodoro(PomodoroAction::Break { long: call.flag("long") }, cx),
            "pomodoro_status" => Ok(self.pomodoro_json()),
            "pomodoro_sessions" => {
                let day = call.text("date").map(day).transpose()?;
                let limit = call.integer("limit").and_then(|n| usize::try_from(n).ok());
                let zone = self.tasks.zone;
                let mut all: Vec<&Session> = self
                    .tasks
                    .history
                    .daily
                    .iter()
                    .chain(&self.tasks.history.fallback)
                    .filter(|s| day.is_none_or(|d| s.start.with_timezone(&zone).date_naive() == d))
                    .collect();
                all.sort_by_key(|s| std::cmp::Reverse(s.start));
                all.truncate(limit.unwrap_or(all.len()));
                Ok(json!({"sessions": all.into_iter().map(session_json).collect::<Vec<_>>()}))
            }
            "pomodoro_stats" => {
                let date = match call.text("date") {
                    Some(text) => day(text)?,
                    None => Utc::now().with_timezone(&self.tasks.zone).date_naive(),
                };
                let stats = self.tasks.history.stats(date, date, self.tasks.zone);
                Ok(json!({"date": date.to_string(), "attempted": stats.attempted, "completed": stats.completed,
                    "focusMinutes": stats.focus.num_minutes(), "breakMinutes": stats.breaks.num_minutes()}))
            }
            "calendars" => Ok(self.calendar_overview()),
            "events" => {
                let from = call.text("start").map(day).transpose()?;
                let to = call.text("end").map(day).transpose()?;
                Ok(self.calendar_events_json(from, to))
            }
            "model" => {
                let choices = |all: Vec<notes::Choice>| {
                    all.into_iter()
                        .map(|c| json!({"value": c.value, "label": c.label, "completed": c.completed}))
                        .collect::<Vec<_>>()
                };
                let fields: Vec<Value> = [
                    "title",
                    "status",
                    "priority",
                    "due",
                    "scheduled",
                    "contexts",
                    "projects",
                    "tags",
                    "timeEstimate",
                    "recurrence",
                    "recurrence_anchor",
                    "complete_instances",
                    "skipped_instances",
                    "completedDate",
                    "dateCreated",
                    "dateModified",
                    "timeEntries",
                    "reminders",
                    "blockedBy",
                    "archived",
                ]
                .into_iter()
                .map(|f| json!({"name": f, "property": self.tasks.index.fields.key(f)}))
                .collect();
                Ok(json!({"statuses": choices(notes::statuses()), "priorities": choices(notes::priorities()),
                    "fields": fields}))
            }
            "stats" => {
                let today = Local::now().date_naive().to_string();
                let all: Vec<&TaskNote> = self.readable_tasks(call).map(|(_, n)| n).collect();
                let count = |test: &dyn Fn(&TaskNote) -> bool| all.iter().filter(|n| test(n)).count();
                let done = |n: &TaskNote| notes::statuses().iter().any(|s| s.completed && s.value == n.status);
                Ok(json!({
                    "total": all.len(),
                    "completed": count(&done),
                    "active": count(&|n| !done(n) && !n.archived),
                    "overdue": count(&|n| !done(n) && !n.archived
                        && n.due.as_deref().is_some_and(|d| d.get(..10).unwrap_or(d) < today.as_str())),
                    "archived": count(&|n| n.archived),
                    "withTimeTracking": count(&|n| !n.time_entries.is_empty()),
                }))
            }
            "filters" => {
                let distinct = |values: &dyn Fn(&TaskNote) -> Vec<String>| {
                    let mut all: Vec<String> = self.readable_tasks(call).flat_map(|(_, n)| values(n)).collect();
                    all.sort();
                    all.dedup();
                    all
                };
                Ok(json!({
                    "statuses": notes::statuses().into_iter().map(|c| c.value).collect::<Vec<_>>(),
                    "priorities": notes::priorities().into_iter().map(|c| c.value).collect::<Vec<_>>(),
                    "tags": distinct(&|n| n.tags.clone()),
                    "contexts": distinct(&|n| n.contexts.clone()),
                    "projects": distinct(&|n| n.projects.clone()),
                    "userProperties": distinct(&|n| n.extra.keys().cloned().collect()),
                    "properties": filter::PROPERTIES,
                    "operators": filter::OPERATORS,
                }))
            }
            "bases" => self.api_default_bases(cx),
            _ => Err(ApiError::new(ErrorCode::MethodNotFound, format!("unknown method: {name}"))),
        }
    }

    fn readable_tasks<'a>(&'a self, call: &'a Call) -> impl Iterator<Item = (&'a VaultPath, &'a TaskNote)> {
        self.tasks.index.notes.iter().filter(|(p, _)| call.may_read(p.as_str()))
    }

    fn wanted_task(&self, call: &Call) -> Result<(VaultPath, TaskNote)> {
        let text = call.text("path").ok_or_else(|| invalid("A path is needed"))?;
        let path = VaultPath::new(text).ok_or_else(|| invalid(format!("\"{text}\" is no path of the vault")))?;
        let note = self.tasks.index.notes.get(&path).ok_or_else(|| missing(format!("No task note at {path}")))?;
        Ok((path, note.clone()))
    }

    fn api_task_list(&self, call: &Call) -> Value {
        let all: Vec<_> = self.readable_tasks(call).collect();
        let total = all.len();
        let number = |name| call.integer(name).and_then(|n| usize::try_from(n).ok());
        let offset = number("offset").unwrap_or(0);
        let limit = number("limit").unwrap_or(total);
        let tasks: Vec<Value> = all.into_iter().skip(offset).take(limit).map(|(p, n)| task_json(p, n).into()).collect();
        let more = offset.saturating_add(tasks.len()) < total;
        json!({"tasks": tasks, "pagination": {"total": total, "offset": offset, "limit": limit, "hasMore": more}})
    }

    fn api_task_query(&self, call: &Call) -> Result<Value> {
        let total = self.readable_tasks(call).count();
        if let Some(filter_query) = call.json("filter") {
            let tasks: Vec<Map<String, Value>> = self
                .readable_tasks(call)
                .map(|(path, note)| {
                    let mut out = self.related_json(call, path, note);
                    let done = notes::statuses().iter().any(|s| s.completed && s.value == note.status);
                    out.insert("status.isCompleted".into(), done.into());
                    let blocked = !note.blocked_by.is_empty();
                    out.insert("dependencies.isBlocked".into(), blocked.into());
                    let flag = |key: &str, out: &Map<String, Value>| {
                        out.get(key).and_then(Value::as_array).is_some_and(|a| !a.is_empty())
                    };
                    let (blocking, subtasks) = (flag("blocking", &out), flag("subtasks", &out));
                    out.insert("dependencies.isBlocking".into(), blocking.into());
                    out.insert("hasSubtasks".into(), subtasks.into());
                    out
                })
                .collect();
            let groups = filter::run(filter_query, &tasks).map_err(invalid)?;
            let pick = |items: &[usize]| items.iter().filter_map(|i| tasks.get(*i)).cloned().collect::<Vec<_>>();
            let flat: Vec<_> = groups.iter().flat_map(|(_, items)| pick(items)).collect();
            let groups: Vec<Value> =
                groups.iter().map(|(name, items)| json!({"name": name, "tasks": pick(items)})).collect();
            return Ok(json!({"total": total, "filtered": flat.len(), "tasks": flat, "groups": groups}));
        }
        let source = call.text("source").ok_or_else(|| invalid("Give source or filter"))?;
        let mut defaults = self.tasks.defaults.clone();
        defaults.today = Local::now().date_naive();
        let parsed = query::parse(source, &defaults).map_err(|errors| invalid(query::diagnostics(&errors)))?;
        let items: Vec<_> = self.tasks.index.items.iter().filter(|i| call.may_read(i.path.as_str())).cloned().collect();
        let results = parsed.run(&items, &self.tasks.query_context());
        let groups: Vec<Value> = results
            .groups
            .iter()
            .map(|group| {
                let tasks: Vec<Value> = group
                    .rows
                    .iter()
                    .map(|row| {
                        let item = row.item;
                        json!({"path": item.path.as_str(), "line": item.line + 1, "text": item.markdown,
                            "status": item.task.status.to_string(), "heading": item.heading})
                    })
                    .collect();
                json!({"headings": group.headings, "tasks": tasks})
            })
            .collect();
        Ok(json!({"total": results.total, "groups": groups}))
    }

    fn related_json(&self, call: &Call, path: &VaultPath, note: &TaskNote) -> Map<String, Value> {
        let mut out = task_json(path, note);
        let paths = |test: &dyn Fn(&TaskNote) -> bool| {
            self.readable_tasks(call).filter(|(_, n)| test(n)).map(|(p, _)| p.as_str().to_owned()).collect::<Vec<_>>()
        };
        out.insert("subtasks".into(), paths(&|n| n.projects.iter().any(|l| points_at(l, path))).into());
        out.insert("blocking".into(), paths(&|n| n.blocked_by.iter().any(|d| points_at(&d.uid, path))).into());
        out
    }

    pub(super) fn captured(&self, text: &str) -> capture::Captured {
        capture::parse(text, &capture::CaptureSettings::default(), Local::now().date_naive())
    }

    /// The parser's output, and the task it would make.
    pub(super) fn api_parse(&self, text: &str) -> Value {
        let captured = self.captured(text);
        let task = captured.task;
        let split = |value: &Option<String>| match value.as_deref().map(|v| v.split_once('T')) {
            Some(Some((d, t))) => (Some(d.to_owned()), Some(t.to_owned())),
            _ => (value.clone(), None),
        };
        let (due, due_time) = split(&task.due);
        let (scheduled, scheduled_time) = split(&task.scheduled);
        let some = |s: &str| (!s.is_empty()).then(|| s.to_owned());
        let parsed = json!({
            "title": task.title, "details": some(&captured.details), "tags": task.tags, "contexts": task.contexts,
            "projects": task.projects, "priority": some(&task.priority), "status": some(&task.status),
            "dueDate": due, "dueTime": due_time, "scheduledDate": scheduled, "scheduledTime": scheduled_time,
            "recurrence": task.recurrence, "estimate": task.time_estimate,
            "isCompleted": notes::statuses().iter().any(|s| s.completed && s.value == task.status),
        });
        let mut data = notes::encode(&task, &notes::FieldMap::default());
        data.entry("status").or_insert_with(|| "open".into());
        json!({"parsed": parsed, "taskData": data})
    }

    fn api_create(&mut self, mut note: TaskNote, details: &str, cx: &mut Context<Self>) -> Result<Value> {
        if note.title.trim().is_empty() {
            return Err(invalid("A task needs a title"));
        }
        if note.status.is_empty() {
            note.status = "open".into();
        }
        let now = now_text(Utc::now());
        note.date_created.get_or_insert_with(|| now.clone());
        note.date_modified = Some(now);
        let path = self.new_task_note(note, details, cx).map_err(failed)?;
        let note = self.tasks.index.notes.get(&path);
        let note = note.ok_or_else(|| failed(format!("{path} was written but is no task note under the settings")))?;
        Ok(task_json(&path, note).into())
    }

    /// Writes `updated` over `note`, with the undo and the checks of a click.
    fn api_save(
        &mut self,
        path: &VaultPath,
        note: &TaskNote,
        mut updated: TaskNote,
        cx: &mut Context<Self>,
    ) -> Result<Value> {
        if updated != *note {
            updated.date_modified = Some(now_text(Utc::now()));
            self.edit_task_notes(vec![(path.clone(), updated.clone())], cx);
            self.tasks_changed(std::slice::from_ref(path), false, cx);
            let now = self.tasks.index.notes.get(path);
            if now.is_none_or(|n| n == note) {
                return Err(conflict(format!("{path} changed or cannot be written; read it again")));
            }
        }
        let now = self.tasks.index.notes.get(path).ok_or_else(|| missing("The task is gone"))?;
        Ok(task_json(path, now).into())
    }

    fn api_update(
        &mut self,
        path: &VaultPath,
        note: &TaskNote,
        mut updated: TaskNote,
        details: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<Value> {
        let text = self.task_source(path, cx).ok_or_else(|| missing("The file is gone"))?;
        let front = index::front(&text).ok_or_else(|| failed("The note has no properties"))?;
        let yaml = text.get(front.clone()).ok_or_else(|| failed("The note has no properties"))?;
        let fields = &self.tasks.index.fields;
        let mut current = notes::read(yaml, fields);
        if current.title.is_empty() {
            current.title = path.stem().into();
        }
        if current != *note {
            return Err(conflict(format!("{path} changed; read it again")));
        }
        let mut next = text.clone();
        if let Some(details) = details {
            let start = text.get(front.end..).and_then(|r| r.find('\n')).map_or(text.len(), |n| front.end + n + 1);
            next.truncate(start);
            if !details.is_empty() && !next.ends_with('\n') {
                next.push('\n');
            }
            next.push_str(details);
        }
        if updated != *note {
            updated.date_modified = Some(now_text(Utc::now()));
            let properties = notes::write_named(&updated, path, fields, yaml);
            next.replace_range(front, &properties);
        }
        if next != text {
            let edit = olivin_core::Edit { range: 0..text.len(), text: next.clone() };
            self.apply_task_edits(Some(vec![(path.clone(), text, edit)]), cx);
            if self.task_source(path, cx).as_deref() != Some(next.as_str()) {
                return Err(conflict(format!("{path} changed or cannot be written; read it again")));
            }
        }
        let now = self.tasks.index.notes.get(path).ok_or_else(|| missing("The task is gone"))?;
        Ok(task_json(path, now).into())
    }

    fn api_time_summary(&self, call: &Call) -> Result<Value> {
        let zone = self.tasks.zone;
        let now = Utc::now();
        let today = now.with_timezone(&zone).date_naive();
        let period = call.text("period").unwrap_or("today");
        let back = |days| today.checked_sub_days(Days::new(days)).unwrap_or(today);
        let (mut first, mut last) = match period {
            "today" => (today, today),
            "week" => (back(u64::from(today.weekday().num_days_from_monday())), today),
            "month" => (back(u64::from(today.day0())), today),
            "all" => (NaiveDate::MIN, NaiveDate::MAX),
            other => return Err(invalid(format!("Unknown period \"{other}\": today, week, month or all"))),
        };
        if let Some(text) = call.text("from") {
            first = day(text)?;
            last = today;
        }
        if let Some(text) = call.text("to") {
            last = day(text)?;
        }
        let mut tasks: BTreeMap<&str, (i64, &str)> = BTreeMap::new();
        for (path, note) in self.readable_tasks(call) {
            let minutes = tracked(note, first, last, zone, now).num_minutes();
            if minutes > 0 {
                tasks.insert(path.as_str(), (minutes, &note.title));
            }
        }
        let total: i64 = tasks.values().map(|t| t.0).sum();
        let tasks: Vec<Value> =
            tasks.into_iter().map(|(p, (m, t))| json!({"path": p, "title": t, "minutes": m})).collect();
        Ok(json!({"period": period, "totalMinutes": total, "tasks": tasks}))
    }

    fn pomodoro_json(&self) -> Value {
        let p = &self.tasks.pomodoro;
        let zone = self.tasks.zone;
        let today = Utc::now().with_timezone(&zone).date_naive();
        let left = p.finish.map(|end| end - Utc::now()).or_else(|| p.paused());
        let stats = self.tasks.history.stats(today, today, zone);
        let total = self.tasks.history.stats(NaiveDate::MIN, NaiveDate::MAX, zone);
        json!({
            "isRunning": p.finish.is_some(),
            "isPaused": p.paused().is_some(),
            "phase": match p.phase { Phase::Focus => "work", Phase::Short => "short-break", Phase::Long => "long-break" },
            "remainingSeconds": left.map(|l| l.num_seconds().max(0)),
            "task": self.tasks.pomodoro_task.as_ref().map(VaultPath::as_str),
            "totalPomodoros": total.completed,
            "currentStreak": p.completed,
            "totalMinutesToday": stats.focus.num_minutes(),
        })
    }

    fn api_pomodoro(&mut self, action: PomodoroAction, cx: &mut Context<Self>) -> Result<Value> {
        self.pomodoro(action, cx).map_err(conflict)?;
        Ok(self.pomodoro_json())
    }

    /// The task of the Pomodoro, to change its time entries with `run`.
    fn with_pomodoro_task<T>(
        &mut self,
        cx: &mut Context<Self>,
        run: impl FnOnce(&mut Self, Option<&mut TaskNote>) -> T,
    ) -> T {
        let found =
            self.tasks.pomodoro_task.clone().and_then(|p| Some((p.clone(), self.tasks.index.notes.get(&p)?.clone())));
        let Some((path, note)) = found else { return run(self, None) };
        let mut updated = note.clone();
        let out = run(self, Some(&mut updated));
        if updated != note {
            self.edit_task_notes(vec![(path.clone(), updated)], cx);
            self.tasks_changed(&[path], false, cx);
        }
        out
    }

    /// Stops the running session and keeps it in the history.
    fn end_session(&mut self, cx: &mut Context<Self>) -> bool {
        let now = Utc::now();
        let session = self.with_pomodoro_task(cx, |this, task| this.tasks.pomodoro.stop(now, task));
        if let Some(usual) = self.tasks.pomodoro_usual.take() {
            self.tasks.pomodoro.intervals = usual;
        }
        let Some(session) = session else { return false };
        let kind = if session.completed { "pomodoro.completed" } else { "pomodoro.interrupted" };
        let data = session_json(&session);
        self.tasks.history.save(session, true);
        self.announce(kind, vec![], data, cx);
        true
    }

    pub(in crate::workspace) fn pomodoro(
        &mut self,
        action: PomodoroAction,
        cx: &mut Context<Self>,
    ) -> std::result::Result<(), String> {
        let now = Utc::now();
        match action {
            PomodoroAction::Start(task, minutes) => {
                if self.tasks.pomodoro.finish.is_some() {
                    return Err("A Pomodoro runs already".into());
                }
                let fresh = self.tasks.pomodoro.paused().is_none();
                if task.is_some() {
                    self.tasks.pomodoro_task = task;
                } else if fresh {
                    self.tasks.pomodoro_task = None;
                }
                if let Some(minutes) = minutes.filter(|_| fresh) {
                    let p = &mut self.tasks.pomodoro;
                    self.tasks.pomodoro_usual.get_or_insert(p.intervals.clone());
                    match p.phase {
                        Phase::Focus => p.intervals.focus = minutes,
                        Phase::Short => p.intervals.short = minutes,
                        Phase::Long => p.intervals.long = minutes,
                    }
                }
                if !self.with_pomodoro_task(cx, |this, task| this.tasks.pomodoro.start(now, task)) {
                    return Err("The Pomodoro cannot start".into());
                }
                let data = self.pomodoro_json();
                self.announce("pomodoro.started", vec![], data, cx);
            }
            PomodoroAction::Resume => {
                if self.tasks.pomodoro.paused().is_none() {
                    return Err("No Pomodoro is paused".into());
                }
                return self.pomodoro(PomodoroAction::Start(None, None), cx);
            }
            PomodoroAction::Pause => {
                if !self.with_pomodoro_task(cx, |this, task| this.tasks.pomodoro.pause(now, task)) {
                    return Err("No Pomodoro runs".into());
                }
            }
            PomodoroAction::Stop => {
                if !self.end_session(cx) {
                    return Err("No Pomodoro runs".into());
                }
            }
            PomodoroAction::Reset => {
                self.end_session(cx);
                self.tasks.pomodoro.reset(now, None);
            }
            PomodoroAction::Break { long } => {
                self.end_session(cx);
                self.tasks.pomodoro.phase = if long { Phase::Long } else { Phase::Short };
                return self.pomodoro(PomodoroAction::Start(None, None), cx);
            }
        }
        self.refresh_clocks(cx);
        Ok(())
    }

    /// Ends a session whose time is up. `true` when one ended.
    pub(super) fn pomodoro_tick(&mut self, now: DateTime<Utc>, cx: &mut Context<Self>) -> bool {
        let session = self.with_pomodoro_task(cx, |this, task| this.tasks.pomodoro.tick(now, task));
        let Some(session) = session else { return false };
        if let Some(usual) = self.tasks.pomodoro_usual.take() {
            self.tasks.pomodoro.intervals = usual;
        }
        self.report(format!("{:?} complete", session.phase), cx);
        let data = session_json(&session);
        self.tasks.history.save(session, true);
        self.announce("pomodoro.completed", vec![], data, cx);
        true
    }

    /// Writes the default Base files of task notes, over the files that are there.
    fn api_default_bases(&mut self, cx: &mut Context<Self>) -> Result<Value> {
        let tag = match &self.tasks.index.identifier {
            notes::Identifier::Tag(tag) => format!("file.hasTag(\"{}\")", tag.replace('"', "")),
            notes::Identifier::Property { key, value } => {
                format!("note[\"{}\"] == \"{}\"", key.replace('"', ""), value.replace('"', ""))
            }
        };
        let key = |name: &str| self.tasks.index.fields.key(name).to_owned();
        let (status, due, scheduled, priority) = (key("status"), key("due"), key("scheduled"), key("priority"));
        let files = [
            ("tasks-default.base", "Tasks", format!("sort:\n      - property: {due}\n        direction: ASC\n")),
            (
                "by-status-default.base",
                "By status",
                format!("groupBy:\n      property: {status}\n      direction: ASC\n"),
            ),
            (
                "agenda-default.base",
                "Agenda",
                format!("sort:\n      - property: {scheduled}\n        direction: ASC\n"),
            ),
        ];
        let (mut created, mut updated, mut skipped) = (vec![], vec![], vec![]);
        for (file, name, extra) in files {
            let text = format!(
                "filters:\n  and:\n    - '{tag}'\nviews:\n  - type: table\n    name: {name}\n    order:\n      - \
                 file.name\n      - {status}\n      - {priority}\n      - {due}\n      - {scheduled}\n    {extra}"
            );
            let path = VaultPath::new(&format!("TaskNotes/Views/{file}")).ok_or_else(|| failed("Invalid path"))?;
            match self.task_source(&path, cx) {
                Some(old) if old == text => skipped.push(path.to_string()),
                Some(old) => {
                    let edit = olivin_core::Edit { range: 0..old.len(), text };
                    self.apply_task_edits(Some(vec![(path.clone(), old, edit)]), cx);
                    updated.push(path.to_string());
                }
                None => {
                    if let Some(folder) = path.parent() {
                        // The folder may be there already.
                        drop(self.session.vault().create_folder(&folder));
                    }
                    self.session.vault().create_new(&path, &text).map_err(|e| failed(format!("{path}: {e}")))?;
                    self.wrote_file(&path, &text, cx);
                    created.push(path.to_string());
                }
            }
        }
        Ok(json!({"created": created, "updated": updated, "skipped": skipped}))
    }
}

/// The events of `all` that touch a day from `from` to `to`.
pub(super) fn in_range(
    event: &ics::Event,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    zone: chrono_tz::Tz,
) -> bool {
    let first = event.start.with_timezone(&zone).date_naive();
    let last = event.end.with_timezone(&zone).date_naive();
    from.is_none_or(|d| last >= d) && to.is_none_or(|d| first <= d)
}

#[cfg(test)]
#[path = "agent_api_tasks_tests.rs"]
mod tests;
