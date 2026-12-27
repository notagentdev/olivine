//! The words for tasks, as TaskNotes' command line has them: `task`, `time`, `pomodoro` (F51, X07). Each is one method
//! `tasks.*` of the running app; a task named by its title or a part of it is looked up first.

use std::io::Write;

use olivin_agent_api::Client;
use serde_json::{Map, Value, json};

use crate::{Failure, client_failure, pretty, wrong_use};

pub(crate) const USAGE: &str = "\
       olivin-cli task capture|list|query|show|update|done|archive|delete [<task>] [<field>=<value> ...] [--json]
       olivin-cli time start|stop|status [<task>] [description=<text>] [--json]
       olivin-cli pomodoro status|start|pause|resume|stop|short-break|long-break [<task>] [duration=<minutes>] [--json]
a <task> is path=<path>, title=<title>, query=<words>, or one word that is a path or a title
";

/// The keys that set a field of a task, with the name of the field.
const FIELDS: &[(&str, &str)] = &[
    ("title", "title"),
    ("details", "details"),
    ("status", "status"),
    ("priority", "priority"),
    ("due", "due"),
    ("scheduled", "scheduled"),
    ("tags", "tags"),
    ("contexts", "contexts"),
    ("projects", "projects"),
    ("recurrence", "recurrence"),
    ("recurrence-anchor", "recurrence_anchor"),
    ("reminders", "reminders"),
    ("estimate", "timeEstimate"),
];

#[derive(Default)]
pub(crate) struct Words {
    group: String,
    verb: String,
    free: Vec<String>,
    named: Vec<(String, String)>,
    literal: bool,
    json: bool,
}

pub(crate) fn parse(group: &str, args: &[String]) -> Result<Words, Failure> {
    let verbs: &[&str] = match group {
        "task" => &["capture", "list", "query", "show", "update", "done", "archive", "delete"],
        "time" => &["start", "stop", "status"],
        _ => &["status", "start", "pause", "resume", "stop", "short-break", "long-break"],
    };
    let verb = args.first().filter(|v| verbs.contains(&v.as_str()));
    let Some(verb) = verb else {
        return Err(wrong_use(format!("olivin-cli {group} needs one of: {}", verbs.join(", "))));
    };
    let mut words = Words { group: group.into(), verb: verb.clone(), ..Default::default() };
    let known = ["path", "query", "text", "source", "filter", "description", "duration", "date", "limit", "offset"];
    for arg in args.iter().skip(1) {
        match arg.as_str() {
            "--json" => words.json = true,
            "literal" | "--literal" => words.literal = true,
            other => match other.split_once('=') {
                Some((key, value)) if known.contains(&key) || FIELDS.iter().any(|f| f.0 == key) => {
                    words.named.push((key.into(), value.into()));
                }
                _ if other.starts_with("--") => return Err(wrong_use(format!("olivin-cli has no option {other}"))),
                _ => words.free.push(other.into()),
            },
        }
    }
    Ok(words)
}

/// `due:-PT1H;scheduled:-PT30M;at:2026-04-02T09:00`, or a JSON array as TaskNotes stores reminders.
fn reminders(text: &str) -> Result<Value, Failure> {
    if text.trim_start().starts_with('[') {
        return serde_json::from_str(text).map_err(|e| wrong_use(format!("reminders is JSON: {e}")));
    }
    text.split(';')
        .filter(|s| !s.trim().is_empty())
        .enumerate()
        .map(|(i, part)| {
            let (kind, value) = part.trim().split_once(':').ok_or_else(|| {
                wrong_use(format!("a reminder is due:<offset>, scheduled:<offset> or at:<time>, not \"{part}\""))
            })?;
            let id = format!("rem-{i}");
            match kind {
                "due" | "scheduled" => Ok(json!({"id": id, "type": "relative", "relatedTo": kind, "offset": value})),
                "at" => Ok(json!({"id": id, "type": "absolute", "absoluteTime": value})),
                other => Err(wrong_use(format!("unknown reminder \"{other}\""))),
            }
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Value::Array)
}

impl Words {
    fn named(&self, key: &str) -> Option<&str> {
        self.named.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    /// The fields the call sets.
    fn fields(&self, with_title: bool) -> Result<Map<String, Value>, Failure> {
        let mut out = Map::new();
        for (key, value) in &self.named {
            let Some(&(_, field)) = FIELDS.iter().find(|f| f.0 == key) else { continue };
            if field == "title" && !with_title {
                continue;
            }
            let value = match field {
                "tags" | "contexts" | "projects" => {
                    value.split(',').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().into()
                }
                "reminders" => reminders(value)?,
                "timeEstimate" if !value.is_empty() => {
                    value.parse::<u32>().map_err(|_| wrong_use(format!("estimate is minutes, not \"{value}\"")))?.into()
                }
                _ => Value::from(value.as_str()),
            };
            out.insert(field.into(), value);
        }
        Ok(out)
    }

    fn selects(&self) -> bool {
        !self.free.is_empty() || ["path", "title", "query"].iter().any(|k| self.named(k).is_some())
    }

    /// The path of the task the words name.
    fn task(&self, client: &mut Client) -> Result<String, Failure> {
        if let Some(path) = self.named("path") {
            return Ok(path.into());
        }
        let free = self.free.join(" ");
        if free.ends_with(".md") {
            return Ok(free);
        }
        let title = self.named("title").filter(|_| self.verb != "update");
        let query = self.named("query");
        if title.is_none() && query.is_none() && free.is_empty() {
            return Err(wrong_use(format!("{} {} needs a task: path=, title= or query=", self.group, self.verb)));
        }
        let listed = client.call("tasks.list", Map::new()).map_err(client_failure)?;
        let tasks: Vec<(&str, &str)> = listed
            .get("tasks")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|t| Some((t.get("path")?.as_str()?, t.get("title")?.as_str()?)))
            .collect();
        let exact = title.unwrap_or(&free).to_lowercase();
        let mut found: Vec<_> =
            if query.is_none() { tasks.iter().filter(|(_, t)| t.to_lowercase() == exact).collect() } else { vec![] };
        // A part of the title: every word in it.
        if found.is_empty() && title.is_none() {
            let wanted = query.map_or_else(|| free.to_lowercase(), str::to_lowercase);
            found = tasks
                .iter()
                .filter(|(_, t)| {
                    let t = t.to_lowercase();
                    wanted.split_whitespace().all(|w| t.contains(w))
                })
                .collect();
        }
        match found.as_slice() {
            [(path, _)] => Ok((*path).into()),
            [] => Err(crate::app_failure("not_found", "no task matches")),
            more => Err(crate::app_failure(
                "conflict",
                format!("more than one task matches: {}", more.iter().map(|t| t.0).collect::<Vec<_>>().join(", ")),
            )),
        }
    }

    /// The method and its params; calls the app only to find a task.
    fn call(&self, client: &mut Client) -> Result<(&'static str, Map<String, Value>), Failure> {
        let mut params = Map::new();
        let text = |params: &mut Map<String, Value>, key: &str, value: Option<&str>| {
            if let Some(value) = value {
                params.insert(key.into(), value.into());
            }
        };
        let number = |params: &mut Map<String, Value>, key: &str, value: Option<&str>| {
            if let Some(value) = value {
                let n = value.parse::<i64>().map_err(|_| wrong_use(format!("{key} is a whole number")))?;
                params.insert(key.into(), n.into());
            }
            Ok::<_, Failure>(())
        };
        let method = match (self.group.as_str(), self.verb.as_str()) {
            ("task", "capture") => {
                let free = self.free.join(" ");
                let said = self.named("text").map(str::to_owned).unwrap_or(free);
                let said = if said.is_empty() { self.named("title").unwrap_or_default().to_owned() } else { said };
                if said.is_empty() {
                    return Err(wrong_use("task capture needs a text"));
                }
                params.insert("text".into(), said.into());
                if self.literal {
                    params.insert("literal".into(), true.into());
                }
                let fields = self.fields(true)?;
                if !fields.is_empty() {
                    params.insert("task".into(), fields.into());
                }
                "tasks.capture"
            }
            ("task", "list") => {
                number(&mut params, "limit", self.named("limit"))?;
                number(&mut params, "offset", self.named("offset"))?;
                "tasks.list"
            }
            ("task", "query") => {
                if let Some(filter) = self.named("filter") {
                    let filter: Value =
                        serde_json::from_str(filter).map_err(|e| wrong_use(format!("filter is JSON: {e}")))?;
                    params.insert("filter".into(), filter);
                } else {
                    let free = self.free.join("\n");
                    let source = self.named("source").unwrap_or(&free);
                    if source.is_empty() {
                        return Err(wrong_use("task query needs a query or filter="));
                    }
                    params.insert("source".into(), source.into());
                }
                "tasks.query"
            }
            ("task", verb) => {
                params.insert("path".into(), self.task(client)?.into());
                match verb {
                    "show" => "tasks.get",
                    "update" => {
                        let fields = self.fields(true)?;
                        if fields.is_empty() {
                            return Err(wrong_use("task update needs at least one field=value"));
                        }
                        params.insert("task".into(), fields.into());
                        "tasks.update"
                    }
                    "done" => {
                        text(&mut params, "date", self.named("date"));
                        "tasks.complete"
                    }
                    "archive" => "tasks.archive",
                    _ => "tasks.delete",
                }
            }
            ("time", "start") => {
                params.insert("path".into(), self.task(client)?.into());
                text(&mut params, "description", self.named("description"));
                "tasks.start"
            }
            ("time", verb) => {
                if self.selects() {
                    params.insert("path".into(), self.task(client)?.into());
                }
                if verb == "stop" { "tasks.stop" } else { "tasks.status" }
            }
            (_, "status") => "tasks.pomodoro_status",
            (_, "start") => {
                if self.selects() {
                    params.insert("path".into(), self.task(client)?.into());
                }
                number(&mut params, "duration", self.named("duration"))?;
                "tasks.pomodoro_start"
            }
            (_, "pause") => "tasks.pomodoro_pause",
            (_, "resume") => "tasks.pomodoro_resume",
            (_, "stop") => "tasks.pomodoro_stop",
            (_, rest) => {
                if rest == "long-break" {
                    params.insert("long".into(), true.into());
                }
                "tasks.pomodoro_break"
            }
        };
        Ok((method, params))
    }
}

/// A result as lines a person reads: one line per task or session, else `key: value`.
fn readable(value: &Value, out: &mut String, indent: usize) {
    let pad = " ".repeat(indent);
    match value {
        Value::Object(map) if map.contains_key("path") && map.contains_key("title") => {
            let text = |k: &str| map.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
            out.push_str(&pad);
            if let Some(status) = text("status") {
                out.push_str(&format!("[{status}] "));
            }
            out.push_str(&format!("{} ({})", text("title").unwrap_or_default(), text("path").unwrap_or_default()));
            for key in ["priority", "due", "scheduled", "startTime"] {
                if let Some(value) = text(key) {
                    out.push_str(&format!(" {key}={value}"));
                }
            }
            if let Some(minutes) = map.get("minutes").or_else(|| map.get("totalMinutes")) {
                out.push_str(&format!(" minutes={minutes}"));
            }
            out.push('\n');
        }
        Value::Object(map) => {
            for (key, value) in map {
                match value {
                    Value::Array(_) | Value::Object(_) => {
                        out.push_str(&format!("{pad}{key}:\n"));
                        readable(value, out, indent + 2);
                    }
                    Value::Null => {}
                    Value::String(s) => out.push_str(&format!("{pad}{key}: {s}\n")),
                    other => out.push_str(&format!("{pad}{key}: {other}\n")),
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                readable(item, out, indent);
            }
        }
        Value::String(s) => out.push_str(&format!("{pad}{s}\n")),
        other => out.push_str(&format!("{pad}{other}\n")),
    }
}

pub(crate) fn run(words: &Words, client: &mut Client, stdout: &mut dyn Write) -> Result<(), Failure> {
    let (method, params) = words.call(client)?;
    let result = client.call(method, params).map_err(client_failure)?;
    let text = if words.json {
        format!("{}\n", pretty(&result))
    } else {
        let mut text = String::new();
        readable(&result, &mut text, 0);
        text
    };
    let _ = write!(stdout, "{text}");
    Ok(())
}
